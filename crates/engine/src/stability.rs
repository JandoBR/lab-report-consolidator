//! Stability annexes (`.xlsx`): topographic mesh and piezometer readings.
//!
//! The workbook is not a PDF report: the mesh is a wide sheet with one block
//! per campaign, and the piezometers are another sheet. Both are flattened to
//! one long table so the rest of the pipeline (grouping, profile, Excel) works
//! the same way as with the PDFs.

use std::path::Path;

use calamine::{open_workbook_auto, Data, DataType, Range, Reader};

use crate::error::EngineError;
use crate::models::{collapse, normalize_text, Table};

/// One reading of a mesh point in one campaign.
struct MeshReading {
    key: String,
    point: String,
    vaso: String,
    campaign: String,
    name: String,
    north: String,
    east: String,
    cota: String,
}

/// One pressure reading of a piezometer on one date.
struct PiezoReading {
    name: String,
    cota: String,
    date: String,
    pressure: String,
}

/// Reads a stability workbook and returns its flattened table. An `.xlsx` that
/// does not have a mesh or a piezometer sheet returns no tables.
pub fn extract_stability(path: &Path) -> Result<Vec<Table>, EngineError> {
    let mut workbook =
        open_workbook_auto(path).map_err(|error| EngineError::Source(error.to_string()))?;
    let names = workbook.sheet_names().to_vec();
    let mesh = find_sheet(&names, &["malla"]);
    let mut piezo = find_sheet(&names, &["piezometro"]);

    let mut mesh_readings = Vec::new();
    if let Some(name) = &mesh {
        let range = workbook
            .worksheet_range(name)
            .map_err(|error| EngineError::Source(error.to_string()))?;
        mesh_readings = parse_mesh(&range);
    }
    // Some workbooks name the piezometer sheet `Hoja1`; fall back to the
    // headers when the name does not say it.
    if piezo.is_none() {
        for name in &names {
            if mesh.as_deref() == Some(name.as_str()) {
                continue;
            }
            let Ok(range) = workbook.worksheet_range(name) else {
                continue;
            };
            let matches = range.rows().take(12).any(|row| {
                let cells: Vec<String> = row
                    .iter()
                    .map(|cell| normalize_text(&cell_text(cell), true))
                    .collect();
                cells.iter().any(|cell| cell == "piezometro")
                    && cells.iter().any(|cell| cell.contains("presion"))
            });
            if matches {
                piezo = Some(name.clone());
                break;
            }
        }
    }
    let mut piezo_readings = Vec::new();
    if let Some(name) = piezo {
        let range = workbook
            .worksheet_range(&name)
            .map_err(|error| EngineError::Source(error.to_string()))?;
        piezo_readings = parse_piezometers(&range);
    }
    if mesh_readings.is_empty() && piezo_readings.is_empty() {
        return Ok(Vec::new());
    }

    let source = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut rows = Vec::with_capacity(mesh_readings.len() + piezo_readings.len());
    for reading in &mesh_readings {
        rows.push(vec![
            "Malla".to_string(),
            reading.key.clone(),
            reading.point.clone(),
            reading.vaso.clone(),
            reading.campaign.clone(),
            reading.name.clone(),
            reading.north.clone(),
            reading.east.clone(),
            reading.cota.clone(),
            String::new(),
            String::new(),
        ]);
    }
    for reading in &piezo_readings {
        rows.push(vec![
            "Piezómetro".to_string(),
            reading.name.clone(),
            reading.name.clone(),
            String::new(),
            reading.date.clone(),
            reading.name.clone(),
            String::new(),
            String::new(),
            reading.cota.clone(),
            reading.pressure.clone(),
            reading.date.clone(),
        ]);
    }

    let title = if mesh_readings.is_empty() {
        "Estabilidad (piezómetros)"
    } else if piezo_readings.is_empty() {
        "Estabilidad (malla topográfica)"
    } else {
        "Estabilidad (malla topográfica y piezómetros)"
    };
    Ok(vec![Table {
        source,
        page: 1,
        pages_end: 1,
        header: vec![
            "Tipo".to_string(),
            "Clave".to_string(),
            "Punto".to_string(),
            "Vaso".to_string(),
            "Campaña".to_string(),
            "Nombre".to_string(),
            "Norte".to_string(),
            "Este".to_string(),
            "Cota".to_string(),
            "Presión".to_string(),
            "Fecha".to_string(),
        ],
        rows,
        metadata: vec![
            ("Referencia Cliente".to_string(), "Estabilidad".to_string()),
            ("_tabla".to_string(), title.to_string()),
        ],
        is_result: true,
        title: title.to_string(),
    }])
}

fn find_sheet(names: &[String], needles: &[&str]) -> Option<String> {
    names.iter().find_map(|name| {
        let normalized = normalize_text(name, true);
        needles
            .iter()
            .any(|needle| normalized.contains(needle))
            .then(|| name.clone())
    })
}

fn parse_mesh(range: &Range<Data>) -> Vec<MeshReading> {
    let rows: Vec<&[Data]> = range.rows().take(2000).collect();
    let titles: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| {
            row.iter()
                .any(|cell| normalize_text(&cell_text(cell), true).contains("monitoreo"))
        })
        .map(|(index, _)| index)
        .collect();
    let mut out = Vec::new();
    for (section, &title) in titles.iter().enumerate() {
        let end = titles.get(section + 1).copied().unwrap_or(rows.len());
        let Some(header_index) = (title + 1..end).find(|&index| {
            rows[index]
                .iter()
                .any(|cell| normalize_text(&cell_text(cell), true) == "punto")
        }) else {
            continue;
        };
        let header = rows[header_index];
        let starts: Vec<usize> = header
            .iter()
            .enumerate()
            .filter(|(_, cell)| normalize_text(&cell_text(cell), true) == "punto")
            .map(|(index, _)| index)
            .collect();
        if starts.is_empty() {
            continue;
        }
        let campaigns: Vec<String> = starts
            .iter()
            .enumerate()
            .map(|(index, &column)| {
                let label = rows[title].get(column).map(cell_text).unwrap_or_default();
                campaign_label(&label, index)
            })
            .collect();
        let mut vasos = vec![String::new(); starts.len()];
        for row in rows.iter().take(header_index).skip(title) {
            update_vasos(row, &starts, &mut vasos);
        }
        let mut point_index = 0usize;
        for row in rows.iter().take(end).skip(header_index + 1) {
            update_vasos(row, &starts, &mut vasos);
            let mut found = Vec::new();
            for (campaign, &start) in starts.iter().enumerate() {
                let Some(point) = row.get(start).map(cell_text) else {
                    continue;
                };
                let point = collapse(&point);
                if !is_mesh_point(&point) {
                    continue;
                }
                let values = (
                    row.get(start + 1).map(number_text).unwrap_or_default(),
                    row.get(start + 2).map(number_text).unwrap_or_default(),
                    row.get(start + 3).map(number_text).unwrap_or_default(),
                );
                if values.0.is_empty() && values.1.is_empty() && values.2.is_empty() {
                    continue;
                }
                found.push((campaign, point, values));
            }
            if found.is_empty() {
                continue;
            }
            point_index += 1;
            let key = format!("P{point_index:03}");
            for (campaign, name, (north, east, cota)) in found {
                out.push(MeshReading {
                    key: key.clone(),
                    point: String::new(),
                    vaso: vasos[campaign].clone(),
                    campaign: campaigns[campaign].clone(),
                    name,
                    north,
                    east,
                    cota,
                });
            }
        }
    }
    // The same row of the sheet is the same point across the monthly sections.
    // The last section gives the current name; use it as the display name.
    let mut names: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    for reading in &out {
        names.insert(reading.key.clone(), reading.name.clone());
    }
    for reading in &mut out {
        if let Some(name) = names.get(&reading.key) {
            reading.point = name.clone();
        }
    }
    out
}

fn parse_piezometers(range: &Range<Data>) -> Vec<PiezoReading> {
    let rows: Vec<&[Data]> = range.rows().collect();
    let Some(header_index) = rows.iter().position(|row| {
        let normalized: Vec<String> = row
            .iter()
            .map(|cell| normalize_text(&cell_text(cell), true))
            .collect();
        normalized.iter().any(|cell| cell == "piezometro")
            && normalized.iter().any(|cell| cell.contains("presion"))
    }) else {
        return Vec::new();
    };
    let header = rows[header_index];
    let name_column = header
        .iter()
        .position(|cell| normalize_text(&cell_text(cell), true).contains("piezometro"));
    let Some(name_column) = name_column else {
        return Vec::new();
    };
    let cota_column = header.iter().position(|cell| {
        let text = normalize_text(&cell_text(cell), true);
        text.contains("cota") && text.contains("instalacion")
    });
    let date_row = rows.get(header_index + 1).copied().unwrap_or_default();
    let dates: Vec<(usize, String)> = date_row
        .iter()
        .enumerate()
        .filter_map(|(column, cell)| cell_date(cell).map(|date| (column, date)))
        .collect();
    if dates.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for row in rows.iter().skip(header_index + 2) {
        let name = row.get(name_column).map(cell_text).unwrap_or_default();
        let name = collapse(&name);
        if name.is_empty() || !is_piezo_name(&name) {
            continue;
        }
        let cota = cota_column
            .and_then(|column| row.get(column))
            .map(number_text)
            .unwrap_or_default();
        for (column, date) in &dates {
            let pressure = row.get(*column).map(number_text).unwrap_or_default();
            if !pressure.is_empty() {
                out.push(PiezoReading {
                    name: name.clone(),
                    cota: cota.clone(),
                    date: date.clone(),
                    pressure,
                });
            }
        }
    }
    out
}

fn update_vasos(row: &[Data], starts: &[usize], vasos: &mut [String]) {
    for (index, cell) in row.iter().enumerate() {
        let text = cell_text(cell);
        if text.to_uppercase().starts_with("VASO") {
            if let Some(campaign) = starts.iter().rposition(|&start| start <= index) {
                vasos[campaign] = collapse(&text);
            }
        }
    }
}

fn campaign_label(label: &str, index: usize) -> String {
    let label = collapse(label);
    let label = label
        .trim_start_matches(|c: char| c.is_whitespace())
        .to_string();
    let label = label
        .strip_prefix("MONITOREO")
        .map(str::trim)
        .unwrap_or(&label)
        .to_string();
    if label.is_empty() {
        format!("Campaña {}", index + 1)
    } else {
        label
    }
}

fn is_mesh_point(value: &str) -> bool {
    let value = normalize_text(value, true);
    value.starts_with("m #") || value.starts_with("m#")
}

fn is_piezo_name(value: &str) -> bool {
    let value = normalize_text(value, true);
    value.starts_with("pz") || value.contains("piezometro")
}

fn cell_text(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::String(value) => value.trim().to_string(),
        Data::DateTime(_) => cell_date(cell).unwrap_or_default(),
        Data::Float(value) => value.to_string().replace('.', ","),
        other => other.to_string().trim().to_string(),
    }
}

fn number_text(cell: &Data) -> String {
    let text = cell_text(cell);
    if !text.contains(',') && text.matches('.').count() == 1 && text.parse::<f64>().is_ok() {
        text.replace('.', ",")
    } else {
        text
    }
}

fn cell_date(cell: &Data) -> Option<String> {
    if let Data::DateTimeIso(value) = cell {
        return Some(value.clone());
    }
    let value = cell.as_datetime()?;
    Some(format!(
        "{:02}/{:02}/{}",
        chrono::Datelike::day(&value),
        chrono::Datelike::month(&value),
        chrono::Datelike::year(&value)
    ))
}
