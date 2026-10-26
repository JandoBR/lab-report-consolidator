//! Perfiles de consolidación.
//!
//! Un perfil determina cómo se construye la hoja consolidada de un tipo de
//! tabla (una sola hoja, que puede contener varios bloques apilados). Los
//! perfiles son **predefinidos** en el motor; la app sólo los asigna por firma
//! de encabezado.
//!
//! Cada perfil es una función nativa en Rust ([`NativeFn`]) que arma los
//! bloques de su hoja.
//!
//! Los perfiles tienen un estado ([`ProfileStatus`]) para poder conservar los
//! viejos como archivados cuando aparece una variación nueva.
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::models::{meta_get, normalize_text, TableGroup};
use crate::settings::ExtractionSettings;

mod biogas;
mod indices;
mod limits;
mod pivot;
mod wqi;

pub(crate) use limits::BELOW_DETECTION_NOTE;
pub use limits::{
    default_limits, limit_summary, list_norms, norm_name, LimitStatus, NormInfo, DEFAULT_NORM,
};
pub use pivot::{correct_table, supplement_values};
pub use wqi::{wqi_summary, WqiSummary};

use indices::{ica_profile, icomo_profile, icosus_profile};
use pivot::{apply_row_renames, normalized_renames, pivot_profile};
use wqi::{bc_wqi_profile, ccme_wqi_profile};

use biogas::biogas_profile;

pub const DEFAULT_PROFILE: &str = "default";

/// Clave del bloque-matriz: los índices y los WQI lo comparten, así que al
/// componer una hoja compuesta se escribe **una sola vez**.
pub const MATRIX_DEDUP_KEY: &str = "matriz";

pub fn default_profile_id() -> String {
    DEFAULT_PROFILE.to_string()
}

/// Una salida de consolidación: qué perfil usar y con qué parámetros.
/// Un tipo de tabla puede tener varias salidas (p. ej. BC WQI y CCME WQI).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutputConfig {
    /// Identificador estable (p. ej. "bc_wqi", "ccme_wqi").
    pub id: String,
    /// Perfil de consolidación (ver `registry()`).
    pub profile: String,
    /// Si se incluye esta salida en la vista/exportación.
    #[serde(default = "output_enabled_by_default")]
    pub enabled: bool,
    /// Parámetros del perfil (JSON libre).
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

/// Formato previo a multi-salida, usado solo para la migración de
/// deserialización.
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

/// Configuración de un tipo de tabla: columnas y una o más salidas de
/// consolidación (cada una con su perfil y parámetros).
#[derive(Debug, Clone, Serialize)]
pub struct TableConfig {
    #[serde(default)]
    pub hidden: Vec<String>,
    #[serde(default)]
    pub order: Vec<String>,
    #[serde(default)]
    pub renames: HashMap<String, String>,
    pub outputs: Vec<OutputConfig>,
    /// Los informes de este tipo escriben los números con punto decimal
    /// (`0.5`) en vez de coma: se convierten al leerlos.
    #[serde(default)]
    pub decimal_point: bool,
    /// Apila **todas** las salidas habilitadas del grupo en **una sola hoja**
    /// (p. ej. la matriz y sus índices, como el libro modelo), en vez de una
    /// hoja por salida.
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

/// Configuración por firma de tabla.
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
    /// Programas (ver `program_for`) en los que este perfil se **activa solo**
    /// al ver un grupo nuevo. Vacío = no se activa solo.
    #[serde(default)]
    pub programs: Vec<String>,
}

/// Un bloque dentro de la hoja consolidada: una tabla con su cabecera.
#[derive(Debug, Clone, Serialize)]
pub struct ProfileBlock {
    /// Título opcional que se escribe encima del bloque.
    pub title: Option<String>,
    pub columns: Vec<String>,
    /// Cuántas columnas iniciales son procedencia/identificadores (no datos).
    pub data_start: usize,
    pub rows: Vec<Vec<String>>,
    /// Filas de cabecera multinivel, escritas por encima de `columns`. Cada
    /// fila trae su etiqueta en la primera celda y un valor por columna
    /// (p. ej. `["FECHA", "2026-04-13", ...]`). Vacío en el perfil `default`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_header_rows: Vec<Vec<String>>,
    /// Resaltado por celda (misma forma que `rows`): `true` pinta la celda
    /// (p. ej. valores que superan un límite). Vacío = sin resaltado.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub highlights: Vec<Vec<bool>>,
    /// Índices de columnas que se pintan en amarillo (p. ej. el límite legal).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub limit_columns: Vec<usize>,
    /// Celdas escritas a mano (misma forma que `rows`). Solo para la vista
    /// previa: en el Excel no se distinguen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub manual: Vec<Vec<bool>>,
    /// Celdas que cuentan como incumplimiento solo porque el laboratorio no
    /// mide por debajo del límite legal (`<0,50` con un límite de 0,2). Misma
    /// forma que `rows`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub below_detection: Vec<Vec<bool>>,
    /// Columnas de muestras que se distinguen con un color suave (p. ej. los
    /// pozos The reference sample junto a los del relleno), como en el libro modelo.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tinted_columns: Vec<usize>,
    /// Filas que se pintan con un color de acento (dorado), p. ej. el valor del
    /// índice (ICOMO/ICOSUS/ICA), como en el libro modelo.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accent_rows: Vec<usize>,
    /// Marca de bloque repetible: al apilar salidas en una hoja compuesta, dos
    /// bloques con la misma clave se escriben **una sola vez** (p. ej. la
    /// matriz, que comparten los índices y los WQI). `None` = siempre se escribe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dedup_key: Option<String>,
}

impl ProfileBlock {
    pub fn column_count(&self) -> usize {
        self.columns.len()
    }
}

/// De dónde tomar el valor de una celda de cabecera o de la identidad de una
/// columna (una muestra).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "from", rename_all = "snake_case")]
pub enum FieldSource {
    /// Una clave de metadatos de la muestra (p. ej. `Código Muestra`).
    Meta { key: String },
    /// Una columna de datos de la fila (p. ej. `UNIDADES`).
    Column { name: String },
    /// La fecha `YYYY-MM-DD` tomada del nombre del archivo.
    FilenameDate,
    /// El n-ésimo token alfanumérico del nombre del archivo (0-based).
    FilenamePart { index: usize },
    /// Un valor constante.
    Const { value: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeaderLevel {
    /// Etiqueta de la fila (p. ej. `FECHA`).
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

/// Norma de criterios de calidad por uso del agua y sus ajustes a mano.
/// Es configuración **compartida**: la usan igual el pivote (columna "Límite")
/// y los índices WQI (BC y CCME), para no atar la lógica de límites a un solo
/// perfil.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LimitParams {
    /// Norma de criterios de calidad por uso (`list_norms`). Si falta o no
    /// existe, se usa la agrícola.
    #[serde(default)]
    pub norm: Option<String>,
    /// Límites sobrescritos a mano, **por norma**: `{"agricola": [...]}`. Solo
    /// afectan a la norma con esa clave; cambiar de norma no los mezcla.
    #[serde(default, deserialize_with = "deserialize_norm_limits")]
    pub limits: BTreeMap<String, Vec<LimitEntry>>,
    /// Nombres confirmados por el usuario: nombre en el informe → parámetro
    /// del límite.
    #[serde(default)]
    pub aliases: BTreeMap<String, String>,
    /// Sugerencias descartadas: parámetro del límite → nombres del informe que
    /// **no** son ese parámetro.
    #[serde(default)]
    pub rejected: BTreeMap<String, Vec<String>>,
}

/// Parámetros del perfil `pivote`. Todos son opcionales: si faltan, el perfil
/// los deduce de los encabezados y metadatos del grupo. Así, elegir el perfil
/// funciona sin configurar nada, y `params` sólo se usa para afinar.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PivotParams {
    /// Columna de datos cuyos valores serán las filas (p. ej. `VARIABLE`).
    #[serde(default)]
    pub row_key: Option<String>,
    /// Columna de datos cuyo valor irá en cada celda (p. ej. `RESULTADO`).
    #[serde(default)]
    pub value: Option<String>,
    /// Campos que identifican una columna (una muestra).
    #[serde(default)]
    pub column_key: Vec<FieldSource>,
    /// Filas de cabecera situadas por encima de la matriz.
    #[serde(default)]
    pub header_levels: Vec<HeaderLevel>,
    /// Etiqueta de la esquina superior izquierda (p. ej. `PARÁMETROS`).
    #[serde(default)]
    pub row_header_label: Option<String>,
    /// Renombra las **filas** (los parámetros): `{"ALUMINIO TOTAL": "Aluminio"}`.
    /// La clave se compara sin tildes ni mayúsculas. A diferencia de
    /// `TableConfig.renames` (que renombra columnas del informe), esto cambia
    /// las etiquetas de la matriz y de los bloques de índice.
    #[serde(default)]
    pub row_renames: HashMap<String, String>,
    /// Qué hacer si hay más de un valor para la misma fila y columna.
    #[serde(default)]
    pub on_duplicate: DuplicateMode,
    /// Claves para ordenar las columnas (etiquetas de `header_levels`, p. ej.
    /// `["SITIO", "FECHA"]`), con comparación natural. Vacío = orden natural de los archivos.
    #[serde(default)]
    pub column_sort: Vec<String>,
    /// Orden manual explícito por id de columna; gana sobre `column_sort`.
    #[serde(default)]
    pub column_order: Vec<String>,
    /// Muestra la columna "Límite" (Decreto 1076) y resalta los valores que no
    /// cumplen, con la norma elegida en `limits`.
    #[serde(default)]
    pub show_limits: bool,
    /// Una columna "Límite" por cada norma de esta lista (p. ej. vertimiento y
    /// reúso), en orden, tras la columna de la etiqueta. Si está vacía, se usa
    /// `show_limits` con la norma activa.
    #[serde(default)]
    pub limit_norms: Vec<String>,
    /// Norma y ajustes de límites a mano (compartidos con los índices WQI).
    #[serde(flatten)]
    pub limits: LimitParams,
}

/// Escribe un número calculado con coma decimal, como los valores de los
/// informes: así la hoja usa una sola convención y `maybe_number` lo reconoce.
fn format_number(value: f64) -> String {
    if value.fract().abs() < f64::EPSILON {
        format!("{}", value as i64)
    } else {
        format!("{value}").replace('.', ",")
    }
}

/// Comparación "natural": los tramos numéricos se comparan como números, de modo
/// que `P2` queda antes que `P11`.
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

/// Quita las tildes (y la ñ) para ordenar alfabéticamente como se espera en
/// español: «ÁCIDO» va antes que «ALCALINIDAD».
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

/// Orden alfabético para nombres de parámetros: sin tildes, sin distinguir
/// mayúsculas y con los tramos numéricos como números.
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

/// Mediciones de las mismas muestras que vienen en **otro** tipo de informe
/// (p. ej. el molibdeno, que mide otro laboratorio): parámetro → muestra →
/// valor. Las calcula [`supplement_values`] y la app las pasa en `params`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SupplementParams {
    #[serde(default)]
    pub supplement: BTreeMap<String, BTreeMap<String, String>>,
}

/// Límite normativo de un parámetro. Puede tener cota inferior y/o superior.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LimitEntry {
    pub parameter: String,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    #[serde(default)]
    pub unit: Option<String>,
    /// Texto a mostrar en la columna "Límite" en vez del calculado.
    #[serde(default)]
    pub label: Option<String>,
    /// Otros nombres con los que el laboratorio puede reportar el parámetro.
    #[serde(default)]
    pub aliases: Vec<String>,
}

/// Valores escritos a mano para un parámetro (p. ej. un ensayo que hace otro
/// laboratorio y no viene en el informe).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ManualEntry {
    /// Valor para las muestras de `filled` que no traen dato.
    #[serde(default)]
    pub all: Option<String>,
    /// Muestras a las que se aplicó `all` (las que había al escribirlo). Las
    /// que lleguen después quedan vacías hasta que alguien las revise.
    #[serde(default)]
    pub filled: Vec<String>,
    /// Valor para una muestra concreta (por id de columna); reemplaza al del
    /// informe.
    #[serde(default)]
    pub samples: BTreeMap<String, String>,
}

/// Parámetros de un perfil de índice WQI (`bc_wqi`, `ccme_wqi`).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WqiParams {
    /// Norma y ajustes de límites a mano (compartidos con el pivote).
    #[serde(flatten)]
    pub limits: LimitParams,
    /// Cómo construir la matriz base (variable × muestra).
    #[serde(default)]
    pub pivot: PivotParams,
    /// Claves de orden de las columnas (aplican a la matriz base).
    #[serde(default)]
    pub column_sort: Vec<String>,
    /// Orden manual de columnas (gana sobre `column_sort`).
    #[serde(default)]
    pub column_order: Vec<String>,
}

/// Acepta la forma vieja de `limits` (una lista suelta) como si fuera de la
/// norma agrícola, para no romper ajustes guardados.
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

/// Valores escritos a mano que acompañan a los `params` de un perfil de matriz
/// (`pivote` y `bc_wqi`). Los pone la app a partir de lo guardado en el
/// proyecto; no forman parte de la configuración compartida.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ManualParams {
    /// Valores del proyecto, por parámetro.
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

/// Registro de perfiles. Aquí se añaden los perfiles nuevos; para conservar
/// uno viejo basta con dejarlo con estado [`ProfileStatus::Archived`].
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
                    // Activo: es la matriz de parámetros que se usa en las
                    // aguas superficiales (The surface-water point, escorrentía) y la base de
                    // los índices; el laboratorio puede no marcarlo (BC WQI ya
                    // incluye la matriz).
                    ProfileStatus::Active,
                    &["agua_lixiviado", "agua_colector"],
                ),
                imp: pivot_profile,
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
                    "biogas",
                    "Biogás: matriz y emisiones GEI",
                    "Informe de biogás: la tabla por punto de monitoreo (chimenea) y, si trae las concentraciones en masa, el cálculo de emisiones GEI (CH4 × 28 = CO2 equivalente).",
                    ProfileStatus::Active,
                    &["biogas"],
                ),
                imp: biogas_profile,
            },
        ]
    })
}

/// Perfiles disponibles (activos y archivados) para que la UI los muestre.
pub fn list_profiles() -> Vec<ProfileInfo> {
    registry().iter().map(|def| def.info.clone()).collect()
}

/// Nombre legible de un perfil por su id.
pub fn profile_name(id: &str) -> String {
    registry()
        .iter()
        .find(|def| def.info.id == id)
        .map(|def| def.info.name.clone())
        .unwrap_or_else(|| id.to_string())
}

/// Construye los bloques de la hoja consolidada de `group` con un perfil y
/// sus parámetros. Si el perfil no existe (config vieja), cae al perfil por
/// defecto.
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
    // Los renombres de fila se aplican al final, cuando los perfiles (p. ej.
    // ICOMO) ya emparejaron sus variables por el nombre original.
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
        limit_key, norm_limits, parse_measurement, BELOW_DETECTION_LABEL, BELOW_DETECTION_TITLE,
    };
    use super::pivot::guess_row_key;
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
        // El perfil por defecto conserva la procedencia.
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
        // Las variables van alfabéticas: O2 antes que pH.
        assert_eq!(blocks[0].rows[0], vec!["O2", "", "5"]);
        assert_eq!(blocks[0].rows[1], vec!["pH", "7", ""]);
        assert!(blocks[0].extra_header_rows.is_empty());
        assert_eq!(blocks[0].data_start, 1);
    }

    #[test]
    fn pivot_auto_detects_without_params() {
        // `params: null` (por defecto) → el perfil deduce fila/valor/columnas.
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
            // Llegan en orden 10, 2, 1 para que el orden natural se note.
            entries: vec![
                entry("2026-01-01 Pozo 10 10.pdf", "Pozo 10", "10", "x"),
                entry("2026-01-01 Pozo 2 2.pdf", "Pozo 2", "2", "y"),
                entry("2026-01-01 Pozo 1 1.pdf", "Pozo 1", "1", "z"),
            ],
        }
    }

    #[test]
    fn pivot_default_order_follows_the_files_naturally() {
        // Sin ordenar nada: `Pozo 2` va antes que `Pozo 10`.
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
        // Orden natural: Pozo 1, Pozo 2, Pozo 10 (no Pozo 10, Pozo 2, Pozo 1).
        assert_eq!(blocks[0].columns, vec!["", "1", "2", "10"]);
        assert_eq!(blocks[0].rows[0], vec!["pH", "z", "y", "x"]);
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
        // completa, restringidos, incumplimiento, resumen, cálculo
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
        assert_eq!(blocks[3].rows.len(), 2, "dos parámetros excedidos");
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
                row("MERCURIO TOTAL", "<0,00050", "1"),
            ],
        };
        let (config, output) = test_config("bc_wqi", serde_json::Value::Null);
        let blocks = build_profile(&group, &config, &output, &ExtractionSettings::default());
        // pH 3,6 con mínimo 4,5: 1 - 3,6/4,5 = 20 % (no un porcentaje negativo).
        let summary = &blocks[3];
        // El boro por debajo de 0,3 no incumple: solo hay una fila, la del pH.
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
        assert_eq!(f3[1], "0,2000");
        // El máximo no se redondea a dos decimales.
        let restricted = &blocks[1];
        let mercury = restricted
            .rows
            .iter()
            .find(|row| row[0] == "MERCURIO TOTAL")
            .unwrap();
        assert_eq!(mercury.last().unwrap(), "0,0005");
        assert_eq!(mercury[1], "0,01");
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
        assert_eq!(status(&summary, "SOLIDOS DISUELTOS TOTALES").violations, 1);
        // Nombre alternativo conocido.
        assert_eq!(status(&summary, "SELENIO TOTAL").measured, 1);
        // NITRATO no tiene límite y no se confunde con NITRITO: solo se sugiere.
        let nitrite = status(&summary, "NITRITO");
        assert_eq!(nitrite.measured, 0);
        assert_eq!(nitrite.suggestion.as_deref(), Some("NITRATO"));
        // Dos letras de diferencia ya son otro parámetro: no se sugiere.
        let other = lab_group(&[("BARIO TOTAL", "0,1", "1"), ("CLORUROS", "5", "1")]);
        let unrelated = bc_wqi(&other, serde_json::Value::Null);
        assert!(status(&unrelated, "BORO TOTAL").suggestion.is_none());
        assert!(status(&unrelated, "FLUORURO").suggestion.is_none());
        assert_eq!(summary.measured, 2);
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

        // Molibdeno lo mide otro laboratorio: se escribe a mano (con punto).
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
        // El límite del pH se cambió: 7 ya no cumple.
        assert_eq!(status(&summary, "pH").violations, 1);
        assert!(status(&summary, "pH").custom);

        let (config, output) = test_config("bc_wqi", params);
        let blocks = build_profile(&group, &config, &output, &ExtractionSettings::default());
        assert_eq!(blocks.len(), 5);
        // Orden alfabético: el molibdeno queda antes del pH, con sus marcas.
        assert_eq!(
            blocks[0].rows[0],
            vec!["MOLIBDENO", "0,01", "<0,005", "0,02"]
        );
        // Las celdas a mano quedan marcadas en la tabla completa.
        assert_eq!(blocks[0].manual[0], vec![false, false, true, true]);
        assert!(blocks[0].manual[1].iter().all(|cell| !cell));

        // Un límite sin cotas deja el parámetro sin restricción.
        let removed = bc_wqi(&group, serde_json::json!({"limits": [{"parameter": "pH"}]}));
        assert_eq!(removed.measured, 0);
    }

    #[test]
    fn manual_values_also_reach_the_comparative_table_and_the_report() {
        let group = lab_group(&[("pH", "7", "1"), ("pH", "7,2", "2")]);
        let params = serde_json::json!({
            "manual": {
                // Se llenó cuando solo estaba la muestra 1: la 2 llegó después.
                "MOLIBDENO": {"all": "<0,005", "filled": ["1"]},
                "pH": {"samples": {"2": "6.9"}}
            }
        });
        let (config, output) = test_config("pivote", params.clone());
        let blocks = build_profile(&group, &config, &output, &ExtractionSettings::default());
        // Alfabético: MOLIBDENO antes que pH; las marcas van con su fila.
        assert_eq!(blocks[0].rows[0], vec!["MOLIBDENO", "<0,005", ""]);
        assert_eq!(blocks[0].rows[1], vec!["pH", "7", "6,9"]);
        assert_eq!(blocks[0].manual[1], vec![false, false, true]);

        // La corrección de una muestra llega a la tabla del informe; el valor
        // "para todas" no (no está en el PDF).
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
        // Dos parámetros con límite (A ≤ 10, pH 4,5–9), dos muestras.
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
        // Coliformes fecales es un límite propio del CCME y `2,0E1` vale 20.
        let coliforms = status(&summary, "COLIFORMES FECALES");
        assert_eq!((coliforms.measured, coliforms.violations), (1, 0));
        // 2 de 3 parámetros fallan; 2 de 5 ensayos fallan.
        assert_eq!((summary.failed, summary.measured), (2, 3));
        assert_eq!((summary.exceedances, summary.tests), (2, 5));
        assert!((summary.f1 - 200.0 / 3.0).abs() < 1e-9);
        assert!((summary.f2 - 40.0).abs() < 1e-9);
        // Excursiones: 30/10 − 1 = 2 y 4,5/3 − 1 = 0,5 → NSE = 2,5 / 5 = 0,5.
        let f3 = 0.5 / (0.01 * 0.5 + 0.01);
        assert!((summary.f3 - f3).abs() < 1e-9);
        let root = (summary.f1.powi(2) + summary.f2.powi(2) + f3.powi(2)).sqrt();
        assert!((summary.index - (100.0 - root / 1.732)).abs() < 1e-9);
        assert_eq!(summary.rating, "EN EL LÍMITE");

        let blocks = build_profile(&group, &config, &output, &settings);
        assert_eq!(blocks.len(), 4);
        // Tabla de excursiones: solo los que incumplen, con sus totales.
        assert_eq!(blocks[2].rows[0], vec!["A", "2", "0", "2", "1", "2"]);
        assert_eq!(blocks[2].rows[1], vec!["pH", "0,5", "0", "0,5", "1", "0,5"]);
        // El BC WQI no tiene límite para coliformes.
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
                entry("ZINC TOTAL", "2", "Pozo 1 The reference sample"),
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
        // Columnas: parámetro, límite y las muestras; la The reference sample (2) al final.
        assert_eq!(blocks[0].columns, vec!["", "Límite", "1", "3", "2"]);
        assert_eq!(blocks[0].tinted_columns, vec![4]);
        assert_eq!(blocks[1].tinted_columns, vec![4]);
    }

    #[test]
    fn an_index_with_nothing_measured_is_not_rated() {
        // Ningún parámetro del grupo tiene límite.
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
        // Otro laboratorio: una tabla distinta, con el código de la muestra.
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
                // Una muestra que no está en el grupo no entra.
                entry("Molibdeno Total *", "9", "3"),
                // Un valor que el informe principal ya trae no se reemplaza.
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
        // Límite 0,2: `<0,50` no permite saber si cumple (queda fuera del
        // índice y se cuenta aparte); `<0,10` cumple; `0,9` incumple sin duda.
        let group = lab_group(&[("A", "<0,50", "1"), ("A", "<0,10", "2"), ("A", "0,9", "3")]);
        let (config, output) = test_config(
            "bc_wqi",
            serde_json::json!({"limits": [{"parameter": "A", "max": 0.2}]}),
        );
        let settings = ExtractionSettings::default();
        let summary = wqi_summary(&group, &output, &settings).unwrap();
        // El `<0,50` no cuenta ni como ensayo ni como incumplimiento.
        assert_eq!((summary.exceedances, summary.tests), (1, 2));
        assert_eq!(summary.below_detection, 1);
        assert_eq!(status(&summary, "A").below_detection, 1);

        let blocks = build_profile(&group, &config, &output, &settings);
        // Columnas: parámetro, límite, muestras 1, 2 y 3. Solo `0,9` se pinta
        // en rojo; el `<0,50` va en naranja (no concluyente).
        assert_eq!(
            blocks[0].highlights[0],
            vec![false, false, false, false, true]
        );
        assert_eq!(
            blocks[0].below_detection[0],
            vec![false, false, true, false, false]
        );
        // Con las columnas de totales al final, la marca sigue en su celda.
        assert_eq!(blocks[1].below_detection[0][2], true);
        assert_eq!(blocks[1].below_detection[0].len(), blocks[1].columns.len());
        // Bloque explicativo con la cuenta, antes del cálculo.
        let below = blocks
            .iter()
            .find(|block| block.title.as_deref() == Some(BELOW_DETECTION_TITLE))
            .expect("bloque de resultados no concluyentes");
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
        // El único resultado de A es «<0,50» con un límite de 0,2: no se puede
        // saber si cumple, así que A no cuenta ni como medido ni como fallo, en
        // ninguno de los dos índices (y no se clasifica como "excelente").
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
        // `>0,2` alcanza el máximo: incumple. `>0,1` es dudoso. `<0,10`
        // cumple. `<0,50` es dudoso.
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

        // pH 4,5-9: `<4,5` incumple seguro; `<5` es dudoso; `>9` y `>9,5`
        // incumplen (alcanzan o superan el máximo).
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
        // Una ranura de orden vacía (p. ej. "y luego" sin usar) se ignora.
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
                            "2026-03-10 The surface-water point The surface-water point 436634.pdf".into(),
                        ),
                        ("Referencia Cliente".into(), "The surface-water point The surface-water point".into()),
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
        // Las columnas van en el orden de los archivos, no en el de llegada.
        assert_eq!(
            blocks[0].extra_header_rows[0],
            vec!["FECHA", "2026-03-10", "2026-04-13"]
        );
        assert_eq!(
            blocks[0].extra_header_rows[1],
            vec!["SITIO", "The surface-water point The surface-water point", "Pozo 1"]
        );
        assert_eq!(blocks[0].rows[0], vec!["pH", "6,5", "7"]);
    }

    #[test]
    fn icomo_and_icosus_match_the_model_workbook() {
        // Muestra 436634 de The surface-water point The surface-water point (hoja 9.1.A_MaLUNA_3):
        // DBO5 22,1 · coliformes totales 2400 · oxígeno disuelto 0,28 · SST 95.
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
                .expect("bloque de índice")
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
                // DBO5 muy bajo: el índice DBO crudo es negativo → se recorta.
                entry("DBO5", "0,5"),
                entry("COLIFORMES TOTALES", "100"),
                entry("OXIGENO DISUELTO", "2"),
                // SST altísimo: ICOSUS crudo > 1 → se recorta.
                entry("SOLIDOS SUSPENDIDOS TOTALES", "714"),
            ],
        };
        let settings = ExtractionSettings::default();
        let find = |blocks: &[ProfileBlock], label: &str| -> String {
            blocks
                .last()
                .expect("bloque de índice")
                .rows
                .iter()
                .find(|row| row[0] == label)
                .map(|row| row[1].clone())
                .unwrap_or_default()
        };

        let (config, output) = test_config("icomo", serde_json::Value::Null);
        let blocks = build_profile(&group, &config, &output, &settings);
        assert_eq!(find(&blocks, "Indice DBO"), "0 (recortado)");
        assert_eq!(find(&blocks, "Indice ICOMO"), "0,25");

        let (config, output) = test_config("icosus", serde_json::Value::Null);
        let blocks = build_profile(&group, &config, &output, &settings);
        assert_eq!(find(&blocks, "Indice ICOSUS"), "1 (recortado)");
    }

    #[test]
    fn ica_ph_boundaries_are_official() {
        // pH exactamente 7 cae en el tramo plano (1), no en la exponencial.
        assert_eq!(ica_iph(7.0), (1.0, false));
        assert_eq!(ica_iph(8.0), (1.0, false));
        assert_eq!(ica_iph(3.9), (0.1, false));
        assert_eq!(ica_iph(11.1), (0.1, false));
    }

    #[test]
    fn ica_ideam_follows_the_official_formulas() {
        // Datos de campo del informe de Arroyo The stream (443723): OD 7,36 ·
        // CE 667 · pH 8,16, más SST 50 y DQO 79.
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
                .expect("bloque de índice")
                .rows
                .iter()
                .find(|row| row[0] == label)
                .map(|row| row[1].clone())
                .unwrap_or_default()
        };
        // OD 7,36 → PSOD 92 → 0,92; SST 50 → 0,87; DQO 79 → 0,26;
        // CE 667 deja la curva negativa → 0 (recortado); pH 8,16 → 0,9203.
        assert_eq!(find("Indice OD"), "0,92");
        assert_eq!(find("Indice SST"), "0,87");
        assert_eq!(find("Indice DQO"), "0,26");
        assert_eq!(find("Indice CE"), "0 (recortado)");
        assert_eq!(find("Indice pH"), "0,9203");
        assert_eq!(find("Indice ICA"), "0,5941");
        assert_eq!(find("Calidad del agua"), "REGULAR");
    }

    #[test]
    fn norms_change_the_limits_used() {
        assert_eq!(list_norms().len(), 5);
        let group = lab_group(&[("BORO TOTAL", "4,5", "1"), ("MERCURIO TOTAL", "0,02", "1")]);
        // Agrícola (por defecto): el boro incumple por encima de 4,0.
        let agricola = bc_wqi(&group, serde_json::Value::Null);
        assert_eq!(status(&agricola, "BORO TOTAL").max, Some(4.0));
        // Pecuario: el boro admite hasta 5,0; el mercurio incumple sobre 0,01.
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
                .unwrap_or_else(|| panic!("falta {parameter}"))
                .max
        };
        // Res. 631/15 art. 14 (relleno sanitario): el cianuro es 1,00 (el
        // archivo del cliente traía 0,5, que es el de otra columna).
        let art14 = norm_limits("vertimiento_art14");
        assert_eq!(max(&art14, "CIANURO TOTAL"), Some(1.0));
        assert_eq!(max(&art14, "DBO5"), Some(800.0));
        assert_eq!(max(&art14, "SOLIDOS SUSPENDIDOS TOTALES"), Some(400.0));
        // Res. 631/15 art. 15 (otras actividades).
        let art15 = norm_limits("vertimiento_art15");
        assert_eq!(max(&art15, "DBO5"), Some(50.0));
        assert_eq!(max(&art15, "CLORUROS"), Some(250.0));
        // Reúso = norma agrícola (Decreto 1076) + Res. 1256/21 art. 5.
        let reuso = norm_limits("reuso_riego");
        assert_eq!(
            max(&reuso, "BORO TOTAL"),
            Some(4.0),
            "viene del Decreto 1076"
        );
        assert_eq!(max(&reuso, "CONDUCTIVIDAD"), Some(1500.0));
        assert_eq!(max(&reuso, "SODIO TOTAL"), Some(200.0));
        // La Res. 1256 es más estricta que el 1076 para el mercurio.
        assert_eq!(max(&reuso, "MERCURIO TOTAL"), Some(0.001));
    }

    #[test]
    fn lixiviado_norms_recognize_the_lab_names() {
        let group = lab_group(&[
            ("ZINC TOTAL", "4", "1"),
            ("GRASAS Y ACEITE", "20", "1"),
            ("CIANURO TOTAL", "0,6", "1"),
        ]);
        let art15 = bc_wqi(&group, serde_json::json!({ "norm": "vertimiento_art15" }));
        // `ZINC TOTAL` se empareja con `CINC TOTAL` por el nombre alternativo.
        assert_eq!(status(&art15, "CINC TOTAL").violations, 1);
        assert_eq!(status(&art15, "GRASAS Y ACEITES").violations, 1);
        // Cianuro 0,6 supera el 0,1 del art. 15.
        assert_eq!(status(&art15, "CIANURO TOTAL").violations, 1);
    }

    #[test]
    fn pivot_can_show_several_limit_columns() {
        let group = lab_group(&[("DBO5", "300", "1"), ("CADMIO TOTAL", "0,03", "1")]);
        let (config, output) = test_config(
            "pivote",
            serde_json::json!({ "limit_norms": ["vertimiento_art14", "vertimiento_art15"] }),
        );
        let blocks = build_profile(&group, &config, &output, &ExtractionSettings::default());
        let block = &blocks[0];
        // Etiqueta, una columna «Límite» por norma y la muestra.
        assert_eq!(block.columns, vec!["", "Límite", "Límite", "1"]);
        assert_eq!(block.limit_columns, vec![1, 2]);
        let row = |label: &str| block.rows.iter().find(|row| row[0] == label).unwrap();
        assert_eq!(row("DBO5")[1], "800", "art. 14");
        assert_eq!(row("DBO5")[2], "50", "art. 15");
        assert_eq!(row("CADMIO TOTAL")[1], "0,05");
        assert_eq!(row("CADMIO TOTAL")[2], "0,01");
        // La muestra se resalta si incumple cualquiera de las normas.
        let dbo5 = block.rows.iter().position(|row| row[0] == "DBO5").unwrap();
        assert!(block.highlights[dbo5][3], "300 supera el 50 del art. 15");
        let cadmio = block
            .rows
            .iter()
            .position(|row| row[0] == "CADMIO TOTAL")
            .unwrap();
        assert!(
            block.highlights[cadmio][3],
            "0,03 supera el 0,01 del art. 15"
        );
        // El editor recibe los límites de las dos normas, etiquetados.
        let summary = limit_summary(&group, &output, &ExtractionSettings::default());
        assert!(summary
            .iter()
            .any(|limit| limit.norm == "vertimiento_art14" && limit.parameter == "DBO5"));
        assert!(summary
            .iter()
            .any(|limit| limit.norm == "vertimiento_art15" && limit.parameter == "DBO5"));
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
        // La agrícola no hereda el ajuste de la pecuaria.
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
        // El ICOMO reutiliza la matriz del pivote: un valor escrito a mano (p.
        // ej. el DBO5 que el informe no trae) entra en la matriz y en el índice.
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
            .expect("la fila DBO5 debe existir tras el valor a mano");
        assert_eq!(row[1], "20");
    }

    /// Un grupo de biogás como el que extrae el informe: puntos de monitoreo en
    /// las filas y parámetros en las columnas.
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
        // Matriz + cálculo.
        assert_eq!(blocks.len(), 2);
        let gei = &blocks[1];
        assert!(gei.title.as_deref().unwrap().contains("GEI"));
        assert_eq!(gei.columns.len(), 8);
        // CHIMENEA 1: 54.721,9 mg/m3 de CO2 a 2,50 m3/h → 0,1368 Kg/h.
        assert_eq!(gei.rows[0][0], "CHIMENEA 1");
        let carga_co2 = parse_measurement(&gei.rows[0][1]).unwrap();
        assert!((carga_co2 - 0.1368).abs() < 0.0001, "{carga_co2}");
        // GEI = CO2 (Ton/año) + 28 × CH4 (Ton/año) = 1,1984 + 28 × 0,4353.
        let gei_value = parse_measurement(&gei.rows[0][7]).unwrap();
        assert!((gei_value - 13.3882).abs() < 0.001, "{gei_value}");
        // Fila de total al final, resaltada.
        let last = gei.rows.last().unwrap();
        assert_eq!(last[0], "TOTAL");
        assert_eq!(gei.accent_rows, vec![gei.rows.len() - 1]);

        // La tabla en porcentajes no trae masa: no calcula emisiones.
        let (config, output) = test_config("biogas", serde_json::Value::Null);
        let percent = build_profile(&biogas_group(true), &config, &output, &settings);
        assert_eq!(percent.len(), 1);
    }

    #[test]
    fn biogas_mass_units_in_normal_cubic_metres_still_measure() {
        let (config, output) = test_config("biogas", serde_json::Value::Null);
        let settings = ExtractionSettings::default();
        let mut group = biogas_group(false);
        // El metro cúbico normal y el superíndice del ³ no deben impedir el
        // cálculo: el encabezado se reconoce por la forma de la unidad.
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
        assert_eq!(blocks.len(), 2, "mg/Nm3 y mg/m³ deben medir emisiones");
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
        assert_eq!(programs("bc_wqi"), vec!["agua_subterranea"]);
        assert_eq!(programs("ccme_wqi"), vec!["agua_subterranea"]);
        assert!(programs("icomo").contains(&"agua_superficial".to_string()));
        assert!(programs("ica").contains(&"agua_escorrentia".to_string()));
        assert!(programs("pivote").contains(&"agua_lixiviado".to_string()));
        assert!(programs("default").is_empty());
    }
}
