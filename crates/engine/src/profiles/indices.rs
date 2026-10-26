//! Índices de contaminación de aguas superficiales (ICOMO, ICOSUS e ICA).

use super::limits::{fmt4, limit_key, parse_measurement};
use super::*;

/// Nombres con los que el laboratorio puede reportar cada variable.
pub(crate) const DBO5_NAMES: &[&str] = &["DBO5", "DEMANDA BIOQUIMICA DE OXIGENO"];
pub(crate) const COLIFORMES_TOTALES_NAMES: &[&str] = &["COLIFORMES TOTALES", "COLI TOTALES"];
pub(crate) const OXIGENO_DISUELTO_NAMES: &[&str] = &["OXIGENO DISUELTO"];
pub(crate) const SST_NAMES: &[&str] = &["SOLIDOS SUSPENDIDOS TOTALES", "SST"];

/// Oxígeno de saturación (mg/L) que usa el libro modelo para el % de
/// saturación del ICOMO.
pub(crate) const RV_OXYGEN_SATURATION: f64 = 8.0;

/// Clasificación de los índices de Ramírez & Viña (más alto = peor).
pub(crate) fn rv_rating(index: f64) -> &'static str {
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

/// La fila de la matriz cuyo parámetro coincide con alguno de `names`.
pub(crate) fn matrix_row<'a>(block: &'a ProfileBlock, names: &[&str]) -> Option<&'a Vec<String>> {
    block.rows.iter().find(|row| {
        let key = limit_key(row.first().map(String::as_str).unwrap_or(""));
        names.iter().any(|name| limit_key(name) == key)
    })
}

/// El valor de una fila de la matriz en una columna (una muestra).
pub(crate) fn matrix_cell(row: Option<&Vec<String>>, column: usize) -> Option<f64> {
    parse_measurement(row?.get(column)?)
}

/// Una fila de la matriz a partir de valores calculados (columna 0 = rótulo).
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

/// Una fila de la matriz a partir de textos (p. ej. la clasificación).
pub(crate) fn rating_row(label: &str, values: &[String]) -> Vec<String> {
    let mut row = vec![label.to_string()];
    row.extend(values.iter().skip(1).cloned());
    row
}

/// Recorta un índice de contaminación al rango 0–1. Devuelve el valor y si
/// hubo que recortarlo.
pub(crate) fn clamp_unit(value: f64) -> (f64, bool) {
    if value < 0.0 {
        (0.0, true)
    } else if value > 1.0 {
        (1.0, true)
    } else {
        (value, false)
    }
}

/// Una fila de índices (recortados a 0–1), marcando los que se recortaron.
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
            .filter(|value| *value > 0.0)
            .map(|value| clamp_unit(-0.05 + 0.7 * value.log10()));
        ict[column] = matrix_cell(coliformes.as_ref(), column).map(|value| {
            clamp_unit(if value < 500.0 {
                0.0
            } else if value > 20000.0 {
                1.0
            } else {
                -1.44 + 0.56 * value.log10()
            })
        });
        ox_pct[column] =
            matrix_cell(oxigeno.as_ref(), column).map(|value| value * 100.0 / RV_OXYGEN_SATURATION);
        iox[column] = ox_pct[column].map(|value| {
            clamp_unit(if value > 100.0 {
                0.01 * value - 1.0
            } else {
                1.0 - 0.01 * value
            })
        });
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
        rows,
        extra_header_rows: matrix.extra_header_rows.clone(),
        highlights: Vec::new(),
        limit_columns: Vec::new(),
        manual: Vec::new(),
        below_detection: Vec::new(),
        tinted_columns: Vec::new(),
        accent_rows: Vec::new(),
        dedup_key: None,
    };
    // El valor del índice se destaca en dorado, como el libro modelo.
    if let Some(row) = index_block.rows.iter().position(|r| r[0] == "Indice ICOMO") {
        index_block.accent_rows = vec![row];
    }
    // El informe del índice trae delante la matriz completa (como BC WQI); al
    // componer varias salidas, esa matriz se escribe una sola vez.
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
        icosus[column] =
            matrix_cell(sst.as_ref(), column).map(|value| clamp_unit(-0.02 + 0.003 * value));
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
        rows,
        extra_header_rows: matrix.extra_header_rows.clone(),
        highlights: Vec::new(),
        limit_columns: Vec::new(),
        manual: Vec::new(),
        below_detection: Vec::new(),
        tinted_columns: Vec::new(),
        accent_rows: Vec::new(),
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
// Perfil `ica`: Índice de Calidad del Agua en corrientes superficiales (IDEAM).
// Un valor por muestra, sobre cinco variables (peso 0,20 cada una).
// ---------------------------------------------------------------------------

pub(crate) const OD_NAMES: &[&str] = &["OXIGENO DISUELTO"];
pub(crate) const DQO_NAMES: &[&str] = &["DQO", "DEMANDA QUIMICA DE OXIGENO"];
pub(crate) const CE_NAMES: &[&str] = &["CONDUCTIVIDAD", "CONDUCTIVIDAD ELECTRICA"];
pub(crate) const PH_NAMES: &[&str] = &["pH", "POTENCIAL DE HIDROGENO"];

/// Concentración de oxígeno de saturación (mg/L). El IDEAM la define por
/// temperatura y presión, pero no da la fórmula; de momento, constante 8.
pub(crate) const ICA_OXYGEN_SATURATION: f64 = 8.0;

/// Clasificación del ICA (más alto = mejor).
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

/// Subíndice de oxígeno disuelto (IDEAM).
pub(crate) fn ica_iod(od: f64) -> (f64, bool) {
    let psod = od * 100.0 / ICA_OXYGEN_SATURATION;
    clamp_unit(if psod > 100.0 {
        2.0 - 0.01 * psod
    } else {
        0.01 * psod
    })
}

/// Subíndice de sólidos suspendidos totales (IDEAM).
pub(crate) fn ica_isst(sst: f64) -> (f64, bool) {
    if sst <= 4.5 {
        return (1.0, false);
    }
    if sst >= 320.0 {
        return (0.0, false);
    }
    clamp_unit(1.0 - (-0.02 + 0.003 * sst))
}

/// Subíndice de demanda química de oxígeno (IDEAM).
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

/// Subíndice de conductividad eléctrica (IDEAM). `None` si no hay dato válido.
pub(crate) fn ica_ice(ce: f64) -> Option<(f64, bool)> {
    if ce <= 0.0 {
        return None;
    }
    let value = 1.0 - 10f64.powf(-3.26 + 1.34 * ce.log10());
    Some(clamp_unit(value))
}

/// Subíndice de pH (IDEAM).
pub(crate) fn ica_iph(ph: f64) -> (f64, bool) {
    // El tramo de 4 a 7 es abierto por arriba: con pH exactamente 7 el valor es
    // 1 (no 1,0016, que se marcaría «recortado»).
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
        rows,
        extra_header_rows: matrix.extra_header_rows.clone(),
        highlights: Vec::new(),
        limit_columns: Vec::new(),
        manual: Vec::new(),
        below_detection: Vec::new(),
        tinted_columns: Vec::new(),
        accent_rows: Vec::new(),
        dedup_key: None,
    };
    if let Some(row) = index_block.rows.iter().position(|r| r[0] == "Indice ICA") {
        index_block.accent_rows = vec![row];
    }
    vec![matrix, index_block]
}
