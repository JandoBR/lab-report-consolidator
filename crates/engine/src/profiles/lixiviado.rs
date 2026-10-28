//! `lixiviado` profile: efficiency of the leachate treatment plant.

use super::limits::fmt;
use super::pivot::pivot_profile;
use super::*;
use crate::excel::maybe_number;
use crate::models::normalize_text;

/// Texts that identify the influent (raw leachate) in a sample label.
const RAW_MARKS: &[&str] = &["crudo", "entrada", "afluente", "influente"];
/// Texts that identify the effluent (treated leachate).
const TREATED_MARKS: &[&str] = &["tratado", "salida", "efluente", "osmosis", "permeado"];

pub(crate) fn lixiviado_profile(
    group: &TableGroup,
    config: &TableConfig,
    output: &OutputConfig,
    settings: &ExtractionSettings,
) -> Vec<ProfileBlock> {
    let Some(mut matrix) = pivot_profile(group, config, output, settings)
        .into_iter()
        .next()
    else {
        return Vec::new();
    };
    let (raw, treated) = find_columns(&matrix);
    if raw.is_none() && treated.is_none() {
        // Without a recognisable raw or treated sample the matrix itself is
        // still the useful thing to show.
        return vec![matrix];
    }

    let rows: Vec<Vec<String>> = matrix
        .rows
        .iter()
        .map(|row| {
            let label = row.first().cloned().unwrap_or_default();
            let raw_value = cell(row, raw);
            let treated_value = cell(row, treated);
            let removal = removal(&raw_value, &treated_value);
            vec![label, raw_value, treated_value, removal]
        })
        .collect();

    matrix.columns = vec![
        matrix.columns.first().cloned().unwrap_or_default(),
        "Lixiviado crudo".to_string(),
        "Lixiviado tratado".to_string(),
        "% remoción".to_string(),
    ];
    matrix.rows = rows;
    matrix.data_start = 1;
    matrix.extra_header_rows.clear();
    matrix.highlights.clear();
    matrix.limit_columns.clear();
    matrix.manual.clear();
    matrix.below_detection.clear();
    matrix.tinted_columns.clear();
    matrix.accent_rows.clear();
    matrix.dedup_key = None;
    matrix.title = Some("Eficiencia del tratamiento de lixiviados".to_string());
    vec![matrix]
}

/// The influent and effluent columns. A label that names the influent wins over
/// the effluent one: `Entrada Planta de Osmosis` also contains `Osmosis`.
fn find_columns(block: &ProfileBlock) -> (Option<usize>, Option<usize>) {
    let mut raw = None;
    let mut treated = None;
    for index in 1..block.columns.len() {
        let text = normalize_text(&column_label(block, index), true);
        if raw.is_none() && RAW_MARKS.iter().any(|mark| text.contains(mark)) {
            raw = Some(index);
        } else if treated.is_none() && TREATED_MARKS.iter().any(|mark| text.contains(mark)) {
            treated = Some(index);
        }
    }
    (raw, treated)
}

/// Everything the header says about a column: its own label and the values of
/// the extra header rows (date, client reference, …).
fn column_label(block: &ProfileBlock, index: usize) -> String {
    let mut parts = vec![block.columns.get(index).cloned().unwrap_or_default()];
    for row in &block.extra_header_rows {
        parts.push(row.get(index).cloned().unwrap_or_default());
    }
    parts.join(" ")
}

fn cell(row: &[String], index: Option<usize>) -> String {
    index
        .and_then(|index| row.get(index))
        .cloned()
        .unwrap_or_default()
}

/// `1 − tratado/crudo`, in percent. Empty when a value is missing or the raw
/// measurement is zero; it can be negative when the treatment adds the
/// parameter.
fn removal(raw: &str, treated: &str) -> String {
    let (Some(raw), Some(treated)) = (maybe_number(raw), maybe_number(treated)) else {
        return String::new();
    };
    if raw == 0.0 {
        return String::new();
    }
    fmt((1.0 - treated / raw) * 100.0)
}
