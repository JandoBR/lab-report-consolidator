//! Stability annexes (`.xlsx`): topographic mesh, piezometers and inclinometers.
//!
//! The workbook is not a PDF report: the mesh is a wide sheet with one block
//! per campaign, the piezometers are another sheet and the inclinometers are
//! KLION exports (one sheet per survey). All of them are flattened to one long
//! table so the rest of the pipeline (grouping, profile, Excel) works the same
//! way as with the PDFs.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use calamine::{open_workbook_auto, Data, DataType, Range, Reader, Sheets, Xlsx};
use chrono::{Datelike, NaiveDate};

use crate::error::EngineError;
use crate::models::{collapse, normalize_text, Table};

/// Rows after the last text cell whose non-text cells are still kept. The real
/// annex fills a coordinate column down to the last Excel row, so cells far
/// from any label are skipped instead of stored; a later label resumes it.
const MESH_GAP_ROWS: usize = 200;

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

/// One depth of an inclinometer survey.
#[derive(Debug)]
struct InclinometerReading {
    point: String,
    date: String,
    depth: String,
    north: String,
    east: String,
    resultant: String,
}

/// Reads a stability workbook and returns its flattened table. An `.xlsx` that
/// does not have a mesh, a piezometer sheet or a KLION inclinometer sheet
/// returns no tables.
pub fn extract_stability(path: &Path) -> Result<Vec<Table>, EngineError> {
    let mut workbook =
        open_workbook_auto(path).map_err(|error| EngineError::Source(error.to_string()))?;
    let names = workbook.sheet_names().to_vec();
    let mesh = find_sheet(&names, &["malla"]);
    let mut piezo = find_sheet(&names, &["piezometro"]);

    let mut mesh_readings = Vec::new();
    if let Some(name) = &mesh {
        let rows = mesh_rows(&mut workbook, name)?;
        mesh_readings = parse_mesh(&rows);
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
    if let Some(name) = piezo.as_deref() {
        let range = workbook
            .worksheet_range(name)
            .map_err(|error| EngineError::Source(error.to_string()))?;
        piezo_readings = parse_piezometers(&range);
    }
    // KLION exports are recognised by their content: one sheet per survey, no
    // mesh and no piezometer sheet.
    let mut inclinometer_readings = Vec::new();
    for name in &names {
        if mesh.as_deref() == Some(name.as_str()) || piezo.as_deref() == Some(name.as_str()) {
            continue;
        }
        let Ok(range) = workbook.worksheet_range(name) else {
            continue;
        };
        if let Some(readings) = parse_inclinometer(&range, name)? {
            inclinometer_readings.extend(readings);
        }
    }
    if mesh_readings.is_empty() && piezo_readings.is_empty() && inclinometer_readings.is_empty() {
        return Ok(Vec::new());
    }

    let source = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut rows = Vec::with_capacity(
        mesh_readings.len() + piezo_readings.len() + inclinometer_readings.len(),
    );
    for reading in &mesh_readings {
        let mut row = vec![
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
        ];
        row.extend(vec![String::new(); 4]);
        rows.push(row);
    }
    for reading in &piezo_readings {
        let mut row = vec![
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
        ];
        row.extend(vec![String::new(); 4]);
        rows.push(row);
    }
    for reading in &inclinometer_readings {
        rows.push(vec![
            "Inclinómetro".to_string(),
            reading.point.clone(),
            reading.point.clone(),
            String::new(),
            reading.date.clone(),
            reading.point.clone(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            reading.date.clone(),
            reading.depth.clone(),
            reading.north.clone(),
            reading.east.clone(),
            reading.resultant.clone(),
        ]);
    }

    let mut parts = Vec::new();
    if !mesh_readings.is_empty() {
        parts.push("malla topográfica");
    }
    if !piezo_readings.is_empty() {
        parts.push("piezómetros");
    }
    if !inclinometer_readings.is_empty() {
        parts.push("inclinómetros");
    }
    let title = format!("Estabilidad ({})", parts.join(" y "));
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
            "Profundidad (m)".to_string(),
            "Mov. Norte (mm)".to_string(),
            "Mov. Este (mm)".to_string(),
            "Mov. Resultante (mm)".to_string(),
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

/// Reads the mesh sheet row by row so the inflated sheet range (the annex
/// reaches the last Excel row) is never materialised as a dense matrix.
fn mesh_rows(
    workbook: &mut Sheets<BufReader<File>>,
    name: &str,
) -> Result<Vec<Vec<Data>>, EngineError> {
    match workbook {
        Sheets::Xlsx(xlsx) => stream_rows(xlsx, name),
        other => {
            let range = other
                .worksheet_range(name)
                .map_err(|error| EngineError::Source(error.to_string()))?;
            Ok(range.rows().map(<[Data]>::to_vec).collect())
        }
    }
}

fn stream_rows(
    xlsx: &mut Xlsx<BufReader<File>>,
    name: &str,
) -> Result<Vec<Vec<Data>>, EngineError> {
    let mut cells = xlsx
        .worksheet_cells_reader(name)
        .map_err(|error| EngineError::Source(error.to_string()))?;
    let mut rows: Vec<Vec<Data>> = Vec::new();
    let mut last_text: Option<usize> = None;
    while let Some(cell) = cells
        .next_cell()
        .map_err(|error| EngineError::Source(error.to_string()))?
    {
        let (row, column) = cell.get_position();
        let (row, column) = (row as usize, column as usize);
        let value = Data::from(cell.get_value().clone());
        if matches!(value, Data::String(_)) {
            last_text = Some(row);
        } else if last_text.is_some_and(|last| row > last + MESH_GAP_ROWS) {
            continue;
        }
        if value.is_empty() {
            continue;
        }
        if rows.len() <= row {
            rows.resize(row + 1, Vec::new());
        }
        let target = &mut rows[row];
        if target.len() <= column {
            target.resize(column + 1, Data::Empty);
        }
        target[column] = value;
    }
    Ok(rows)
}

fn parse_mesh(rows: &[Vec<Data>]) -> Vec<MeshReading> {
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
        let header = &rows[header_index];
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

/// Parses a KLION inclinometer export. Returns `None` when the sheet is not a
/// KLION report; once it is, a missing point, date or results block is an error
/// instead of an empty table.
fn parse_inclinometer(
    range: &Range<Data>,
    sheet: &str,
) -> Result<Option<Vec<InclinometerReading>>, EngineError> {
    let rows: Vec<&[Data]> = range.rows().take(2000).collect();
    let is_klion = rows.iter().take(25).any(|row| {
        row.iter().any(|cell| {
            let text = cell_text(cell);
            text.contains("KLION") || text.contains("Inclinometer survey of")
        })
    });
    if !is_klion {
        return Ok(None);
    }
    let mut point = String::new();
    let mut date = String::new();
    for row in rows.iter().take(25) {
        for cell in row.iter() {
            let text = collapse(&cell_text(cell));
            let Some((label, value)) = text.split_once(':') else {
                continue;
            };
            let label = normalize_text(label, true);
            if label == "nombre" && point.is_empty() {
                point = collapse(value);
            } else if label == "fecha/hora" && date.is_empty() {
                date = survey_date(value).unwrap_or_default();
            }
        }
    }
    if date.is_empty() {
        for row in rows.iter().take(25) {
            for cell in row.iter() {
                let text = collapse(&cell_text(cell));
                if let Some(rest) = text.strip_prefix("Inclinometer survey of") {
                    if let Some(found) = survey_date(rest) {
                        date = found;
                        break;
                    }
                }
            }
            if !date.is_empty() {
                break;
            }
        }
    }
    if point.is_empty() {
        return Err(EngineError::Source(format!(
            "no se encontró el nombre del punto en el sondeo del inclinómetro (hoja «{sheet}»)"
        )));
    }
    if date.is_empty() {
        return Err(EngineError::Source(format!(
            "no se encontró la fecha del sondeo del inclinómetro (hoja «{sheet}»)"
        )));
    }
    let Some(header_index) = rows.iter().position(|row| {
        let cells: Vec<String> = row
            .iter()
            .map(|cell| normalize_text(&cell_text(cell), true))
            .collect();
        cells.iter().any(|cell| cell.contains("profundidad"))
            && cells.iter().any(|cell| cell.contains("norte"))
    }) else {
        return Err(EngineError::Source(format!(
            "no se encontró el bloque de resultados del sondeo del inclinómetro (hoja «{sheet}»)"
        )));
    };
    let header = rows[header_index];
    let column = |needle: &str| {
        header
            .iter()
            .position(|cell| normalize_text(&cell_text(cell), true).contains(needle))
    };
    let (Some(depth_column), Some(north_column), Some(east_column), Some(resultant_column)) = (
        column("profundidad"),
        column("norte"),
        column("este"),
        column("resultant"),
    ) else {
        return Err(EngineError::Source(format!(
            "no se encontraron las columnas del bloque de resultados del inclinómetro (hoja «{sheet}»)"
        )));
    };
    let mut out = Vec::new();
    for row in rows.iter().skip(header_index + 1) {
        let depth = row.get(depth_column).map(number_text).unwrap_or_default();
        if numeric(&depth).is_none() {
            break;
        }
        out.push(InclinometerReading {
            point: point.clone(),
            date: date.clone(),
            depth,
            north: row.get(north_column).map(number_text).unwrap_or_default(),
            east: row.get(east_column).map(number_text).unwrap_or_default(),
            resultant: row
                .get(resultant_column)
                .map(number_text)
                .unwrap_or_default(),
        });
    }
    Ok(Some(out))
}

fn numeric(text: &str) -> Option<f64> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    text.replace('.', "").replace(',', ".").parse().ok()
}

/// Takes the `dd/mm/yyyy` date out of a KLION line
/// (`14/01/2026 10:43:18 a. m.`), zero-padded and validated.
fn survey_date(text: &str) -> Option<String> {
    text.split_whitespace().find_map(|token| {
        if !token.contains('/') {
            return None;
        }
        let token = token.trim_matches(|c: char| !c.is_ascii_digit() && c != '/');
        date_text(token)
    })
}

/// `dd/mm/yyyy`, `d/m/yyyy` or ISO `yyyy-mm-dd[Thh:mm…]` → `dd/mm/yyyy`.
fn date_text(text: &str) -> Option<String> {
    parse_text_date(text).or_else(|| parse_iso_date(text))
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
    match cell {
        Data::DateTimeIso(value) => {
            Some(parse_iso_date(value).unwrap_or_else(|| value.trim().to_string()))
        }
        Data::String(value) => {
            let text = value.trim();
            if text.is_empty() {
                return None;
            }
            // A date written as text is read day first and normalised; when it
            // looks like a date but is not one, the raw value is kept so the
            // profile can report it.
            let looks_like_date = text.contains(['/', '-']);
            looks_like_date.then(|| parse_text_date(text).unwrap_or_else(|| text.to_string()))
        }
        _ => {
            let value = cell.as_datetime()?;
            Some(format_date(value.year(), value.month(), value.day()))
        }
    }
}

/// Parses a text date written day first (`22/04/2026`, `22-04-2026`,
/// `5/6/26`), as the annexes do.
fn parse_text_date(value: &str) -> Option<String> {
    let parts: Vec<&str> = value.trim().split(['/', '-']).map(str::trim).collect();
    if parts.len() != 3 {
        return None;
    }
    let first: i32 = parts[0].parse().ok()?;
    let second: i32 = parts[1].parse().ok()?;
    let third: i32 = parts[2].parse().ok()?;
    let (day, month, year) = if parts[0].len() == 4 {
        (third, second, first)
    } else {
        (
            first,
            second,
            if third < 100 { third + 2000 } else { third },
        )
    };
    let date = NaiveDate::from_ymd_opt(year, month as u32, day as u32)?;
    Some(format_date(date.year(), date.month(), date.day()))
}

fn parse_iso_date(value: &str) -> Option<String> {
    let date = value.trim().split(['T', ' ']).next()?;
    let date = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    Some(format_date(date.year(), date.month(), date.day()))
}

fn format_date(year: i32, month: u32, day: u32) -> String {
    format!("{day:02}/{month:02}/{year}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use calamine::Cell;

    fn sheet(rows: &[(u32, &[&str])]) -> Range<Data> {
        let height = rows.iter().map(|(row, _)| row + 1).max().unwrap_or(1);
        let width = rows
            .iter()
            .map(|(_, cells)| cells.len() as u32)
            .max()
            .unwrap_or(1);
        let mut range = Range::new((0, 0), (height - 1, width - 1));
        for (row, cells) in rows {
            for (column, value) in cells.iter().enumerate() {
                range.set_value((*row, column as u32), Data::String((*value).to_string()));
            }
        }
        range
    }

    #[test]
    fn a_klion_sheet_without_identity_or_date_is_a_source_error() {
        let no_point = sheet(&[
            (0, &["KLION Report"]),
            (17, &["Inclinometer survey of 14/01/2026 10:43 a. m."]),
        ]);
        let error = parse_inclinometer(&no_point, "Table 1").unwrap_err();
        assert!(error.to_string().contains("nombre del punto"), "{error}");

        let no_date = sheet(&[
            (0, &["KLION Report"]),
            (2, &["Nombre: ICP 99"]),
            (5, &["Resultados"]),
        ]);
        let error = parse_inclinometer(&no_date, "Table 1").unwrap_err();
        assert!(error.to_string().contains("fecha del sondeo"), "{error}");

        let no_results = sheet(&[
            (0, &["KLION Report"]),
            (2, &["Nombre: ICP 99"]),
            (17, &["Inclinometer survey of 14/01/2026 10:43 a. m."]),
        ]);
        let error = parse_inclinometer(&no_results, "Table 1").unwrap_err();
        assert!(
            error.to_string().contains("bloque de resultados"),
            "{error}"
        );
    }

    #[test]
    fn a_non_klion_sheet_is_not_an_inclinometer() {
        let range = sheet(&[(0, &["Informe de laboratorio"])]);
        assert!(parse_inclinometer(&range, "Hoja1").unwrap().is_none());
    }

    #[test]
    fn text_and_unreadable_dates_are_kept_as_readings() {
        let range = sheet(&[
            (0, &["", "PIEZÓMETROS ELÉCTRICOS"]),
            (
                1,
                &[
                    "",
                    "PIEZOMETRO",
                    "Cota instalación (m.s.n.m.)",
                    "PRESION (m.c.a.)",
                ],
            ),
            (2, &["", "", "", "", "15/01/2026", "31/02/2026"]),
            (3, &["", "PZ-1", "44,4", "13,6", "1,43", "2,00"]),
        ]);
        let readings = parse_piezometers(&range);
        assert_eq!(readings.len(), 2);
        assert_eq!(readings[0].date, "15/01/2026");
        assert_eq!(readings[0].pressure, "1,43");
        assert_eq!(readings[1].date, "31/02/2026");
        assert_eq!(readings[1].pressure, "2,00");
        assert_eq!(
            date_text("2026-05-20T10:00:00"),
            Some("20/05/2026".to_string())
        );
        assert!(date_text("31/02/2026").is_none());
    }

    #[test]
    fn a_mesh_section_far_below_the_previous_one_is_still_read() {
        let path = std::env::temp_dir().join(format!("stability-gap-{}.xlsx", std::process::id()));
        let mut workbook = rust_xlsxwriter::Workbook::new();
        let sheet = workbook.add_worksheet().set_name("MALLA").unwrap();
        for (top, label) in [
            (0u32, "MONITOREO LBASE 2024"),
            (600, "MONITOREO ABRIL SEMANA 1"),
        ] {
            sheet.write_string(top, 0, label).unwrap();
            for (offset, header) in ["PUNTO", "NORTE", "ESTE", "COTA"].iter().enumerate() {
                sheet.write_string(top + 1, offset as u16, *header).unwrap();
            }
            sheet.write_string(top + 2, 0, "M # 1").unwrap();
            sheet.write_number(top + 2, 1, 100.0).unwrap();
            sheet.write_number(top + 2, 2, 200.0).unwrap();
            sheet.write_number(top + 2, 3, 50.0).unwrap();
        }
        for row in 3..600 {
            sheet.write_number(row, 3, 0.0).unwrap();
        }
        workbook.save(&path).unwrap();
        let tables = extract_stability(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let text = format!("{tables:?}");
        assert!(text.contains("LBASE"), "{text}");
        assert!(text.contains("ABRIL SEMANA 1"), "{text}");
    }

    #[test]
    fn text_dates_are_read_day_first() {
        let date = |value: &str| cell_date(&Data::String(value.to_string()));
        assert_eq!(date("22/04/2026").as_deref(), Some("22/04/2026"));
        assert_eq!(date("5/6/26").as_deref(), Some("05/06/2026"));
        assert_eq!(date("22-04-2026").as_deref(), Some("22/04/2026"));
        assert_eq!(date("2026-04-22").as_deref(), Some("22/04/2026"));
        assert_eq!(date("no es fecha"), None);
        assert_eq!(
            cell_date(&Data::DateTimeIso("2026-04-22T00:00:00".to_string())).as_deref(),
            Some("22/04/2026")
        );
    }

    #[test]
    fn piezometers_accept_text_dates() {
        let range = Range::from_sparse(vec![
            Cell::new((0, 0), Data::String("PIEZOMETRO".to_string())),
            Cell::new((0, 1), Data::String("PRESION (m.c.a.)".to_string())),
            Cell::new((1, 1), Data::String("22/04/2026".to_string())),
            Cell::new((1, 2), Data::String("20-05-26".to_string())),
            Cell::new((2, 0), Data::String("PZ-1".to_string())),
            Cell::new((2, 1), Data::Float(1.43)),
            Cell::new((2, 2), Data::Float(1.59)),
        ]);
        let readings = parse_piezometers(&range);
        assert_eq!(readings.len(), 2);
        assert_eq!(readings[0].date, "22/04/2026");
        assert_eq!(readings[0].pressure, "1,43");
        assert_eq!(readings[1].date, "20/05/2026");
        assert_eq!(readings[1].pressure, "1,59");
    }
}
