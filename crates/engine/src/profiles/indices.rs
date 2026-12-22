//! Surface water pollution indices (ICOMO, ICOSUS and ICA).

use super::limits::{fmt4, limit_key, parse_measurement};
use super::*;

/// Names under which the laboratory may report each variable.
pub const DBO5_NAMES: &[&str] = &["DBO5", "DEMANDA BIOQUIMICA DE OXIGENO"];
pub const COLIFORMES_TOTALES_NAMES: &[&str] = &["COLIFORMES TOTALES", "COLI TOTALES"];
pub const OXIGENO_DISUELTO_NAMES: &[&str] = &["OXIGENO DISUELTO"];
pub const SST_NAMES: &[&str] = &["SOLIDOS SUSPENDIDOS TOTALES", "SST"];

/// Saturation oxygen (mg/L) that the model workbook uses for the ICOMO
/// saturation percentage.
pub(crate) const RV_OXYGEN_SATURATION: f64 = 8.0;

/// Classification of the Ramírez & Viña indices (higher = worse).
pub fn rv_rating(index: f64) -> &'static str {
    if index >= 0.8 {
        "PÉSIMA"
    } else if index >= 0.6 {
        "MALA"
    } else if index >= 0.4 {
        "REGULAR"
    } else if index >= 0.2 {
        "BUENA"
    } else {
        "MUY BUENA"
    }
}

/// The matrix row whose parameter matches one of `names`.
pub(crate) fn matrix_row<'a>(block: &'a ProfileBlock, names: &[&str]) -> Option<&'a Vec<String>> {
    block.rows.iter().find(|row| {
        let key = limit_key(row.first().map(String::as_str).unwrap_or(""));
        names.iter().any(|name| limit_key(name) == key)
    })
}

/// The value of a matrix row in one column (one sample).
pub(crate) fn matrix_cell(row: Option<&Vec<String>>, column: usize) -> Option<f64> {
    parse_measurement(row?.get(column)?)
}

/// A matrix row built from calculated values (column 0 = label).
pub(crate) fn number_row(label: &str, values: &[Option<f64>]) -> Vec<String> {
    let mut row = vec![label.to_string()];
    row.extend(
        values
            .iter()
            .skip(1)
            .map(|value| value.map(fmt4).unwrap_or_default()),
    );
    row
}

/// A matrix row built from texts (e.g. the classification).
pub(crate) fn rating_row(label: &str, values: &[String]) -> Vec<String> {
    let mut row = vec![label.to_string()];
    row.extend(values.iter().skip(1).cloned());
    row
}

/// Clamps a pollution index to the 0–1 range. Returns the value and whether it
/// had to be clamped.
pub(crate) fn clamp_unit(value: f64) -> (f64, bool) {
    if value < 0.0 {
        (0.0, true)
    } else if value > 1.0 {
        (1.0, true)
    } else {
        (value, false)
    }
}

/// An index row (clamped to 0–1), marking the ones that were clamped.
pub(crate) fn index_row(label: &str, values: &[Option<(f64, bool)>]) -> Vec<String> {
    let mut row = vec![label.to_string()];
    row.extend(values.iter().skip(1).map(|value| match value {
        Some((number, clamped)) => {
            let text = fmt4(*number);
            if *clamped {
                format!("{text} (recortado)")
            } else {
                text
            }
        }
        None => String::new(),
    }));
    row
}

/// ICOMO sub-index of DBO5 (mg/L) and whether it was clamped to 0–1.
pub fn dbo_index(value: f64) -> (f64, bool) {
    if value < 2.0 {
        (0.0, false)
    } else if value > 30.0 {
        (1.0, false)
    } else {
        clamp_unit(-0.05 + 0.7 * value.log10())
    }
}

/// ICOMO sub-index of total coliforms (NMP/100 mL).
pub fn coliform_index(value: f64) -> (f64, bool) {
    clamp_unit(if value < 500.0 {
        0.0
    } else if value > 20000.0 {
        1.0
    } else {
        -1.44 + 0.56 * value.log10()
    })
}

/// Oxygen saturation (%) of a dissolved oxygen reading (mg/L).
pub fn oxygen_percent(value: f64) -> f64 {
    value * 100.0 / RV_OXYGEN_SATURATION
}

/// ICOMO sub-index of the oxygen saturation (%).
pub fn oxygen_index(percent: f64) -> (f64, bool) {
    clamp_unit(if percent > 100.0 {
        0.01 * percent - 1.0
    } else {
        1.0 - 0.01 * percent
    })
}

/// ICOSUS: index of the total suspended solids (mg/L).
pub fn suspended_solids_index(value: f64) -> (f64, bool) {
    if value < 10.0 {
        (0.0, false)
    } else if value > 340.0 {
        (1.0, false)
    } else {
        clamp_unit(-0.02 + 0.003 * value)
    }
}

pub(crate) fn icomo_profile(
    group: &TableGroup,
    config: &TableConfig,
    output: &OutputConfig,
    settings: &ExtractionSettings,
) -> Vec<ProfileBlock> {
    let Some(matrix) = pivot_profile(group, config, output, settings)
        .into_iter()
        .next()
    else {
        return Vec::new();
    };
    let width = matrix.columns.len();
    if width < 2 {
        return Vec::new();
    }

    let dbo5 = matrix_row(&matrix, DBO5_NAMES).cloned();
    let coliformes = matrix_row(&matrix, COLIFORMES_TOTALES_NAMES).cloned();
    let oxigeno = matrix_row(&matrix, OXIGENO_DISUELTO_NAMES).cloned();

    let mut idbo: Vec<Option<(f64, bool)>> = vec![None; width];
    let mut ict: Vec<Option<(f64, bool)>> = vec![None; width];
    let mut ox_pct: Vec<Option<f64>> = vec![None; width];
    let mut iox: Vec<Option<(f64, bool)>> = vec![None; width];
    let mut icomo: Vec<Option<(f64, bool)>> = vec![None; width];
    let mut rating = vec![String::new(); width];
    for column in 1..width {
        idbo[column] = matrix_cell(dbo5.as_ref(), column)
            .filter(|value| *value >= 0.0)
            .map(dbo_index);
        ict[column] = matrix_cell(coliformes.as_ref(), column).map(coliform_index);
        ox_pct[column] = matrix_cell(oxigeno.as_ref(), column).map(oxygen_percent);
        iox[column] = ox_pct[column].map(oxygen_index);
        icomo[column] = match (idbo[column], ict[column], iox[column]) {
            (Some((a, _)), Some((b, _)), Some((c, _))) => Some(clamp_unit((a + b + c) / 3.0)),
            _ => None,
        };
        if let Some((index, _)) = icomo[column] {
            rating[column] = rv_rating(index).to_string();
        }
    }

    let mut rows: Vec<Vec<String>> = Vec::new();
    for raw in [&dbo5, &coliformes, &oxigeno]
        .into_iter()
        .filter_map(|row| row.as_ref())
    {
        rows.push(raw.clone());
    }
    rows.push(index_row("Indice DBO", &idbo));
    rows.push(index_row("Indice Coli Totales", &ict));
    rows.push(number_row("Oxigeno disuelto (%)", &ox_pct));
    rows.push(index_row("Indice Ox", &iox));
    rows.push(index_row("Indice ICOMO", &icomo));
    rows.push(rating_row("Calidad del agua", &rating));

    let mut index_block = ProfileBlock {
        title: Some("Índice de contaminación por materia orgánica (ICOMO)".to_string()),
        columns: matrix.columns.clone(),
        data_start: 1,
        text_columns: Vec::new(),
        rows,
        extra_header_rows: matrix.extra_header_rows.clone(),
        highlights: Vec::new(),
        limit_columns: Vec::new(),
        manual: Vec::new(),
        below_detection: Vec::new(),
        tinted_columns: Vec::new(),
        accent_rows: Vec::new(),
        centered: false,
        dedup_key: None,
    };
    // The index value is highlighted in gold, as in the model workbook.
    if let Some(row) = index_block.rows.iter().position(|r| r[0] == "Indice ICOMO") {
        index_block.accent_rows = vec![row];
    }
    // The index report carries the full matrix up front (like BC WQI); when
    // composing several outputs, that matrix is written only once.
    vec![matrix, index_block]
}

pub(crate) fn icosus_profile(
    group: &TableGroup,
    config: &TableConfig,
    output: &OutputConfig,
    settings: &ExtractionSettings,
) -> Vec<ProfileBlock> {
    let Some(matrix) = pivot_profile(group, config, output, settings)
        .into_iter()
        .next()
    else {
        return Vec::new();
    };
    let width = matrix.columns.len();
    if width < 2 {
        return Vec::new();
    }

    let sst = matrix_row(&matrix, SST_NAMES).cloned();
    let mut icosus: Vec<Option<(f64, bool)>> = vec![None; width];
    let mut rating = vec![String::new(); width];
    for column in 1..width {
        icosus[column] = matrix_cell(sst.as_ref(), column).map(suspended_solids_index);
        if let Some((index, _)) = icosus[column] {
            rating[column] = rv_rating(index).to_string();
        }
    }

    let mut rows: Vec<Vec<String>> = Vec::new();
    if let Some(raw) = sst.as_ref() {
        rows.push(raw.clone());
    }
    rows.push(index_row("Indice ICOSUS", &icosus));
    rows.push(rating_row("Calidad del agua", &rating));

    let mut index_block = ProfileBlock {
        title: Some("Índice de contaminación por sólidos suspendidos (ICOSUS)".to_string()),
        columns: matrix.columns.clone(),
        data_start: 1,
        text_columns: Vec::new(),
        rows,
        extra_header_rows: matrix.extra_header_rows.clone(),
        highlights: Vec::new(),
        limit_columns: Vec::new(),
        manual: Vec::new(),
        below_detection: Vec::new(),
        tinted_columns: Vec::new(),
        accent_rows: Vec::new(),
        centered: false,
        dedup_key: None,
    };
    if let Some(row) = index_block
        .rows
        .iter()
        .position(|r| r[0] == "Indice ICOSUS")
    {
        index_block.accent_rows = vec![row];
    }
    vec![matrix, index_block]
}

// ---------------------------------------------------------------------------
// `ica` profile: Water Quality Index for surface streams (IDEAM).
// One value per sample, over five variables (weight 0.20 each).
// ---------------------------------------------------------------------------

pub(crate) const OD_NAMES: &[&str] = &["OXIGENO DISUELTO"];
pub(crate) const DQO_NAMES: &[&str] = &["DQO", "DEMANDA QUIMICA DE OXIGENO"];
pub(crate) const CE_NAMES: &[&str] = &["CONDUCTIVIDAD", "CONDUCTIVIDAD ELECTRICA"];
pub(crate) const PH_NAMES: &[&str] = &["pH", "POTENCIAL DE HIDROGENO"];

/// Saturation oxygen concentration (mg/L). IDEAM defines it by temperature and
/// pressure but does not give the formula; for now, the constant 8.
pub(crate) const ICA_OXYGEN_SATURATION: f64 = 8.0;

/// ICA classification (higher = better).
pub(crate) fn ica_rating(index: f64) -> &'static str {
    if index >= 0.91 {
        "BUENO"
    } else if index >= 0.71 {
        "ACEPTABLE"
    } else if index >= 0.51 {
        "REGULAR"
    } else if index >= 0.26 {
        "MALO"
    } else {
        "MUY MALO"
    }
}

/// Dissolved oxygen subindex (IDEAM).
pub(crate) fn ica_iod(od: f64) -> (f64, bool) {
    let psod = od * 100.0 / ICA_OXYGEN_SATURATION;
    clamp_unit(if psod > 100.0 {
        2.0 - 0.01 * psod
    } else {
        0.01 * psod
    })
}

/// Total suspended solids subindex (IDEAM).
pub(crate) fn ica_isst(sst: f64) -> (f64, bool) {
    if sst <= 4.5 {
        return (1.0, false);
    }
    if sst >= 320.0 {
        return (0.0, false);
    }
    clamp_unit(1.0 - (-0.02 + 0.003 * sst))
}

/// Chemical oxygen demand subindex (IDEAM).
pub(crate) fn ica_idqo(dqo: f64) -> (f64, bool) {
    let value = if dqo <= 20.0 {
        0.91
    } else if dqo <= 25.0 {
        0.71
    } else if dqo <= 40.0 {
        0.51
    } else if dqo <= 80.0 {
        0.26
    } else {
        0.125
    };
    clamp_unit(value)
}

/// Electrical conductivity subindex (IDEAM). `None` if there is no valid data
/// point.
pub(crate) fn ica_ice(ce: f64) -> Option<(f64, bool)> {
    if ce <= 0.0 {
        return None;
    }
    let value = 1.0 - 10f64.powf(-3.26 + 1.34 * ce.log10());
    Some(clamp_unit(value))
}

/// pH subindex (IDEAM).
pub(crate) fn ica_iph(ph: f64) -> (f64, bool) {
    // The 4 to 7 range is open at the top: with pH exactly 7 the value is 1
    // (not 1,0016, which would be flagged as «clamped»).
    let value = if ph < 4.0 {
        0.1
    } else if ph < 7.0 {
        0.02628419 * (ph * 0.520025).exp()
    } else if ph <= 8.0 {
        1.0
    } else if ph <= 11.0 {
        ((ph - 8.0) * -0.5187742).exp()
    } else {
        0.1
    };
    clamp_unit(value)
}

pub(crate) fn ica_profile(
    group: &TableGroup,
    config: &TableConfig,
    output: &OutputConfig,
    settings: &ExtractionSettings,
) -> Vec<ProfileBlock> {
    let Some(matrix) = pivot_profile(group, config, output, settings)
        .into_iter()
        .next()
    else {
        return Vec::new();
    };
    let width = matrix.columns.len();
    if width < 2 {
        return Vec::new();
    }

    let od = matrix_row(&matrix, OD_NAMES).cloned();
    let sst = matrix_row(&matrix, SST_NAMES).cloned();
    let dqo = matrix_row(&matrix, DQO_NAMES).cloned();
    let ce = matrix_row(&matrix, CE_NAMES).cloned();
    let ph = matrix_row(&matrix, PH_NAMES).cloned();

    let mut iod: Vec<Option<(f64, bool)>> = vec![None; width];
    let mut isst: Vec<Option<(f64, bool)>> = vec![None; width];
    let mut idqo: Vec<Option<(f64, bool)>> = vec![None; width];
    let mut ice: Vec<Option<(f64, bool)>> = vec![None; width];
    let mut iph: Vec<Option<(f64, bool)>> = vec![None; width];
    let mut ica: Vec<Option<(f64, bool)>> = vec![None; width];
    let mut rating = vec![String::new(); width];
    for column in 1..width {
        iod[column] = matrix_cell(od.as_ref(), column).map(ica_iod);
        isst[column] = matrix_cell(sst.as_ref(), column).map(ica_isst);
        idqo[column] = matrix_cell(dqo.as_ref(), column).map(ica_idqo);
        ice[column] = matrix_cell(ce.as_ref(), column).and_then(ica_ice);
        iph[column] = matrix_cell(ph.as_ref(), column).map(ica_iph);
        ica[column] = match (
            iod[column],
            isst[column],
            idqo[column],
            ice[column],
            iph[column],
        ) {
            (Some((a, _)), Some((b, _)), Some((c, _)), Some((d, _)), Some((e, _))) => {
                Some(clamp_unit(0.2 * (a + b + c + d + e)))
            }
            _ => None,
        };
        if let Some((index, _)) = ica[column] {
            rating[column] = ica_rating(index).to_string();
        }
    }

    let mut rows: Vec<Vec<String>> = Vec::new();
    for raw in [&od, &sst, &dqo, &ce, &ph]
        .into_iter()
        .filter_map(|row| row.as_ref())
    {
        rows.push(raw.clone());
    }
    rows.push(index_row("Indice OD", &iod));
    rows.push(index_row("Indice SST", &isst));
    rows.push(index_row("Indice DQO", &idqo));
    rows.push(index_row("Indice CE", &ice));
    rows.push(index_row("Indice pH", &iph));
    rows.push(index_row("Indice ICA", &ica));
    rows.push(rating_row("Calidad del agua", &rating));

    let mut index_block = ProfileBlock {
        title: Some(
            "Índice de calidad del agua en corrientes superficiales (ICA, IDEAM)".to_string(),
        ),
        columns: matrix.columns.clone(),
        data_start: 1,
        text_columns: Vec::new(),
        rows,
        extra_header_rows: matrix.extra_header_rows.clone(),
        highlights: Vec::new(),
        limit_columns: Vec::new(),
        manual: Vec::new(),
        below_detection: Vec::new(),
        tinted_columns: Vec::new(),
        accent_rows: Vec::new(),
        centered: false,
        dedup_key: None,
    };
    if let Some(row) = index_block.rows.iter().position(|r| r[0] == "Indice ICA") {
        index_block.accent_rows = vec![row];
    }
    vec![matrix, index_block]
}
