//! Biogas profile: the matrix by monitoring point (stack) and the GHG emission
//! calculation from the flow rate and the concentration of each gas.
//!
//! The ALS biogas reports carry a table with the monitoring points in the
//! **rows** and the parameters in the **columns** (the other way round than the
//! water reports). The calculation replicates the client's sheet:
//!
//! ```text
//! CO2 LOAD (Kg/h)   = CO2 (mg/m3) × Flow rate (m3/h) / 1e6
//! CO2 (Kg/d)        = CO2 LOAD × 24
//! CO2 (Ton/year)    = CO2 (Kg/d) × 365 / 1000
//! (the same for CH4)
//! GHG (Ton CO2eq/year) = CO2 (Ton/year) + 28 × CH4 (Ton/year)
//! ```

use super::limits::{fmt4, parse_measurement};
use super::*;
use crate::models::normalize_text;

/// 28 is the global warming potential of methane (CH4) relative to CO2,
/// according to the client's model.
const CH4_GWP: f64 = 28.0;

/// `biogas` profile: the measurement matrix as is (one row per stack) and, when
/// the report carries the concentrations by mass, the GHG emissions block. Both
/// are stacked on the same sheet.
pub(crate) fn biogas_profile(
    group: &TableGroup,
    config: &TableConfig,
    output: &OutputConfig,
    settings: &ExtractionSettings,
) -> Vec<ProfileBlock> {
    let mut blocks = crate::excel::default_group_profile(group, config, output, settings);
    if let Some(gei) = gei_block(group) {
        blocks.push(gei);
    }
    blocks
}

/// Normalized header for matching parameters: lowercase without accents and
/// with superscripts and `µ` reduced to digits and to `u` (the PDF writes
/// `m³` as `m 3` or `m3` depending on where it splits the cell).
fn normalized(cell: &str) -> String {
    normalize_text(cell, true)
        .replace('³', "3")
        .replace('²', "2")
        .replace('¹', "1")
        .replace('µ', "u")
}

/// Recognizes a **mass** concentration (`mg/m3`, `mg/Nm3` —normal cubic
/// metre—, `mg/m 3`, `mg/l`): what is needed to calculate emissions.
fn mass_re() -> &'static regex::Regex {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| regex::Regex::new(r"(mg|ug|ng)\s*/\s*(n?\s*m\s*3?|l)").unwrap())
}

/// Recognizes any unit in the report, to strip it from the parameter name
/// (`CH mg/m3 4` → `ch4`, `Caudal m3/h` → `caudal`, `H S % 2` → `h2s`). It is
/// stripped by shape, not by a closed list, so it does not fail on `mg/Nm3`,
/// `mg/m³` or on stray spaces.
fn unit_re() -> &'static regex::Regex {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        regex::Regex::new(
            r"(mg|ug|ng|ppm|ppb)\s*/\s*(n?\s*m\s*3?|l)|m\s*3\s*/\s*[hs]|m\s*/\s*s|ppm|ppb|%",
        )
        .unwrap()
    })
}

fn parameter_key(cell: &str) -> String {
    let normalized = normalized(cell);
    let text = unit_re().replace_all(&normalized, " ");
    let key: String = text.chars().filter(|c| c.is_alphanumeric()).collect();
    match key.as_str() {
        "hs2" => "h2s".to_string(),
        _ => key,
    }
}

fn find_column(header: &[String], key: &str) -> Option<usize> {
    header.iter().position(|cell| parameter_key(cell) == key)
}

/// Does the table measure the concentrations by mass (mg/m³, mg/Nm³…)? The
/// percentage one is no use for the emission calculation, which needs mass.
fn is_mass_table(header: &[String]) -> bool {
    header
        .iter()
        .any(|cell| mass_re().is_match(&normalized(cell)))
}

/// GHG emissions block, or `None` if the table does not carry CH4, CO2 and flow
/// rate in mg/m³ / m³/h.
fn gei_block(group: &TableGroup) -> Option<ProfileBlock> {
    if !is_mass_table(&group.header) {
        return None;
    }
    let ch4 = find_column(&group.header, "ch4")?;
    let co2 = find_column(&group.header, "co2")?;
    let caudal = find_column(&group.header, "caudal")?;

    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut total = [0.0f64; 6];
    for entry in &group.entries {
        let fuente = entry.row.first().cloned().unwrap_or_default();
        // Rows without a monitoring point (e.g. the report's units row) are not
        // data.
        if fuente.trim().is_empty() {
            continue;
        }
        let value = |index: usize| {
            entry
                .row
                .get(index)
                .and_then(|cell| parse_measurement(cell))
                .unwrap_or(0.0)
        };
        let (ch4_mg, co2_mg, q) = (value(ch4), value(co2), value(caudal));

        let carga_co2 = co2_mg * q / 1e6;
        let co2_d = carga_co2 * 24.0;
        let co2_y = co2_d * 365.0 / 1000.0;
        let carga_ch4 = ch4_mg * q / 1e6;
        let ch4_d = carga_ch4 * 24.0;
        let ch4_y = ch4_d * 365.0 / 1000.0;
        let gei = co2_y + CH4_GWP * ch4_y;

        for (slot, part) in total
            .iter_mut()
            .zip([carga_co2, co2_d, co2_y, carga_ch4, ch4_d, ch4_y])
        {
            *slot += part;
        }
        rows.push(vec![
            fuente,
            fmt4(carga_co2),
            fmt4(co2_d),
            fmt4(co2_y),
            fmt4(carga_ch4),
            fmt4(ch4_d),
            fmt4(ch4_y),
            fmt4(gei),
        ]);
    }
    if rows.is_empty() {
        return None;
    }

    let gei_total = total[2] + CH4_GWP * total[5];
    rows.push(vec![
        "TOTAL".to_string(),
        fmt4(total[0]),
        fmt4(total[1]),
        fmt4(total[2]),
        fmt4(total[3]),
        fmt4(total[4]),
        fmt4(total[5]),
        fmt4(gei_total),
    ]);
    let total_row = rows.len() - 1;

    Some(ProfileBlock {
        title: Some(format!(
            "Cálculo de emisiones GEI (CH4 × {CH4_GWP:.0} = CO2 equivalente)"
        )),
        columns: vec![
            "Punto de monitoreo".to_string(),
            "CARGA CO2 (Kg/h)".to_string(),
            "CO2 (Kg/d)".to_string(),
            "CO2 (Ton/año)".to_string(),
            "CARGA CH4 (Kg/h)".to_string(),
            "CH4 (Kg/d)".to_string(),
            "CH4 (Ton/año)".to_string(),
            "GEI (Ton CO2eq/año)".to_string(),
        ],
        data_start: 1,
        text_columns: Vec::new(),
        rows,
        extra_header_rows: Vec::new(),
        highlights: Vec::new(),
        limit_columns: Vec::new(),
        manual: Vec::new(),
        below_detection: Vec::new(),
        tinted_columns: Vec::new(),
        accent_rows: vec![total_row],
        centered: false,
        dedup_key: None,
    })
}
