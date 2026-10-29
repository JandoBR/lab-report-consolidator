//! `lixiviado` profile: efficiency of the leachate treatment plant and
//! compliance of the effluent with the selected standards.

use std::collections::HashMap;

use super::limits::{
    active_norm, effective_limits_for, fmt, limit_key, limit_label, match_limit, norm_limits,
    read_measurement, Reading,
};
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
    let params: PivotParams = serde_json::from_value(output.params.clone()).unwrap_or_default();
    let Some(matrix) = matrix(group, config, &params, settings) else {
        return Vec::new();
    };
    let (raw, treated) = find_columns(&matrix);
    if raw.is_none() && treated.is_none() {
        // Without a recognisable raw or treated sample the matrix itself is
        // still the useful thing to show.
        return vec![matrix];
    }
    let mut blocks = vec![efficiency(&matrix, raw, treated)];
    let norms = selected_norms(&params);
    if treated.is_some() && !norms.is_empty() {
        let units = units_of(group);
        blocks.push(compliance(&matrix, treated, &params, &norms, &units));
    }
    if norms.iter().any(|norm| norm.starts_with("vertimiento")) {
        blocks.push(analysis_and_report());
    }
    blocks
}

/// The pivot matrix without its own limit columns: the efficiency and the
/// compliance tables replace them.
fn matrix(
    group: &TableGroup,
    config: &TableConfig,
    params: &PivotParams,
    settings: &ExtractionSettings,
) -> Option<ProfileBlock> {
    let mut pivot_params = params.clone();
    pivot_params.show_limits = false;
    let output = OutputConfig {
        id: "pivote".to_string(),
        profile: "pivote".to_string(),
        enabled: true,
        params: serde_json::to_value(&pivot_params).unwrap_or(serde_json::Value::Null),
    };
    pivot_profile(group, config, &output, settings)
        .into_iter()
        .next()
}

fn efficiency(matrix: &ProfileBlock, raw: Option<usize>, treated: Option<usize>) -> ProfileBlock {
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
    block(
        "Eficiencia del tratamiento de lixiviados",
        vec![
            matrix.columns.first().cloned().unwrap_or_default(),
            "Lixiviado crudo".to_string(),
            "Lixiviado tratado".to_string(),
            "% remoción".to_string(),
        ],
        rows,
    )
}

fn selected_norms(params: &PivotParams) -> Vec<String> {
    if !params.limit_norms.is_empty() {
        params.limit_norms.clone()
    } else if params.show_limits {
        vec![active_norm(&params.limits).to_string()]
    } else {
        Vec::new()
    }
}

fn compliance(
    matrix: &ProfileBlock,
    treated: Option<usize>,
    params: &PivotParams,
    norms: &[String],
    units: &HashMap<String, String>,
) -> ProfileBlock {
    let limits: Vec<Vec<LimitEntry>> = norms
        .iter()
        .map(|norm| effective_limits_for(&params.limits, norm, norm_limits(norm)))
        .collect();
    let rows: Vec<Vec<String>> = matrix
        .rows
        .iter()
        .map(|row| {
            let label = row.first().cloned().unwrap_or_default();
            let value = cell(row, treated);
            let matched: Vec<&LimitEntry> = limits
                .iter()
                .filter_map(|list| {
                    match_limit(&label, list, &params.limits).map(|index| &list[index])
                })
                .collect();
            let Some(limit) = tightest(&matched) else {
                return vec![label, value, String::new(), String::new(), String::new()];
            };
            let (state, note) = verdict(&value, &limit);
            vec![label, value, limit_label(&limit), state, note]
        })
        .collect();
    let mut rows = rows;
    if norms.iter().any(|norm| norm == "reuso_riego") {
        if let Some(row) = ras_row(matrix, treated, units) {
            rows.push(row);
        }
    }
    block(
        "Cumplimiento del efluente tratado",
        vec![
            matrix.columns.first().cloned().unwrap_or_default(),
            "Resultado tratado".to_string(),
            "Criterio de evaluación".to_string(),
            "Estado".to_string(),
            "Observación".to_string(),
        ],
        rows,
    )
}

/// Sodium adsorption ratio of the effluent (`Na / √((Ca + Mg) / 2)`, in
/// meq/L), the additional criterion of the reuse standard (CRA 103 de 2008:
/// below 20).
fn ras_row(
    matrix: &ProfileBlock,
    treated: Option<usize>,
    units: &HashMap<String, String>,
) -> Option<Vec<String>> {
    let column = treated?;
    let sodium = number_of(matrix, "sodio", column)?;
    let calcium = number_of(matrix, "calcio", column)?;
    let magnesium = number_of(matrix, "magnesio", column)?;
    let sodium = meq(sodium.1, unit_of(units, &sodium.0), 23.0);
    let calcium = meq(calcium.1, unit_of(units, &calcium.0), 20.04);
    let magnesium = meq(magnesium.1, unit_of(units, &magnesium.0), 12.15);
    let divalent = (calcium + magnesium) / 2.0;
    if divalent <= 0.0 {
        return None;
    }
    let ras = sodium / divalent.sqrt();
    let complies = ras < 20.0;
    Some(vec![
        "RAS".to_string(),
        fmt(ras),
        "< 20".to_string(),
        if complies { "CUMPLE" } else { "NO CUMPLE" }.to_string(),
        if complies {
            String::new()
        } else {
            "Supera el criterio".to_string()
        },
    ])
}

fn unit_of<'a>(units: &'a HashMap<String, String>, label: &str) -> &'a str {
    units
        .get(&limit_key(label))
        .map(String::as_str)
        .unwrap_or("")
}

/// Milliequivalents per litre. The laboratory reports the cations in mg/L, but
/// sodium usually comes in µg/L (`µg Na/L`).
fn meq(value: f64, unit: &str, equivalent: f64) -> f64 {
    let unit = normalize_text(unit, true);
    if unit.contains("meq") {
        value
    } else if unit.contains("µg") || unit.contains("ug") {
        value / 1000.0 / equivalent
    } else {
        value / equivalent
    }
}

/// Unit of each parameter (`mg Na/L`) by its normalized name.
fn units_of(group: &TableGroup) -> HashMap<String, String> {
    let mut units = HashMap::new();
    let Some(variable) = column_index(&group.header, &["variable", "parametro"]) else {
        return units;
    };
    let Some(unit) = column_index(&group.header, &["unidad"]) else {
        return units;
    };
    for entry in &group.entries {
        if let (Some(name), Some(value)) = (entry.row.get(variable), entry.row.get(unit)) {
            units
                .entry(limit_key(name))
                .or_insert_with(|| value.clone());
        }
    }
    units
}

fn column_index(header: &[String], hints: &[&str]) -> Option<usize> {
    header.iter().position(|cell| {
        let text = normalize_text(cell, true);
        hints.iter().any(|hint| text.contains(hint))
    })
}

fn number_of(matrix: &ProfileBlock, needle: &str, column: usize) -> Option<(String, f64)> {
    matrix.rows.iter().find_map(|row| {
        let label = row.first()?;
        if limit_key(label).contains(needle) {
            maybe_number(row.get(column)?).map(|value| (label.clone(), value))
        } else {
            None
        }
    })
}

/// Res. 631 de 2015, art. 14 (landfill): parameters that only require
/// "análisis y reporte", with no maximum value.
const ANALISIS_Y_REPORTE: &[&str] = &[
    "Compuestos semivolátiles fenólicos",
    "Formaldehído",
    "Sustancias activas al azul de metileno (SAAM)",
    "Hidrocarburos aromáticos policíclicos (HAP)",
    "BTEX (benceno, tolueno, etilbenceno y xileno)",
    "Compuestos orgánicos halogenados adsorbibles (AOX)",
    "Ortofosfatos",
    "Nitratos",
    "Nitritos",
    "Fósforo total (P)",
    "Nitrógeno amoniacal",
    "Nitrógeno total",
    "Aluminio (Al)",
    "Berilio (Be)",
    "Litio (Li)",
    "Manganeso (Mn)",
    "Molibdeno (Mo)",
    "Titanio (Ti)",
    "Acidez total",
    "Alcalinidad total",
    "Dureza cálcica",
    "Dureza total",
    "Color real",
    "Absorbancia a 436 nm, 525 nm y 620 nm",
];

fn analysis_and_report() -> ProfileBlock {
    let rows = ANALISIS_Y_REPORTE
        .iter()
        .map(|name| vec![(*name).to_string()])
        .collect();
    let mut list = block(
        "Parámetros que solo requieren análisis y reporte",
        vec!["Parámetro".to_string()],
        rows,
    );
    list.data_start = 0;
    list
}

fn block(title: &str, columns: Vec<String>, rows: Vec<Vec<String>>) -> ProfileBlock {
    ProfileBlock {
        title: Some(title.to_string()),
        columns,
        data_start: 1,
        rows,
        extra_header_rows: Vec::new(),
        highlights: Vec::new(),
        limit_columns: Vec::new(),
        manual: Vec::new(),
        below_detection: Vec::new(),
        tinted_columns: Vec::new(),
        accent_rows: Vec::new(),
        dedup_key: None,
    }
}

/// The strictest of the matched limits: the lowest maximum and the highest
/// minimum. With a single standard its own label is kept.
fn tightest(entries: &[&LimitEntry]) -> Option<LimitEntry> {
    let first = *entries.first()?;
    if entries.len() == 1 {
        return Some(first.clone());
    }
    Some(LimitEntry {
        parameter: first.parameter.clone(),
        min: entries
            .iter()
            .filter_map(|entry| entry.min)
            .reduce(f64::max),
        max: entries
            .iter()
            .filter_map(|entry| entry.max)
            .reduce(f64::min),
        unit: first.unit.clone(),
        ..LimitEntry::default()
    })
}

fn verdict(value: &str, limit: &LimitEntry) -> (String, String) {
    if value.trim().is_empty() {
        return (String::new(), "Sin dato".to_string());
    }
    match read_measurement(value, limit) {
        Some(Reading::Value(number)) => {
            if limit.max.is_some_and(|max| number > max) {
                ("NO CUMPLE".to_string(), "Supera el máximo".to_string())
            } else if limit.min.is_some_and(|min| number < min) {
                ("NO CUMPLE".to_string(), "Por debajo del mínimo".to_string())
            } else {
                ("CUMPLE".to_string(), String::new())
            }
        }
        Some(Reading::Violation(_)) => {
            ("NO CUMPLE".to_string(), "No cumple el criterio".to_string())
        }
        Some(Reading::Unknown) => (
            "NO CUMPLE".to_string(),
            "El laboratorio no mide por debajo del límite".to_string(),
        ),
        None => (String::new(), "Sin dato".to_string()),
    }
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
