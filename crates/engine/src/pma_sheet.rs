//! Workbook of the management plan (PMA): one action per row, the card and the
//! measure merged over their actions, and one colour per card.

use std::path::Path;

use rust_xlsxwriter::{Color, Format, FormatAlign, FormatBorder, Workbook, Worksheet, XlsxError};

use crate::error::EngineError;
use crate::models::Table;

/// Width of each column and the characters that fit in one of its lines.
const COLUMNS: [(f64, usize); 3] = [(26.0, 24), (36.0, 34), (100.0, 95)];
const HEADER: [&str; 3] = ["Nombre de la ficha", "Medida de manejo", "Acciones"];
const LINE_HEIGHT: f64 = 15.0;
const MAX_ROW_HEIGHT: f64 = 409.0;

/// Dark and light shade of each card; red and yellow are left out because they
/// mean non-compliance and criteria in the other sheets.
const SHADES: [(u32, u32); 8] = [
    (0x1F_4E78, 0xDD_EBF7),
    (0x37_5623, 0xE2_EFDA),
    (0x5B_3A86, 0xEA_E2F3),
    (0x0B_6B6B, 0xD9_F2F2),
    (0x7F_4F24, 0xF4_E6D8),
    (0x2F_5597, 0xDA_E3F3),
    (0x4E_5D2E, 0xEB_F1DE),
    (0x44_546A, 0xE4_E7EC),
];

fn cell_format() -> Format {
    Format::new()
        .set_text_wrap()
        .set_indent(1)
        .set_align(FormatAlign::Left)
        .set_align(FormatAlign::Top)
        .set_border(FormatBorder::Thin)
        .set_border_color(Color::RGB(0xBF_BFBF))
}

fn text_height(text: &str, column: usize) -> f64 {
    let lines: usize = text
        .split('\n')
        .map(|part| part.chars().count().div_ceil(COLUMNS[column].1).max(1))
        .sum();
    lines as f64 * LINE_HEIGHT + 8.0
}

/// End of the run of rows starting at `start` that share the first `keys` cells.
fn run_end(rows: &[Vec<String>], start: usize, keys: usize) -> usize {
    (start..rows.len())
        .find(|&index| rows[index][..keys] != rows[start][..keys])
        .unwrap_or(rows.len())
}

/// Writes `text` over the rows `start..end` of the data, merging if needed.
fn write_span(
    worksheet: &mut Worksheet,
    column: u16,
    start: usize,
    end: usize,
    text: &str,
    format: &Format,
) -> Result<(), XlsxError> {
    let first = start as u32 + 1;
    let last = end as u32;
    if last > first {
        worksheet.merge_range(first, column, last, column, text, format)?;
    } else {
        worksheet.write_string_with_format(first, column, text, format)?;
    }
    Ok(())
}

fn write_pma_sheet(worksheet: &mut Worksheet, rows: &[Vec<String>]) -> Result<(), XlsxError> {
    let header = cell_format()
        .set_bold()
        .set_font_color(Color::White)
        .set_background_color(Color::RGB(SHADES[0].0));
    worksheet.set_row_height(0, 30)?;
    for (index, (width, _)) in COLUMNS.iter().enumerate() {
        worksheet.set_column_width(index as u16, *width)?;
        worksheet.write_string_with_format(0, index as u16, HEADER[index], &header)?;
    }

    let mut heights: Vec<f64> = rows.iter().map(|row| text_height(&row[2], 2)).collect();
    let body = cell_format();
    let mut start = 0;
    let mut card = 0;
    while start < rows.len() {
        let end = run_end(rows, start, 1);
        let (dark, light) = SHADES[card % SHADES.len()];
        let title = cell_format()
            .set_bold()
            .set_font_color(Color::White)
            .set_background_color(Color::RGB(dark));
        let measure_format = cell_format()
            .set_bold()
            .set_background_color(Color::RGB(light));
        write_span(worksheet, 0, start, end, &rows[start][0], &title)?;
        let mut at = start;
        while at < end {
            let next = run_end(rows, at, 2).min(end);
            write_span(worksheet, 1, at, next, &rows[at][1], &measure_format)?;
            // A long measure name over few short actions needs more room.
            let missing = text_height(&rows[at][1], 1) - heights[at..next].iter().sum::<f64>();
            if missing > 0.0 {
                heights[next - 1] += missing;
            }
            at = next;
        }
        start = end;
        card += 1;
    }
    for (index, row) in rows.iter().enumerate() {
        let at = index as u32 + 1;
        worksheet.set_row_height(at, heights[index].min(MAX_ROW_HEIGHT))?;
        worksheet.write_string_with_format(at, 2, &row[2], &body)?;
    }
    worksheet.set_freeze_panes(1, 0)?;
    Ok(())
}

/// The three columns of the sheet from rows holding the code, the card, the
/// measure and the action.
fn sheet_rows(rows: &[Vec<String>]) -> Vec<Vec<String>> {
    rows.iter()
        .map(|row| {
            let cell = |index: usize| row.get(index).cloned().unwrap_or_default();
            vec![format!("{} · {}", cell(0), cell(1)), cell(2), cell(3)]
        })
        .collect()
}

/// Writes the cards read by `extract_pma_docx` to a workbook of their own.
pub fn write_pma_workbook(table: &Table, output: &Path) -> Result<(), EngineError> {
    let excel = |e: XlsxError| EngineError::Excel(e.to_string());
    let mut workbook = Workbook::new();
    let worksheet = workbook.add_worksheet();
    worksheet.set_name("PMA").map_err(excel)?;
    write_pma_sheet(worksheet, &sheet_rows(&table.rows)).map_err(excel)?;
    workbook.save(output).map_err(excel)
}
