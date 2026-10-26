use serde::{Deserialize, Serialize};

/// Regla que asigna un **programa** (p. ej. `agua_subterranea`) a una muestra
/// según una palabra clave presente en `Referencia Cliente` o en el nombre del
/// archivo. Sirve para no mezclar en un mismo grupo tablas con el mismo
/// encabezado que pertenecen a programas distintos (p. ej. agua superficial vs.
/// agua subterránea).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupRule {
    /// Texto a buscar (sin distinguir mayúsculas ni tildes).
    pub contains: String,
    /// Etiqueta del programa cuando coincide.
    pub program: String,
}

/// Reglas por defecto: pozos → agua subterránea; The surface-water point/The surface-water point → agua
/// superficial. Editables desde los ajustes.
pub fn default_group_rules() -> Vec<GroupRule> {
    vec![
        GroupRule {
            contains: "pozo".to_string(),
            program: "agua_subterranea".to_string(),
        },
        GroupRule {
            contains: "the surface-water point".to_string(),
            program: "agua_superficial".to_string(),
        },
        GroupRule {
            contains: "the surface-water point".to_string(),
            program: "agua_superficial".to_string(),
        },
        // Arroyo The stream: aguas de escorrentía del relleno (índice ICA).
        GroupRule {
            contains: "the stream".to_string(),
            program: "agua_escorrentia".to_string(),
        },
        // Salida de la planta de osmosis: lixiviado tratado del relleno.
        GroupRule {
            contains: "osmosis".to_string(),
            program: "agua_lixiviado".to_string(),
        },
        // Colectores del relleno (mismo formato que The stream, otro programa).
        GroupRule {
            contains: "colector".to_string(),
            program: "agua_colector".to_string(),
        },
        // Informes de monitoreo de biogás de las chimeneas (ALS).
        GroupRule {
            contains: "biogas".to_string(),
            program: "biogas".to_string(),
        },
    ]
}

/// Parámetros que controlan la extracción y consolidación de tablas.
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
    /// Reglas que separan grupos por programa aunque compartan encabezado.
    #[serde(default = "default_group_rules")]
    pub group_rules: Vec<GroupRule>,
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
    /// true si cambiarlo obliga a reprocesar las tablas (no sólo a mostrarlas).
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
    /// Describe los campos para que el frontend construya el panel de ajustes.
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
