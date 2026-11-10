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
    let mut dates = Vec::new();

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
        "Los puntos sin lectura en alguna de las campañas comparadas no aparecen en la tabla."
            .to_string(),
    ]);
    plain_block(
        "Pendientes y notas".to_string(),
        vec!["Nota".to_string()],
        rows,
    )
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
        dedup_key: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::GroupEntry;

    const HEADER: [&str; 11] = [
        "Tipo", "Clave", "Punto", "Vaso", "Campaña", "Nombre", "Norte", "Este", "Cota", "Presión",
        "Fecha",
    ];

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
