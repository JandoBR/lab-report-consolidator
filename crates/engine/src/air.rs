//! Air-quality reports: the PM10/PM2.5 daily tables and their ICA.
//!
//! The report is a narrative document with several tables that share the
//! `Fecha / Estación 1…` shape. The captions are what tell them apart, so the
//! four relevant tables are joined into a single table (`Fecha`, PM10 by
//! station, PM2.5 by station) before consolidation.

use std::collections::BTreeMap;

use regex::Regex;

use crate::excel::maybe_number;
use crate::models::{meta_get, normalize_text, Table};

/// Daily PM10 cut points (Res. 2254 de 2017, table 21): PCbajo, PCalto,
/// Ibajo, Ialto.
const PM10_CUTS: &[(f64, f64, f64, f64)] = &[
    (0.0, 54.0, 0.0, 50.0),
    (55.0, 154.0, 51.0, 100.0),
    (155.0, 254.0, 101.0, 150.0),
    (255.0, 354.0, 151.0, 200.0),
    (355.0, 424.0, 201.0, 300.0),
    (425.0, 604.0, 301.0, 500.0),
];

/// Daily PM2.5 cut points (Res. 2254 de 2017, table 24).
const PM25_CUTS: &[(f64, f64, f64, f64)] = &[
    (0.0, 12.0, 0.0, 50.0),
    (13.0, 37.0, 51.0, 100.0),
    (38.0, 55.0, 101.0, 150.0),
    (56.0, 150.0, 151.0, 200.0),
    (151.0, 250.0, 201.0, 300.0),
    (251.0, 500.0, 301.0, 500.0),
];

pub(crate) fn ica_pm10(concentration: f64) -> f64 {
    ica(concentration, PM10_CUTS)
}

pub(crate) fn ica_pm25(concentration: f64) -> f64 {
    ica(concentration, PM25_CUTS)
}

fn ica(concentration: f64, cuts: &[(f64, f64, f64, f64)]) -> f64 {
    if concentration <= 0.0 {
        return 0.0;
    }
    for (below, above, ica_below, ica_above) in cuts {
        if concentration <= *above {
            return ica_below + (ica_above - ica_below) / (above - below) * (concentration - below);
        }
    }
    500.0
}

/// Category of an ICA value, as in Res. 2254 de 2017.
pub(crate) fn ica_category(value: f64) -> &'static str {
    let value = value.floor();
    if value <= 50.0 {
        "Buena"
    } else if value <= 100.0 {
        "Aceptable"
    } else if value <= 150.0 {
        "Dañina a la salud de grupos sensibles"
    } else if value <= 200.0 {
        "Dañina para la salud"
    } else if value <= 300.0 {
        "Muy dañina para la salud"
    } else {
        "Peligrosa"
    }
}

/// Joins the PM10 and PM2.5 daily tables of an air report. Tables are found by
/// their caption (`_tabla`); if the four captions are not there, the tables are
/// left untouched.
pub(crate) fn combine_air_report(tables: Vec<Table>) -> Vec<Table> {
    let pm10 = find_daily(&tables, "pm10");
    let pm25 = find_daily(&tables, "pm2.5");
    let (Some(pm10), Some(pm25)) = (pm10, pm25) else {
        return tables;
    };
    let station_source = tables
        .iter()
        .filter(|table| {
            let caption = normalize_text(&caption(table), true);
            caption.contains("indices de calidad de aire") || caption.contains("resultados diarios")
        })
        .collect::<Vec<_>>();
    let stations = station_labels(&station_source);
    if stations.is_empty() {
        return tables;
    }
    let Some(pm10_series) = series(pm10, stations.len()) else {
        return tables;
    };
    let Some(pm25_series) = series(pm25, stations.len()) else {
        return tables;
    };

    let mut dates: Vec<String> = pm10_series
        .keys()
        .chain(pm25_series.keys())
        .cloned()
        .collect();
    dates.sort_by_key(|date| date_key(date));
    dates.dedup();

    let mut header = vec!["Fecha".to_string()];
    for station in &stations {
        header.push(format!("PM10 · {station}"));
    }
    for station in &stations {
        header.push(format!("PM2.5 · {station}"));
    }
    let mut rows = Vec::with_capacity(dates.len());
    for date in &dates {
        let mut row = vec![date.clone()];
        let blank = vec![String::new(); stations.len()];
        row.extend(
            pm10_series
                .get(date)
                .cloned()
                .unwrap_or_else(|| blank.clone()),
        );
        row.extend(
            pm25_series
                .get(date)
                .cloned()
                .unwrap_or_else(|| blank.clone()),
        );
        rows.push(row);
    }

    let first = dates.first().cloned().unwrap_or_default();
    let last = dates.last().cloned().unwrap_or_default();
    let source = pm10.source.clone();
    let page = pm10.page.min(pm25.page);
    let pages_end = pm10.pages_end.max(pm25.pages_end);
    let combined = Table {
        source,
        page,
        pages_end,
        header,
        rows,
        metadata: vec![
            (
                "Referencia Cliente".to_string(),
                "Material particulado".to_string(),
            ),
            (
                "_tabla".to_string(),
                "Material particulado (PM10 y PM2.5)".to_string(),
            ),
            ("Periodo".to_string(), format!("{first} a {last}")),
        ],
        is_result: true,
        title: "Material particulado (PM10 y PM2.5)".to_string(),
    };
    vec![combined]
}

fn find_daily<'a>(tables: &'a [Table], pollutant: &str) -> Option<&'a Table> {
    tables.iter().find(|table| {
        let caption = normalize_text(&caption(table), true);
        caption.contains("resultados diarios") && caption.contains(pollutant)
    })
}

fn caption(table: &Table) -> String {
    let caption = meta_get(&table.metadata, "_tabla");
    if !caption.is_empty() {
        return caption;
    }
    table.title.clone()
}

fn station_labels(tables: &[&Table]) -> Vec<String> {
    let mut best: Vec<String> = Vec::new();
    for table in tables {
        let labels: Vec<String> = table
            .header
            .iter()
            .filter(|cell| normalize_text(cell, true).contains("estacion"))
            .map(|cell| cell.trim().to_string())
            .collect();
        let score: usize = labels.iter().map(String::len).sum();
        let best_score: usize = best.iter().map(String::len).sum();
        if labels.len() > best.len() || (labels.len() == best.len() && score > best_score) {
            best = labels;
        }
    }
    best.iter()
        .enumerate()
        .map(|(index, label)| clean_station(label, index))
        .collect()
}

fn clean_station(label: &str, index: usize) -> String {
    let pattern = Regex::new(r"(?i)^\s*estaci[oó]n\s*\d+\s*[.)]?\s*").unwrap();
    let name = pattern.replace(label, "").trim().to_string();
    if name.is_empty() {
        format!("Estación {}", index + 1)
    } else {
        name
    }
}

fn series(table: &Table, stations: usize) -> Option<BTreeMap<String, Vec<String>>> {
    let data: Vec<&Vec<String>> = table
        .rows
        .iter()
        .filter(|row| row.first().is_some_and(|cell| date_key(cell).is_some()))
        .collect();
    if data.is_empty() {
        return None;
    }
    let has_value = |column: usize| {
        data.iter()
            .any(|row| row.get(column).is_some_and(|cell| !cell.trim().is_empty()))
    };
    let has_number = |column: usize| {
        data.iter().any(|row| {
            row.get(column)
                .and_then(|cell| maybe_number(cell))
                .is_some()
        })
    };
    // The station labels in the header locate each station's column. When the
    // header does not name them (or names a different number), the columns are
    // the ones that hold numbers, as before.
    let station_columns: Vec<usize> = table
        .header
        .iter()
        .enumerate()
        .filter(|(_, cell)| normalize_text(cell, true).contains("estacion"))
        .map(|(index, _)| index)
        .collect();
    let columns: Vec<usize> = if station_columns.len() == stations {
        let columns: Vec<usize> = station_columns
            .iter()
            .map(|&column| {
                // A merged header puts the label one column to the right of its
                // values, with a blank column in between.
                if !has_value(column)
                    && column > 0
                    && table.header[column - 1].trim().is_empty()
                    && has_value(column - 1)
                {
                    column - 1
                } else {
                    column
                }
            })
            .collect();
        if columns.windows(2).any(|pair| pair[0] >= pair[1]) {
            numeric_columns(table, &data, stations)
        } else {
            columns
        }
    } else {
        numeric_columns(table, &data, stations)
    };
    if columns.is_empty() || !columns.iter().any(|&column| has_number(column)) {
        return None;
    }
    let mut out = BTreeMap::new();
    for row in data {
        let date = display_date(row.first()?);
        let mut values = columns
            .iter()
            .map(|&column| row.get(column).cloned().unwrap_or_default())
            .collect::<Vec<_>>();
        values.resize(stations, String::new());
        out.insert(date, values);
    }
    Some(out)
}

/// Fallback when the header does not locate the stations: the numeric columns,
/// left to right. At least one value is required (a one-day table has none if
/// the threshold is rounded to zero).
fn numeric_columns(table: &Table, data: &[&Vec<String>], stations: usize) -> Vec<usize> {
    let needed = (data.len() * 8 / 10).max(1);
    let mut columns: Vec<usize> = (1..table.header.len())
        .filter(|&column| {
            data.iter()
                .filter(|row| {
                    row.get(column)
                        .and_then(|cell| maybe_number(cell))
                        .is_some()
                })
                .count()
                >= needed
        })
        .collect();
    columns.truncate(stations);
    columns
}

fn display_date(value: &str) -> String {
    let Some((year, month, day)) = date_key(value) else {
        return value.trim().to_string();
    };
    format!("{day:02}/{month:02}/{year}")
}

pub(crate) fn date_key(value: &str) -> Option<(i32, u32, u32)> {
    let value = value.trim();
    if let [day, month, year] = value.split('/').collect::<Vec<_>>().as_slice() {
        let day = day.trim().parse().ok()?;
        let month = month.trim().parse().ok()?;
        let year = year.trim().parse().ok()?;
        return Some((year, month, day));
    }
    if let [year, month, day] = value.split('-').collect::<Vec<_>>().as_slice() {
        let year = year.trim().parse().ok()?;
        let month = month.trim().parse().ok()?;
        let day = day.trim().parse().ok()?;
        return Some((year, month, day));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ica_matches_the_report() {
        // PM10 30 → 27,78; PM2.5 6 → 25.
        assert!((ica_pm10(30.0) - 27.78).abs() < 0.01);
        assert!((ica_pm25(6.0) - 25.0).abs() < 0.01);
        assert_eq!(ica_category(ica_pm10(30.0)), "Buena");
        assert_eq!(ica_category(ica_pm25(6.0)), "Buena");
        // The report counts 50,57 as Buena: the ranges are integer bins.
        assert_eq!(ica_category(50.57), "Buena");
        assert_eq!(ica_category(51.0), "Aceptable");
    }

    #[test]
    fn ica_stays_within_the_scale() {
        assert_eq!(ica_pm10(0.0), 0.0);
        assert_eq!(ica_pm10(700.0), 500.0);
        assert_eq!(ica_pm10(54.0), 50.0);
        assert_eq!(ica_pm10(55.0), 51.0);
    }
}

#[cfg(test)]
mod combine_tests {
    use super::*;

    fn table(caption: &str, rows: Vec<Vec<String>>, header: Vec<&str>) -> Table {
        Table {
            source: "aire.pdf".to_string(),
            page: 1,
            pages_end: 1,
            header: header.into_iter().map(String::from).collect(),
            rows,
            metadata: vec![("_tabla".to_string(), caption.to_string())],
            is_result: true,
            title: caption.to_string(),
        }
    }

    #[test]
    fn combines_the_daily_tables_and_derives_the_stations() {
        let pm10 = table(
            "Tabla 11. Resultados diarios – PM10",
            vec![
                vec![
                    "12/03/2026".into(),
                    "".into(),
                    "29,92".into(),
                    "".into(),
                    "33,11".into(),
                    "".into(),
                    "26,79".into(),
                ],
                vec![
                    "13/03/2026".into(),
                    "".into(),
                    "25,10".into(),
                    "".into(),
                    "47,41".into(),
                    "".into(),
                    "44,15".into(),
                ],
                vec![
                    "Máximo".into(),
                    "".into(),
                    "29,92".into(),
                    "".into(),
                    "47,41".into(),
                    "".into(),
                    "44,15".into(),
                ],
            ],
            vec![
                "Fecha",
                "",
                "",
                "Estación 1. Entrada",
                "",
                "Estación 2. Aula",
                "",
                "Estación 3. Cuatro",
            ],
        );
        let pm25 = table(
            "Tabla 15. Resultados diarios – PM2.5",
            vec![
                vec![
                    "12/03/2026".into(),
                    "".into(),
                    "5,48".into(),
                    "".into(),
                    "4,40".into(),
                    "".into(),
                    "4,54".into(),
                ],
                vec![
                    "13/03/2026".into(),
                    "".into(),
                    "4,75".into(),
                    "".into(),
                    "5,03".into(),
                    "".into(),
                    "4,75".into(),
                ],
            ],
            vec![
                "Fecha",
                "",
                "",
                "Estación 1.",
                "",
                "Estación 2. Aula",
                "",
                "Estación 3. Cuatro",
            ],
        );
        let tables = combine_air_report(vec![pm10, pm25]);
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].rows.len(), 2);
        assert_eq!(tables[0].header[0], "Fecha");
        assert_eq!(tables[0].rows[0][1], "29,92");
        assert_eq!(tables[0].rows[0][4], "5,48");
    }

    #[test]
    fn one_day_table_keeps_the_station_columns() {
        let header = vec![
            "Fecha",
            "",
            "",
            "Estación 1. Punto A",
            "",
            "Estación 2. Punto B",
            "",
            "Estación 3. Punto C",
        ];
        let pm10 = table(
            "Tabla 11. Resultados diarios – PM10",
            vec![vec![
                "12/03/2026".into(),
                "".into(),
                "30,00".into(),
                "".into(),
                "40,00".into(),
                "".into(),
                "26,00".into(),
            ]],
            header.clone(),
        );
        let pm25 = table(
            "Tabla 15. Resultados diarios – PM2.5",
            vec![vec![
                "12/03/2026".into(),
                "".into(),
                "6,00".into(),
                "".into(),
                "4,00".into(),
                "".into(),
                "5,00".into(),
            ]],
            header,
        );
        let tables = combine_air_report(vec![pm10, pm25]);
        assert_eq!(tables.len(), 1);
        assert_eq!(
            tables[0].header,
            vec![
                "Fecha",
                "PM10 · Punto A",
                "PM10 · Punto B",
                "PM10 · Punto C",
                "PM2.5 · Punto A",
                "PM2.5 · Punto B",
                "PM2.5 · Punto C",
            ]
        );
        // The values stay with their station instead of shifting left.
        assert_eq!(tables[0].rows[0][1], "30,00");
        assert_eq!(tables[0].rows[0][2], "40,00");
        assert_eq!(tables[0].rows[0][3], "26,00");
        assert_eq!(tables[0].rows[0][5], "4,00");
    }

    #[test]
    fn empty_station_column_keeps_the_other_stations() {
        let header = vec![
            "Fecha",
            "Estación 1. Punto A",
            "Estación 2. Punto B",
            "Estación 3. Punto C",
        ];
        let pm10 = table(
            "Tabla 11. Resultados diarios – PM10",
            vec![
                vec![
                    "12/03/2026".into(),
                    "30,00".into(),
                    "".into(),
                    "26,00".into(),
                ],
                vec![
                    "13/03/2026".into(),
                    "25,00".into(),
                    "".into(),
                    "44,00".into(),
                ],
            ],
            header.clone(),
        );
        let pm25 = table(
            "Tabla 15. Resultados diarios – PM2.5",
            vec![
                vec!["12/03/2026".into(), "6,00".into(), "".into(), "5,00".into()],
                vec!["13/03/2026".into(), "4,00".into(), "".into(), "4,00".into()],
            ],
            header,
        );
        let tables = combine_air_report(vec![pm10, pm25]);
        assert_eq!(tables.len(), 1);
        // Station 2 has no data anywhere: it stays empty and does not take the
        // values of station 3.
        assert_eq!(tables[0].rows[0][1], "30,00");
        assert_eq!(tables[0].rows[0][2], "");
        assert_eq!(tables[0].rows[0][3], "26,00");
        assert_eq!(tables[0].rows[0][4], "6,00");
        assert_eq!(tables[0].rows[0][5], "");
        assert_eq!(tables[0].rows[0][6], "5,00");
    }
}
