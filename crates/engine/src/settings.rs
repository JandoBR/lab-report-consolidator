use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

/// Rule that assigns a **program** (e.g. `agua_subterranea`) to a sample
/// according to a keyword present in `Referencia Cliente` or in the file name.
/// It keeps tables with the same header that belong to different programs
/// (e.g. surface water vs. groundwater) out of the same group.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupRule {
    /// Text to look for (case- and accent-insensitive).
    pub contains: String,
    /// Program label when it matches.
    pub program: String,
}

/// Default rules and display labels, bundled from `assets/rules.default.json`.
/// Per-site deployments can override both with `rules.json`.
pub fn default_group_rules() -> Vec<GroupRule> {
    defaults().rules.clone()
}

/// Default display labels (program id -> label). Labels are user-facing, so they
/// stay in Spanish; overrides come from `rules.json`.
pub fn default_program_labels() -> BTreeMap<String, String> {
    defaults().labels.clone()
}

/// Programs every project is expected to contain, used to warn about missing
/// reports when a project is opened.
pub fn default_expected_programs() -> Vec<String> {
    defaults().expected_programs.clone()
}

#[derive(Deserialize)]
struct Defaults {
    rules: Vec<GroupRule>,
    #[serde(default)]
    labels: BTreeMap<String, String>,
    #[serde(default)]
    expected_programs: Vec<String>,
}

fn defaults() -> &'static Defaults {
    static DEFAULTS: OnceLock<Defaults> = OnceLock::new();
    DEFAULTS.get_or_init(|| {
        serde_json::from_str(DEFAULT_RULES_JSON)
            .expect("assets/rules.default.json must be a valid defaults file")
    })
}

/// Defaults file bundled with the binary.
const DEFAULT_RULES_JSON: &str = include_str!("../assets/rules.default.json");

/// Parameters that control table extraction and consolidation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ExtractionSettings {
    pub min_rows: usize,
    pub min_cols: usize,
    pub header_scan_limit: usize,
    pub detect_running_headers: bool,
    pub running_header_min_pages: usize,
    pub group_ignore_accents: bool,
    pub merge_same_headers: bool,
    pub parse_numbers: bool,
    pub include_metadata: bool,
    pub drop_empty_rows_cols: bool,
    pub table_strategy: String,
    pub only_result_tables: bool,
    /// Rules that split groups by program even when they share a header.
    #[serde(default = "default_group_rules")]
    pub group_rules: Vec<GroupRule>,
    /// Display labels of the programs (program id → label).
    #[serde(default = "default_program_labels")]
    pub program_labels: BTreeMap<String, String>,
}

impl Default for ExtractionSettings {
    fn default() -> Self {
        Self {
            min_rows: 2,
            min_cols: 2,
            header_scan_limit: 6,
            detect_running_headers: true,
            running_header_min_pages: 3,
            group_ignore_accents: true,
            merge_same_headers: true,
            parse_numbers: false,
            include_metadata: true,
            drop_empty_rows_cols: true,
            table_strategy: "lines".to_string(),
            only_result_tables: true,
            group_rules: default_group_rules(),
            program_labels: default_program_labels(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SettingsField {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub label: String,
    pub help: String,
    pub advanced: bool,
    /// true if changing it forces the tables to be reprocessed (not just
    /// redisplayed).
    pub processing: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
}

fn field(
    name: &str,
    kind: &str,
    label: &str,
    help: &str,
    advanced: bool,
    processing: bool,
    choices: &[&str],
) -> SettingsField {
    SettingsField {
        name: name.to_string(),
        kind: kind.to_string(),
        label: label.to_string(),
        help: help.to_string(),
        advanced,
        processing,
        choices: choices.iter().map(|c| c.to_string()).collect(),
    }
}

impl ExtractionSettings {
    /// Describes the fields so the frontend can build the settings panel.
    pub fn describe() -> Vec<SettingsField> {
        vec![
            field("only_result_tables", "bool", "Mostrar solo tablas de resultados", "Oculta tablas que no son de resultados (fases, historial, anexos).", false, false, &[]),
            field("parse_numbers", "bool", "Convertir números al formato de Excel", "Convierte en números reales las columnas de datos (no la procedencia ni los identificadores).", false, false, &[]),
            field("merge_same_headers", "bool", "Combinar tablas con los mismos encabezados", "Apila en una sola hoja las tablas que comparten encabezado.", false, true, &[]),
            field("include_metadata", "bool", "Incluir datos de la muestra", "Agrega columnas como código de muestra, hora y referencia.", true, false, &[]),
            field("group_ignore_accents", "bool", "Ignorar tildes al comparar encabezados", "Trata TÉCNICA y TECNICA como el mismo encabezado.", true, true, &[]),
            field("detect_running_headers", "bool", "Descartar encabezados y pies repetidos", "Elimina el texto que se repite en cada página del informe.", true, true, &[]),
            field("min_rows", "int", "Mínimo de filas por tabla", "Descarta tablas con menos filas que este valor.", true, true, &[]),
            field("min_cols", "int", "Mínimo de columnas por tabla", "Descarta tablas con menos columnas que este valor.", true, true, &[]),
            field("header_scan_limit", "int", "Filas a revisar para hallar el encabezado", "Cuántas filas iniciales se examinan para detectar el encabezado.", true, true, &[]),
            field("running_header_min_pages", "int", "Páginas mínimas para considerar un texto repetido", "Umbral para descartar encabezados y pies repetidos.", true, true, &[]),
            field("drop_empty_rows_cols", "bool", "Eliminar filas y columnas vacías", "Limpia filas y columnas sin contenido.", true, true, &[]),
            field("table_strategy", "choice", "Estrategia de detección de tablas", "lines usa las líneas de la tabla; text las separa por espacios.", true, true, &["lines", "text"]),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bundled JSON must keep the rule order: the first matching rule wins,
    /// so order is semantic.
    #[test]
    fn bundled_rules_keep_their_order() {
        let rules = default_group_rules();
        let actual: Vec<(&str, &str)> = rules
            .iter()
            .map(|rule| (rule.contains.as_str(), rule.program.as_str()))
            .collect();
        let expected = vec![
            ("pozo", "agua_subterranea"),
            ("superficial", "agua_superficial"),
            ("escorrentia", "agua_escorrentia"),
            ("lixiviado", "agua_lixiviado"),
            ("osmosis", "agua_lixiviado"),
            ("colector", "agua_colector"),
            ("biogas", "biogas"),
            ("pm10", "material_particulado"),
            ("pm2.5", "material_particulado"),
            ("estacion 1", "material_particulado"),
            ("material particulado", "material_particulado"),
            ("estabilidad", "estabilidad"),
        ];
        assert_eq!(actual, expected);
    }

    #[test]
    fn bundled_expected_programs_cover_every_program() {
        let expected = default_expected_programs();
        // A management plan is not a periodic report, so it is never expected.
        for program in default_program_labels().keys().filter(|p| *p != "pma") {
            assert!(
                expected.contains(program),
                "missing expected program {program}"
            );
        }
    }

    #[test]
    fn bundled_labels_cover_every_program() {
        let labels = default_program_labels();
        for program in [
            "agua_subterranea",
            "agua_superficial",
            "agua_escorrentia",
            "agua_lixiviado",
            "agua_colector",
            "biogas",
            "material_particulado",
            "estabilidad",
        ] {
            assert!(labels.contains_key(program), "missing label for {program}");
        }
    }
}
