use std::path::Path;
use std::sync::OnceLock;

use pdfsink_rs::{BBox, Page, PdfDocument, TableSettings, TableStrategy};
use regex::Regex;

use crate::error::EngineError;
use crate::models::{collapse, normalize_text, Table};
use crate::settings::ExtractionSettings;

const RUNNING_HEADER_MIN_PAGES: usize = 3;

/// A table as it comes out of the PDF, before the processing settings are applied.
#[derive(Debug, Clone)]
pub struct RawTable {
    pub page: usize,
    pub rows: Vec<Vec<String>>,
    /// Caption printed above the table (`Tabla 11. Resultados diarios – PM10`).
    pub caption: Option<String>,
}

/// All the raw tables of a document.
#[derive(Debug, Clone)]
pub struct RawDocument {
    pub source: String,
    pub page_count: usize,
    pub tables: Vec<RawTable>,
    /// Text of all pages: used to read what the report carries outside the
    /// tables (e.g. the "información de campo").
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

/// Column header that actually identifies the sample
/// (`Sample 1/Código: 441542`).
fn sample_header_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)^(.*?)[\s/,;:\-]*c[oó]digo\s*:?\s*(\d{3,})$").unwrap())
}

/// Some laboratories title the result column with the sample instead of
/// "Resultado". It is left as `Resultado` and the sample goes to the metadata
/// (`Referencia Cliente` and `Código Muestra`), as in the other reports: that
/// way multi-sample reports land in the same table type and can be matched by
/// code.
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
    // With several sample columns (a multi-sample report) there is no single
    // one to attribute the table to: it is left as it is.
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

/// Placeholder printed instead of a value (`N/A`, `s/d`, `ND`): some reports
/// use those in the cells where others print a unit.
fn is_placeholder_value(text: &str) -> bool {
    matches!(
        text.to_lowercase().as_str(),
        "n/a" | "n.a." | "s/d" | "n.d." | "n.d" | "nd" | "-" | "--" | "---"
    )
}

/// Is the row a units row (e.g. `mg/m3`, `(m/s)`, `%`) rather than data? The
/// units row that follows a multi-line header is not data; it is dropped so the
/// merged columns can collapse.
fn is_units_row(row: &[String]) -> bool {
    let mut units = 0usize;
    for cell in row {
        let text = collapse(cell);
        if text.is_empty() || is_placeholder_value(&text) {
            continue;
        }
        // A unit is short and carries a unit symbol; a data cell does not.
        let unit_like =
            text.chars().count() <= 8 && (text == "%" || text.contains(['/', '°', '(', ')']));
        if !unit_like {
            return false;
        }
        units += 1;
    }
    units > 0
}

/// Merges columns that come from a merged cell in the PDF: the header sits in
/// one column and the data in the previous one (with an empty column in
/// between). Leaves a single column, with header and data together.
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
    tables: Vec<(usize, Vec<Vec<String>>, Option<String>)>,
    page_count: usize,
    settings: &ExtractionSettings,
) -> Vec<(usize, Vec<Vec<String>>, Option<String>)> {
    if !settings.detect_running_headers || page_count < RUNNING_HEADER_MIN_PAGES {
        return tables;
    }
    let mut counts: Vec<(Vec<Vec<String>>, usize)> = Vec::new();
    for (_, rows, _) in &tables {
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
        .filter(|(_, rows, _)| {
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

fn caption_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)^\s*tabla\s+\d+").unwrap())
}

/// Caption immediately above a table (`Tabla 11. …`). The table captions are
/// the only text that says whether a table is PM10, PM2.5 or an ICA, so they
/// are kept as `_tabla` metadata.
///
/// `page_mentions_captions` is the page checked with [`page_letters`]: a caption
/// can only be there if the page prints `Tabla` somewhere.
fn caption_above(page: &Page, bbox: BBox, page_mentions_captions: bool) -> Option<String> {
    if !page_mentions_captions {
        return None;
    }
    let top = bbox.top - 2.0;
    let bottom = (top - 120.0).max(page.bbox.top);
    if bottom >= top {
        return None;
    }
    // Every caption starts with `Tabla`: without that letter in the band there
    // is nothing to find, and cropping the page for the layout pass is by far
    // the most expensive part of reading the captions.
    let left = bbox.x0.min(bbox.x1);
    let right = bbox.x0.max(bbox.x1);
    let may_have_caption = page.chars.iter().any(|c| {
        c.bottom > bottom
            && c.top < top
            && c.x1 > left
            && c.x0 < right
            && c.text.to_lowercase().contains('t')
    });
    if !may_have_caption {
        return None;
    }
    let text = page
        .extract_text_in_bbox(BBox::new(bbox.x0, bottom, bbox.x1, top))
        .ok()?;
    text.lines()
        .map(str::trim)
        .filter(|line| caption_re().is_match(line))
        .last()
        .map(collapse)
        .filter(|line| !line.is_empty())
}

fn strategy_for(value: &str) -> TableStrategy {
    match value {
        "text" => TableStrategy::Text,
        _ => TableStrategy::Lines,
    }
}

/// Reads all the raw tables of a PDF (without applying processing settings).
pub fn extract_raw(path: &Path, table_strategy: &str) -> Result<RawDocument, EngineError> {
    let never = std::sync::atomic::AtomicBool::new(false);
    extract_raw_cancellable(path, table_strategy, &never)
}

/// Lowercase letters of the page in content order, without the layout analysis
/// of the text extractors: cheap enough to ask whether a word is printed on the
/// page at all.
fn page_letters(page: &Page) -> String {
    page.chars
        .iter()
        .flat_map(|c| c.text.chars())
        .filter(|c: &char| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Text of a page. The full layout pass is several times slower than the simple
/// one and the text is only read for the field measurements, so it only runs on
/// the pages that can carry them.
fn page_text(page: &Page, letters: &str) -> String {
    let simple = page.extract_text_simple();
    let mentions_fields = collapse(&simple).to_lowercase().contains("campo");
    if letters.contains("decampo") || mentions_fields {
        page.extract_text()
    } else {
        simple
    }
}

/// Same as [`extract_raw`] but checks `cancel` on every page so it can stop
/// halfway through a large document.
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
    let table_settings = TableSettings {
        vertical_strategy: strategy.clone(),
        horizontal_strategy: strategy,
        ..Default::default()
    };
    for page in document.pages() {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(EngineError::Cancelled);
        }
        let letters = page_letters(page);
        text.push_str(&page_text(page, &letters));
        text.push('\n');
        let mentions_captions = letters.contains("tabla");
        for table in page.find_tables(table_settings.clone()).unwrap_or_default() {
            let rows: Vec<Vec<String>> = table
                .extract(&page, &table_settings.text_options)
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
                caption: caption_above(page, table.bbox, mentions_captions),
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

/// Returns the text if the row has a single cell with text (non-numeric) in a
/// table of three or more columns: a title or section row.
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

/// Measurements the report carries as text outside the tables, in the
/// "información de campo" (`pH 8,16, Conductividad 667 µs/cm, Oxigeno Disuelto
/// 7,36 mg/L, Temperatura 31,0 °C`). Returns `(name, value)`.
fn field_measurements(text: &str) -> Vec<(String, String)> {
    let lower = collapse(text).to_lowercase();
    let Some(position) = lower.find("de campo:") else {
        return Vec::new();
    };
    // The same text that was searched is sliced: `to_lowercase` can change the
    // length in bytes and an index into a different string might not be valid.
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

/// Key of a variable name without punctuation or spaces.
fn variable_key(name: &str) -> String {
    normalize_text(name, true)
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// Adds the field measurements that are not yet present as a variable to the
/// first results table. That way they reach the profiles (e.g. the ICA, which
/// uses dissolved oxygen, conductivity and pH measured in the field).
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
    // Same as the pivot: the variable is the first named column and the
    // result is the last one (some reports title that column with the sample
    // instead of "Resultado").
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
        // A short name (`pH`) only matches exactly: that way `pH` is not
        // confused with a variable that starts the same way (`PHOSPHORO`).
        // Long names do allow variants (`CONDUCTIVIDAD` vs `CONDUCTIVIDAD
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

/// Applies the processing settings to the raw tables of a document.
/// A daily PM or ICA table is a result table even though its header only says
/// `Fecha / Estación 1…`.
fn caption_is_result(caption: Option<&str>) -> bool {
    let Some(caption) = caption else {
        return false;
    };
    let caption = normalize_text(caption, true);
    caption.contains("resultados diarios")
        || caption.contains("indices de calidad de aire")
        || caption.contains("indice de calidad de aire")
}

pub fn process_raw(document: &RawDocument, settings: &ExtractionSettings) -> Vec<Table> {
    let mut kept: Vec<(usize, Vec<Vec<String>>, Option<String>)> = Vec::new();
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
        kept.push((table.page, rows, table.caption.clone()));
    }

    let kept = drop_running_headers(kept, document.page_count, settings);

    let mut result = Vec::new();
    for (index, (page, rows, caption)) in kept.iter().enumerate() {
        let header_idx = detect_header_row(rows, settings.header_scan_limit);
        let mut header: Vec<String> = rows[header_idx].iter().map(|c| collapse(c)).collect();
        let width = header.len();

        // Multi-row header: the row immediately above is only used to name
        // columns that ended up empty. If it names none, it is metadata (as in
        // laboratory reports).
        let mut metadata_end = header_idx;
        if header_idx > 0 {
            let previous = &rows[header_idx - 1];
            // If the upper row contains a number, it is metadata (key/value),
            // not a header.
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
        if let Some(caption) = caption {
            metadata.push(("_tabla".to_string(), caption.clone()));
        }

        let mut data: Vec<Vec<String>> = Vec::new();
        // The units row that follows a multi-line header (e.g. `mg/m3` under
        // `CH4`) is not data: it is dropped so the merged columns can collapse
        // and the header stays aligned.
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

        // Initial section: last single-label row before the header (e.g. the
        // title that precedes the first section).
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
                continue; // header repeated between sections
            }
            if let Some(label) = single_label(&row) {
                if seen_data {
                    section = label;
                    switches += 1;
                }
                continue; // section or subheader row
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
            is_result: is_result_table(&final_header) || caption_is_result(caption.as_deref()),
            header: final_header,
            rows: final_rows,
            metadata,
            title: caption
                .clone()
                .unwrap_or_else(|| format!("Tabla {} (pág. {})", index + 1, page)),
        });
    }
    add_field_measurements(&mut result, &document.text);
    crate::air::combine_air_report(result)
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
        // A data row (numbers, long names) is not a units row.
        let data: Vec<String> = ["CH1", "28,1", "0,0", "130.596,9"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert!(!is_units_row(&data));
    }

    #[test]
    fn placeholder_row_is_data_not_units() {
        for placeholder in ["N/A", "n/a", "s/d", "S/D", "n.d.", "ND", "-"] {
            let row: Vec<String> = [placeholder, placeholder, placeholder]
                .iter()
                .map(|s| s.to_string())
                .collect();
            assert!(!is_units_row(&row), "{placeholder} read as a units row");
        }
        // Real units are still recognised next to a placeholder.
        let row: Vec<String> = ["N/A", "mg/L", "(°C)"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert!(is_units_row(&row));
    }

    #[test]
    fn sample_named_result_column_becomes_metadata() {
        let mut header: Vec<String> = ["Parámetro", "Unidad", "Pozo 2/ Código: 441543"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let mut metadata = Vec::new();
        lift_sample_header(&mut header, &mut metadata);
        assert_eq!(header, vec!["Parámetro", "Unidad", "Resultado"]);
        assert_eq!(
            metadata,
            vec![
                ("Referencia Cliente".to_string(), "Pozo 2".to_string()),
                ("Código Muestra".to_string(), "441543".to_string()),
            ]
        );

        // A table with one column per sample is not a single-sample one.
        let mut header = vec![
            "Parámetro".to_string(),
            "Pozo 1/Código: 441542".to_string(),
            "Pozo 2/Código: 441543".to_string(),
        ];
        let mut metadata = Vec::new();
        lift_sample_header(&mut header, &mut metadata);
        assert_eq!(header[1], "Pozo 1/Código: 441542");
        assert!(metadata.is_empty());

        // A report that already carries the code is left untouched.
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
        // Comma-separated fields: the value must not drag the separator along
        // (otherwise `8,16,` is not read as a number).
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
                // Already carries conductivity (under another name): not duplicated.
                vec![
                    "IDEAM".into(),
                    "m".into(),
                    "CONDUCTIVIDAD ELECTRICA".into(),
                    "t".into(),
                    "µS/cm".into(),
                    "667".into(),
                ],
                // A variable starting with «PH» must not prevent pH.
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
        // The result column carries the sample name, not "Resultado": the last
        // column is used, as the pivot does.
        let header: Vec<String> = ["Item", "Parámetro", "Unidad", "Sample / 443723"]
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
