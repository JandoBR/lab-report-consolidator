//! `estabilidad` profile: topographic mesh, piezometer and inclinometer annexes.
//!
//! Calculated tables: first/last reading against the baseline, the monthly
//! maximum weekly difference (3A–3C), the piezometer readings of the current
//! quarter and of the one right before it, their difference (4–6) and the
//! inclinometer listing (7). Tables 5–6 are only written when the workbook has
//! the quarter that precedes the latest one, and 7 only when the KLION exports
//! are.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};

use chrono::Datelike;

use super::limits::fmt;
use super::pivot::pivot_profile;
use super::*;
use crate::excel::maybe_number;
use crate::models::strip_accents;

const ALERT_MM: f64 = 20.0;

pub(crate) fn estabilidad_profile(
    group: &TableGroup,
    config: &TableConfig,
    output: &OutputConfig,
    settings: &ExtractionSettings,
) -> Vec<ProfileBlock> {
    let Some(data) = stability_data(group) else {
        return pivot_profile(group, config, output, settings);
    };
    let mut blocks = Vec::new();
    let baseline = data
        .campaigns
        .iter()
        .position(|campaign| {
            let campaign = normalize_text(campaign, true);
            campaign.contains("lbase")
                || campaign.contains("linea base")
                || campaign.contains("agosto 2024")
        })
        .unwrap_or(0);
    let baseline_found = data.campaigns.get(baseline).is_some_and(|campaign| {
        let campaign = normalize_text(campaign, true);
        campaign.contains("lbase")
            || campaign.contains("linea base")
            || campaign.contains("agosto 2024")
    });
    let first = baseline + 1;
    if first < data.campaigns.len() {
        blocks.push(difference_table(
            &data,
            baseline,
            first,
            "Tabla 1 — primera lectura vs línea base",
        ));
    }
    let last = data.campaigns.len().saturating_sub(1);
    if last > first {
        blocks.push(difference_table(
            &data,
            baseline,
            last,
            "Tabla 2 — última lectura vs línea base",
        ));
    }
    blocks.extend(monthly_tables(&data, baseline));
    let piezometers = normalized_piezometers(&data.piezometers);
    let mut has_previous = false;
    if let Some(quarter) = latest_quarter(&data.dates) {
        let current = dates_in_quarter(&data.dates, quarter);
        let previous = dates_in_quarter(&data.dates, preceding_quarter(quarter));
        if !current.is_empty() && !piezometers.is_empty() {
            blocks.push(piezometer_table(
                &piezometers,
                &current,
                "Tabla 4 — lecturas de piezómetros",
            ));
        }
        if !previous.is_empty() && !piezometers.is_empty() {
            blocks.push(piezometer_table(
                &piezometers,
                &previous,
                "Tabla 5 — lecturas de piezómetros del trimestre anterior",
            ));
            blocks.push(piezometer_difference_table(
                &piezometers,
                &previous,
                &current,
            ));
            has_previous = true;
        }
    }
    if !data.inclinometers.is_empty() {
        blocks.extend(inclinometer_tables(&data));
    }
    blocks.push(notes(&data, baseline_found, has_previous));
    blocks.retain(|block| !block.rows.is_empty() || block.title.is_some());
    blocks
}

struct MeshPoint {
    point: String,
    vaso: String,
    names: HashMap<String, String>,
    values: HashMap<String, Reading>,
}

#[derive(Clone, Copy, Default)]
struct Reading {
    north: Option<f64>,
    east: Option<f64>,
    cota: Option<f64>,
}

struct Piezometer {
    name: String,
    cota: String,
    values: BTreeMap<String, f64>,
}

struct Inclinometer {
    point: String,
    date: String,
    depth: f64,
    north: f64,
    east: f64,
    resultant: f64,
}

struct StabilityData {
    campaigns: Vec<String>,
    mesh: Vec<MeshPoint>,
    piezometers: Vec<Piezometer>,
    inclinometers: Vec<Inclinometer>,
    dates: Vec<String>,
    /// Piezometer dates that are not a valid calendar date, kept so the loss is
    /// visible in the notes.
    invalid_dates: Vec<String>,
}

fn stability_data(group: &TableGroup) -> Option<StabilityData> {
    let column = |name: &str| {
        group
            .header
            .iter()
            .position(|cell| normalize_text(cell, true) == normalize_text(name, true))
    };
    let tipo = column("Tipo")?;
    let clave = column("Clave")?;
    let punto = column("Punto")?;
    let vaso = column("Vaso")?;
    let campana = column("Campaña")?;
    let nombre = column("Nombre")?;
    let norte = column("Norte")?;
    let este = column("Este")?;
    let cota = column("Cota")?;
    let presion = column("Presión")?;
    let fecha = column("Fecha")?;
    let inclinometer_columns = match (
        column("Profundidad (m)"),
        column("Mov. Norte (mm)"),
        column("Mov. Este (mm)"),
        column("Mov. Resultante (mm)"),
    ) {
        (Some(depth), Some(north), Some(east), Some(resultant)) => {
            Some((depth, north, east, resultant))
        }
        _ => None,
    };

    let mut sequences: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for entry in &group.entries {
        if entry.row.get(tipo).map(String::as_str) != Some("Malla") {
            continue;
        }
        let campaign = entry.row.get(campana).cloned().unwrap_or_default();
        if campaign.is_empty() {
            continue;
        }
        let key = entry.row.get(clave).cloned().unwrap_or_default();
        let sequence = sequences.entry(key).or_default();
        if !sequence.contains(&campaign) {
            sequence.push(campaign);
        }
    }
    let mut campaigns = Vec::new();
    for sequence in sequences.values() {
        merge_campaigns(&mut campaigns, sequence);
    }

    let mut mesh: Vec<MeshPoint> = Vec::new();
    let mut mesh_index: HashMap<String, usize> = HashMap::new();
    let mut piezometers: Vec<Piezometer> = Vec::new();
    let mut piezo_index: HashMap<String, usize> = HashMap::new();
    let mut inclinometers = Vec::new();
    let mut dates = Vec::new();
    let mut invalid_dates = Vec::new();

    for entry in &group.entries {
        let cell = |index: usize| entry.row.get(index).cloned().unwrap_or_default();
        let kind = cell(tipo);
        if kind == "Malla" {
            let campaign = cell(campana);
            let key = cell(clave);
            let reading = Reading {
                north: maybe_number(&cell(norte)),
                east: maybe_number(&cell(este)),
                cota: maybe_number(&cell(cota)),
            };
            if reading.north.is_none() && reading.east.is_none() && reading.cota.is_none() {
                continue;
            }
            let index = *mesh_index.entry(key.clone()).or_insert_with(|| {
                mesh.push(MeshPoint {
                    point: cell(punto),
                    vaso: cell(vaso),
                    names: HashMap::new(),
                    values: HashMap::new(),
                });
                mesh.len() - 1
            });
            let point = &mut mesh[index];
            point.point = cell(punto);
            point.vaso = cell(vaso);
            point.names.insert(campaign.clone(), cell(nombre));
            point.values.insert(campaign, reading);
        } else if kind == "Piezómetro" {
            let name = cell(punto);
            if name.is_empty() {
                continue;
            }
            let date = cell(fecha);
            if !date.is_empty() {
                if date_key(&date).is_some() {
                    if !dates.contains(&date) {
                        dates.push(date.clone());
                    }
                } else if !invalid_dates.contains(&date) {
                    invalid_dates.push(date.clone());
                }
            }
            let index = *piezo_index.entry(name.clone()).or_insert_with(|| {
                piezometers.push(Piezometer {
                    name: cell(punto),
                    cota: cell(cota),
                    values: BTreeMap::new(),
                });
                piezometers.len() - 1
            });
            if let Some(value) = maybe_number(&cell(presion)) {
                piezometers[index].values.insert(date, value);
            }
            piezometers[index].cota = cell(cota);
        } else if kind == "Inclinómetro" {
            let Some((depth_column, north_column, east_column, resultant_column)) =
                inclinometer_columns
            else {
                continue;
            };
            let point = cell(punto);
            let date = cell(fecha);
            let (Some(depth), Some(north), Some(east), Some(resultant)) = (
                maybe_number(&cell(depth_column)),
                maybe_number(&cell(north_column)),
                maybe_number(&cell(east_column)),
                maybe_number(&cell(resultant_column)),
            ) else {
                continue;
            };
            if point.is_empty() || date.is_empty() {
                continue;
            }
            inclinometers.push(Inclinometer {
                point,
                date,
                depth,
                north,
                east,
                resultant,
            });
        }
    }
    dates.sort_by(|left, right| match (date_key(left), date_key(right)) {
        (Some(left), Some(right)) => left.cmp(&right),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => left.cmp(right),
    });
    invalid_dates.sort();

    if campaigns.is_empty() && piezometers.is_empty() && inclinometers.is_empty() {
        return None;
    }
    Some(StabilityData {
        campaigns,
        mesh,
        piezometers,
        inclinometers,
        dates,
        invalid_dates,
    })
}

/// Campaigns follow the sheet column order. Every point lists its campaigns in
/// that order, so a point without the reading of one campaign still places the
/// later campaigns where the sheet does.
fn merge_campaigns(order: &mut Vec<String>, sequence: &[String]) {
    for (index, campaign) in sequence.iter().enumerate() {
        if order.contains(campaign) {
            continue;
        }
        let position = sequence[..index]
            .iter()
            .rev()
            .find_map(|previous| {
                order
                    .iter()
                    .position(|item| item.as_str() == previous.as_str())
            })
            .map(|position| position + 1)
            .or_else(|| {
                sequence[index + 1..]
                    .iter()
                    .find_map(|next| order.iter().position(|item| item.as_str() == next.as_str()))
            })
            .unwrap_or(order.len());
        order.insert(position, campaign.clone());
    }
}

fn difference_table(
    data: &StabilityData,
    before: usize,
    after: usize,
    title: &str,
) -> ProfileBlock {
    let mut rows = Vec::new();
    let mut marks = Vec::new();
    for point in &data.mesh {
        let (Some(before_values), Some(after_values)) = (
            point.values.get(&data.campaigns[before]),
            point.values.get(&data.campaigns[after]),
        ) else {
            let missing = [
                (
                    !point.values.contains_key(&data.campaigns[before]),
                    &data.campaigns[before],
                ),
                (
                    !point.values.contains_key(&data.campaigns[after]),
                    &data.campaigns[after],
                ),
            ]
            .iter()
            .filter(|(absent, _)| *absent)
            .map(|(_, campaign)| campaign.as_str())
            .collect::<Vec<_>>()
            .join(" y ");
            let mut row = vec![point.point.clone(), point.vaso.clone()];
            row.extend(vec!["Sin lectura".to_string(); 4]);
            row.push(format!("Sin lectura en {missing}"));
            marks.push(vec![false; row.len()]);
            rows.push(row);
            continue;
        };
        let delta = Delta::new(before_values, after_values);
        let mut row = vec![
            point.point.clone(),
            point.vaso.clone(),
            fmt_reading(delta.north),
            fmt_reading(delta.east),
            fmt_reading(delta.cota),
            fmt_reading(delta.horizontal),
            if delta.alert { "Sí" } else { "" }.to_string(),
        ];
        let mut flags = vec![false; row.len()];
        if delta.alert {
            for flag in flags.iter_mut().skip(2) {
                *flag = true;
            }
        }
        row.truncate(7);
        rows.push(row);
        marks.push(flags);
    }
    let mut block = plain_block(
        title.to_string(),
        vec![
            "Punto".to_string(),
            "Vaso".to_string(),
            "ΔN (mm)".to_string(),
            "ΔE (mm)".to_string(),
            "ΔCota (mm)".to_string(),
            "Desplazamiento (mm)".to_string(),
            "Alerta".to_string(),
        ],
        rows,
    );
    block.data_start = 2;
    block.highlights = marks;
    block
}

fn monthly_tables(data: &StabilityData, baseline: usize) -> Vec<ProfileBlock> {
    let mut blocks = Vec::new();
    let mut month: Option<String> = None;
    let mut indexes: Vec<usize> = Vec::new();
    let finish = |month: &str, indexes: &[usize], blocks: &mut Vec<ProfileBlock>| {
        if indexes.len() < 2 {
            return;
        }
        let mut rows = Vec::new();
        let mut marks = Vec::new();
        for point in &data.mesh {
            let mut best: Option<(String, Delta)> = None;
            for pair in indexes.windows(2) {
                let (before, after) = (pair[0], pair[1]);
                let (Some(before_values), Some(after_values)) = (
                    point.values.get(&data.campaigns[before]),
                    point.values.get(&data.campaigns[after]),
                ) else {
                    continue;
                };
                let delta = Delta::new(before_values, after_values);
                let label = format!("{} → {}", data.campaigns[before], data.campaigns[after]);
                if best
                    .as_ref()
                    .map(|(_, current)| delta.magnitude() > current.magnitude())
                    .unwrap_or(true)
                {
                    best = Some((label, delta));
                }
            }
            let Some((label, delta)) = best else {
                let mut row = vec![
                    point.point.clone(),
                    point.vaso.clone(),
                    "Sin lectura".to_string(),
                ];
                row.extend(vec!["Sin lectura".to_string(); 4]);
                row.push("Sin lectura".to_string());
                marks.push(vec![false; row.len()]);
                rows.push(row);
                continue;
            };
            let mut row = vec![
                point.point.clone(),
                point.vaso.clone(),
                label,
                fmt_reading(delta.north),
                fmt_reading(delta.east),
                fmt_reading(delta.cota),
                fmt_reading(delta.horizontal),
                if delta.alert { "Sí" } else { "" }.to_string(),
            ];
            let mut flags = vec![false; row.len()];
            if delta.alert {
                for flag in flags.iter_mut().skip(3) {
                    *flag = true;
                }
            }
            row.truncate(8);
            rows.push(row);
            marks.push(flags);
        }
        if rows.is_empty() {
            return;
        }
        let letter = (b'A' + blocks.len() as u8) as char;
        let mut block = plain_block(
            format!("Tabla 3{letter} — diferencia semanal máxima ({month})"),
            vec![
                "Punto".to_string(),
                "Vaso".to_string(),
                "Semana".to_string(),
                "ΔN (mm)".to_string(),
                "ΔE (mm)".to_string(),
                "ΔCota (mm)".to_string(),
                "Desplazamiento (mm)".to_string(),
                "Alerta".to_string(),
            ],
            rows,
        );
        block.data_start = 3;
        block.highlights = marks;
        blocks.push(block);
    };

    for (index, campaign) in data.campaigns.iter().enumerate() {
        if index <= baseline {
            continue;
        }
        let current_month = campaign.split_whitespace().next().unwrap_or("").to_string();
        if month.as_deref() != Some(current_month.as_str()) {
            if let Some(month) = month.take() {
                finish(&month, &indexes, &mut blocks);
            }
            month = Some(current_month.clone());
            indexes.clear();
            if index > baseline + 1 {
                indexes.push(index - 1);
            }
        }
        indexes.push(index);
    }
    if let Some(month) = month {
        finish(&month, &indexes, &mut blocks);
    }
    blocks
}

/// Merges the piezometers of the two annexes: the same point can be written
/// `PZ-6 S1` in one and `PZ-6-S1` in the other. The spelling of the first
/// annex of the group is kept for every table.
fn normalized_piezometers(piezometers: &[Piezometer]) -> Vec<Piezometer> {
    let mut merged: Vec<Piezometer> = Vec::new();
    let mut index: HashMap<Vec<String>, usize> = HashMap::new();
    for piezometer in piezometers {
        let position = *index.entry(point_key(&piezometer.name)).or_insert_with(|| {
            merged.push(Piezometer {
                name: piezometer.name.clone(),
                cota: piezometer.cota.clone(),
                values: BTreeMap::new(),
            });
            merged.len() - 1
        });
        if merged[position].cota.is_empty() {
            merged[position].cota = piezometer.cota.clone();
        }
        for (date, value) in &piezometer.values {
            merged[position].values.insert(date.clone(), *value);
        }
    }
    merged
}

fn piezometer_table(piezometers: &[Piezometer], dates: &[String], title: &str) -> ProfileBlock {
    let mut columns = vec![
        "Piezómetro".to_string(),
        "Cota instalación (m.s.n.m.)".to_string(),
    ];
    columns.extend(dates.iter().cloned());
    let mut rows = Vec::new();
    for piezometer in piezometers {
        if !dates
            .iter()
            .any(|date| piezometer.values.contains_key(date))
        {
            continue;
        }
        let mut row = vec![piezometer.name.clone(), piezometer.cota.clone()];
        for date in dates {
            row.push(
                piezometer
                    .values
                    .get(date)
                    .map(|value| fmt(*value))
                    .unwrap_or_default(),
            );
        }
        rows.push(row);
    }
    let mut block = plain_block(title.to_string(), columns, rows);
    block.data_start = 2;
    block
}

type Quarter = (i32, u32);

/// The quarter of the latest piezometer date: the tables 4–6 are about it.
fn latest_quarter(dates: &[String]) -> Option<Quarter> {
    dates
        .iter()
        .filter_map(|date| date_key(date))
        .max()
        .map(quarter_of)
}

fn quarter_of((year, month, _): (i32, u32, u32)) -> Quarter {
    (year, (month - 1) / 3 + 1)
}

/// The calendar quarter right before `quarter`, with the year rollover.
fn preceding_quarter((year, quarter): Quarter) -> Quarter {
    if quarter > 1 {
        (year, quarter - 1)
    } else {
        (year - 1, 4)
    }
}

fn dates_in_quarter(dates: &[String], quarter: Quarter) -> Vec<String> {
    dates
        .iter()
        .filter(|date| date_key(date).map(quarter_of) == Some(quarter))
        .cloned()
        .collect()
}

fn date_key(date: &str) -> Option<(i32, u32, u32)> {
    let text = date.trim();
    let head = text.get(..10).unwrap_or(text);
    let date = chrono::NaiveDate::parse_from_str(head, "%d/%m/%Y").ok()?;
    Some((date.year(), date.month(), date.day()))
}

/// Last reading of the piezometer inside `dates`, in that order.
fn latest_reading(piezometer: &Piezometer, dates: &[String]) -> Option<f64> {
    dates
        .iter()
        .rev()
        .find_map(|date| piezometer.values.get(date).copied())
}

/// Difference between each piezometer's own last reading of the current
/// quarter and its own last reading of the previous one, one row per point. A
/// missing reading is `Sin lectura`; the instructivo defines no alert criterion
/// for piezometers.
fn piezometer_difference_table(
    piezometers: &[Piezometer],
    previous: &[String],
    current: &[String],
) -> ProfileBlock {
    let mut rows = Vec::new();
    for piezometer in piezometers {
        let previous_value = latest_reading(piezometer, previous);
        let current_value = latest_reading(piezometer, current);
        if previous_value.is_none() && current_value.is_none() {
            continue;
        }
        let (previous, current, difference) = match (previous_value, current_value) {
            (Some(previous), Some(current)) => {
                (fmt(previous), fmt(current), signed(current - previous))
            }
            (previous, current) => (
                previous
                    .map(fmt)
                    .unwrap_or_else(|| "Sin lectura".to_string()),
                current
                    .map(fmt)
                    .unwrap_or_else(|| "Sin lectura".to_string()),
                "Sin lectura".to_string(),
            ),
        };
        rows.push(vec![
            piezometer.name.clone(),
            piezometer.cota.clone(),
            previous,
            current,
            difference,
        ]);
    }
    let mut block = plain_block(
        "Tabla 6 — diferencia de piezómetros".to_string(),
        vec![
            "Piezómetro".to_string(),
            "Cota instalación (m.s.n.m.)".to_string(),
            "Lectura trimestre anterior".to_string(),
            "Lectura actual".to_string(),
            "Diferencia (m.c.a.)".to_string(),
        ],
        rows,
    );
    block.data_start = 2;
    block
}

fn signed(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    let text = fmt(rounded);
    if rounded > 0.0 {
        format!("+{text}")
    } else {
        text
    }
}

/// One block per inclinometer, one row per depth and three columns per survey.
fn inclinometer_tables(data: &StabilityData) -> Vec<ProfileBlock> {
    let mut points: Vec<(String, Vec<&Inclinometer>)> = Vec::new();
    let mut index: HashMap<Vec<String>, usize> = HashMap::new();
    for reading in &data.inclinometers {
        let position = *index.entry(point_key(&reading.point)).or_insert_with(|| {
            points.push((reading.point.clone(), Vec::new()));
            points.len() - 1
        });
        points[position].1.push(reading);
    }
    points.sort_by(|left, right| natural_cmp(&left.0, &right.0));
    points
        .into_iter()
        .map(|(point, readings)| inclinometer_table(&point, &readings))
        .collect()
}

fn inclinometer_table(point: &str, readings: &[&Inclinometer]) -> ProfileBlock {
    let mut dates: Vec<String> = readings
        .iter()
        .map(|reading| reading.date.clone())
        .collect();
    dates.sort_by(|left, right| match (date_key(left), date_key(right)) {
        (Some(left), Some(right)) => left.cmp(&right),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => left.cmp(right),
    });
    dates.dedup();
    let mut depths: Vec<f64> = readings.iter().map(|reading| reading.depth).collect();
    depths.sort_by(f64::total_cmp);
    depths.dedup_by(|left, right| (*left - *right).abs() < 1e-9);
    let mut cells: HashMap<(String, i64), &Inclinometer> = HashMap::new();
    for reading in readings {
        cells.insert((reading.date.clone(), depth_key(reading.depth)), reading);
    }
    let mut rows = Vec::new();
    for depth in &depths {
        let mut row = vec![format!("{depth:.2}").replace('.', ",")];
        for date in &dates {
            match cells.get(&(date.clone(), depth_key(*depth))) {
                Some(reading) => row.extend([
                    fmt(reading.north),
                    fmt(reading.east),
                    fmt(reading.resultant),
                ]),
                None => row.extend(vec![String::new(); 3]),
            }
        }
        rows.push(row);
    }
    let mut dates_row = vec!["Profundidad (m)".to_string()];
    let mut columns = vec!["Profundidad (m)".to_string()];
    for date in &dates {
        dates_row.push(date.clone());
        dates_row.extend([String::new(), String::new()]);
        columns.extend([
            "Norte (mm)".to_string(),
            "Este (mm)".to_string(),
            "Resultante (mm)".to_string(),
        ]);
    }
    let mut block = plain_block(format!("Tabla 7 — inclinómetros ({point})"), columns, rows);
    block.extra_header_rows = vec![dates_row];
    block.data_start = 1;
    block
}

fn depth_key(depth: f64) -> i64 {
    (depth * 1000.0).round() as i64
}

/// Identity of an instrument as a token list: `PZ-6 S1` and `PZ-6-S1` match,
/// while `PZ-13` and `PZ1-3` stay apart.
fn point_key(name: &str) -> Vec<String> {
    strip_accents(name)
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(str::to_string)
        .collect()
}

fn notes(data: &StabilityData, baseline_found: bool, has_previous: bool) -> ProfileBlock {
    let mut rows = vec![vec![
        "Criterio de alerta: diferencia horizontal o vertical mayor a 20 mm.".to_string(),
    ]];
    if !has_previous {
        rows.push(vec![
            "Tablas 5 y 6: pendientes; falta el trimestre anterior de piezómetros.".to_string(),
        ]);
    }
    if data.inclinometers.is_empty() {
        rows.push(vec![
            "Tabla 7: pendiente; faltan los inclinómetros.".to_string()
        ]);
    }
    if !baseline_found && !data.mesh.is_empty() {
        rows.push(vec![
            "No se encontró una campaña marcada como línea base; se usó la primera.".to_string(),
        ]);
    }
    if data.mesh.is_empty() {
        rows.push(vec!["No se encontró la malla topográfica.".to_string()]);
    }
    if data.piezometers.is_empty() {
        rows.push(vec!["No se encontraron piezómetros.".to_string()]);
    }
    if !data.invalid_dates.is_empty() {
        let values = data
            .invalid_dates
            .iter()
            .map(|date| format!("«{date}»"))
            .collect::<Vec<_>>()
            .join(", ");
        let count = data.invalid_dates.len();
        rows.push(vec![if count == 1 {
            format!(
                "1 fecha de piezómetro no se pudo interpretar y quedó fuera de las tablas 4–6: {values}."
            )
        } else {
            format!(
                "{count} fechas de piezómetro no se pudieron interpretar y quedaron fuera de las tablas 4–6: {values}."
            )
        }]);
    }
    rows.push(vec![
        "Las tablas 3A–3C usan la diferencia semanal máxima de cada mes.".to_string(),
    ]);
    rows.push(vec![
        "Los puntos sin lectura en alguna de las campañas comparadas aparecen marcados como «Sin lectura».".to_string(),
    ]);
    let mut block = plain_block(
        "Pendientes y notas".to_string(),
        vec!["Nota".to_string()],
        rows,
    );
    block.centered = false;
    block
}

struct Delta {
    north: Option<f64>,
    east: Option<f64>,
    cota: Option<f64>,
    horizontal: Option<f64>,
    alert: bool,
}

impl Delta {
    fn new(before: &Reading, after: &Reading) -> Self {
        let north = difference(before.north, after.north);
        let east = difference(before.east, after.east);
        let cota = difference(before.cota, after.cota);
        let horizontal = match (north, east) {
            (Some(north), Some(east)) => Some((north * north + east * east).sqrt()),
            _ => None,
        };
        let alert = horizontal.is_some_and(|value| value > ALERT_MM + 1e-6)
            || cota.is_some_and(|value| value.abs() > ALERT_MM + 1e-6);
        Self {
            north,
            east,
            cota,
            horizontal,
            alert,
        }
    }

    fn magnitude(&self) -> f64 {
        [self.horizontal, self.cota, self.north, self.east]
            .into_iter()
            .flatten()
            .map(f64::abs)
            .fold(0.0, f64::max)
    }
}

fn difference(before: Option<f64>, after: Option<f64>) -> Option<f64> {
    Some((after? - before?) * 1000.0)
}

fn fmt_reading(value: Option<f64>) -> String {
    value.map(fmt).unwrap_or_default()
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
        centered: true,
        dedup_key: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::GroupEntry;

    const HEADER: [&str; 15] = [
        "Tipo",
        "Clave",
        "Punto",
        "Vaso",
        "Campaña",
        "Nombre",
        "Norte",
        "Este",
        "Cota",
        "Presión",
        "Fecha",
        "Profundidad (m)",
        "Mov. Norte (mm)",
        "Mov. Este (mm)",
        "Mov. Resultante (mm)",
    ];

    fn piezometer_group(readings: &[(&str, &str, &str)]) -> TableGroup {
        TableGroup {
            signature: Vec::new(),
            header: HEADER.iter().map(|cell| cell.to_string()).collect(),
            metadata_keys: Vec::new(),
            is_result: true,
            entries: readings
                .iter()
                .map(|(name, date, pressure)| GroupEntry {
                    metadata: Vec::new(),
                    row: vec![
                        "Piezómetro".to_string(),
                        name.to_string(),
                        name.to_string(),
                        String::new(),
                        date.to_string(),
                        name.to_string(),
                        String::new(),
                        String::new(),
                        "44,4".to_string(),
                        pressure.to_string(),
                        date.to_string(),
                        String::new(),
                        String::new(),
                        String::new(),
                        String::new(),
                    ],
                })
                .collect(),
        }
    }

    fn build(readings: &[(&str, &str, &str)]) -> Vec<ProfileBlock> {
        estabilidad_profile(
            &piezometer_group(readings),
            &TableConfig::default(),
            &OutputConfig::new("estabilidad", "estabilidad"),
            &ExtractionSettings::default(),
        )
    }

    fn titled<'a>(blocks: &'a [ProfileBlock], prefix: &str) -> Vec<&'a ProfileBlock> {
        blocks
            .iter()
            .filter(|block| {
                block
                    .title
                    .as_deref()
                    .is_some_and(|title| title.starts_with(prefix))
            })
            .collect()
    }

    fn mesh_entry(
        key: &str,
        point: &str,
        campaign: &str,
        north: &str,
        east: &str,
        cota: &str,
    ) -> GroupEntry {
        GroupEntry {
            metadata: vec![("Archivo".to_string(), "estabilidad.xlsx".to_string())],
            row: vec![
                "Malla".to_string(),
                key.to_string(),
                point.to_string(),
                "VASO 1".to_string(),
                campaign.to_string(),
                point.to_string(),
                north.to_string(),
                east.to_string(),
                cota.to_string(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ],
        }
    }

    fn blocks(entries: Vec<GroupEntry>) -> Vec<ProfileBlock> {
        let group = TableGroup {
            signature: vec!["estabilidad".to_string()],
            header: HEADER.iter().map(|cell| cell.to_string()).collect(),
            metadata_keys: vec!["Archivo".to_string()],
            is_result: true,
            entries,
        };
        estabilidad_profile(
            &group,
            &TableConfig::default(),
            &OutputConfig::new("estabilidad", "estabilidad"),
            &ExtractionSettings::default(),
        )
    }

    fn table<'a>(blocks: &'a [ProfileBlock], prefix: &str) -> &'a ProfileBlock {
        blocks
            .iter()
            .find(|block| {
                block
                    .title
                    .as_deref()
                    .is_some_and(|title| title.starts_with(prefix))
            })
            .unwrap_or_else(|| panic!("no {prefix}"))
    }

    #[test]
    fn point_key_keeps_distinct_instruments_apart() {
        assert_eq!(point_key("PZ-6 S1"), point_key("PZ-6-S1"));
        assert_eq!(point_key("PZ-6 S1"), vec!["pz", "6", "s1"]);
        assert_eq!(point_key("PZ-13"), vec!["pz", "13"]);
        assert_eq!(point_key("PZ1-3"), vec!["pz1", "3"]);
        assert_ne!(point_key("PZ-13"), point_key("PZ1-3"));
    }

    #[test]
    fn signed_does_not_paint_a_sign_on_a_rounded_zero() {
        assert_eq!(signed(0.001), "0");
        assert_eq!(signed(-0.001), "0");
        assert_eq!(signed(0.0), "0");
        assert_eq!(signed(0.006), "+0,01");
        assert_eq!(signed(-0.006), "-0,01");
        assert_eq!(signed(2.0 - 1.59), "+0,41");
    }

    #[test]
    fn the_previous_quarter_is_the_calendar_one_before() {
        assert_eq!(preceding_quarter((2026, 2)), (2026, 1));
        assert_eq!(preceding_quarter((2026, 4)), (2026, 3));
        assert_eq!(preceding_quarter((2026, 1)), (2025, 4));
        assert!(date_key("31/02/2026").is_none());
        assert!(date_key("15/01/2026").is_some());
    }

    #[test]
    fn table_five_skips_the_quarters_before_the_previous_one() {
        let blocks = build(&[
            ("PZ-1", "10/11/2025", "1"),
            ("PZ-1", "15/01/2026", "2"),
            ("PZ-1", "22/04/2026", "3"),
        ]);
        let table4 = titled(&blocks, "Tabla 4 —");
        assert_eq!(
            table4[0].columns,
            vec!["Piezómetro", "Cota instalación (m.s.n.m.)", "22/04/2026"]
        );
        let table5 = titled(&blocks, "Tabla 5 —");
        assert_eq!(
            table5[0].columns,
            vec!["Piezómetro", "Cota instalación (m.s.n.m.)", "15/01/2026"]
        );
        let table6 = titled(&blocks, "Tabla 6 —");
        assert_eq!(table6[0].rows[0], vec!["PZ-1", "44,4", "2", "3", "+1"]);
    }

    #[test]
    fn tables_five_and_six_stay_pending_when_a_quarter_is_missing() {
        let blocks = build(&[("PZ-1", "10/11/2025", "1"), ("PZ-1", "22/04/2026", "3")]);
        assert!(titled(&blocks, "Tabla 4 —").len() == 1);
        assert!(titled(&blocks, "Tabla 5 —").is_empty());
        assert!(titled(&blocks, "Tabla 6 —").is_empty());
        let notes = titled(&blocks, "Pendientes y notas");
        assert!(notes[0]
            .rows
            .iter()
            .any(|row| row[0].starts_with("Tablas 5 y 6")));
    }

    #[test]
    fn the_previous_quarter_may_be_in_the_previous_year() {
        let blocks = build(&[("PZ-1", "10/11/2025", "1"), ("PZ-1", "15/01/2026", "2")]);
        let table5 = titled(&blocks, "Tabla 5 —");
        assert_eq!(
            table5[0].columns,
            vec!["Piezómetro", "Cota instalación (m.s.n.m.)", "10/11/2025"]
        );
        let table6 = titled(&blocks, "Tabla 6 —");
        assert_eq!(table6[0].rows[0], vec!["PZ-1", "44,4", "1", "2", "+1"]);
    }

    #[test]
    fn table_six_uses_each_piezometers_own_latest_reading() {
        let blocks = build(&[
            ("PZ-1", "15/01/2026", "1"),
            ("PZ-1", "22/04/2026", "2"),
            ("PZ-1", "20/05/2026", "3"),
            ("PZ-2", "22/04/2026", "5"),
        ]);
        let table6 = titled(&blocks, "Tabla 6 —");
        let first = table6[0].rows.iter().find(|row| row[0] == "PZ-1").unwrap();
        assert_eq!(first[2..], ["1", "3", "+2"]);
        let second = table6[0].rows.iter().find(|row| row[0] == "PZ-2").unwrap();
        assert_eq!(second[2..], ["Sin lectura", "5", "Sin lectura"]);
    }

    #[test]
    fn campaign_order_follows_the_sheet_when_a_point_skips_one() {
        let entries = vec![
            mesh_entry("P001", "M # 1", "LBASE", "100", "200", "50"),
            mesh_entry("P001", "M # 1", "ABRIL 2", "100,010", "200", "50"),
            mesh_entry("P002", "M # 2", "LBASE", "100", "200", "50"),
            mesh_entry("P002", "M # 2", "MARZO", "100,020", "200", "50"),
            mesh_entry("P002", "M # 2", "ABRIL 2", "100,030", "200", "50"),
        ];
        let blocks = blocks(entries);
        let first = table(&blocks, "Tabla 1");
        let point = first
            .rows
            .iter()
            .find(|row| row[0] == "M # 2")
            .expect("point 2");
        assert_eq!(point[2], "20");
        let last = table(&blocks, "Tabla 2");
        let point = last
            .rows
            .iter()
            .find(|row| row[0] == "M # 1")
            .expect("point 1");
        assert_eq!(point[2], "10");
    }

    #[test]
    fn a_missing_coordinate_only_empties_its_component() {
        let entries = vec![
            mesh_entry("P001", "M # 1", "LBASE", "100", "200", ""),
            mesh_entry("P001", "M # 1", "SEMANA 1", "100,030", "200", "50"),
            mesh_entry("P002", "M # 2", "LBASE", "", "", "50"),
            mesh_entry("P002", "M # 2", "SEMANA 1", "100", "200", "50,040"),
        ];
        let blocks = blocks(entries);
        let first = table(&blocks, "Tabla 1");
        let point = first
            .rows
            .iter()
            .find(|row| row[0] == "M # 1")
            .expect("point 1 without baseline cota");
        assert_eq!(point[2], "30");
        assert_eq!(point[3], "0");
        assert_eq!(point[4], "");
        assert_eq!(point[5], "30");
        assert_eq!(point[6], "Sí");
        let point = first
            .rows
            .iter()
            .find(|row| row[0] == "M # 2")
            .expect("point 2 without baseline north and east");
        assert_eq!(point[2], "");
        assert_eq!(point[3], "");
        assert_eq!(point[4], "40");
        assert_eq!(point[5], "");
        assert_eq!(point[6], "Sí");
    }
}
