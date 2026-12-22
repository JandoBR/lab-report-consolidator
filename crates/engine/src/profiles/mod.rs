//! Consolidation profiles.
//!
//! A profile determines how the consolidated sheet of a table type is built
//! (a single sheet, which may contain several stacked blocks). Profiles are
//! **predefined** in the engine; the app only assigns them by header
//! signature.
//!
//! Each profile is a native Rust function ([`NativeFn`]) that assembles the
//! blocks of its sheet.
//!
//! Profiles have a status ([`ProfileStatus`]) so that old ones can be kept as
//! archived when a new variation appears.
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::models::{meta_get, normalize_text, TableGroup};
use crate::settings::ExtractionSettings;

mod biogas;
mod estabilidad;
pub mod indices;
mod limits;
mod lixiviado;
mod material_particulado;
mod pivot;
mod pma;
mod wqi;

pub(crate) use limits::BELOW_DETECTION_NOTE;
pub use limits::{
    default_limits, limit_key, limit_summary, list_norms, norm_name, parse_measurement,
    unit_factor, LimitStatus, NormInfo, DEFAULT_NORM,
};
pub use pivot::{correct_table, supplement_values};
pub use wqi::{wqi_summary, WqiSummary};

use estabilidad::estabilidad_profile;
use indices::{ica_profile, icomo_profile, icosus_profile};
use lixiviado::lixiviado_profile;
use material_particulado::material_particulado_profile;
use pivot::{apply_row_renames, normalized_renames, pivot_profile};
use pma::pma_profile;
use wqi::{bc_wqi_profile, ccme_wqi_profile};

use biogas::biogas_profile;

pub const DEFAULT_PROFILE: &str = "default";
pub(crate) const PMA_PROFILE: &str = "pma";

/// Key of the matrix block: the indices and the WQI share it, so when composing
/// a composite sheet it is written **only once**.
pub const MATRIX_DEDUP_KEY: &str = "matriz";

pub fn default_profile_id() -> String {
    DEFAULT_PROFILE.to_string()
}

/// A consolidation output: which profile to use and with which parameters.
/// A table type can have several outputs (e.g. BC WQI and CCME WQI).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutputConfig {
    /// Stable identifier (e.g. "bc_wqi", "ccme_wqi").
    pub id: String,
    /// Consolidation profile (see `registry()`).
    pub profile: String,
    /// Whether this output is included in the view/export.
    #[serde(default = "output_enabled_by_default")]
    pub enabled: bool,
    /// Profile parameters (free-form JSON).
    #[serde(default)]
    pub params: serde_json::Value,
}

fn output_enabled_by_default() -> bool {
    true
}

impl OutputConfig {
    pub fn new(id: impl Into<String>, profile: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            profile: profile.into(),
            enabled: true,
            params: serde_json::Value::Null,
        }
    }
}

/// Pre-multi-output format, used only for the deserialization migration.
#[derive(Deserialize)]
struct LegacyTableConfig {
    #[serde(default)]
    hidden: Vec<String>,
    #[serde(default)]
    order: Vec<String>,
    #[serde(default)]
    renames: HashMap<String, String>,
    #[serde(default = "default_profile_id")]
    profile: String,
    #[serde(default)]
    params: serde_json::Value,
    #[serde(default)]
    decimal_point: bool,
    #[serde(default)]
    compose: bool,
    #[serde(default)]
    outputs: Option<Vec<OutputConfig>>,
}

/// Configuration of a table type: columns and one or more consolidation
/// outputs (each with its own profile and parameters).
#[derive(Debug, Clone, Serialize)]
pub struct TableConfig {
    #[serde(default)]
    pub hidden: Vec<String>,
    #[serde(default)]
    pub order: Vec<String>,
    #[serde(default)]
    pub renames: HashMap<String, String>,
    pub outputs: Vec<OutputConfig>,
    /// The reports of this type write numbers with a decimal dot (`0.5`)
    /// instead of a comma: they are converted when read.
    #[serde(default)]
    pub decimal_point: bool,
    /// Stacks **all** the enabled outputs of the group on **a single sheet**
    /// (e.g. the matrix and its indices, like the model workbook), instead of
    /// one sheet per output.
    #[serde(default)]
    pub compose: bool,
}

impl<'de> Deserialize<'de> for TableConfig {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let legacy = LegacyTableConfig::deserialize(deserializer)?;
        let outputs = legacy.outputs.unwrap_or_else(|| {
            vec![OutputConfig {
                id: legacy.profile.clone(),
                profile: legacy.profile,
                enabled: true,
                params: legacy.params,
            }]
        });
        Ok(Self {
            hidden: legacy.hidden,
            order: legacy.order,
            renames: legacy.renames,
            outputs,
            decimal_point: legacy.decimal_point,
            compose: legacy.compose,
        })
    }
}

impl Default for TableConfig {
    fn default() -> Self {
        Self {
            hidden: Vec::new(),
            order: Vec::new(),
            renames: HashMap::new(),
            outputs: vec![OutputConfig::new("default", "default")],
            decimal_point: false,
            compose: false,
        }
    }
}

/// Configuration per table signature.
pub type TableConfigs = HashMap<String, TableConfig>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProfileStatus {
    Active,
    Archived,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub status: ProfileStatus,
    /// Programs (see `program_for`) in which this profile **activates itself**
    /// when a new group appears. Empty = it does not activate itself.
    #[serde(default)]
    pub programs: Vec<String>,
}

/// A block inside the consolidated sheet: a table with its header.
#[derive(Debug, Clone, Serialize)]
pub struct ProfileBlock {
    /// Optional title written above the block.
    pub title: Option<String>,
    pub columns: Vec<String>,
    /// How many leading columns are provenance/identifiers (not data).
    pub data_start: usize,
    /// Columns that always hold text even when `parse_numbers` is on
    /// (provenance/identifiers that a custom order may have moved elsewhere).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub text_columns: Vec<usize>,
    pub rows: Vec<Vec<String>>,
    /// Centre the header and the values in their columns (stability tables).
    #[serde(default)]
    pub centered: bool,
    /// Multi-level header rows, written above `columns`. Each row carries its
    /// label in the first cell and one value per column (e.g.
    /// `["FECHA", "2026-04-13", ...]`). Empty in the `default` profile.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_header_rows: Vec<Vec<String>>,
    /// Per-cell highlighting (same shape as `rows`): `true` paints the cell
    /// (e.g. values that exceed a limit). Empty = no highlighting.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub highlights: Vec<Vec<bool>>,
    /// Indices of the columns painted yellow (e.g. the legal limit).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub limit_columns: Vec<usize>,
    /// Hand-written cells (same shape as `rows`). For the preview only: in the
    /// Excel file they are not distinguished.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub manual: Vec<Vec<bool>>,
    /// Cells that count as a violation only because the laboratory does not
    /// measure below the legal limit (`<0,50` with a limit of 0.2). Same shape
    /// as `rows`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub below_detection: Vec<Vec<bool>>,
    /// Columns of samples that are distinguished with a soft colour (e.g. the
    /// reference samples next to the landfill ones), as in the model workbook.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tinted_columns: Vec<usize>,
    /// Rows painted with an accent colour (gold), e.g. the index value
    /// (ICOMO/ICOSUS/ICA), as in the model workbook.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accent_rows: Vec<usize>,
    /// Repeatable-block mark: when stacking outputs on a composite sheet, two
    /// blocks with the same key are written **only once** (e.g. the matrix,
    /// which the indices and the WQI share). `None` = always written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dedup_key: Option<String>,
}

impl ProfileBlock {
    pub fn column_count(&self) -> usize {
        self.columns.len()
    }
}

/// Where to take the value of a header cell or of the identity of a column
/// (one sample).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "from", rename_all = "snake_case")]
pub enum FieldSource {
    /// A sample metadata key (e.g. `Código Muestra`).
    Meta { key: String },
    /// A data column of the row (e.g. `UNIDADES`).
    Column { name: String },
    /// The `YYYY-MM-DD` date taken from the file name.
    FilenameDate,
    /// The n-th alphanumeric token of the file name (0-based).
    FilenamePart { index: usize },
    /// A constant value.
    Const { value: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeaderLevel {
    /// Label of the row (e.g. `FECHA`).
    pub label: String,
    pub source: FieldSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DuplicateMode {
    First,
    Last,
    Join,
    Sum,
    Average,
}

impl Default for DuplicateMode {
    fn default() -> Self {
        DuplicateMode::First
    }
}

/// Standard of quality criteria by water use and its manual adjustments.
/// It is **shared** configuration: the pivot (column "Límite") and the WQI
/// indices (BC and CCME) use it alike, so the limit logic is not tied to a
/// single profile.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LimitParams {
    /// Standard of quality criteria by use (`list_norms`). If missing or
    /// unknown, the agricultural one is used.
    #[serde(default)]
    pub norm: Option<String>,
    /// Limits overridden by hand, **per standard**: `{"agricola": [...]}`.
    /// They only affect the standard with that key; switching standards does
    /// not mix them.
    #[serde(default, deserialize_with = "deserialize_norm_limits")]
    pub limits: BTreeMap<String, Vec<LimitEntry>>,
    /// Names confirmed by the user: name in the report → limit parameter.
    #[serde(default)]
    pub aliases: BTreeMap<String, String>,
    /// Discarded suggestions: limit parameter → names in the report that are
    /// **not** that parameter.
    #[serde(default)]
    pub rejected: BTreeMap<String, Vec<String>>,
}

/// Parameters of the `pivote` profile. All of them are optional: if missing,
/// the profile deduces them from the group headers and metadata. That way,
/// choosing the profile works without configuring anything, and `params` is
/// only used to fine-tune.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PivotParams {
    /// Data column whose values will be the rows (e.g. `VARIABLE`).
    #[serde(default)]
    pub row_key: Option<String>,
    /// Data column whose value goes into each cell (e.g. `RESULTADO`).
    #[serde(default)]
    pub value: Option<String>,
    /// Fields that identify a column (one sample).
    #[serde(default)]
    pub column_key: Vec<FieldSource>,
    /// Header rows placed above the matrix.
    #[serde(default)]
    pub header_levels: Vec<HeaderLevel>,
    /// Label of the top-left corner (e.g. `PARÁMETROS`).
    #[serde(default)]
    pub row_header_label: Option<String>,
    /// Renames the **rows** (the parameters): `{"ALUMINIO TOTAL": "Aluminio"}`.
    /// The key is compared without accents or capitals. Unlike
    /// `TableConfig.renames` (which renames report columns), this changes the
    /// labels of the matrix and of the index blocks.
    #[serde(default)]
    pub row_renames: HashMap<String, String>,
    /// What to do when there is more than one value for the same row and
    /// column.
    #[serde(default)]
    pub on_duplicate: DuplicateMode,
    /// Keys to sort the columns (`header_levels` labels, e.g.
    /// `["SITIO", "FECHA"]`), with natural comparison. Empty = natural order of
    /// the files.
    #[serde(default)]
    pub column_sort: Vec<String>,
    /// Explicit manual order by column id; it wins over `column_sort`.
    #[serde(default)]
    pub column_order: Vec<String>,
    /// Shows the "Límite" column (Decreto 1076) and highlights the values that
    /// do not comply, with the standard chosen in `limits`.
    #[serde(default)]
    pub show_limits: bool,
    /// One "Límite" column per standard in this list (e.g. discharge and
    /// reuse), in order, after the label column. If empty, `show_limits` is
    /// used with the active standard.
    #[serde(default)]
    pub limit_norms: Vec<String>,
    /// Standard and manual limit adjustments (shared with the WQI indices).
    #[serde(flatten)]
    pub limits: LimitParams,
}

/// Writes a calculated number with a decimal comma, like the report values:
/// that way the sheet uses a single convention and `maybe_number` recognizes it.
fn format_number(value: f64) -> String {
    if value.fract().abs() < f64::EPSILON {
        format!("{}", value as i64)
    } else {
        format!("{value}").replace('.', ",")
    }
}

/// "Natural" comparison: numeric runs are compared as numbers, so that `P2`
/// comes before `P11`.
fn natural_cmp(a: &str, b: &str) -> Ordering {
    let a = a.as_bytes();
    let b = b.as_bytes();
    let (mut i, mut j) = (0usize, 0usize);
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let (num_a, next_a) = number_run(a, i);
            let (num_b, next_b) = number_run(b, j);
            match compare_number_runs(num_a, num_b) {
                Ordering::Equal => {
                    i = next_a;
                    j = next_b;
                }
                other => return other,
            }
        } else {
            match a[i].to_ascii_lowercase().cmp(&b[j].to_ascii_lowercase()) {
                Ordering::Equal => {
                    i += 1;
                    j += 1;
                }
                other => return other,
            }
        }
    }
    (a.len() - i).cmp(&(b.len() - j))
}

/// Strips the accents (and the ñ) to sort alphabetically as expected in
/// Spanish: «ÁCIDO» comes before «ALCALINIDAD».
fn fold_accents(text: &str) -> String {
    text.chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            other => other,
        })
        .collect()
}

/// Alphabetical order for parameter names: without accents, ignoring capitals
/// and with numeric runs compared as numbers.
fn alpha_cmp(a: &str, b: &str) -> Ordering {
    natural_cmp(&fold_accents(a), &fold_accents(b))
}

fn number_run(bytes: &[u8], start: usize) -> (&[u8], usize) {
    let mut end = start;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    (&bytes[start..end], end)
}

fn compare_number_runs(a: &[u8], b: &[u8]) -> Ordering {
    let trimmed_a = trim_zeros(a);
    let trimmed_b = trim_zeros(b);
    trimmed_a
        .len()
        .cmp(&trimmed_b.len())
        .then_with(|| trimmed_a.cmp(trimmed_b))
}

fn trim_zeros(mut bytes: &[u8]) -> &[u8] {
    while bytes.len() > 1 && bytes[0] == b'0' {
        bytes = &bytes[1..];
    }
    bytes
}

/// Measurements of the same samples that come in **another** report type
/// (e.g. molybdenum, which another laboratory measures): parameter → sample →
/// value. [`supplement_values`] calculates them and the app passes them in
/// `params`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SupplementParams {
    #[serde(default)]
    pub supplement: BTreeMap<String, BTreeMap<String, String>>,
}

/// Regulatory limit of a parameter. It may have a lower and/or an upper bound.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LimitEntry {
    pub parameter: String,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    #[serde(default)]
    pub unit: Option<String>,
    /// Text to show in the "Límite" column instead of the calculated one.
    #[serde(default)]
    pub label: Option<String>,
    /// Other names under which the laboratory may report the parameter.
    #[serde(default)]
    pub aliases: Vec<String>,
}

/// Hand-written values for a parameter (e.g. an assay done by another
/// laboratory that does not come in the report).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ManualEntry {
    /// Value for the samples in `filled` that carry no data.
    #[serde(default)]
    pub all: Option<String>,
    /// Samples to which `all` was applied (the ones present when it was
    /// written). Those that arrive later stay empty until someone reviews them.
    #[serde(default)]
    pub filled: Vec<String>,
    /// Value for a specific sample (by column id); it replaces the one from the
    /// report.
    #[serde(default)]
    pub samples: BTreeMap<String, String>,
}

/// Parameters of a WQI index profile (`bc_wqi`, `ccme_wqi`).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WqiParams {
    /// Standard and manual limit adjustments (shared with the pivot).
    #[serde(flatten)]
    pub limits: LimitParams,
    /// How to build the base matrix (variable × sample).
    #[serde(default)]
    pub pivot: PivotParams,
    /// Column sort keys (they apply to the base matrix).
    #[serde(default)]
    pub column_sort: Vec<String>,
    /// Manual column order (wins over `column_sort`).
    #[serde(default)]
    pub column_order: Vec<String>,
}

/// Accepts the old shape of `limits` (a flat list) as if it belonged to the
/// agricultural standard, so saved settings do not break.
#[derive(Deserialize)]
#[serde(untagged)]
enum NormLimitsCompat {
    ByNorm(BTreeMap<String, Vec<LimitEntry>>),
    Flat(Vec<LimitEntry>),
}

fn deserialize_norm_limits<'de, D>(
    deserializer: D,
) -> Result<BTreeMap<String, Vec<LimitEntry>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(match NormLimitsCompat::deserialize(deserializer)? {
        NormLimitsCompat::ByNorm(map) => map,
        NormLimitsCompat::Flat(list) => {
            let mut map = BTreeMap::new();
            if !list.is_empty() {
                map.insert(DEFAULT_NORM.to_string(), list);
            }
            map
        }
    })
}

/// Hand-written values that accompany the `params` of a matrix profile
/// (`pivote` and `bc_wqi`). The app fills them from what is saved in the
/// project; they are not part of the shared configuration.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ManualParams {
    /// Project values, per parameter.
    #[serde(default)]
    pub manual: BTreeMap<String, ManualEntry>,
}

type NativeFn =
    fn(&TableGroup, &TableConfig, &OutputConfig, &ExtractionSettings) -> Vec<ProfileBlock>;

pub struct ProfileDef {
    pub info: ProfileInfo,
    pub imp: NativeFn,
}

fn info(
    id: &str,
    name: &str,
    description: &str,
    status: ProfileStatus,
    programs: &[&str],
) -> ProfileInfo {
    ProfileInfo {
        id: id.to_string(),
        name: name.to_string(),
        description: description.to_string(),
        status,
        programs: programs.iter().map(|program| program.to_string()).collect(),
    }
}

/// Registry of profiles. New profiles are added here; to keep an old one it is
/// enough to leave it with the [`ProfileStatus::Archived`] status.
pub fn registry() -> &'static [ProfileDef] {
    static REGISTRY: OnceLock<Vec<ProfileDef>> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        vec![
            ProfileDef {
                info: info(
                    DEFAULT_PROFILE,
                    "Lista de mediciones",
                    "Una fila por medición, con el archivo y la página de dónde salió. Es el formato más simple.",
                    ProfileStatus::Active,
                    &[],
                ),
                imp: crate::excel::default_group_profile,
            },
            ProfileDef {
                info: info(
                    "pivote",
                    "Tabla comparativa",
                    "Cada variable en una fila y cada muestra en una columna, para compararlas lado a lado. Base de los índices.",
                    // Active but never selected by itself: the default for a
                    // table is the measurement list; the matrix is chosen by hand.
                    ProfileStatus::Active,
                    &[],
                ),
                imp: pivot_profile,
            },
            ProfileDef {
                info: info(
                    "lixiviado",
                    "Eficiencia de lixiviado",
                    "Crudo contra tratado, con el porcentaje de remoción de cada parámetro (`1 − tratado/crudo × 100`), las tablas de reúso y vertimiento y la lista de análisis y reporte.",
                    ProfileStatus::Active,
                    &["agua_lixiviado"],
                ),
                imp: lixiviado_profile,
            },
            ProfileDef {
                info: info(
                    "bc_wqi",
                    "Índice BC WQI",
                    "Mide el cumplimiento de los límites del Decreto 1076 con el índice BC WQI (un valor por período).",
                    ProfileStatus::Active,
                    &["agua_subterranea"],
                ),
                imp: bc_wqi_profile,
            },
            ProfileDef {
                info: info(
                    "ccme_wqi",
                    "Índice CCME WQI",
                    "Mide el cumplimiento de los límites del Decreto 1076 con el índice CCME WQI (alcance, frecuencia y amplitud).",
                    ProfileStatus::Active,
                    &["agua_subterranea"],
                ),
                imp: ccme_wqi_profile,
            },
            ProfileDef {
                info: info(
                    "icomo",
                    "Índice ICOMO",
                    "Contaminación por materia orgánica (Ramírez & Viña, 1998): DBO5, coliformes totales y oxígeno disuelto. Un valor por muestra.",
                    ProfileStatus::Active,
                    &["agua_superficial", "agua_escorrentia"],
                ),
                imp: icomo_profile,
            },
            ProfileDef {
                info: info(
                    "icosus",
                    "Índice ICOSUS",
                    "Contaminación por sólidos suspendidos (Ramírez & Viña, 1998): un valor por muestra.",
                    ProfileStatus::Active,
                    &["agua_superficial", "agua_escorrentia"],
                ),
                imp: icosus_profile,
            },
            ProfileDef {
                info: info(
                    "ica",
                    "Índice ICA (IDEAM)",
                    "Calidad del agua en corrientes superficiales (IDEAM): oxígeno disuelto, sólidos suspendidos, DQO, conductividad y pH. Un valor por muestra.",
                    ProfileStatus::Active,
                    &["agua_escorrentia"],
                ),
                imp: ica_profile,
            },
            ProfileDef {
                info: info(
                    "material_particulado",
                    "Material particulado (ICA IDEAM)",
                    "PM10 y PM2.5 diarios por estación, el índice de calidad del aire (Res. 2254 de 2017) calculado desde las concentraciones y el resumen de cumplimiento y categorías.",
                    ProfileStatus::Active,
                    &["material_particulado"],
                ),
                imp: material_particulado_profile,
            },
            ProfileDef {
                info: info(
                    "estabilidad",
                    "Estabilidad de la masa de residuos",
                    "Malla topográfica contra la línea base, diferencia semanal máxima por mes (3A–3C), lecturas de piezómetros del trimestre actual y del inmediatamente anterior con su diferencia (4–6) y listado de inclinómetros (7). Las tablas 5–6 solo se generan si el libro trae ese trimestre anterior y la 7 si vienen los exportes KLION.",
                    ProfileStatus::Active,
                    &["estabilidad"],
                ),
                imp: estabilidad_profile,
            },
            ProfileDef {
                info: info(
                    "biogas",
                    "Biogás: matriz y emisiones GEI",
                    "Informe de biogás: la tabla por punto de monitoreo (chimenea) y, si trae las concentraciones en masa, el cálculo de emisiones GEI (CH4 × 28 = CO2 equivalente).",
                    ProfileStatus::Active,
                    &["biogas"],
                ),
                imp: biogas_profile,
            },
            ProfileDef {
                info: info(
                    PMA_PROFILE,
                    "Plan de manejo",
                    "Las fichas PMA una debajo de otra: ficha, medida de manejo y una acción por fila.",
                    ProfileStatus::Active,
                    &["pma"],
                ),
                imp: pma_profile,
            },
        ]
    })
}

/// Available profiles (active and archived) for the UI to show them.
pub fn list_profiles() -> Vec<ProfileInfo> {
    registry().iter().map(|def| def.info.clone()).collect()
}

/// Readable name of a profile by its id.
pub fn profile_name(id: &str) -> String {
    registry()
        .iter()
        .find(|def| def.info.id == id)
        .map(|def| def.info.name.clone())
        .unwrap_or_else(|| id.to_string())
}

/// Builds the blocks of the consolidated sheet of `group` with a profile and
/// its parameters. If the profile does not exist (old config), it falls back to
/// the default profile.
pub fn build_profile(
    group: &TableGroup,
    config: &TableConfig,
    output: &OutputConfig,
    settings: &ExtractionSettings,
) -> Vec<ProfileBlock> {
    let id = if output.profile.is_empty() {
        DEFAULT_PROFILE
    } else {
        output.profile.as_str()
    };
    let mut blocks = match registry().iter().find(|def| def.info.id == id) {
        Some(def) => (def.imp)(group, config, output, settings),
        None => (crate::excel::default_group_profile)(group, config, output, settings),
    };
    // The row renames are applied at the end, once the profiles (e.g. ICOMO)
    // have already matched their variables by the original name.
    let params: PivotParams = serde_json::from_value(output.params.clone()).unwrap_or_default();
    apply_row_renames(&mut blocks, &normalized_renames(&params.row_renames));
    blocks
}

fn normalized(value: &str) -> String {
    value.trim().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::indices::ica_iph;
    use super::limits::{
        limit_key, norm_limits, parse_measurement, unit_factor, BELOW_DETECTION_LABEL,
        BELOW_DETECTION_TITLE,
    };
    use super::pivot::{guess_row_key, sample_point_key};
    use super::*;
    use crate::models::GroupEntry;

    fn group() -> TableGroup {
        TableGroup {
            signature: vec!["parametro".to_string(), "resultado".to_string()],
            header: vec!["Parametro".to_string(), "Resultado".to_string()],
            metadata_keys: vec!["Archivo".to_string(), "Pagina".to_string()],
            is_result: true,
            entries: vec![
                GroupEntry {
                    metadata: vec![
                        ("Archivo".to_string(), "a.pdf".to_string()),
                        ("Pagina".to_string(), "1".to_string()),
                    ],
                    row: vec!["pH".to_string(), "7".to_string()],
                },
                GroupEntry {
                    metadata: vec![
                        ("Archivo".to_string(), "b.pdf".to_string()),
                        ("Pagina".to_string(), "2".to_string()),
                    ],
                    row: vec!["O2".to_string(), "5".to_string()],
                },
            ],
        }
    }

    fn test_config(profile: &str, params: serde_json::Value) -> (TableConfig, OutputConfig) {
        let output = OutputConfig {
            id: profile.to_string(),
            profile: profile.to_string(),
            enabled: true,
            params,
        };
        (TableConfig::default(), output)
    }

    #[test]
    fn legacy_table_config_migrates_to_one_enabled_output() {
        let config: TableConfig = serde_json::from_value(serde_json::json!({
            "profile": "bc_wqi",
            "params": {"aliases": {"pH informe": "pH"}},
            "decimal_point": true
        }))
        .unwrap();

        assert!(config.decimal_point);
        assert_eq!(config.outputs.len(), 1);
        assert_eq!(config.outputs[0].id, "bc_wqi");
        assert_eq!(config.outputs[0].profile, "bc_wqi");
        assert!(config.outputs[0].enabled);
        assert_eq!(config.outputs[0].params["aliases"]["pH informe"], "pH");

        let recent_config: TableConfig = serde_json::from_value(serde_json::json!({
            "outputs": [{"id": "ccme_wqi", "profile": "ccme_wqi"}]
        }))
        .unwrap();
        assert!(recent_config.outputs[0].enabled);
    }

    #[test]
    fn default_profile_present_and_active() {
        let profiles = list_profiles();
        let default = profiles.iter().find(|p| p.id == DEFAULT_PROFILE).unwrap();
        assert_eq!(default.status, ProfileStatus::Active);
    }

    #[test]
    fn build_profile_falls_back_to_default_for_unknown_id() {
        let (config, output) = test_config("no-existe", serde_json::Value::Null);
        let blocks = build_profile(&group(), &config, &output, &ExtractionSettings::default());
        assert_eq!(blocks.len(), 1);
        // The default profile keeps the provenance.
        assert!(blocks[0].columns.iter().any(|c| c == "Archivo"));
        assert!(blocks[0].columns.iter().any(|c| c == "Parametro"));
    }

    #[test]
    fn pivot_arranges_variables_by_sample() {
        let (config, output) = test_config(
            "pivote",
            serde_json::json!({
                "row_key": "Parametro",
                "value": "Resultado",
                "column_key": [{"from": "meta", "key": "Archivo"}],
                "row_header_label": "PARÁMETROS"
            }),
        );
        let blocks = build_profile(&group(), &config, &output, &ExtractionSettings::default());
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].columns, vec!["PARÁMETROS", "a.pdf", "b.pdf"]);
        // The variables go alphabetically: O2 before pH.
        assert_eq!(blocks[0].rows[0], vec!["O2", "", "5"]);
        assert_eq!(blocks[0].rows[1], vec!["pH", "7", ""]);
        assert!(blocks[0].extra_header_rows.is_empty());
        assert_eq!(blocks[0].data_start, 1);
    }

    #[test]
    fn pivot_auto_detects_without_params() {
        // `params: null` (the default) → the profile deduces row/value/columns.
        let (config, output) = test_config("pivote", serde_json::Value::Null);
        let blocks = build_profile(&group(), &config, &output, &ExtractionSettings::default());
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].columns, vec!["", "a.pdf", "b.pdf"]);
        assert_eq!(blocks[0].rows[0], vec!["O2", "", "5"]);
        assert_eq!(blocks[0].rows[1], vec!["pH", "7", ""]);
    }

    fn site_group() -> TableGroup {
        let entry = |source: &str, site: &str, code: &str, value: &str| GroupEntry {
            metadata: vec![
                ("Archivo".into(), source.into()),
                ("Referencia Cliente".into(), site.into()),
                ("Código Muestra".into(), code.into()),
            ],
            row: vec!["pH".into(), value.into()],
        };
        TableGroup {
            signature: vec!["variable".into(), "resultado".into()],
            header: vec!["Variable".into(), "Resultado".into()],
            metadata_keys: vec![
                "Archivo".into(),
                "Referencia Cliente".into(),
                "Código Muestra".into(),
            ],
            is_result: true,
            // They arrive in the order 10, 2, 1 so the natural order shows.
            entries: vec![
                entry("2026-01-01 Pozo 10 10.pdf", "Pozo 10", "10", "x"),
                entry("2026-01-01 Pozo 2 2.pdf", "Pozo 2", "2", "y"),
                entry("2026-01-01 Pozo 1 1.pdf", "Pozo 1", "1", "z"),
            ],
        }
    }

    #[test]
    fn pivot_default_order_follows_the_files_naturally() {
        // Without sorting anything: `Pozo 2` comes before `Pozo 10`.
        let (config, output) = test_config("pivote", serde_json::Value::Null);
        let blocks = build_profile(
            &site_group(),
            &config,
            &output,
            &ExtractionSettings::default(),
        );
        assert_eq!(blocks[0].columns, vec!["", "1", "2", "10"]);
        assert_eq!(blocks[0].rows[0], vec!["pH", "z", "y", "x"]);
    }

    fn stream_group() -> TableGroup {
        let entry = |source: &str, site: &str, code: &str, value: &str| GroupEntry {
            metadata: vec![
                ("Archivo".into(), source.into()),
                ("Referencia Cliente".into(), site.into()),
                ("Código Muestra".into(), code.into()),
            ],
            row: vec!["pH".into(), value.into()],
        };
        TableGroup {
            signature: vec!["variable".into(), "resultado".into()],
            header: vec!["Variable".into(), "Resultado".into()],
            metadata_keys: vec![
                "Archivo".into(),
                "Referencia Cliente".into(),
                "Código Muestra".into(),
            ],
            is_result: true,
            // They arrive in the order of the files: downstream first.
            entries: vec![
                entry(
                    "2026-04-22 Malembo 100m Aguas Abajo 443723.pdf",
                    "Malembo 100m Aguas Abajo / 443723",
                    "443723",
                    "a",
                ),
                entry(
                    "2026-04-22 Malembo 500m Aguas Abajo 443724.pdf",
                    "Malembo 500m Aguas Abajo / 443724",
                    "443724",
                    "b",
                ),
                entry(
                    "2026-04-22 Malembo 100m Aguas Arriba 443725.pdf",
                    "Malembo 100m Aguas Arriba / 443725",
                    "443725",
                    "c",
                ),
                entry(
                    "2026-04-22 Malembo 500m Aguas Arriba 443726.pdf",
                    "Malembo 500m Aguas Arriba / 443726",
                    "443726",
                    "d",
                ),
            ],
        }
    }

    #[test]
    fn pivot_orders_samples_by_distance_and_direction() {
        let (config, output) = test_config("pivote", serde_json::Value::Null);
        let blocks = build_profile(
            &stream_group(),
            &config,
            &output,
            &ExtractionSettings::default(),
        );
        // 100 m upstream, 100 m downstream, 500 m upstream, 500 m downstream.
        assert_eq!(
            blocks[0].columns,
            vec!["", "443725", "443723", "443726", "443724"]
        );
        assert_eq!(blocks[0].rows[0], vec!["pH", "c", "a", "d", "b"]);
    }

    #[test]
    fn sample_point_key_reads_distance_and_direction() {
        assert_eq!(
            sample_point_key("Malembo 100m Aguas Abajo / 443723"),
            Some((100, 1))
        );
        assert_eq!(
            sample_point_key("Malembo 500 m Aguas Arriba"),
            Some((500, 0))
        );
        assert_eq!(
            sample_point_key("Colector Norte Aguas Arriba"),
            Some((0, 0))
        );
        assert_eq!(sample_point_key("Pozo 2"), None);
    }

    #[test]
    fn pivot_natural_column_sort() {
        let (config, output) = test_config(
            "pivote",
            serde_json::json!({
                "row_key": "Variable",
                "value": "Resultado",
                "header_levels": [
                    {"label": "SITIO", "source": {"from": "meta", "key": "Referencia Cliente"}}
                ],
                "column_sort": ["SITIO"]
            }),
        );
        let blocks = build_profile(
            &site_group(),
            &config,
            &output,
            &ExtractionSettings::default(),
        );
        // Natural order: Pozo 1, Pozo 2, Pozo 10 (not Pozo 10, Pozo 2, Pozo 1).
        assert_eq!(blocks[0].columns, vec!["", "1", "2", "10"]);
        assert_eq!(blocks[0].rows[0], vec!["pH", "z", "y", "x"]);
    }

    fn leachate_group() -> TableGroup {
        let entry = |source: &str, site: &str, code: &str, value: &str| GroupEntry {
            metadata: vec![
                ("Archivo".into(), source.into()),
                ("Referencia Cliente".into(), site.into()),
                ("Código Muestra".into(), code.into()),
            ],
            row: vec!["DBO5".into(), value.into()],
        };
        TableGroup {
            signature: vec!["variable".into(), "resultado".into()],
            header: vec!["Variable".into(), "Resultado".into()],
            metadata_keys: vec![
                "Archivo".into(),
                "Referencia Cliente".into(),
                "Código Muestra".into(),
            ],
            is_result: true,
            entries: vec![
                entry(
                    "2026-04-10 Entrada Planta de Osmosis 111.pdf",
                    "Entrada Planta de Osmosis",
                    "111",
                    "500",
                ),
                entry(
                    "2026-04-16 Salida Planta de Osmosis 222.pdf",
                    "Salida Planta de Osmosis",
                    "222",
                    "50",
                ),
            ],
        }
    }

    #[test]
    fn lixiviado_computes_the_removal_percentage() {
        let (config, output) = test_config("lixiviado", serde_json::Value::Null);
        let blocks = build_profile(
            &leachate_group(),
            &config,
            &output,
            &ExtractionSettings::default(),
        );
        // By default: efficiency and reuse; the discharge tables are off.
        assert_eq!(blocks.len(), 2);
        assert_eq!(
            blocks[0].columns,
            vec!["", "Lixiviado crudo", "Lixiviado tratado", "% remoción"]
        );
        assert_eq!(blocks[0].rows[0], vec!["DBO5", "500", "50", "90"]);
    }

    fn limit_params(max: f64) -> serde_json::Value {
        serde_json::json!({
            "show_limits": true,
            "norm": "agricola",
            "limits": {"agricola": [{"parameter": "DBO5", "max": max}]}
        })
    }

    #[test]
    fn lixiviado_checks_the_effluent_against_the_standard() {
        let (config, output) = test_config("lixiviado", limit_params(50.0));
        let blocks = build_profile(
            &leachate_group(),
            &config,
            &output,
            &ExtractionSettings::default(),
        );
        let reuse = &blocks[1];
        assert_eq!(
            reuse.columns,
            vec![
                "",
                "Uso agrícola (riego)",
                "Criterios adicionales de reúso",
                "RAS",
                "Más restrictivo",
                "Resultado tratado",
                "Estado",
                "Observación"
            ]
        );
        // The treated sample is 50, exactly the limit: it complies.
        assert_eq!(
            reuse.rows[0],
            vec!["DBO5", "50", "", "", "50", "50", "CUMPLE", ""]
        );
        // Without sodium, calcium and magnesium the RAS row still appears,
        // with the criterion and the reason why it has no value.
        let ras = reuse.rows.last().expect("the RAS row");
        assert_eq!(ras[0], "RAS");
        assert_eq!(ras[5], "");
        assert_eq!(ras[6], "");
        assert_eq!(
            ras[7],
            "Sin dato: falta sodio, calcio o magnesio en el efluente"
        );
    }

    #[test]
    fn lixiviado_flags_the_effluent_above_the_limit() {
        let mut group = leachate_group();
        group.entries[1].row[1] = "80".to_string();
        let (config, output) = test_config("lixiviado", limit_params(50.0));
        let blocks = build_profile(&group, &config, &output, &ExtractionSettings::default());
        assert_eq!(
            blocks[1].rows[0],
            vec![
                "DBO5",
                "50",
                "",
                "",
                "50",
                "80",
                "NO CUMPLE",
                "Supera el máximo"
            ]
        );
        // The value and the verdict are painted.
        let columns = &blocks[1].columns;
        let value_column = columns
            .iter()
            .position(|name| name == "Resultado tratado")
            .unwrap();
        let state_column = columns.iter().position(|name| name == "Estado").unwrap();
        assert!(blocks[1].highlights[0][value_column]);
        assert!(blocks[1].highlights[0][state_column]);
        // The criteria columns (1076, 1256, RAS, most restrictive) are yellow.
        assert_eq!(blocks[1].limit_columns, vec![1, 2, 3, 4]);
    }

    #[test]
    fn lixiviado_marks_a_negative_removal() {
        let mut group = leachate_group();
        // The treatment increases the parameter: 1 - 800/500 = -60 %.
        group.entries[1].row[1] = "800".to_string();
        let (config, output) = test_config("lixiviado", serde_json::Value::Null);
        let blocks = build_profile(&group, &config, &output, &ExtractionSettings::default());
        assert_eq!(blocks[0].rows[0][3], "-60");
        assert!(blocks[0].highlights[0][3]);
    }

    #[test]
    fn lixiviado_lists_the_analysis_and_report_parameters() {
        let (config, output) = test_config("lixiviado", serde_json::json!({"discharge": true}));
        let blocks = build_profile(
            &leachate_group(),
            &config,
            &output,
            &ExtractionSettings::default(),
        );
        assert_eq!(blocks.len(), 4);
        assert_eq!(blocks[3].columns, vec!["Parámetro"]);
        assert!(blocks[3].rows.iter().any(|row| row[0] == "Nitratos"));
        assert!(blocks[3].rows.iter().any(|row| row[0] == "Color real"));
    }

    #[test]
    fn lixiviado_can_skip_the_discharge_table() {
        let (config, output) = test_config("lixiviado", serde_json::json!({"discharge": false}));
        let blocks = build_profile(
            &leachate_group(),
            &config,
            &output,
            &ExtractionSettings::default(),
        );
        // Efficiency and reuse only: no discharge table and no analysis list.
        assert_eq!(blocks.len(), 2);
        assert_eq!(
            blocks[1].title.as_deref(),
            Some("Reúso para riego agrícola")
        );
    }

    #[test]
    fn unit_factor_brings_the_mass_units_to_mg() {
        assert_eq!(unit_factor("mg Ca/L"), 1.0);
        assert_eq!(unit_factor("µg Na/L"), 0.001);
        assert_eq!(unit_factor("ug/L"), 0.001);
        assert_eq!(unit_factor("ng/L"), 0.000001);
        assert_eq!(unit_factor("µS/cm"), 1.0);
        assert_eq!(unit_factor("Unidades de pH"), 1.0);
        assert_eq!(unit_factor("mL/L"), 1.0);
        // The units the reports use in practice, none of them mass-scaled.
        for unit in [
            "mg CaCO3/L",
            "mgHg/L",
            "meq/L",
            "NTU",
            "m-1",
            "NMP/100 mL",
            "°C",
            "%",
            "-",
        ] {
            assert_eq!(unit_factor(unit), 1.0, "{unit}");
        }
    }

    #[test]
    fn limits_use_the_unit_of_the_report() {
        let group = TableGroup {
            signature: vec!["variable".into(), "unidades".into(), "resultado".into()],
            header: vec!["Variable".into(), "Unidades".into(), "Resultado".into()],
            metadata_keys: vec!["Archivo".into(), "Pagina".into()],
            is_result: true,
            entries: vec![GroupEntry {
                metadata: vec![
                    ("Archivo".into(), "a.pdf".into()),
                    ("Pagina".into(), "1".into()),
                ],
                row: vec!["PLOMO TOTAL".into(), "µg Pb/L".into(), "30".into()],
            }],
        };
        let (config, output) = test_config(
            "pivote",
            serde_json::json!({
                "show_limits": true,
                "norm": "agricola",
                "limits": {"agricola": [{"parameter": "PLOMO TOTAL", "max": 0.05}]}
            }),
        );
        let blocks = build_profile(&group, &config, &output, &ExtractionSettings::default());
        let row = &blocks[0].rows[0];
        assert_eq!(row[0], "PLOMO TOTAL");
        assert_eq!(row[1], "0,05");
        // 30 µg/L = 0,03 mg/L, below the 0,05 mg/L limit.
        assert_eq!(row[2], "30");
        assert!(!blocks[0].highlights[0][2]);
    }

    #[test]
    fn lixiviado_computes_the_sodium_adsorption_ratio() {
        // Reference values of the model workbook: RAS 42.98 for the treated
        // sample (sodium in µg/L; calcium and magnesium in mg/L).
        let entry = |name: &str, unit: &str, value: &str| GroupEntry {
            metadata: vec![
                (
                    "Archivo".into(),
                    "2026-03-09 Salida Planta de Osmosis 436641.pdf".into(),
                ),
                (
                    "Referencia Cliente".into(),
                    "Salida Planta de Osmosis".into(),
                ),
                ("Código Muestra".into(), "436641".into()),
            ],
            row: vec![name.into(), unit.into(), value.into()],
        };
        let group = TableGroup {
            signature: vec!["variable".into(), "unidades".into(), "resultado".into()],
            header: vec!["Variable".into(), "Unidades".into(), "Resultado".into()],
            metadata_keys: vec![
                "Archivo".into(),
                "Referencia Cliente".into(),
                "Código Muestra".into(),
            ],
            is_result: true,
            entries: vec![
                entry("SODIO TOTAL", "µg Na/L", "2137000"),
                entry("CALCIO TOTAL", "mg Ca/L", "49,95"),
                entry("MAGNESIO TOTAL", "mg Mg/L", "83,39"),
            ],
        };
        let (config, output) = test_config(
            "lixiviado",
            serde_json::json!({"limit_norms": ["reuso_riego"]}),
        );
        let blocks = build_profile(&group, &config, &output, &ExtractionSettings::default());
        let columns = &blocks[1].columns;
        let value_column = columns
            .iter()
            .position(|name| name == "Resultado tratado")
            .unwrap();
        let state_column = columns.iter().position(|name| name == "Estado").unwrap();
        let ras = blocks[1]
            .rows
            .iter()
            .find(|row| row[0] == "RAS")
            .expect("the RAS row");
        let value: f64 = ras[value_column].replace(',', ".").parse().unwrap();
        assert!((value - 42.98).abs() < 0.1, "RAS {value}");
        assert_eq!(ras[state_column], "NO CUMPLE");
    }

    #[test]
    fn lixiviado_reports_its_limits_for_the_editor() {
        let (_, output) = test_config("lixiviado", limit_params(50.0));
        let summary = limit_summary(&leachate_group(), &output, &ExtractionSettings::default());
        assert!(summary.iter().any(|item| item.parameter == "DBO5"));
    }

    #[test]
    fn lixiviado_without_the_raw_sample_leaves_the_removal_empty() {
        let mut group = leachate_group();
        group.entries.remove(0);
        let (config, output) = test_config("lixiviado", serde_json::Value::Null);
        let blocks = build_profile(&group, &config, &output, &ExtractionSettings::default());
        assert_eq!(blocks[0].rows[0], vec!["DBO5", "", "50", ""]);
    }

    #[test]
    fn lixiviado_keeps_the_matrix_without_raw_or_treated() {
        let (config, output) = test_config("lixiviado", serde_json::Value::Null);
        let blocks = build_profile(
            &site_group(),
            &config,
            &output,
            &ExtractionSettings::default(),
        );
        assert_eq!(blocks[0].columns, vec!["", "1", "2", "10"]);
    }

    #[test]
    fn bc_wqi_computes_index() {
        let row = |variable: &str, value: &str, code: &str, source: &str| GroupEntry {
            metadata: vec![
                ("Archivo".into(), source.into()),
                ("Código Muestra".into(), code.into()),
            ],
            row: vec![variable.into(), value.into()],
        };
        let group = TableGroup {
            signature: vec!["variable".into(), "resultado".into()],
            header: vec!["Variable".into(), "Resultado".into()],
            metadata_keys: vec!["Archivo".into(), "Código Muestra".into()],
            is_result: true,
            entries: vec![
                row("A", "12", "1", "a.pdf"),
                row("B", "1", "1", "a.pdf"),
                row("A", "8", "2", "b.pdf"),
                row("B", "6", "2", "b.pdf"),
            ],
        };
        let (config, output) = test_config(
            "bc_wqi",
            serde_json::json!({
                "limits": [
                    {"parameter": "A", "max": 10},
                    {"parameter": "B", "max": 5}
                ]
            }),
        );
        let blocks = build_profile(&group, &config, &output, &ExtractionSettings::default());
        // full, restricted, exceeded, summary, calculation
        assert_eq!(blocks.len(), 5);
        let calc = &blocks[4];
        let value = |label: &str| -> String {
            calc.rows
                .iter()
                .find(|row| row[0] == label)
                .map(|row| row[1].clone())
                .unwrap_or_default()
        };
        assert_eq!(value("ONA: objetivos no alcanzados"), "2");
        assert_eq!(value("OM: objetivos medidos"), "2");
        assert_eq!(value("F1 = (ONA / OM) × 100"), "100");
        assert_eq!(value("m: veces que se superó el límite"), "2");
        assert_eq!(value("M: veces que se midió"), "4");
        assert_eq!(value("F2 = (m / M) × 100"), "50");
        assert_eq!(value("Clasificación"), "POBRE");
        let f3: f64 = 100.0 * (1.0 - 10.0 / 12.0);
        let expected = (100.0f64.powi(2) + 50.0f64.powi(2) + (f3 / 3.0).powi(2)).sqrt() / 1.45;
        assert_eq!(
            value("Índice = IBCWQI / 1.45"),
            format_number((expected * 100.0).round() / 100.0)
        );
        assert_eq!(blocks[3].rows.len(), 2, "two exceeded parameters");
    }

    #[test]
    fn bc_wqi_lower_bound_and_decimal_format() {
        let row = |variable: &str, value: &str, code: &str| GroupEntry {
            metadata: vec![
                ("Archivo".into(), format!("{code}.pdf")),
                ("Código Muestra".into(), code.into()),
            ],
            row: vec![variable.into(), value.into()],
        };
        let group = TableGroup {
            signature: vec!["variable".into(), "resultado".into()],
            header: vec!["Variable".into(), "Resultado".into()],
            metadata_keys: vec!["Archivo".into(), "Código Muestra".into()],
            is_result: true,
            entries: vec![
                row("**pH", "3,6", "1"),
                row("**pH", "7,1", "2"),
                row("BORO TOTAL", "0,1", "1"),
                row("CADMIO TOTAL", "<0,00050", "1"),
            ],
        };
        let (config, output) = test_config("bc_wqi", serde_json::Value::Null);
        let blocks = build_profile(&group, &config, &output, &ExtractionSettings::default());
        // pH 3,6 with a minimum of 4,5: 1 - 3,6/4,5 = 20 % (not a negative
        // percentage).
        let summary = &blocks[3];
        // Boron below 0,3 does not violate: there is only one row, the pH one.
        assert_eq!(summary.rows.len(), 1);
        assert_eq!(
            summary.rows[0],
            vec!["**pH", "4,5 - 9", "1", "3,6", "20,0%"]
        );
        let f3 = blocks[4]
            .rows
            .iter()
            .find(|row| row[0].starts_with("F3 ="))
            .unwrap();
        assert_eq!(f3[1], "20,0000");
        // The maximum is not rounded to two decimals.
        let restricted = &blocks[1];
        let cadmium = restricted
            .rows
            .iter()
            .find(|row| row[0] == "CADMIO TOTAL")
            .unwrap();
        assert_eq!(cadmium.last().unwrap(), "0,0005");
        assert_eq!(cadmium[1], "0,01");
    }

    fn lab_group(rows: &[(&str, &str, &str)]) -> TableGroup {
        TableGroup {
            signature: vec!["variable".into(), "resultado".into()],
            header: vec!["Variable".into(), "Resultado".into()],
            metadata_keys: vec!["Archivo".into(), "Código Muestra".into()],
            is_result: true,
            entries: rows
                .iter()
                .map(|(variable, value, code)| GroupEntry {
                    metadata: vec![
                        ("Archivo".into(), format!("{code}.pdf")),
                        ("Código Muestra".into(), code.to_string()),
                    ],
                    row: vec![variable.to_string(), value.to_string()],
                })
                .collect(),
        }
    }

    fn bc_wqi(group: &TableGroup, params: serde_json::Value) -> WqiSummary {
        let output = OutputConfig {
            id: "bc_wqi".to_string(),
            profile: "bc_wqi".to_string(),
            enabled: true,
            params,
        };
        wqi_summary(group, &output, &ExtractionSettings::default()).unwrap()
    }

    fn status<'a>(summary: &'a WqiSummary, parameter: &str) -> &'a LimitStatus {
        summary
            .limits
            .iter()
            .find(|limit| limit.parameter == parameter)
            .unwrap()
    }

    #[test]
    fn limit_matching_tolerates_harmless_differences() {
        assert_eq!(
            limit_key("SOLIDOS TOTALES DISUELTOS"),
            limit_key("Sólidos  disueltos totales (SDT)")
        );
        assert_eq!(limit_key("**pH"), limit_key("PH"));
        assert_ne!(limit_key("NITRATO"), limit_key("NITRITO"));
        assert_ne!(limit_key("NITRATO + NITRITO"), limit_key("NITRITO"));

        let group = lab_group(&[
            ("SOLIDOS TOTALES DISUELTOS", "3500", "1"),
            ("SELENIO", "0,01", "1"),
            ("NITRATO", "50", "1"),
        ]);
        let summary = bc_wqi(&group, serde_json::Value::Null);
        // Known alternative name.
        assert_eq!(status(&summary, "SELENIO TOTAL").measured, 1);
        // Two letters of difference are already another parameter: nothing is
        // suggested.
        let other = lab_group(&[("BARIO TOTAL", "0,1", "1"), ("CLORUROS", "5", "1")]);
        let unrelated = bc_wqi(&other, serde_json::Value::Null);
        assert!(status(&unrelated, "BORO TOTAL").suggestion.is_none());
        assert!(status(&unrelated, "FLUORURO").suggestion.is_none());
        // Only selenium has a limit: the total dissolved solids and the nitrate
        // no longer do (Decreto 1076 agricultural table).
        assert_eq!(summary.measured, 1);
    }

    #[test]
    fn misspelled_name_is_suggested_then_confirmed_or_rejected() {
        let group = lab_group(&[("MAGNANESO TOTAL", "8,7", "1")]);
        let summary = bc_wqi(&group, serde_json::Value::Null);
        let manganese = status(&summary, "MANGANESO TOTAL");
        assert_eq!(manganese.measured, 0);
        assert_eq!(manganese.suggestion.as_deref(), Some("MAGNANESO TOTAL"));

        let confirmed = bc_wqi(
            &group,
            serde_json::json!({"aliases": {"MAGNANESO TOTAL": "MANGANESO TOTAL"}}),
        );
        let manganese = status(&confirmed, "MANGANESO TOTAL");
        assert_eq!(manganese.violations, 1);
        assert!(manganese.suggestion.is_none());

        let rejected = bc_wqi(
            &group,
            serde_json::json!({"rejected": {"MANGANESO TOTAL": ["MAGNANESO TOTAL"]}}),
        );
        let manganese = status(&rejected, "MANGANESO TOTAL");
        assert_eq!(manganese.measured, 0);
        assert!(manganese.suggestion.is_none());
    }

    #[test]
    fn manual_values_and_edited_limits_enter_the_calculation() {
        let group = lab_group(&[("pH", "7", "1"), ("pH", "7,2", "2")]);
        let base = bc_wqi(&group, serde_json::Value::Null);
        assert_eq!((base.measured, base.tests), (1, 2));

        // Molybdenum is measured by another laboratory: it is written by hand
        // (with a dot).
        let params = serde_json::json!({
            "manual": {"MOLIBDENO": {
                "all": "<0.005", "filled": ["1", "2"], "samples": {"2": "0,02"}
            }},
            "limits": [{"parameter": "pH", "min": 7.1, "max": 9.0}]
        });
        let summary = bc_wqi(&group, params.clone());
        assert_eq!((summary.measured, summary.tests), (2, 4));
        let molybdenum = status(&summary, "MOLIBDENO");
        assert!(molybdenum.manual);
        assert_eq!((molybdenum.measured, molybdenum.violations), (2, 1));
        // The pH limit was changed: 7 no longer complies.
        assert_eq!(status(&summary, "pH").violations, 1);
        assert!(status(&summary, "pH").custom);

        let (config, output) = test_config("bc_wqi", params);
        let blocks = build_profile(&group, &config, &output, &ExtractionSettings::default());
        assert_eq!(blocks.len(), 5);
        // Alphabetical order: molybdenum comes before pH, with its marks.
        assert_eq!(
            blocks[0].rows[0],
            vec!["MOLIBDENO", "0,01", "<0,005", "0,02"]
        );
        // Hand-written cells stay marked in the full table.
        assert_eq!(blocks[0].manual[0], vec![false, false, true, true]);
        assert!(blocks[0].manual[1].iter().all(|cell| !cell));

        // A limit without bounds leaves the parameter unrestricted.
        let removed = bc_wqi(&group, serde_json::json!({"limits": [{"parameter": "pH"}]}));
        assert_eq!(removed.measured, 0);
    }

    #[test]
    fn manual_values_also_reach_the_comparative_table_and_the_report() {
        let group = lab_group(&[("pH", "7", "1"), ("pH", "7,2", "2")]);
        let params = serde_json::json!({
            "manual": {
                // It was filled when only sample 1 existed: 2 arrived later.
                "MOLIBDENO": {"all": "<0,005", "filled": ["1"]},
                "pH": {"samples": {"2": "6.9"}}
            }
        });
        let (config, output) = test_config("pivote", params.clone());
        let blocks = build_profile(&group, &config, &output, &ExtractionSettings::default());
        // Alphabetical: MOLIBDENO before pH; the marks go with their row.
        assert_eq!(blocks[0].rows[0], vec!["MOLIBDENO", "<0,005", ""]);
        assert_eq!(blocks[0].rows[1], vec!["pH", "7", "6,9"]);
        assert_eq!(blocks[0].manual[1], vec![false, false, true]);

        // The correction of one sample reaches the report table; the "for all"
        // value does not (it is not in the PDF).
        let mut table = crate::models::Table {
            source: "2.pdf".into(),
            page: 1,
            pages_end: 1,
            header: vec!["Variable".into(), "Resultado".into()],
            rows: vec![vec!["pH".into(), "7,2".into()]],
            metadata: vec![("Código Muestra".into(), "2".into())],
            is_result: true,
            title: String::new(),
        };
        let entries: BTreeMap<String, ManualEntry> =
            serde_json::from_value(params["manual"].clone()).unwrap();
        correct_table(
            &mut table,
            &OutputConfig::new("default", "default"),
            &entries,
        );
        assert_eq!(table.rows, vec![vec!["pH".to_string(), "6,9".to_string()]]);
    }

    #[test]
    fn ccme_wqi_follows_the_standard_formula() {
        // Two parameters with a limit (A ≤ 10, pH 4,5–9), two samples.
        let group = lab_group(&[
            ("A", "30", "1"),
            ("A", "5", "2"),
            ("pH", "3", "1"),
            ("pH", "7", "2"),
            ("COLIFORMES TERMOTOLERANTES(fecales)", "2,0E1", "1"),
        ]);
        let (config, output) = test_config(
            "ccme_wqi",
            serde_json::json!({"limits": [{"parameter": "A", "max": 10}]}),
        );
        let settings = ExtractionSettings::default();
        let summary = wqi_summary(&group, &output, &settings).unwrap();
        // Faecal coliforms are a limit specific to CCME and `2,0E1` is worth 20.
        let coliforms = status(&summary, "COLIFORMES FECALES");
        assert_eq!((coliforms.measured, coliforms.violations), (1, 0));
        // 2 out of 3 parameters fail; 2 out of 5 tests fail.
        assert_eq!((summary.failed, summary.measured), (2, 3));
        assert_eq!((summary.exceedances, summary.tests), (2, 5));
        assert!((summary.f1 - 200.0 / 3.0).abs() < 1e-9);
        assert!((summary.f2 - 40.0).abs() < 1e-9);
        // Excursions: 30/10 − 1 = 2 and 4,5/3 − 1 = 0,5 → NSE = 2,5 / 5 = 0,5.
        let f3 = 0.5 / (0.01 * 0.5 + 0.01);
        assert!((summary.f3 - f3).abs() < 1e-9);
        let root = (summary.f1.powi(2) + summary.f2.powi(2) + f3.powi(2)).sqrt();
        assert!((summary.index - (100.0 - root / 1.732)).abs() < 1e-9);
        assert_eq!(summary.rating, "EN EL LÍMITE");

        let blocks = build_profile(&group, &config, &output, &settings);
        assert_eq!(blocks.len(), 4);
        // Excursion table: only the ones that violate, with their totals.
        assert_eq!(blocks[2].rows[0], vec!["A", "2", "0", "2", "1", "2"]);
        assert_eq!(blocks[2].rows[1], vec!["pH", "0,5", "0", "0,5", "1", "0,5"]);
        // BC WQI has no limit for coliforms.
        let bc_output = OutputConfig {
            id: "bc_wqi".to_string(),
            profile: "bc_wqi".to_string(),
            enabled: true,
            params: output.params.clone(),
        };
        let bc = wqi_summary(&group, &bc_output, &settings).unwrap();
        assert!(bc
            .limits
            .iter()
            .all(|limit| limit.parameter != "COLIFORMES FECALES"));
    }

    #[test]
    fn index_rows_are_alphabetical_and_marked_samples_are_tinted() {
        let entry = |variable: &str, code: &str, reference: &str| GroupEntry {
            metadata: vec![
                ("Archivo".into(), format!("{code}.pdf")),
                ("Referencia Cliente".into(), reference.to_string()),
                ("Código Muestra".into(), code.to_string()),
            ],
            row: vec![variable.to_string(), "1".to_string()],
        };
        let group = TableGroup {
            signature: vec!["variable".into(), "resultado".into()],
            header: vec!["Variable".into(), "Resultado".into()],
            metadata_keys: vec![
                "Archivo".into(),
                "Referencia Cliente".into(),
                "Código Muestra".into(),
            ],
            is_result: true,
            entries: vec![
                entry("ZINC TOTAL", "1", "Pozo 1"),
                entry("**pH", "1", "Pozo 1"),
                entry("NITRÓGENO KJELDAHL", "1", "Pozo 1"),
                entry("NITRATO", "1", "Pozo 1"),
                entry("ZINC TOTAL", "2", "Pozo 1 Reference"),
                entry("ZINC TOTAL", "3", "Pozo 2"),
            ],
        };
        let (config, output) = test_config("bc_wqi", serde_json::Value::Null);
        let blocks = build_profile(&group, &config, &output, &ExtractionSettings::default());
        let labels: Vec<&str> = blocks[0].rows.iter().map(|row| row[0].as_str()).collect();
        assert_eq!(
            labels,
            vec!["NITRATO", "NITRÓGENO KJELDAHL", "**pH", "ZINC TOTAL"]
        );
        // Columns: parameter, limit and the samples; the reference sample (2) at
        // the end.
        assert_eq!(blocks[0].columns, vec!["", "Límite", "1", "3", "2"]);
        assert_eq!(blocks[0].tinted_columns, vec![4]);
        assert_eq!(blocks[1].tinted_columns, vec![4]);
    }

    #[test]
    fn an_index_with_nothing_measured_is_not_rated() {
        // No parameter of the group has a limit.
        let group = lab_group(&[("TURBIDEZ", "5", "1")]);
        for profile in ["bc_wqi", "ccme_wqi"] {
            let output = OutputConfig::new(profile, profile);
            let summary = wqi_summary(&group, &output, &ExtractionSettings::default()).unwrap();
            assert_eq!(summary.measured, 0);
            assert_eq!(summary.rating, "SIN DATOS");
        }
    }

    #[test]
    fn row_key_is_found_despite_accents() {
        let header: Vec<String> = ["ACREDITACIÓN", "DESCRIPCIÓN", "RESULTADO"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(guess_row_key(&header).as_deref(), Some("DESCRIPCIÓN"));
        let header: Vec<String> = ["Item", "Parámetro", "Resultado"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(guess_row_key(&header).as_deref(), Some("Parámetro"));
    }

    #[test]
    fn other_reports_fill_the_gaps_of_the_same_samples() {
        let group = lab_group(&[("pH", "7", "1"), ("pH", "8", "2"), ("ZINC TOTAL", "1", "1")]);
        // Another laboratory: a different table, with the sample code.
        let entry = |parameter: &str, value: &str, code: &str| GroupEntry {
            metadata: vec![
                ("Archivo".into(), format!("R {code}.pdf")),
                ("Código Muestra".into(), code.to_string()),
            ],
            row: vec!["1".into(), parameter.into(), value.into()],
        };
        let other = TableGroup {
            signature: vec!["item".into(), "parametro".into(), "resultado".into()],
            header: vec!["Item".into(), "Parámetro".into(), "Resultado".into()],
            metadata_keys: vec!["Archivo".into(), "Código Muestra".into()],
            is_result: true,
            entries: vec![
                entry("Molibdeno Total *", "<0,00500", "1"),
                entry("Molibdeno Total *", "0,02", "2"),
                // A sample that is not in the group does not go in.
                entry("Molibdeno Total *", "9", "3"),
                // A value that the main report already carries is not replaced.
                entry("ZINC TOTAL", "99", "1"),
            ],
        };
        let config = TableConfig::default();
        let mut output = OutputConfig::new("bc_wqi", "bc_wqi");
        let found = supplement_values(&group, &output, &[group.clone(), other]);
        assert_eq!(found["Molibdeno Total *"].len(), 2);
        output.params = serde_json::json!({ "supplement": found });

        let settings = ExtractionSettings::default();
        let blocks = build_profile(&group, &config, &output, &settings);
        let row = |label: &str| {
            blocks[0]
                .rows
                .iter()
                .find(|row| row[0] == label)
                .cloned()
                .unwrap()
        };
        assert_eq!(
            row("Molibdeno Total *"),
            vec!["Molibdeno Total *", "0,01", "<0,00500", "0,02"]
        );
        assert_eq!(row("ZINC TOTAL")[2], "1");
        let summary = wqi_summary(&group, &output, &settings).unwrap();
        let molybdenum = status(&summary, "MOLIBDENO");
        assert_eq!((molybdenum.measured, molybdenum.violations), (2, 1));
        assert!(!molybdenum.manual);
    }

    #[test]
    fn below_detection_results_are_counted_apart_and_left_out_of_the_index() {
        // Limit 0.2: `<0,50` does not allow knowing whether it complies (it is
        // left out of the index and counted separately); `<0,10` complies; `0,9`
        // violates without doubt.
        let group = lab_group(&[("A", "<0,50", "1"), ("A", "<0,10", "2"), ("A", "0,9", "3")]);
        let (config, output) = test_config(
            "bc_wqi",
            serde_json::json!({"limits": [{"parameter": "A", "max": 0.2}]}),
        );
        let settings = ExtractionSettings::default();
        let summary = wqi_summary(&group, &output, &settings).unwrap();
        // The `<0,50` counts neither as a test nor as a violation.
        assert_eq!((summary.exceedances, summary.tests), (1, 2));
        assert_eq!(summary.below_detection, 1);
        assert_eq!(status(&summary, "A").below_detection, 1);

        let blocks = build_profile(&group, &config, &output, &settings);
        // Columns: parameter, limit, samples 1, 2 and 3. Only `0,9` is painted
        // red; the `<0,50` goes in orange (inconclusive).
        assert_eq!(
            blocks[0].highlights[0],
            vec![false, false, false, false, true]
        );
        assert_eq!(
            blocks[0].below_detection[0],
            vec![false, false, true, false, false]
        );
        // With the total columns at the end, the mark stays in its cell.
        assert_eq!(blocks[1].below_detection[0][2], true);
        assert_eq!(blocks[1].below_detection[0].len(), blocks[1].columns.len());
        // Explanatory block with the count, before the calculation.
        let below = blocks
            .iter()
            .find(|block| block.title.as_deref() == Some(BELOW_DETECTION_TITLE))
            .expect("inconclusive results block");
        assert_eq!(below.rows[0], vec!["A", "<0,50", "0,2", "1", "1"]);
        let flagged = blocks
            .last()
            .unwrap()
            .rows
            .iter()
            .find(|row| row[0] == BELOW_DETECTION_LABEL)
            .unwrap();
        assert_eq!(flagged[1], "1");
    }

    #[test]
    fn a_parameter_with_only_non_conclusive_results_is_not_measured() {
        // The only result for A is «<0,50» with a limit of 0.2: it cannot be
        // known whether it complies, so A counts neither as measured nor as a
        // failure, in either of the two indices (and it is not rated as
        // "excellent").
        let group = lab_group(&[("A", "<0,50", "1"), ("A", "<0,50", "2")]);
        let settings = ExtractionSettings::default();
        let params = serde_json::json!({"limits": [{"parameter": "A", "max": 0.2}]});
        for profile in ["bc_wqi", "ccme_wqi"] {
            let output = test_config(profile, params.clone()).1;
            let summary = wqi_summary(&group, &output, &settings).unwrap();
            assert_eq!((summary.measured, summary.tests), (0, 0), "{profile}");
            assert_eq!((summary.failed, summary.exceedances), (0, 0), "{profile}");
            assert_eq!(summary.below_detection, 2, "{profile}");
            assert_eq!(summary.rating, "SIN DATOS", "{profile}");
        }
    }

    #[test]
    fn inequalities_are_resolved_or_counted_apart() {
        let max02 = serde_json::json!({"limits": [{"parameter": "A", "max": 0.2}]});
        // `>0,2` reaches the maximum: it violates. `>0,1` is doubtful. `<0,10`
        // complies. `<0,50` is doubtful.
        let cases = [
            (">0,2", (1, 1, 0)),
            (">0,1", (0, 0, 1)),
            ("<0,10", (1, 0, 0)),
            ("<0,50", (0, 0, 1)),
        ];
        for (value, expected) in cases {
            let summary = bc_wqi(&lab_group(&[("A", value, "1")]), max02.clone());
            assert_eq!(
                (summary.tests, summary.exceedances, summary.below_detection),
                expected,
                "A = {value}"
            );
        }

        // pH 4,5-9: `<4,5` violates for sure; `<5` is doubtful; `>9` and `>9,5`
        // violate (they reach or exceed the maximum).
        let cases = [
            ("<4,5", (1, 1, 0)),
            ("<5", (0, 0, 1)),
            (">9", (1, 1, 0)),
            (">9,5", (1, 1, 0)),
            ("no aplica", (0, 0, 0)),
        ];
        for (value, expected) in cases {
            let summary = bc_wqi(&lab_group(&[("pH", value, "1")]), serde_json::Value::Null);
            assert_eq!(
                (summary.tests, summary.exceedances, summary.below_detection),
                expected,
                "pH = {value}"
            );
        }
    }

    #[test]
    fn pivot_column_sort_ignores_empty_slot() {
        // An empty sort slot (e.g. "and then" left unused) is ignored.
        let (config, output) = test_config(
            "pivote",
            serde_json::json!({
                "row_key": "Variable",
                "value": "Resultado",
                "header_levels": [
                    {"label": "SITIO", "source": {"from": "meta", "key": "Referencia Cliente"}}
                ],
                "column_sort": ["", "SITIO"]
            }),
        );
        let blocks = build_profile(
            &site_group(),
            &config,
            &output,
            &ExtractionSettings::default(),
        );
        assert_eq!(blocks[0].columns, vec!["", "1", "2", "10"]);
        assert_eq!(blocks[0].rows[0], vec!["pH", "z", "y", "x"]);
    }

    #[test]
    fn pivot_manual_column_order_wins_over_sort() {
        let (config, output) = test_config(
            "pivote",
            serde_json::json!({
                "row_key": "Variable",
                "value": "Resultado",
                "column_order": ["2", "10", "1"]
            }),
        );
        let blocks = build_profile(
            &site_group(),
            &config,
            &output,
            &ExtractionSettings::default(),
        );
        assert_eq!(blocks[0].columns, vec!["", "2", "10", "1"]);
        assert_eq!(blocks[0].rows[0], vec!["pH", "y", "x", "z"]);
    }

    #[test]
    fn pivot_header_levels_from_metadata_and_filename() {
        let group = TableGroup {
            signature: vec!["variable".into(), "resultado".into()],
            header: vec!["Variable".into(), "Resultado".into()],
            metadata_keys: vec!["Archivo".into(), "Referencia Cliente".into()],
            is_result: true,
            entries: vec![
                GroupEntry {
                    metadata: vec![
                        ("Archivo".into(), "2026-04-13 Pozo 1 441542.pdf".into()),
                        ("Referencia Cliente".into(), "Pozo 1".into()),
                    ],
                    row: vec!["pH".into(), "7".into()],
                },
                GroupEntry {
                    metadata: vec![
                        (
                            "Archivo".into(),
                            "2026-03-10 surface water 436634.pdf".into(),
                        ),
                        ("Referencia Cliente".into(), "surface water".into()),
                    ],
                    row: vec!["pH".into(), "6,5".into()],
                },
            ],
        };
        let (config, output) = test_config(
            "pivote",
            serde_json::json!({
                "row_key": "Variable",
                "value": "Resultado",
                "header_levels": [
                    {"label": "FECHA", "source": {"from": "filename_date"}},
                    {"label": "SITIO", "source": {"from": "meta", "key": "Referencia Cliente"}}
                ]
            }),
        );
        let blocks = build_profile(&group, &config, &output, &ExtractionSettings::default());
        // The columns go in the order of the files, not in the order they
        // arrived.
        assert_eq!(
            blocks[0].extra_header_rows[0],
            vec!["FECHA", "2026-03-10", "2026-04-13"]
        );
        assert_eq!(
            blocks[0].extra_header_rows[1],
            vec!["SITIO", "surface water", "Pozo 1"]
        );
        assert_eq!(blocks[0].rows[0], vec!["pH", "6,5", "7"]);
    }

    #[test]
    fn icomo_and_icosus_match_the_model_workbook() {
        // Sample 436634 from surface water (sheet 9.1.A_MaLUNA_3):
        // BOD5 22,1 · total coliforms 2400 · dissolved oxygen 0,28 · TSS 95.
        let entry = |variable: &str, value: &str| GroupEntry {
            metadata: vec![
                ("Archivo".into(), "436634.pdf".into()),
                ("Código Muestra".into(), "436634".into()),
            ],
            row: vec![variable.into(), value.into()],
        };
        let group = TableGroup {
            signature: vec!["variable".into(), "resultado".into()],
            header: vec!["Variable".into(), "Resultado".into()],
            metadata_keys: vec!["Archivo".into(), "Código Muestra".into()],
            is_result: true,
            entries: vec![
                entry("DBO5", "22,1"),
                entry("COLIFORMES TOTALES", "2400"),
                entry("OXIGENO DISUELTO", "0,28"),
                entry("SOLIDOS SUSPENDIDOS TOTALES", "95"),
            ],
        };
        let settings = ExtractionSettings::default();
        let find = |blocks: &[ProfileBlock], label: &str| -> String {
            blocks
                .last()
                .expect("index block")
                .rows
                .iter()
                .find(|row| row[0] == label)
                .map(|row| row[1].clone())
                .unwrap_or_default()
        };

        let (config, output) = test_config("icomo", serde_json::Value::Null);
        let blocks = build_profile(&group, &config, &output, &settings);
        assert_eq!(find(&blocks, "Indice ICOMO"), "0,7697");
        assert_eq!(find(&blocks, "Calidad del agua"), "MALA");

        let (config, output) = test_config("icosus", serde_json::Value::Null);
        let blocks = build_profile(&group, &config, &output, &settings);
        assert_eq!(find(&blocks, "Indice ICOSUS"), "0,265");
        assert_eq!(find(&blocks, "Calidad del agua"), "BUENA");
    }

    #[test]
    fn icomo_and_icosus_clamp_out_of_range() {
        let entry = |variable: &str, value: &str| GroupEntry {
            metadata: vec![
                ("Archivo".into(), "x.pdf".into()),
                ("Código Muestra".into(), "1".into()),
            ],
            row: vec![variable.into(), value.into()],
        };
        let group = TableGroup {
            signature: vec!["variable".into(), "resultado".into()],
            header: vec!["Variable".into(), "Resultado".into()],
            metadata_keys: vec!["Archivo".into(), "Código Muestra".into()],
            is_result: true,
            entries: vec![
                // BOD5 very low: the raw BOD index is negative → it is clamped.
                entry("DBO5", "0,5"),
                entry("COLIFORMES TOTALES", "100"),
                entry("OXIGENO DISUELTO", "2"),
                // TSS very high: raw ICOSUS > 1 → it is clamped.
                entry("SOLIDOS SUSPENDIDOS TOTALES", "714"),
            ],
        };
        let settings = ExtractionSettings::default();
        let find = |blocks: &[ProfileBlock], label: &str| -> String {
            blocks
                .last()
                .expect("index block")
                .rows
                .iter()
                .find(|row| row[0] == label)
                .map(|row| row[1].clone())
                .unwrap_or_default()
        };

        let (config, output) = test_config("icomo", serde_json::Value::Null);
        let blocks = build_profile(&group, &config, &output, &settings);
        assert_eq!(find(&blocks, "Indice DBO"), "0");
        assert_eq!(find(&blocks, "Indice ICOMO"), "0,25");

        let (config, output) = test_config("icosus", serde_json::Value::Null);
        let blocks = build_profile(&group, &config, &output, &settings);
        assert_eq!(find(&blocks, "Indice ICOSUS"), "1");
    }

    #[test]
    fn icomo_counts_a_zero_dbo5_as_subindex_zero() {
        let entry = |variable: &str, value: &str| GroupEntry {
            metadata: vec![
                ("Archivo".into(), "x.pdf".into()),
                ("Código Muestra".into(), "1".into()),
            ],
            row: vec![variable.into(), value.into()],
        };
        let group = TableGroup {
            signature: vec!["variable".into(), "resultado".into()],
            header: vec!["Variable".into(), "Resultado".into()],
            metadata_keys: vec!["Archivo".into(), "Código Muestra".into()],
            is_result: true,
            entries: vec![
                entry("DBO5", "0"),
                entry("COLIFORMES TOTALES", "100"),
                entry("OXIGENO DISUELTO", "2"),
                entry("SOLIDOS SUSPENDIDOS TOTALES", "10"),
            ],
        };
        let settings = ExtractionSettings::default();
        let find = |blocks: &[ProfileBlock], label: &str| -> String {
            blocks
                .last()
                .expect("index block")
                .rows
                .iter()
                .find(|row| row[0] == label)
                .map(|row| row[1].clone())
                .unwrap_or_default()
        };
        let (config, output) = test_config("icomo", serde_json::Value::Null);
        let blocks = build_profile(&group, &config, &output, &settings);
        assert_eq!(find(&blocks, "Indice DBO"), "0");
        assert_eq!(find(&blocks, "Indice ICOMO"), "0,25");
    }

    #[test]
    fn ica_ph_boundaries_are_official() {
        // pH exactly 7 falls in the flat range (1), not in the exponential one.
        assert_eq!(ica_iph(7.0), (1.0, false));
        assert_eq!(ica_iph(8.0), (1.0, false));
        assert_eq!(ica_iph(3.9), (0.1, false));
        assert_eq!(ica_iph(11.1), (0.1, false));
    }

    #[test]
    fn ica_ideam_follows_the_official_formulas() {
        // Field data from the surface water report (443723): DO 7,36 ·
        // EC 667 · pH 8,16, plus TSS 50 and COD 79.
        let entry = |variable: &str, value: &str| GroupEntry {
            metadata: vec![
                ("Archivo".into(), "443723.pdf".into()),
                ("Código Muestra".into(), "443723".into()),
            ],
            row: vec![variable.into(), value.into()],
        };
        let group = TableGroup {
            signature: vec!["variable".into(), "resultado".into()],
            header: vec!["Variable".into(), "Resultado".into()],
            metadata_keys: vec!["Archivo".into(), "Código Muestra".into()],
            is_result: true,
            entries: vec![
                entry("OXIGENO DISUELTO", "7,36"),
                entry("SOLIDOS SUSPENDIDOS TOTALES", "50"),
                entry("DQO", "79"),
                entry("CONDUCTIVIDAD", "667"),
                entry("pH", "8,16"),
            ],
        };
        let settings = ExtractionSettings::default();
        let (config, output) = test_config("ica", serde_json::Value::Null);
        let blocks = build_profile(&group, &config, &output, &settings);
        let find = |label: &str| -> String {
            blocks
                .last()
                .expect("index block")
                .rows
                .iter()
                .find(|row| row[0] == label)
                .map(|row| row[1].clone())
                .unwrap_or_default()
        };
        // DO 7,36 → PSOD 92 → 0,92; TSS 50 → 0,87; COD 79 → 0,26;
        // EC 667 leaves the curve negative → 0 (clamped); pH 8,16 → 0,9203.
        assert_eq!(find("Indice OD"), "0,92");
        assert_eq!(find("Indice SST"), "0,87");
        assert_eq!(find("Indice DQO"), "0,26");
        assert_eq!(find("Indice CE"), "0 (recortado)");
        assert_eq!(find("Indice pH"), "0,9203");
        assert_eq!(find("Indice ICA"), "0,5941");
        assert_eq!(find("Calidad del agua"), "REGULAR");
    }

    #[test]
    fn the_combined_reuse_standard_is_archived() {
        let norms = list_norms();
        let combined = norms
            .iter()
            .find(|norm| norm.id == "reuso_riego")
            .expect("the combined standard");
        assert!(combined.archived);
        let additional = norms
            .iter()
            .find(|norm| norm.id == "reuso_1256")
            .expect("the additional criteria");
        assert!(!additional.archived);
    }

    #[test]
    fn norms_change_the_limits_used() {
        assert_eq!(list_norms().len(), 5);
        let group = lab_group(&[("BORO TOTAL", "4,5", "1"), ("MERCURIO TOTAL", "0,02", "1")]);
        // Agricultural (by default): boron violates above 4.0.
        let agricola = bc_wqi(&group, serde_json::Value::Null);
        assert_eq!(status(&agricola, "BORO TOTAL").max, Some(4.0));
        // Livestock: boron is allowed up to 5.0; mercury violates above 0.01.
        let pecuario = bc_wqi(&group, serde_json::json!({ "norm": "pecuario" }));
        assert_eq!(status(&pecuario, "BORO TOTAL").max, Some(5.0));
        assert_eq!(status(&pecuario, "MERCURIO TOTAL").max, Some(0.01));
    }

    #[test]
    fn lixiviado_norms_match_their_articles() {
        let max = |limits: &[LimitEntry], parameter: &str| {
            limits
                .iter()
                .find(|limit| limit.parameter == parameter)
                .unwrap_or_else(|| panic!("missing {parameter}"))
                .max
        };
        // Res. 631/15 art. 14 (landfill): cyanide is 0.50 (checked in the
        // resolution's table).
        let art14 = norm_limits("vertimiento_art14");
        assert_eq!(max(&art14, "CIANURO TOTAL"), Some(0.5));
        assert_eq!(max(&art14, "DBO5"), Some(800.0));
        assert_eq!(max(&art14, "SOLIDOS SUSPENDIDOS TOTALES"), Some(400.0));
        // Res. 1256/21 art. 5 on its own.
        let adicionales = norm_limits("reuso_1256");
        assert_eq!(max(&adicionales, "CONDUCTIVIDAD"), Some(1500.0));
        assert_eq!(max(&adicionales, "SODIO TOTAL"), Some(200.0));
        assert_eq!(max(&adicionales, "MERCURIO TOTAL"), Some(0.001));
        // Reuse = agricultural standard (Decreto 1076) + Res. 1256/21 art. 5.
        let reuso = norm_limits("reuso_riego");
        assert_eq!(
            max(&reuso, "BORO TOTAL"),
            Some(4.0),
            "comes from Decreto 1076"
        );
        assert_eq!(max(&reuso, "CONDUCTIVIDAD"), Some(1500.0));
        assert_eq!(max(&reuso, "SODIO TOTAL"), Some(200.0));
        // Res. 1256 is stricter than 1076 for mercury.
        assert_eq!(max(&reuso, "MERCURIO TOTAL"), Some(0.001));
    }

    #[test]
    fn lixiviado_norms_recognize_the_lab_names() {
        let group = lab_group(&[
            ("ZINC TOTAL", "4", "1"),
            ("GRASAS Y ACEITE", "60", "1"),
            ("CIANURO TOTAL", "1,2", "1"),
        ]);
        let art14 = bc_wqi(&group, serde_json::json!({ "norm": "vertimiento_art14" }));
        // `ZINC TOTAL` is matched with `CINC TOTAL` through the alternative name.
        assert_eq!(status(&art14, "CINC TOTAL").violations, 1);
        assert_eq!(status(&art14, "GRASAS Y ACEITES").violations, 1);
        // Cyanide 1,2 exceeds the 1,0 of art. 14.
        assert_eq!(status(&art14, "CIANURO TOTAL").violations, 1);
    }

    #[test]
    fn pivot_can_show_several_limit_columns() {
        let group = lab_group(&[
            ("CADMIO TOTAL", "0,03", "1"),
            ("MERCURIO TOTAL", "0,002", "1"),
        ]);
        let (config, output) = test_config(
            "pivote",
            serde_json::json!({ "limit_norms": ["vertimiento_art14", "reuso_riego"] }),
        );
        let blocks = build_profile(&group, &config, &output, &ExtractionSettings::default());
        let block = &blocks[0];
        // Label, one «Límite» column per standard and the sample.
        assert_eq!(block.columns, vec!["", "Límite", "Límite", "1"]);
        assert_eq!(block.limit_columns, vec![1, 2]);
        let row = |label: &str| block.rows.iter().find(|row| row[0] == label).unwrap();
        assert_eq!(row("CADMIO TOTAL")[1], "0,05", "art. 14");
        assert_eq!(row("CADMIO TOTAL")[2], "0,01", "reuse");
        assert_eq!(row("MERCURIO TOTAL")[1], "0,01", "art. 14");
        assert_eq!(row("MERCURIO TOTAL")[2], "0,001", "reuse");
        // The sample is highlighted if it violates any of the standards: 0,03
        // exceeds the 0,01 of the reuse criteria but not the 0,05 of art. 14.
        let cadmio = block
            .rows
            .iter()
            .position(|row| row[0] == "CADMIO TOTAL")
            .unwrap();
        assert!(block.highlights[cadmio][3]);
        // The editor receives the limits of both standards, labelled.
        let summary = limit_summary(&group, &output, &ExtractionSettings::default());
        assert!(summary
            .iter()
            .any(|limit| limit.norm == "vertimiento_art14" && limit.parameter == "CADMIO TOTAL"));
        assert!(summary
            .iter()
            .any(|limit| limit.norm == "reuso_riego" && limit.parameter == "CADMIO TOTAL"));
    }

    #[test]
    fn norm_overrides_only_apply_to_their_norm() {
        let group = lab_group(&[("BORO TOTAL", "2,0", "1")]);
        let pecuario = bc_wqi(
            &group,
            serde_json::json!({
                "norm": "pecuario",
                "limits": { "pecuario": [{ "parameter": "BORO TOTAL", "max": 1.0 }] }
            }),
        );
        assert_eq!(status(&pecuario, "BORO TOTAL").max, Some(1.0));
        // The agricultural one does not inherit the livestock adjustment.
        let agricola = bc_wqi(&group, serde_json::json!({ "norm": "agricola" }));
        assert_eq!(status(&agricola, "BORO TOTAL").max, Some(4.0));
    }

    #[test]
    fn legacy_flat_limits_apply_to_the_agricola_norm() {
        let group = lab_group(&[("A", "12", "1")]);
        let summary = bc_wqi(
            &group,
            serde_json::json!({ "limits": [{ "parameter": "A", "max": 10 }] }),
        );
        assert_eq!(status(&summary, "A").max, Some(10.0));
    }

    #[test]
    fn limits_are_listed_alphabetically() {
        let group = lab_group(&[("BORO TOTAL", "4,5", "1"), ("MERCURIO TOTAL", "0,02", "1")]);
        let summary = bc_wqi(&group, serde_json::Value::Null);
        let names: Vec<&str> = summary
            .limits
            .iter()
            .map(|limit| limit.parameter.as_str())
            .collect();
        let mut expected = names.clone();
        expected.sort_by(|a, b| alpha_cmp(a, b));
        assert_eq!(names, expected, "{names:?}");
    }

    #[test]
    fn alpha_order_ignores_accents() {
        assert_eq!(alpha_cmp("ÁCIDO", "ALCALINIDAD"), Ordering::Less);
        assert_eq!(alpha_cmp("NITRATO", "NITRÓGENO"), Ordering::Less);
    }

    #[test]
    fn index_profiles_take_manual_values() {
        // ICOMO reuses the pivot matrix: a hand-written value (e.g. the BOD5 the
        // report does not carry) goes into the matrix and the index.
        let group = lab_group(&[("COLIFORMES TOTALES", "100", "1")]);
        let (config, output) = test_config(
            "icomo",
            serde_json::json!({"manual": {"DBO5": {"all": "20", "filled": ["1"]}}}),
        );
        let blocks = build_profile(&group, &config, &output, &ExtractionSettings::default());
        let row = blocks[0]
            .rows
            .iter()
            .find(|row| row[0] == "DBO5")
            .expect("the DBO5 row must exist after the manual value");
        assert_eq!(row[1], "20");
    }

    /// A biogas group like the one the report yields: monitoring points in the
    /// rows and parameters in the columns.
    fn biogas_group(percent: bool) -> TableGroup {
        let header: Vec<String> = if percent {
            vec![
                "Fuentes",
                "T°C",
                "CH % 4",
                "CO % 2",
                "O % 2",
                "H S % 2",
                "CO %",
                "Velocidad m/s",
                "Caudal m3/h",
                "LEL %",
            ]
        } else {
            vec![
                "Fuentes",
                "T°C",
                "CH mg/m3 4",
                "CO mg/m3 2",
                "O mg/m3 2",
                "H S mg/m3 2",
                "CO mg/m3",
                "Velocidad m/s",
                "Caudal m3/h",
                "LEL %",
            ]
        }
        .into_iter()
        .map(String::from)
        .collect();
        let entry = |cells: &[&str]| GroupEntry {
            metadata: vec![
                ("Archivo".to_string(), "Monitoreo Biogas.pdf".to_string()),
                ("Pagina".to_string(), "20".to_string()),
            ],
            row: cells.iter().map(|c| c.to_string()).collect(),
        };
        TableGroup {
            signature: header
                .iter()
                .map(|c| crate::models::normalize_text(c, true))
                .collect(),
            header,
            metadata_keys: vec!["Archivo".to_string(), "Pagina".to_string()],
            is_result: true,
            entries: vec![
                entry(&[
                    "CHIMENEA 1",
                    "31,0",
                    "19.878,9",
                    "54.721,9",
                    "95.251,3",
                    "0,1",
                    "0,0",
                    "0,038",
                    "2,50",
                    "0,1",
                ]),
                entry(&[
                    "CHIMENEA 2",
                    "27,3",
                    "19.357,5",
                    "59.729,1",
                    "85.700,2",
                    "0,1",
                    "0,0",
                    "0,19",
                    "12,48",
                    "0,0",
                ]),
            ],
        }
    }

    #[test]
    fn biogas_profile_adds_the_gei_calculation() {
        let (config, output) = test_config("biogas", serde_json::Value::Null);
        let settings = ExtractionSettings::default();
        let blocks = build_profile(&biogas_group(false), &config, &output, &settings);
        // Matrix + calculation.
        assert_eq!(blocks.len(), 2);
        let gei = &blocks[1];
        assert!(gei.title.as_deref().unwrap().contains("GEI"));
        assert_eq!(gei.columns.len(), 8);
        // CHIMENEA 1: 54.721,9 mg/m3 of CO2 at 2,50 m3/h → 0,1368 Kg/h.
        assert_eq!(gei.rows[0][0], "CHIMENEA 1");
        let carga_co2 = parse_measurement(&gei.rows[0][1]).unwrap();
        assert!((carga_co2 - 0.1368).abs() < 0.0001, "{carga_co2}");
        // GHG = CO2 (Ton/year) + 28 × CH4 (Ton/year) = 1,1984 + 28 × 0,4353.
        let gei_value = parse_measurement(&gei.rows[0][7]).unwrap();
        assert!((gei_value - 13.3882).abs() < 0.001, "{gei_value}");
        // Total row at the end, highlighted.
        let last = gei.rows.last().unwrap();
        assert_eq!(last[0], "TOTAL");
        assert_eq!(gei.accent_rows, vec![gei.rows.len() - 1]);

        // The percentage table carries no mass: it does not calculate emissions.
        let (config, output) = test_config("biogas", serde_json::Value::Null);
        let percent = build_profile(&biogas_group(true), &config, &output, &settings);
        assert_eq!(percent.len(), 1);
    }

    #[test]
    fn biogas_mass_units_in_normal_cubic_metres_still_measure() {
        let (config, output) = test_config("biogas", serde_json::Value::Null);
        let settings = ExtractionSettings::default();
        let mut group = biogas_group(false);
        // The normal cubic metre and the ³ superscript must not prevent the
        // calculation: the header is recognized by the shape of the unit.
        group.header = [
            "Fuentes",
            "T°C",
            "CH mg/Nm3 4",
            "CO mg/m³ 2",
            "O mg/m3 2",
            "H S mg/m3 2",
            "CO mg/m3",
            "Velocidad m/s",
            "Caudal m3/h",
            "LEL %",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let blocks = build_profile(&group, &config, &output, &settings);
        assert_eq!(blocks.len(), 2, "mg/Nm3 and mg/m³ must measure emissions");
    }

    #[test]
    fn profiles_declare_the_programs_they_serve() {
        let programs = |id: &str| {
            list_profiles()
                .into_iter()
                .find(|profile| profile.id == id)
                .map(|profile| profile.programs)
                .unwrap_or_default()
        };
        assert_eq!(programs("biogas"), vec!["biogas"]);
        assert_eq!(
            programs("material_particulado"),
            vec!["material_particulado"]
        );
        assert_eq!(programs("estabilidad"), vec!["estabilidad"]);
        assert_eq!(programs("bc_wqi"), vec!["agua_subterranea"]);
        assert_eq!(programs("ccme_wqi"), vec!["agua_subterranea"]);
        assert!(programs("icomo").contains(&"agua_superficial".to_string()));
        assert!(programs("ica").contains(&"agua_escorrentia".to_string()));
        assert!(programs("pivote").is_empty());
        assert!(programs("default").is_empty());
    }
}
