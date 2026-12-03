//! `estabilidad` profile: topographic mesh and piezometer annexes.
//!
//! Only the tables the current annexes support are calculated: first/last
//! reading against the baseline, the monthly maximum weekly difference (3A–3C)
//! and the piezometer readings. Tables 5–7 need information that is not in the
//! workbook and are left as pending notes.

use std::collections::{BTreeMap, HashMap};

use super::limits::fmt;
use super::pivot::pivot_profile;
use super::*;
use crate::excel::maybe_number;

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
    if !data.piezometers.is_empty() {
        blocks.push(piezometer_table(&data));
    }
    blocks.push(notes(&data, baseline_found));
    blocks.retain(|block| !block.rows.is_empty() || block.title.is_some());
    blocks
}

struct MeshPoint {
    point: String,
    vaso: String,
    names: HashMap<String, String>,
    values: HashMap<String, (f64, f64, f64)>,
}

struct Piezometer {
    name: String,
    cota: String,
    values: BTreeMap<String, f64>,
}

struct StabilityData {
    campaigns: Vec<String>,
    mesh: Vec<MeshPoint>,
    piezometers: Vec<Piezometer>,
    dates: Vec<String>,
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

    let mut campaigns = Vec::new();
    let mut mesh: Vec<MeshPoint> = Vec::new();
    let mut mesh_index: HashMap<String, usize> = HashMap::new();
    let mut piezometers: Vec<Piezometer> = Vec::new();
    let mut piezo_index: HashMap<String, usize> = HashMap::new();
    let mut dates = Vec::new();

    for entry in &group.entries {
        let cell = |index: usize| entry.row.get(index).cloned().unwrap_or_default();
        let kind = cell(tipo);
        if kind == "Malla" {
            let campaign = cell(campana);
            if !campaign.is_empty() && !campaigns.contains(&campaign) {
                campaigns.push(campaign.clone());
            }
            let key = cell(clave);
            let (Some(north), Some(east), Some(height)) = (
                maybe_number(&cell(norte)),
                maybe_number(&cell(este)),
                maybe_number(&cell(cota)),
            ) else {
                continue;
            };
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
            point.values.insert(campaign, (north, east, height));
        } else if kind == "Piezómetro" {
            let name = cell(punto);
            if name.is_empty() {
                continue;
            }
            let date = cell(fecha);
            if !date.is_empty() && !dates.contains(&date) {
                dates.push(date.clone());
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
        }
    }

    if campaigns.is_empty() && piezometers.is_empty() {
        return None;
    }
    Some(StabilityData {
        campaigns,
        mesh,
        piezometers,
        dates,
    })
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
        let delta = Delta::new(*before_values, *after_values);
        let mut row = vec![
            point.point.clone(),
            point.vaso.clone(),
            fmt(delta.north),
            fmt(delta.east),
            fmt(delta.cota),
            fmt(delta.horizontal),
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
                let delta = Delta::new(*before_values, *after_values);
                let label = format!("{} → {}", data.campaigns[before], data.campaigns[after]);
                if best
                    .as_ref()
                    .map(|(_, current)| {
                        delta.horizontal.max(delta.cota.abs())
                            > current.horizontal.max(current.cota.abs())
                    })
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
                fmt(delta.north),
                fmt(delta.east),
                fmt(delta.cota),
                fmt(delta.horizontal),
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

fn piezometer_table(data: &StabilityData) -> ProfileBlock {
    let mut columns = vec![
        "Piezómetro".to_string(),
        "Cota instalación (m.s.n.m.)".to_string(),
    ];
    columns.extend(data.dates.iter().cloned());
    let mut rows = Vec::new();
    for piezometer in &data.piezometers {
        let mut row = vec![piezometer.name.clone(), piezometer.cota.clone()];
        for date in &data.dates {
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
    let mut block = plain_block(
        "Tabla 4 — lecturas de piezómetros".to_string(),
        columns,
        rows,
    );
    block.data_start = 2;
    block
}

fn notes(data: &StabilityData, baseline_found: bool) -> ProfileBlock {
    let mut rows = vec![
        vec!["Criterio de alerta: diferencia horizontal o vertical mayor a 20 mm.".to_string()],
        vec!["Tablas 5 y 6: pendientes; falta el trimestre anterior de piezómetros.".to_string()],
        vec!["Tabla 7: pendiente; faltan los inclinómetros.".to_string()],
    ];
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
    rows.push(vec![
        "Las tablas 3A–3C usan la diferencia semanal máxima de cada mes.".to_string(),
    ]);
    rows.push(vec![
        "Los puntos sin lectura en alguna de las campañas comparadas aparecen marcados como «Sin lectura».".to_string(),
    ]);
    plain_block(
        "Pendientes y notas".to_string(),
        vec!["Nota".to_string()],
        rows,
    )
}

struct Delta {
    north: f64,
    east: f64,
    cota: f64,
    horizontal: f64,
    alert: bool,
}

impl Delta {
    fn new(before: (f64, f64, f64), after: (f64, f64, f64)) -> Self {
        let north = (after.0 - before.0) * 1000.0;
        let east = (after.1 - before.1) * 1000.0;
        let cota = (after.2 - before.2) * 1000.0;
        let horizontal = (north * north + east * east).sqrt();
        Self {
            north,
            east,
            cota,
            horizontal,
            alert: horizontal > ALERT_MM + 1e-6 || cota.abs() > ALERT_MM + 1e-6,
        }
    }
}

fn plain_block(title: String, columns: Vec<String>, rows: Vec<Vec<String>>) -> ProfileBlock {
    ProfileBlock {
        title: Some(title),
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
