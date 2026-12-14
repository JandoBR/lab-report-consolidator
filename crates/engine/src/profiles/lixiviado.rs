//! `lixiviado` profile: efficiency of the leachate treatment plant and
//! compliance of the effluent with the selected standards.

use std::collections::HashMap;

use super::limits::{
    effective_limits_for, fmt, limit_key, limit_label, match_limit, norm_limits, norm_name,
    read_measurement_in, unit_factor, units_of, Reading,
};
use super::pivot::pivot_profile;
use super::*;
use crate::excel::maybe_number;
use crate::models::normalize_text;

/// Standards of each table: reuse (Decreto 1076 + Res. 1256) and discharge
/// (Res. 631 art. 14).
const REUSE_1076: &str = "agricola";
const REUSE_1256: &str = "reuso_1256";
const DISCHARGE: &str = "vertimiento_art14";
/// Criterion b of the guide: sodium adsorption ratio below 20.
const RAS_CRITERION: &str = "< 20";

/// Options of the profile. The three tables are written by default.
#[derive(Debug, Clone, serde::Deserialize)]
struct LixiviadoParams {
    #[serde(default = "enabled")]
    reuse: bool,
    #[serde(default)]
    discharge: bool,
    #[serde(default = "enabled")]
    analysis: bool,
}

fn enabled() -> bool {
    true
}

impl Default for LixiviadoParams {
    fn default() -> Self {
        Self {
            reuse: true,
            discharge: false,
            analysis: true,
        }
    }
}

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
    let options: LixiviadoParams =
        serde_json::from_value(output.params.clone()).unwrap_or_default();
    let mut blocks = vec![efficiency(&matrix, raw, treated)];
    if treated.is_some() {
        let units = units_of(group);
        if options.reuse {
            blocks.push(compliance(
                &matrix,
                treated,
                &params,
                &[REUSE_1076.to_string(), REUSE_1256.to_string()],
                &units,
                "Reúso para riego agrícola",
            ));
        }
        if options.discharge {
            blocks.push(compliance(
                &matrix,
                treated,
                &params,
                &[DISCHARGE.to_string()],
                &units,
                "Vertimiento al cuerpo de agua",
            ));
        }
        if options.discharge && options.analysis {
            blocks.push(analysis_and_report());
        }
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
    let mut result = block(
        "Eficiencia del tratamiento de lixiviados",
        vec![
            matrix.columns.first().cloned().unwrap_or_default(),
            "Lixiviado crudo".to_string(),
            "Lixiviado tratado".to_string(),
            "% remoción".to_string(),
        ],
        rows,
    );
    // A negative removal means the treatment increased the parameter.
    result.highlights = result
        .rows
        .iter()
        .map(|row| {
            let negative = row
                .get(3)
                .and_then(|value| value.replace(',', ".").parse::<f64>().ok())
                .is_some_and(|value| value < 0.0);
            vec![false, false, false, negative]
        })
        .collect();
    result
}

fn compliance(
    matrix: &ProfileBlock,
    treated: Option<usize>,
    params: &PivotParams,
    norms: &[String],
    units: &HashMap<String, String>,
    title: &str,
) -> ProfileBlock {
    let sets: Vec<(String, Vec<LimitEntry>)> = norms
        .iter()
        .map(|norm| {
            (
                norm_name(norm),
                effective_limits_for(&params.limits, norm, norm_limits(norm)),
            )
        })
        .collect();
    // The reuse table also carries the RAS row (criterion b of the guide).
    let reuse = norms
        .iter()
        .any(|norm| norm == "reuso_riego" || norm == "reuso_1256");
    let show_best = sets.len() + usize::from(reuse) > 1;

    let mut columns = vec![matrix.columns.first().cloned().unwrap_or_default()];
    columns.extend(sets.iter().map(|(name, _)| name.clone()));
    if reuse {
        columns.push("RAS".to_string());
    }
    if show_best {
        columns.push("Más restrictivo".to_string());
    }
    columns.push("Resultado tratado".to_string());
    columns.push("Estado".to_string());
    columns.push("Observación".to_string());

    let value_column = columns
        .iter()
        .position(|name| name == "Resultado tratado")
        .unwrap_or(0);
    let state_column = columns
        .iter()
        .position(|name| name == "Estado")
        .unwrap_or(0);
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut marks: Vec<Vec<bool>> = Vec::new();
    for row in &matrix.rows {
        let label = row.first().cloned().unwrap_or_default();
        let matched: Vec<Option<&LimitEntry>> = sets
            .iter()
            .map(|(_, limits)| {
                match_limit(&label, limits, &params.limits).map(|index| &limits[index])
            })
            .collect();
        // Only the parameters that some criterion restricts.
        if matched.iter().all(Option::is_none) {
            continue;
        }
        let value = cell(row, treated);
        let factor = unit_factor(units.get(&limit_key(&label)).map_or("", String::as_str));
        let mut cells = vec![label];
        for entry in &matched {
            cells.push(entry.map(|limit| limit_label(limit)).unwrap_or_default());
        }
        if reuse {
            cells.push(String::new());
        }
        let available: Vec<&LimitEntry> = matched.iter().flatten().copied().collect();
        let limit = tightest(&available);
        if show_best {
            cells.push(limit.as_ref().map(limit_label).unwrap_or_default());
        }
        cells.push(value.clone());
        let (state, note) = match &limit {
            Some(limit) => verdict(&value, limit, factor),
            None => (String::new(), "Sin dato".to_string()),
        };
        let mut flags = vec![false; columns.len()];
        if state == "NO CUMPLE" {
            flags[value_column] = true;
            flags[state_column] = true;
        }
        cells.push(state);
        cells.push(note);
        rows.push(cells);
        marks.push(flags);
    }

    if reuse {
        let (value, criterion, state, note) = ras(matrix, treated, units).unwrap_or_else(|| {
            (
                String::new(),
                RAS_CRITERION.to_string(),
                String::new(),
                "Sin dato: falta sodio, calcio o magnesio en el efluente".to_string(),
            )
        });
        let fails = state == "NO CUMPLE";
        let mut cells = vec!["RAS".to_string()];
        cells.extend(sets.iter().map(|_| String::new()));
        cells.push(criterion.clone());
        if show_best {
            cells.push(criterion);
        }
        cells.push(value);
        cells.push(state);
        cells.push(note);
        let mut flags = vec![false; columns.len()];
        if fails {
            flags[value_column] = true;
            flags[state_column] = true;
        }
        rows.push(cells);
        marks.push(flags);
    }

    let mut result = block(title, columns, rows);
    result.highlights = marks;
    // The criteria columns keep the yellow of the pivot's «Límite» column.
    result.limit_columns = (1..value_column).collect();
    result
}

/// Sodium adsorption ratio of the effluent (`Na / √((Ca + Mg) / 2)`, in
/// meq/L), the additional criterion of the reuse standard (CRA 103 de 2008:
/// below 20). Returns the value, the criterion, the state and the observation.
fn ras(
    matrix: &ProfileBlock,
    treated: Option<usize>,
    units: &HashMap<String, String>,
) -> Option<(String, String, String, String)> {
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
    let value = sodium / divalent.sqrt();
    let complies = value < 20.0;
    Some((
        fmt(value),
        RAS_CRITERION.to_string(),
        if complies { "CUMPLE" } else { "NO CUMPLE" }.to_string(),
        if complies {
            String::new()
        } else {
            "Supera el criterio".to_string()
        },
    ))
}

fn unit_of<'a>(units: &'a HashMap<String, String>, label: &str) -> &'a str {
    units
        .get(&limit_key(label))
        .map(String::as_str)
        .unwrap_or("")
}

/// Milliequivalents per litre, from the value in the unit of the report.
fn meq(value: f64, unit: &str, equivalent: f64) -> f64 {
    if normalize_text(unit, true).contains("meq") {
        value
    } else {
        value * unit_factor(unit) / equivalent
    }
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
        text_columns: Vec::new(),
        rows,
        extra_header_rows: Vec::new(),
        highlights: Vec::new(),
        limit_columns: Vec::new(),
        manual: Vec::new(),
        below_detection: Vec::new(),
        tinted_columns: Vec::new(),
        accent_rows: Vec::new(),
        centered: false,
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

fn verdict(value: &str, limit: &LimitEntry, factor: f64) -> (String, String) {
    if value.trim().is_empty() {
        return (String::new(), "Sin dato".to_string());
    }
    match read_measurement_in(value, limit, factor) {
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
