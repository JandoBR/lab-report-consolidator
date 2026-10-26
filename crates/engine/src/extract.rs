use std::path::Path;
use std::sync::OnceLock;

use pdfsink_rs::{PdfDocument, TableSettings, TableStrategy};
use regex::Regex;

use crate::error::EngineError;
use crate::models::{collapse, normalize_text, Table};
use crate::settings::ExtractionSettings;

const RUNNING_HEADER_MIN_PAGES: usize = 3;

/// Una tabla tal como sale del PDF, antes de aplicar los ajustes de proceso.
#[derive(Debug, Clone)]
pub struct RawTable {
    pub page: usize,
    pub rows: Vec<Vec<String>>,
}

/// Todas las tablas crudas de un documento.
#[derive(Debug, Clone)]
pub struct RawDocument {
    pub source: String,
    pub page_count: usize,
    pub tables: Vec<RawTable>,
    /// Texto de todas las páginas: sirve para leer lo que el informe trae
    /// fuera de las tablas (p. ej. la "información de campo").
    pub text: String,
}

fn numeric_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[<>=]?\s*[\d.,\s%]+$").unwrap())
}

fn digit_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\d+").unwrap())
}

/// Encabezado de columna que en realidad identifica la muestra
/// (`Relleno Sanitario Los The landfill Pozo 1/Código: 441542`).
fn sample_header_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)^(.*?)[\s/,;:\-]*c[oó]digo\s*:?\s*(\d{3,})$").unwrap())
}

/// Algunos laboratorios titulan la columna del resultado con la muestra en vez
/// de "Resultado". Se deja como `Resultado` y la muestra pasa a los metadatos
/// (`Referencia Cliente` y `Código Muestra`), como en los demás informes: así
/// los informes de varias muestras caen en un mismo tipo de tabla y se pueden
/// emparejar por código.
fn lift_sample_header(header: &mut [String], metadata: &mut Vec<(String, String)>) {
    if metadata.iter().any(|(key, _)| key == "Código Muestra") {
        return;
    }
    let mut found = header.iter().enumerate().filter_map(|(index, cell)| {
        let captures = sample_header_re().captures(cell.trim())?;
        Some((
            index,
            captures[1].trim().to_string(),
            captures[2].to_string(),
        ))
    });
    // Con varias columnas de muestra (un informe de varias muestras) no hay
    // una sola a la que atribuir la tabla: se deja como está.
    let (Some((index, reference, code)), None) = (found.next(), found.next()) else {
        return;
    };
    header[index] = "Resultado".to_string();
    if !reference.is_empty() && !metadata.iter().any(|(key, _)| key == "Referencia Cliente") {
        metadata.push(("Referencia Cliente".to_string(), reference));
    }
    metadata.push(("Código Muestra".to_string(), code));
}

fn is_numeric(cell: &str) -> bool {
    numeric_re().is_match(cell)
}

fn is_empty(cell: &str) -> bool {
    collapse(cell).is_empty()
}

fn rectangular(rows: &[Vec<String>]) -> Vec<Vec<String>> {
    let width = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    rows.iter()
        .map(|r| {
            let mut row = r.clone();
            row.resize(width, String::new());
            row
        })
        .collect()
}

fn drop_empty(rows: &[Vec<String>]) -> Vec<Vec<String>> {
    let rows: Vec<Vec<String>> = rows
        .iter()
        .filter(|r| r.iter().any(|c| !is_empty(c)))
        .cloned()
        .collect();
    if rows.is_empty() {
        return rows;
    }
    let rows = rectangular(&rows);
    let width = rows[0].len();
    let keep: Vec<usize> = (0..width)
        .filter(|&c| rows.iter().any(|r| !is_empty(&r[c])))
        .collect();
    rows.iter()
        .map(|r| keep.iter().map(|&c| r[c].clone()).collect())
        .collect()
}

fn trim_only(value: &str) -> String {
    value.trim().to_string()
}

/// ¿La fila es de unidades (p. ej. `mg/m3`, `(m/s)`, `%`) y no de datos? La fila
/// de unidades que sigue a un encabezado de varias líneas no es un dato; se
/// descarta para que las columnas combinadas se puedan colapsar.
fn is_units_row(row: &[String]) -> bool {
    let mut units = 0usize;
    for cell in row {
        let text = collapse(cell);
        if text.is_empty() {
            continue;
        }
        // Una unidad es corta y trae un símbolo de unidad; un dato no.
        let unit_like =
            text.chars().count() <= 8 && (text == "%" || text.contains(['/', '°', '(', ')']));
        if !unit_like {
            return false;
        }
        units += 1;
    }
    units > 0
}

/// Combina columnas que provienen de una celda combinada del PDF: la cabecera
/// está en una columna y el dato en la anterior (con una columna vacía de por
/// medio). Deja una sola columna, con la cabecera y el dato juntos.
fn collapse_merged_columns(
    header: Vec<String>,
    rows: Vec<Vec<String>>,
) -> (Vec<String>, Vec<Vec<String>>) {
    let width = header.len();
    if width < 2 {
        return (header, rows);
    }
    let mut new_header = header.clone();
    let mut removed = vec![false; width];
    let mut i = 0;
    while i + 1 < width {
        if new_header[i].trim().is_empty()
            && !new_header[i + 1].trim().is_empty()
            && !removed[i + 1]
        {
            let next_is_empty = rows.iter().all(|row| {
                row.get(i + 1)
                    .map(|cell| cell.trim().is_empty())
                    .unwrap_or(true)
            });
            if next_is_empty {
                new_header[i] = new_header[i + 1].clone();
                removed[i + 1] = true;
                i += 2;
                continue;
            }
        }
        i += 1;
    }
    if !removed.iter().any(|&flag| flag) {
        return (header, rows);
    }
    let keep: Vec<usize> = (0..width).filter(|&j| !removed[j]).collect();
    let header = keep.iter().map(|&j| new_header[j].clone()).collect();
    let rows = rows
        .iter()
        .map(|row| {
            keep.iter()
                .map(|&j| row.get(j).cloned().unwrap_or_default())
                .collect()
        })
        .collect();
    (header, rows)
}

fn detect_header_row(rows: &[Vec<String>], scan_limit: usize) -> usize {
    let limit = scan_limit.min(rows.len());
    let mut best = 0usize;
    let mut best_score: i64 = -1;
    for (i, row) in rows.iter().take(limit).enumerate() {
        let score = row
            .iter()
            .filter(|c| {
                let text = collapse(c);
                !text.is_empty() && !is_numeric(&text)
            })
            .count() as i64;
        if score > best_score {
            best_score = score;
            best = i;
        }
    }
    best
}

fn split_metadata(rows: &[Vec<String>]) -> Vec<(String, String)> {
    let mut meta: Vec<(String, String)> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    for row in rows {
        let filled: Vec<&String> = row.iter().filter(|c| !is_empty(c)).collect();
        match filled.len() {
            2 => {
                let key = filled[0]
                    .split('\n')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let value = collapse(filled[1]);
                if !key.is_empty() && !meta.iter().any(|(k, _)| k == &key) {
                    meta.push((key, value));
                }
            }
            1 => notes.push(collapse(filled[0])),
            _ => {}
        }
    }
    if !notes.is_empty() {
        meta.push(("_notas".to_string(), notes.join(" | ")));
    }
    meta
}

fn fingerprint(rows: &[Vec<String>]) -> Vec<Vec<String>> {
    rows.iter()
        .map(|row| {
            row.iter()
                .map(|c| {
                    digit_re()
                        .replace_all(&normalize_text(c, true), "#")
                        .to_string()
                })
                .collect()
        })
        .collect()
}

fn drop_running_headers(
    tables: Vec<(usize, Vec<Vec<String>>)>,
    page_count: usize,
    settings: &ExtractionSettings,
) -> Vec<(usize, Vec<Vec<String>>)> {
    if !settings.detect_running_headers || page_count < RUNNING_HEADER_MIN_PAGES {
        return tables;
    }
    let mut counts: Vec<(Vec<Vec<String>>, usize)> = Vec::new();
    for (_, rows) in &tables {
        let fp = fingerprint(rows);
        if let Some(entry) = counts.iter_mut().find(|(k, _)| k == &fp) {
            entry.1 += 1;
        } else {
            counts.push((fp, 1));
        }
    }
    let threshold = settings.running_header_min_pages.max(page_count / 2 + 1);
    tables
        .into_iter()
        .filter(|(_, rows)| {
            let fp = fingerprint(rows);
            let count = counts
                .iter()
                .find(|(k, _)| k == &fp)
                .map(|(_, c)| *c)
                .unwrap_or(0);
            count < threshold
        })
        .collect()
}

const RESULT_PATTERNS: &[&str] = &[
    "resultado",
    "valor",
    "promedio",
    "media",
    "minimo",
    "maximo",
    "unidades",
    "parametro",
    "% lel",
    "mg/m",
    "m/s",
    "m3/h",
];

pub fn is_result_table(header: &[String]) -> bool {
    let joined = header
        .iter()
        .filter(|c| !c.is_empty())
        .map(|c| normalize_text(c, true))
        .collect::<Vec<_>>()
        .join(" ");
    RESULT_PATTERNS
        .iter()
        .any(|pattern| joined.contains(pattern))
}

fn strategy_for(value: &str) -> TableStrategy {
    match value {
        "text" => TableStrategy::Text,
        _ => TableStrategy::Lines,
    }
}

/// Lee todas las tablas crudas de un PDF (sin aplicar ajustes de proceso).
pub fn extract_raw(path: &Path, table_strategy: &str) -> Result<RawDocument, EngineError> {
    let never = std::sync::atomic::AtomicBool::new(false);
    extract_raw_cancellable(path, table_strategy, &never)
}

/// Igual que [`extract_raw`] pero revisa `cancel` en cada página para poder
/// detenerse a mitad de un documento grande.
pub fn extract_raw_cancellable(
    path: &Path,
    table_strategy: &str,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<RawDocument, EngineError> {
    let document = PdfDocument::open(path).map_err(|e| EngineError::Pdf(e.to_string()))?;
    let source = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let strategy = strategy_for(table_strategy);

    let mut tables = Vec::new();
    let mut text = String::new();
    for page in document.pages() {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(EngineError::Cancelled);
        }
        text.push_str(&page.extract_text());
        text.push('\n');
        let table_settings = TableSettings {
            vertical_strategy: strategy.clone(),
            horizontal_strategy: strategy.clone(),
            ..Default::default()
        };
        for table in page.extract_tables(table_settings).unwrap_or_default() {
            let rows: Vec<Vec<String>> = table
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|c| trim_only(c.as_deref().unwrap_or("")))
                        .collect()
                })
                .collect();
            tables.push(RawTable {
                page: page.page_number,
                rows: rectangular(&rows),
            });
        }
    }

    Ok(RawDocument {
        source,
        page_count: document.len(),
        tables,
        text,
    })
}

/// Devuelve el texto si la fila tiene una única celda con texto (no numérica)
/// en una tabla de tres o más columnas: fila de título o de sección.
fn single_label(row: &[String]) -> Option<String> {
    if row.len() < 3 {
        return None;
    }
    let filled: Vec<&String> = row.iter().filter(|c| !c.is_empty()).collect();
    if filled.len() != 1 || is_numeric(filled[0]) {
        return None;
    }
    Some(filled[0].clone())
}

fn field_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(pH|conductividad(?:\s+el[eé]ctrica)?|ox[ií]geno\s+disuelto|temperatura)\s*:?\s*([<>]?\s*\d+(?:[.,]\d+)*)",
        )
        .unwrap()
    })
}

/// Mediciones que el informe trae como texto fuera de las tablas, en la
/// "información de campo" (`pH 8,16, Conductividad 667 µs/cm, Oxigeno Disuelto
/// 7,36 mg/L, Temperatura 31,0 °C`). Devuelve `(nombre, valor)`.
fn field_measurements(text: &str) -> Vec<(String, String)> {
    let lower = collapse(text).to_lowercase();
    let Some(position) = lower.find("de campo:") else {
        return Vec::new();
    };
    // Se corta el mismo texto en que se buscó: `to_lowercase` puede cambiar la
    // longitud en bytes y un índice sobre otra cadena podría no ser válido.
    let segment: String = lower[position + "de campo:".len()..]
        .chars()
        .take(400)
        .collect();
    let mut found: Vec<(String, String)> = Vec::new();
    for captures in field_re().captures_iter(&segment) {
        let matched = captures[1].to_lowercase();
        let name = if matched == "ph" {
            "pH"
        } else if matched.starts_with("conductividad") {
            "CONDUCTIVIDAD"
        } else if matched.starts_with("ox") {
            "OXIGENO DISUELTO"
        } else if matched.starts_with("temperatura") {
            "TEMPERATURA"
        } else {
            continue;
        };
        let value = collapse(&captures[2]);
        if !value.is_empty() && !found.iter().any(|(existing, _)| existing == name) {
            found.push((name.to_string(), value));
        }
    }
    found
}

/// Clave de un nombre de variable sin puntuación ni espacios.
fn variable_key(name: &str) -> String {
    normalize_text(name, true)
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// Añade al primer cuadro de resultados las mediciones de campo que aún no
/// estén como variable. Así entran a los perfiles (p. ej. el ICA, que usa
/// oxígeno disuelto, conductividad y pH medidos en campo).
fn add_field_measurements(tables: &mut [Table], text: &str) {
    let fields = field_measurements(text);
    if fields.is_empty() {
        return;
    }
    let Some(table) = tables.iter_mut().find(|table| table.is_result) else {
        return;
    };
    let column = |needles: &[&str]| {
        table.header.iter().position(|cell| {
            let key = normalize_text(cell, true);
            needles.iter().any(|needle| key.contains(needle))
        })
    };
    // Igual que el pivote: la variable es la primera columna con nombre y el
    // resultado, la última (algunos informes titulan esa columna con la
    // muestra en vez de "Resultado").
    let variable_col = column(&["variable", "parametro", "descripcion"])
        .or_else(|| table.header.iter().position(|cell| !cell.trim().is_empty()));
    let result_col = column(&["resultado", "valor"]).or_else(|| {
        table
            .header
            .iter()
            .rposition(|cell| !cell.trim().is_empty())
    });
    let (Some(variable_col), Some(result_col)) = (variable_col, result_col) else {
        return;
    };
    if variable_col == result_col {
        return;
    }
    let existing: Vec<String> = table
        .rows
        .iter()
        .map(|row| variable_key(row.get(variable_col).map(String::as_str).unwrap_or("")))
        .collect();
    for (name, value) in fields {
        let key = variable_key(&name);
        // Un nombre corto (`pH`) solo coincide exacto: así `pH` no se confunde
        // con una variable que empiece igual (`PHOSPHORO`). Los nombres largos
        // sí admiten variantes (`CONDUCTIVIDAD` frente a `CONDUCTIVIDAD
        // ELECTRICA`).
        let already = existing
            .iter()
            .any(|known| known == &key || (key.len() >= 5 && known.starts_with(&key)));
        if key.is_empty() || already {
            continue;
        }
        let mut row = vec![String::new(); table.header.len()];
        row[variable_col] = name;
        row[result_col] = value;
        table.rows.push(row);
    }
}

/// Aplica los ajustes de proceso a las tablas crudas de un documento.
pub fn process_raw(document: &RawDocument, settings: &ExtractionSettings) -> Vec<Table> {
    let mut kept: Vec<(usize, Vec<Vec<String>>)> = Vec::new();
    for table in &document.tables {
        let rows = if settings.drop_empty_rows_cols {
            drop_empty(&table.rows)
        } else {
            rectangular(&table.rows)
                .into_iter()
                .filter(|r| r.iter().any(|c| !is_empty(c)))
                .collect()
        };
        if rows.len() < settings.min_rows {
            continue;
        }
        let width = rows.iter().map(|r| r.len()).max().unwrap_or(0);
        if width < settings.min_cols {
            continue;
        }
        kept.push((table.page, rows));
    }

    let kept = drop_running_headers(kept, document.page_count, settings);

    let mut result = Vec::new();
    for (index, (page, rows)) in kept.iter().enumerate() {
        let header_idx = detect_header_row(rows, settings.header_scan_limit);
        let mut header: Vec<String> = rows[header_idx].iter().map(|c| collapse(c)).collect();
        let width = header.len();

        // Cabecera de varias filas: la fila inmediatamente superior sólo se usa
        // para nombrar columnas que quedaron vacías. Si no nombra ninguna, es
        // metadato (como en los informes de laboratorio).
        let mut metadata_end = header_idx;
        if header_idx > 0 {
            let previous = &rows[header_idx - 1];
            // Si la fila superior contiene un número, es metadato (clave/valor),
            // no una cabecera.
            let previous_has_number = previous.iter().any(|cell| {
                let text = collapse(cell);
                !text.is_empty() && is_numeric(&text)
            });
            if !previous_has_number {
                let mut candidate = header.clone();
                let mut fills = 0usize;
                for j in 0..width {
                    let cell = previous.get(j).map(|c| collapse(c)).unwrap_or_default();
                    if header[j].trim().is_empty() && !cell.is_empty() && !is_numeric(&cell) {
                        candidate[j] = cell;
                        fills += 1;
                    }
                }
                if fills > 0 {
                    header = candidate;
                    metadata_end = header_idx - 1;
                }
            }
        }

        let mut metadata = split_metadata(&rows[..metadata_end]);

        let mut data: Vec<Vec<String>> = Vec::new();
        // La fila de unidades que sigue a un encabezado de varias líneas (p. ej.
        // `mg/m3` bajo `CH4`) no es un dato: se descarta para que las columnas
        // combinadas se puedan colapsar y el encabezado quede alineado.
        let data_start = if rows
            .get(header_idx + 1)
            .map(|row| is_units_row(row))
            .unwrap_or(false)
        {
            header_idx + 2
        } else {
            header_idx + 1
        };
        for row in rows.iter().skip(data_start) {
            let mut padded = row.clone();
            padded.resize(width, String::new());
            padded.truncate(width);
            let padded: Vec<String> = padded.iter().map(|c| collapse(c)).collect();
            if padded.iter().any(|c| !c.is_empty()) {
                data.push(padded);
            }
        }
        if data.is_empty() {
            continue;
        }
        let (mut header, data) = collapse_merged_columns(header, data);
        if data.is_empty() {
            continue;
        }
        lift_sample_header(&mut header, &mut metadata);
        let header_norm: Vec<String> = header.iter().map(|c| normalize_text(c, true)).collect();

        // Sección inicial: última fila de una sola etiqueta antes del encabezado
        // (p. ej. el título que precede a la primera sección).
        let initial_section = rows[..metadata_end]
            .iter()
            .filter_map(|row| single_label(row))
            .last();

        let mut section = initial_section.clone().unwrap_or_default();
        let mut switches = 0usize;
        let mut seen_data = false;
        let mut section_rows: Vec<(String, Vec<String>)> = Vec::new();
        for row in data {
            let row_norm: Vec<String> = row.iter().map(|c| normalize_text(c, true)).collect();
            if row_norm == header_norm {
                continue; // cabecera repetida entre secciones
            }
            if let Some(label) = single_label(&row) {
                if seen_data {
                    section = label;
                    switches += 1;
                }
                continue; // fila de sección o subcabecera
            }
            seen_data = true;
            section_rows.push((section.clone(), row));
        }

        let sectioned = initial_section.is_some() && switches > 0;
        if section_rows.is_empty() {
            continue;
        }
        let mut final_rows: Vec<Vec<String>> = Vec::new();
        let final_header = if sectioned {
            let mut with_section = vec!["Sección".to_string()];
            with_section.extend(header.iter().cloned());
            for (sec, row) in &section_rows {
                let mut values = vec![sec.clone()];
                values.extend(row.iter().cloned());
                final_rows.push(values);
            }
            with_section
        } else {
            for (_, row) in &section_rows {
                final_rows.push(row.clone());
            }
            header
        };

        if sectioned {
            metadata.retain(|(key, _)| key != "_notas");
        }
        result.push(Table {
            source: document.source.clone(),
            page: *page,
            pages_end: *page,
            is_result: is_result_table(&final_header),
            header: final_header,
            rows: final_rows,
            metadata,
            title: format!("Tabla {} (pág. {})", index + 1, page),
        });
    }
    add_field_measurements(&mut result, &document.text);
    result
}

pub fn extract_document(
    path: &Path,
    settings: &ExtractionSettings,
) -> Result<Vec<Table>, EngineError> {
    let raw = extract_raw(path, &settings.table_strategy)?;
    Ok(process_raw(&raw, settings))
}

#[cfg(test)]
mod tests {
    use super::{
        add_field_measurements, collapse_merged_columns, field_measurements, is_units_row,
        lift_sample_header,
    };

    #[test]
    fn units_row_is_not_data() {
        let units: Vec<String> = ["", "", "", "mg/m\n3", "", "(m/s)", "%"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert!(is_units_row(&units));
        // Una fila de datos (números, nombres largos) no es de unidades.
        let data: Vec<String> = ["CH1", "28,1", "0,0", "130.596,9"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert!(!is_units_row(&data));
    }

    #[test]
    fn sample_named_result_column_becomes_metadata() {
        let mut header: Vec<String> = [
            "Parámetro",
            "Unidad",
            "Relleno Los The landfill Pozo 2/ Código: 441543",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let mut metadata = Vec::new();
        lift_sample_header(&mut header, &mut metadata);
        assert_eq!(header, vec!["Parámetro", "Unidad", "Resultado"]);
        assert_eq!(
            metadata,
            vec![
                (
                    "Referencia Cliente".to_string(),
                    "Relleno Los The landfill Pozo 2".to_string()
                ),
                ("Código Muestra".to_string(), "441543".to_string()),
            ]
        );

        // Una tabla con una columna por muestra no es de una sola muestra.
        let mut header = vec![
            "Parámetro".to_string(),
            "Pozo 1/Código: 441542".to_string(),
            "Pozo 2/Código: 441543".to_string(),
        ];
        let mut metadata = Vec::new();
        lift_sample_header(&mut header, &mut metadata);
        assert_eq!(header[1], "Pozo 1/Código: 441542");
        assert!(metadata.is_empty());

        // Un informe que ya trae el código no se toca.
        let mut header = vec!["Código: 123456".to_string()];
        let mut metadata = vec![("Código Muestra".to_string(), "9".to_string())];
        lift_sample_header(&mut header, &mut metadata);
        assert_eq!(header, vec!["Código: 123456"]);
    }

    #[test]
    fn collapses_merged_header_columns() {
        let header: Vec<String> = ["", "", "T°C", "", "CH mg/m3 4"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let rows = vec![vec![
            "CHIMENEA 1".to_string(),
            "31,0".to_string(),
            "".to_string(),
            "19.878,9".to_string(),
            "".to_string(),
        ]];
        let (header, rows) = collapse_merged_columns(header, rows);
        assert_eq!(header, vec!["", "T°C", "CH mg/m3 4"]);
        assert_eq!(rows[0], vec!["CHIMENEA 1", "31,0", "19.878,9"]);
    }

    #[test]
    fn reads_field_measurements_from_text() {
        let text = "El cliente entrega la siguiente informacion de campo: pH 8,16 \
                    Unidades de pH, Conductividad 667 µs/cm, Oxigeno Disuelto 7,36 mg/L, \
                    Temperatura 31,0 °C, y mas datos.";
        assert_eq!(
            field_measurements(text),
            vec![
                ("pH".to_string(), "8,16".to_string()),
                ("CONDUCTIVIDAD".to_string(), "667".to_string()),
                ("OXIGENO DISUELTO".to_string(), "7,36".to_string()),
                ("TEMPERATURA".to_string(), "31,0".to_string()),
            ]
        );
        assert!(field_measurements("sin informacion de campo").is_empty());
    }

    #[test]
    fn field_measurements_do_not_keep_the_separating_comma() {
        // Campos separados por comas: el valor no debe arrastrar el separador
        // (si no, `8,16,` no se lee como número).
        let text = "informacion de campo: pH 8,16, Conductividad 667, \
                    Oxigeno Disuelto 7,36, Temperatura 31,0";
        assert_eq!(
            field_measurements(text),
            vec![
                ("pH".to_string(), "8,16".to_string()),
                ("CONDUCTIVIDAD".to_string(), "667".to_string()),
                ("OXIGENO DISUELTO".to_string(), "7,36".to_string()),
                ("TEMPERATURA".to_string(), "31,0".to_string()),
            ]
        );
    }

    #[test]
    fn field_measurements_become_rows_when_missing() {
        use crate::models::Table;
        let header: Vec<String> = [
            "ACREDITACIÓN",
            "MÉTODO",
            "VARIABLE",
            "TECNICA",
            "UNIDADES",
            "RESULTADO",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let mut tables = vec![Table {
            source: "x.pdf".to_string(),
            page: 1,
            pages_end: 1,
            header,
            rows: vec![
                vec![
                    "IDEAM".into(),
                    "m".into(),
                    "DQO".into(),
                    "t".into(),
                    "mg/L".into(),
                    "79,0".into(),
                ],
                // Ya trae la conductividad (con otro nombre): no se duplica.
                vec![
                    "IDEAM".into(),
                    "m".into(),
                    "CONDUCTIVIDAD ELECTRICA".into(),
                    "t".into(),
                    "µS/cm".into(),
                    "667".into(),
                ],
                // Una variable que empieza por «PH» no debe impedir el pH.
                vec![
                    "IDEAM".into(),
                    "m".into(),
                    "PHENOL".into(),
                    "t".into(),
                    "mg/L".into(),
                    "0".into(),
                ],
            ],
            metadata: Vec::new(),
            is_result: true,
            title: String::new(),
        }];
        let text = "informacion de campo: pH 8,16, Conductividad 667 µs/cm, \
                    Oxigeno Disuelto 7,36 mg/L, Temperatura 31,0 °C";
        add_field_measurements(&mut tables, text);
        let variables: Vec<&str> = tables[0].rows.iter().map(|row| row[2].as_str()).collect();
        assert!(variables.contains(&"pH"));
        assert!(variables.contains(&"OXIGENO DISUELTO"));
        assert!(variables.contains(&"TEMPERATURA"));
        assert_eq!(
            variables
                .iter()
                .filter(|name| name.contains("CONDUCTIVIDAD"))
                .count(),
            1
        );
    }

    #[test]
    fn field_measurements_fall_back_to_the_last_column() {
        use crate::models::Table;
        // La columna del resultado lleva el nombre de la muestra, no
        // "Resultado": se usa la última columna, como hace el pivote.
        let header: Vec<String> = ["Item", "Parámetro", "Unidad", "The stream / 443723"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let mut tables = vec![Table {
            source: "x.pdf".into(),
            page: 1,
            pages_end: 1,
            header,
            rows: vec![vec!["1".into(), "DQO".into(), "mg/L".into(), "79".into()]],
            metadata: Vec::new(),
            is_result: true,
            title: String::new(),
        }];
        add_field_measurements(
            &mut tables,
            "informacion de campo: pH 8,16, Oxigeno Disuelto 7,36",
        );
        let ph = tables[0].rows.iter().find(|row| row[1] == "pH").unwrap();
        assert_eq!(ph[3], "8,16");
        let od = tables[0]
            .rows
            .iter()
            .find(|row| row[1] == "OXIGENO DISUELTO")
            .unwrap();
        assert_eq!(od[3], "7,36");
    }
}
