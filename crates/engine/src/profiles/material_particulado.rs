//! `material_particulado` profile: daily PM10/PM2.5 concentrations and their
//! air quality index (ICA, Res. 2254 de 2017).

use super::limits::fmt;
use super::pivot::pivot_profile;
use super::*;
use crate::air::{date_key, ica_category, ica_pm10, ica_pm25};
use crate::excel::maybe_number;

const PM10_DAILY: f64 = 75.0;
const PM10_ANNUAL: f64 = 50.0;
const PM25_DAILY: f64 = 37.0;
const PM25_ANNUAL: f64 = 25.0;

pub(crate) fn material_particulado_profile(
    group: &TableGroup,
    config: &TableConfig,
    output: &OutputConfig,
    settings: &ExtractionSettings,
) -> Vec<ProfileBlock> {
    let Some(air) = air_data(group) else {
        return pivot_profile(group, config, output, settings);
    };
    let mut blocks = vec![
        concentrations("PM10", &air.dates, &air.stations, &air.pm10, "µg/m³"),
        concentrations("PM2.5", &air.dates, &air.stations, &air.pm25, "µg/m³"),
        index_block("ICA PM10", &air.dates, &air.stations, &air.pm10, ica_pm10),
        index_block("ICA PM2.5", &air.dates, &air.stations, &air.pm25, ica_pm25),
        summary(&air),
    ];
    blocks.retain(|block| !block.rows.is_empty());
    blocks
}

struct AirData {
    dates: Vec<String>,
    stations: Vec<String>,
    pm10: Vec<Vec<Option<f64>>>,
    pm25: Vec<Vec<Option<f64>>>,
}

fn air_data(group: &TableGroup) -> Option<AirData> {
    let pm10_columns: Vec<usize> = group
        .header
        .iter()
        .enumerate()
        .filter(|(_, cell)| cell.starts_with("PM10 ·"))
        .map(|(index, _)| index)
        .collect();
    let pm25_columns: Vec<usize> = group
        .header
        .iter()
        .enumerate()
        .filter(|(_, cell)| cell.starts_with("PM2.5 ·"))
        .map(|(index, _)| index)
        .collect();
    if pm10_columns.is_empty() || pm10_columns.len() != pm25_columns.len() {
        return None;
    }
    let stations: Vec<String> = pm10_columns
        .iter()
        .map(|&column| {
            group
                .header
                .get(column)
                .map(|cell| cell.trim_start_matches("PM10 ·").trim().to_string())
                .unwrap_or_default()
        })
        .collect();
    let mut rows: Vec<(String, Vec<Option<f64>>, Vec<Option<f64>>)> = group
        .entries
        .iter()
        .filter_map(|entry| {
            let date = entry.row.first()?.trim().to_string();
            if date.is_empty() {
                return None;
            }
            let values = |columns: &[usize]| {
                columns
                    .iter()
                    .map(|&column| entry.row.get(column).and_then(|cell| maybe_number(cell)))
                    .collect::<Vec<_>>()
            };
            Some((date, values(&pm10_columns), values(&pm25_columns)))
        })
        .collect();
    if rows.is_empty() {
        return None;
    }
    rows.sort_by_key(|(date, _, _)| date_key(date));
    Some(AirData {
        dates: rows.iter().map(|(date, _, _)| date.clone()).collect(),
        stations,
        pm10: rows.iter().map(|(_, values, _)| values.clone()).collect(),
        pm25: rows.iter().map(|(_, _, values)| values.clone()).collect(),
    })
}

fn concentrations(
    pollutant: &str,
    dates: &[String],
    stations: &[String],
    values: &[Vec<Option<f64>>],
    unit: &str,
) -> ProfileBlock {
    let mut columns = vec!["Fecha".to_string()];
    columns.extend(stations.iter().cloned());
    let mut rows: Vec<Vec<String>> = dates
        .iter()
        .enumerate()
        .map(|(index, date)| {
            let mut row = vec![date.clone()];
            row.extend(
                stations
                    .iter()
                    .enumerate()
                    .map(|(station, _)| values[index][station].map(fmt).unwrap_or_default()),
            );
            row
        })
        .collect();
    for (label, operation) in [
        ("Máximo", "max"),
        ("Mínimo", "min"),
        ("Promedio", "avg"),
        ("Rango", "range"),
    ] {
        let mut row = vec![label.to_string()];
        for station in 0..stations.len() {
            row.push(
                summary_value(values, station, operation)
                    .map(fmt)
                    .unwrap_or_default(),
            );
        }
        rows.push(row);
    }
    plain_block(
        format!("{pollutant} — concentraciones diarias ({unit})"),
        columns,
        rows,
    )
}

fn index_block(
    label: &str,
    dates: &[String],
    stations: &[String],
    values: &[Vec<Option<f64>>],
    ica: fn(f64) -> f64,
) -> ProfileBlock {
    let mut columns = vec!["Fecha".to_string()];
    columns.extend(stations.iter().cloned());
    let index_values: Vec<Vec<Option<f64>>> = values
        .iter()
        .map(|row| row.iter().map(|value| value.map(ica)).collect())
        .collect();
    let mut rows: Vec<Vec<String>> = dates
        .iter()
        .enumerate()
        .map(|(row_index, date)| {
            let mut row = vec![date.clone()];
            row.extend(stations.iter().enumerate().map(|(station, _)| {
                index_values[row_index][station]
                    .map(fmt)
                    .unwrap_or_default()
            }));
            row
        })
        .collect();
    for (label, operation) in [("Máximo", "max"), ("Promedio", "avg")] {
        let mut row = vec![label.to_string()];
        for station in 0..stations.len() {
            row.push(
                summary_value(&index_values, station, operation)
                    .map(fmt)
                    .unwrap_or_default(),
            );
        }
        rows.push(row);
    }
    let mut category = vec!["Categoría".to_string()];
    for station in 0..stations.len() {
        category.push(
            summary_value(&index_values, station, "max")
                .map(ica_category)
                .unwrap_or("")
                .to_string(),
        );
    }
    rows.push(category);
    plain_block(
        format!("{label} — índice de calidad del aire"),
        columns,
        rows,
    )
}

fn summary(air: &AirData) -> ProfileBlock {
    let columns = vec![
        "Contaminante".to_string(),
        "Estación".to_string(),
        "Máximo (µg/m³)".to_string(),
        "Promedio (µg/m³)".to_string(),
        "Norma 24 h".to_string(),
        "Cumple (máx.)".to_string(),
        "Norma anual".to_string(),
        "Cumple (prom.)".to_string(),
        "ICA máximo".to_string(),
        "Categoría".to_string(),
    ];
    let mut rows = Vec::new();
    for (pollutant, values, daily, annual, ica) in [
        (
            "PM10",
            &air.pm10,
            PM10_DAILY,
            PM10_ANNUAL,
            ica_pm10 as fn(f64) -> f64,
        ),
        (
            "PM2.5",
            &air.pm25,
            PM25_DAILY,
            PM25_ANNUAL,
            ica_pm25 as fn(f64) -> f64,
        ),
    ] {
        for (station, name) in air.stations.iter().enumerate() {
            let maximum = summary_value(values, station, "max");
            let average = summary_value(values, station, "avg");
            let index_max = maximum.map(ica);
            rows.push(vec![
                pollutant.to_string(),
                name.clone(),
                maximum.map(fmt).unwrap_or_default(),
                average.map(fmt).unwrap_or_default(),
                fmt(daily),
                maximum
                    .map(|value| if value <= daily { "Sí" } else { "No" })
                    .unwrap_or("")
                    .to_string(),
                fmt(annual),
                average
                    .map(|value| if value <= annual { "Sí" } else { "No" })
                    .unwrap_or("")
                    .to_string(),
                index_max.map(fmt).unwrap_or_default(),
                index_max.map(ica_category).unwrap_or("").to_string(),
            ]);
        }
    }
    plain_block(
        "Resumen de material particulado y del ICA".to_string(),
        columns,
        rows,
    )
}

fn summary_value(values: &[Vec<Option<f64>>], station: usize, operation: &str) -> Option<f64> {
    let column: Vec<f64> = values.iter().filter_map(|row| row[station]).collect();
    if column.is_empty() {
        return None;
    }
    match operation {
        "max" => column.iter().copied().reduce(f64::max),
        "min" => column.iter().copied().reduce(f64::min),
        "avg" => Some(column.iter().sum::<f64>() / column.len() as f64),
        "range" => {
            let max = column.iter().copied().reduce(f64::max)?;
            let min = column.iter().copied().reduce(f64::min)?;
            Some(max - min)
        }
        _ => None,
    }
}

fn plain_block(title: String, columns: Vec<String>, rows: Vec<Vec<String>>) -> ProfileBlock {
    ProfileBlock {
        title: Some(title),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::GroupEntry;

    #[test]
    fn computes_the_ica_from_the_combined_table() {
        let group = TableGroup {
            signature: vec!["fecha".into()],
            header: vec![
                "Fecha".into(),
                "PM10 · Punto A".into(),
                "PM10 · Punto B".into(),
                "PM10 · Punto C".into(),
                "PM2.5 · Punto A".into(),
                "PM2.5 · Punto B".into(),
                "PM2.5 · Punto C".into(),
            ],
            metadata_keys: vec!["Archivo".into()],
            is_result: true,
            entries: vec![GroupEntry {
                metadata: vec![("Archivo".into(), "aire.pdf".into())],
                row: vec![
                    "12/03/2026".into(),
                    "30,00".into(),
                    "33,11".into(),
                    "26,79".into(),
                    "6,00".into(),
                    "5,48".into(),
                    "4,40".into(),
                ],
            }],
        };
        let blocks = material_particulado_profile(
            &group,
            &TableConfig::default(),
            &OutputConfig::new("material_particulado", "material_particulado"),
            &ExtractionSettings::default(),
        );
        assert_eq!(blocks.len(), 5);
        let ica = blocks
            .iter()
            .find(|block| block.title.as_deref() == Some("ICA PM10 — índice de calidad del aire"))
            .unwrap();
        assert_eq!(ica.rows[0][1], "27,78");
        assert_eq!(ica.rows[0][2], "30,66");
        let summary = blocks.last().unwrap();
        assert!(summary.rows.iter().any(|row| row[8] == "27,78"));
    }
}
