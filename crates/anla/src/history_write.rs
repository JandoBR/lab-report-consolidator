use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use chrono::Datelike;
use consucaribe_engine::{
    build_profile, default_limits, indices, limit_key, parse_measurement, unit_factor,
    ExtractionSettings, GroupEntry, OutputConfig, ProfileBlock, TableConfig, TableGroup,
};
use rust_xlsxwriter::{
    Color, ExcelDateTime, Format, FormatAlign, FormatBorder, Workbook, Worksheet,
};

use crate::build::{number, split_condition};
use crate::history::{HistoryRow, HistorySample, WellHistory};
use crate::schema::fold;
use crate::{date, AnlaError};

const REPORT_ROW: u32 = 2;
const DATE_ROW: u32 = 4;
const FIRST_VALUE_ROW: u32 = 6;
const FIRST_VALUE_COLUMN: u16 = 3;

/// `POZO 2` goes before `POZO 11`.
fn natural_key(name: &str) -> Vec<(String, u64)> {
    let mut key = Vec::new();
    let mut rest = fold(name);
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
        let tail = rest.split_off(start);
        let end = tail
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(tail.len());
        key.push((rest, tail[..end].parse().unwrap_or(u64::MAX)));
        rest = tail[end..].to_string();
    }
    key.push((rest, 0));
    key
}

struct Styles {
    title: Format,
    header: Format,
    header_date: Format,
    label: [Format; 2],
    value: [Format; 2],
    exceeded: Format,
    index: Format,
    result: Format,
    result_text: Format,
}

impl Styles {
    fn new() -> Self {
        let cell = |align: FormatAlign| {
            Format::new()
                .set_align(align)
                .set_align(FormatAlign::VerticalCenter)
                .set_border(FormatBorder::Thin)
                .set_border_color(Color::RGB(0xD0_D7_E5))
        };
        let banded = |align: FormatAlign| {
            let plain = cell(align);
            let band = plain.clone().set_background_color(Color::RGB(0xF3_F6_FB));
            [plain, band]
        };
        let header = cell(FormatAlign::Center)
            .set_bold()
            .set_text_wrap()
            .set_background_color(Color::RGB(0xDD_E6_F2));
        let result_text = cell(FormatAlign::Center)
            .set_bold()
            .set_background_color(Color::RGB(0xFF_E6_99));
        Self {
            title: cell(FormatAlign::Center)
                .set_bold()
                .set_font_color(Color::White)
                .set_background_color(Color::RGB(0x1F_4E_79)),
            header_date: header.clone().set_num_format("dd/mm/yyyy"),
            header,
            label: banded(FormatAlign::Left),
            value: banded(FormatAlign::Center),
            exceeded: cell(FormatAlign::Center)
                .set_bold()
                .set_font_color(Color::RGB(0x9C_00_06))
                .set_background_color(Color::RGB(0xFF_C7_CE)),
            index: cell(FormatAlign::Center).set_num_format("0.000"),
            result: result_text.clone().set_num_format("0.000"),
            result_text,
        }
    }
}

struct Column<'a> {
    quarter: u32,
    well: &'a WellHistory,
    index: usize,
}

impl Column<'_> {
    fn sample(&self) -> &HistorySample {
        &self.well.samples[self.index]
    }

    /// The cell of the first of `names` the sample has.
    fn reading(&self, names: &[&str]) -> &str {
        self.well
            .rows
            .iter()
            .filter(|row| {
                row.names.iter().any(|own| {
                    let key = limit_key(own);
                    names.iter().any(|name| limit_key(name) == key)
                })
            })
            .map(|row| row.values[self.index].as_str())
            .find(|value| !value.is_empty())
            .unwrap_or("")
    }

    fn same_well(&self, other: &Self) -> bool {
        self.quarter == other.quarter && std::ptr::eq(self.well, other.well)
    }
}

/// Runs of consecutive columns that belong together, as `(first, last)`.
fn runs(columns: &[Column], same: impl Fn(&Column, &Column) -> bool) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for i in 0..columns.len() {
        match out.last_mut() {
            Some((first, last)) if same(&columns[*first], &columns[i]) => *last = i,
            _ => out.push((i, i)),
        }
    }
    out
}

fn write_value(
    sheet: &mut Worksheet,
    row: u32,
    column: u16,
    value: &str,
    format: &Format,
) -> Result<(), AnlaError> {
    let (condition, raw) = split_condition(value);
    match number(raw).filter(|_| condition.is_empty()) {
        Some(x) => sheet.write_with_format(row, column, x, format)?,
        None if value.is_empty() => sheet.write_blank(row, column, format)?,
        None => sheet.write_with_format(row, column, value, format)?,
    };
    Ok(())
}

enum Span<'a> {
    Text(&'a str),
    Number(f64),
}

fn write_span(
    sheet: &mut Worksheet,
    row: u32,
    (first, last): (u16, u16),
    value: Span,
    format: &Format,
) -> Result<(), AnlaError> {
    if first < last {
        sheet.merge_range(row, first, row, last, "", format)?;
    }
    match value {
        Span::Text(text) => sheet.write_with_format(row, first, text, format)?,
        Span::Number(x) => sheet.write_with_format(row, first, x, format)?,
    };
    Ok(())
}

fn at(index: usize) -> u16 {
    FIRST_VALUE_COLUMN + index as u16
}

fn write_date(
    sheet: &mut Worksheet,
    row: u32,
    column: u16,
    text: &str,
    styles: &Styles,
) -> Result<(), AnlaError> {
    match date::parse(text) {
        Some(d) => {
            let day = d.value.date();
            let day =
                ExcelDateTime::from_ymd(day.year() as u16, day.month() as u8, day.day() as u8)?;
            sheet.write_with_format(row, column, &day, &styles.header_date)?;
        }
        None => {
            sheet.write_with_format(row, column, text, &styles.header)?;
        }
    }
    Ok(())
}

fn write_wells(
    sheet: &mut Worksheet,
    row: u32,
    columns: &[Column],
    styles: &Styles,
) -> Result<(), AnlaError> {
    for (first, last) in runs(columns, |a, b| a.same_well(b)) {
        let name = Span::Text(&columns[first].well.name);
        write_span(sheet, row, (at(first), at(last)), name, &styles.title)?;
    }
    Ok(())
}

fn text_width<'a>(texts: impl Iterator<Item = &'a str>, min: f64, max: usize) -> f64 {
    let longest = texts.map(|t| t.chars().count()).max().unwrap_or(0);
    (longest.min(max) as f64 * 1.15 + 3.0).max(min)
}

/// One index: a line per input and sub-index, the index of each sample, the
/// average of each well and the average of the wells in the quarter.
fn write_index(
    sheet: &mut Worksheet,
    top: u32,
    name: &str,
    columns: &[Column],
    lines: &[(&str, Vec<Option<Reading>>)],
    index: &[Option<f64>],
    styles: &Styles,
) -> Result<u32, AnlaError> {
    let labels = (0, FIRST_VALUE_COLUMN - 1);
    write_span(
        sheet,
        top,
        labels,
        Span::Text(&format!("ÍNDICE {name}")),
        &styles.title,
    )?;
    write_wells(sheet, top, columns, styles)?;
    let mut row = top + 1;
    write_span(
        sheet,
        row,
        labels,
        Span::Text("Fecha Muestreo"),
        &styles.header,
    )?;
    for (c, column) in columns.iter().enumerate() {
        write_date(sheet, row, at(c), &column.sample().date, styles)?;
    }
    for (label, cells) in lines {
        row += 1;
        write_span(sheet, row, labels, Span::Text(label), &styles.label[0])?;
        for (c, cell) in cells.iter().enumerate() {
            match cell {
                Some(Reading::Printed(text)) => {
                    write_value(sheet, row, at(c), text, &styles.value[0])?
                }
                Some(Reading::Index(x)) => {
                    sheet.write_with_format(row, at(c), *x, &styles.index)?;
                }
                None => {
                    sheet.write_blank(row, at(c), &styles.index)?;
                }
            }
        }
    }
    row += 1;
    let label = format!("Índice {name}");
    write_span(sheet, row, labels, Span::Text(&label), &styles.result_text)?;
    for (c, value) in index.iter().enumerate() {
        match value {
            Some(x) => sheet.write_with_format(row, at(c), *x, &styles.result)?,
            None => sheet.write_blank(row, at(c), &styles.result)?,
        };
    }

    let mean = |values: &[f64]| {
        (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64)
    };
    let wells: Vec<((usize, usize), Option<f64>)> = runs(columns, |a, b| a.same_well(b))
        .into_iter()
        .map(|(first, last)| {
            let values: Vec<f64> = index[first..=last].iter().flatten().copied().collect();
            ((first, last), mean(&values))
        })
        .collect();
    let quarters: Vec<((usize, usize), Option<f64>)> = runs(columns, |a, b| a.quarter == b.quarter)
        .into_iter()
        .map(|(first, last)| {
            let values: Vec<f64> = wells
                .iter()
                .filter(|((start, _), _)| (first..=last).contains(start))
                .filter_map(|(_, value)| *value)
                .collect();
            ((first, last), mean(&values))
        })
        .collect();
    for (scope, averages) in [("POR POZO", wells), ("DEL TRIMESTRE", quarters)] {
        row += 1;
        let label = format!("{name} PROMEDIO {scope}");
        write_span(sheet, row, labels, Span::Text(&label), &styles.header)?;
        write_span(
            sheet,
            row + 1,
            labels,
            Span::Text("Calidad del agua"),
            &styles.header,
        )?;
        for ((first, last), value) in averages {
            let span = (at(first), at(last));
            let (average, rating) = match value {
                Some(x) => (Span::Number(x), indices::rv_rating(x)),
                None => (Span::Text(""), "SIN DATOS"),
            };
            write_span(sheet, row, span, average, &styles.result)?;
            write_span(
                sheet,
                row + 1,
                span,
                Span::Text(rating),
                &styles.result_text,
            )?;
        }
        row += 1;
    }
    Ok(row + 1)
}

#[derive(Clone)]
enum Reading {
    Printed(String),
    Index(f64),
}

fn printed(columns: &[Column], names: &[&str]) -> Vec<Option<Reading>> {
    columns
        .iter()
        .map(|c| Some(Reading::Printed(c.reading(names).to_string())))
        .collect()
}

fn calculated(
    columns: &[Column],
    names: &[&str],
    formula: impl Fn(f64) -> f64,
) -> Vec<Option<f64>> {
    columns
        .iter()
        .map(|c| {
            parse_measurement(c.reading(names))
                .filter(|value| *value >= 0.0)
                .map(&formula)
        })
        .collect()
}

fn write_indices(
    sheet: &mut Worksheet,
    top: u32,
    columns: &[Column],
    styles: &Styles,
) -> Result<(), AnlaError> {
    let shown = |values: &[Option<f64>]| -> Vec<Option<Reading>> {
        values.iter().map(|v| v.map(Reading::Index)).collect()
    };
    let dbo = calculated(columns, indices::DBO5_NAMES, |x| indices::dbo_index(x).0);
    let coliforms = calculated(columns, indices::COLIFORMES_TOTALES_NAMES, |x| {
        indices::coliform_index(x).0
    });
    let saturation = calculated(
        columns,
        indices::OXIGENO_DISUELTO_NAMES,
        indices::oxygen_percent,
    );
    let oxygen: Vec<Option<f64>> = saturation
        .iter()
        .map(|v| v.map(|x| indices::oxygen_index(x).0))
        .collect();
    let icomo: Vec<Option<f64>> = (0..columns.len())
        .map(|c| Some((dbo[c]? + coliforms[c]? + oxygen[c]?) / 3.0))
        .collect();
    let next = write_index(
        sheet,
        top,
        "ICOMO",
        columns,
        &[
            ("DBO5", printed(columns, indices::DBO5_NAMES)),
            (
                "Coliformes totales",
                printed(columns, indices::COLIFORMES_TOTALES_NAMES),
            ),
            (
                "Oxígeno disuelto",
                printed(columns, indices::OXIGENO_DISUELTO_NAMES),
            ),
            ("Índice DBO", shown(&dbo)),
            ("Índice coliformes totales", shown(&coliforms)),
            ("Oxígeno disuelto (%)", shown(&saturation)),
            ("Índice oxígeno", shown(&oxygen)),
        ],
        &icomo,
        styles,
    )?;
    let icosus = calculated(columns, indices::SST_NAMES, |x| {
        indices::suspended_solids_index(x).0
    });
    write_index(
        sheet,
        next + 1,
        "ICOSUS",
        columns,
        &[(
            "Sólidos suspendidos totales",
            printed(columns, indices::SST_NAMES),
        )],
        &icosus,
        styles,
    )?;
    Ok(())
}

fn write_results(
    sheet: &mut Worksheet,
    year: i32,
    columns: &[Column],
    styles: &Styles,
) -> Result<(), AnlaError> {
    type Line<'a> = (&'a HistoryRow, Vec<&'a str>, Vec<&'a str>);
    let mut rows: BTreeMap<&(String, String, String), Line> = BTreeMap::new();
    for (c, column) in columns.iter().enumerate() {
        for row in &column.well.rows {
            let value = row.values[column.index].as_str();
            if value.is_empty() {
                continue;
            }
            let line = rows
                .entry(&row.key)
                .or_insert_with(|| (row, Vec::new(), vec![""; columns.len()]));
            for method in &row.methods {
                if !line.1.iter().any(|m| fold(m) == fold(method)) {
                    line.1.push(method);
                }
            }
            line.2[c] = value;
        }
    }
    let mut rows: Vec<Line> = rows.into_values().collect();
    rows.sort_by_cached_key(|(row, ..)| (fold(&row.name), row.key.clone()));

    sheet.merge_range(
        0,
        0,
        1,
        FIRST_VALUE_COLUMN - 1,
        "AGUA SUBTERRÁNEA",
        &styles.title,
    )?;
    for (first, last) in runs(columns, |a, b| a.quarter == b.quarter) {
        let text = format!("{}° TRIMESTRE {year}", columns[first].quarter);
        let span = (at(first), at(last));
        write_span(sheet, 0, span, Span::Text(&text), &styles.title)?;
    }
    write_wells(sheet, 1, columns, styles)?;
    let labels = [
        "INFORME No.",
        "ID MUESTRA",
        "Fecha Muestreo",
        "Hora de muestreo",
    ];
    for (row, label) in (REPORT_ROW..).zip(labels) {
        let span = (0, FIRST_VALUE_COLUMN - 1);
        write_span(sheet, row, span, Span::Text(label), &styles.header)?;
    }
    for (c, column) in columns.iter().enumerate() {
        let sample = column.sample();
        let c = at(c);
        sheet.write_with_format(REPORT_ROW, c, sample.report_number.as_str(), &styles.header)?;
        sheet.write_with_format(REPORT_ROW + 1, c, sample.sample_id.as_str(), &styles.header)?;
        write_date(sheet, DATE_ROW, c, &sample.date, styles)?;
        sheet.write_with_format(DATE_ROW + 1, c, sample.time.as_str(), &styles.header)?;
        sheet.set_column_width(c, 12)?;
    }
    for (first, last) in runs(columns, |a, b| a.same_well(b)) {
        let samples = (last - first + 1) as f64;
        let name = columns[first].well.name.as_str();
        let width = text_width(std::iter::once(name), 12.0, 60) * 1.1 / samples;
        for c in first..=last {
            sheet.set_column_width(at(c), width.max(12.0))?;
        }
    }
    let lines = columns
        .iter()
        .map(|c| c.sample().report_number.lines().count())
        .max()
        .unwrap_or(1)
        .max(1);
    sheet.set_row_height(REPORT_ROW, 15.0 * lines as f64)?;

    let heading = FIRST_VALUE_ROW;
    for (c, label) in (0u16..).zip(["Parámetro", "Unidad", "Método analítico"]) {
        sheet.write_with_format(heading, c, label, &styles.header)?;
    }
    for c in 0..columns.len() {
        sheet.write_blank(heading, at(c), &styles.header)?;
    }
    let mut r = heading;
    let methods: Vec<String> = rows.iter().map(|(_, m, _)| m.join(" / ")).collect();
    for (i, (row, _, values)) in rows.iter().enumerate() {
        r += 1;
        let label = &styles.label[i % 2];
        sheet.write_with_format(r, 0, row.name.as_str(), label)?;
        sheet.write_with_format(r, 1, row.unit.as_str(), label)?;
        sheet.write_with_format(r, 2, methods[i].as_str(), label)?;
        for (c, value) in values.iter().enumerate() {
            write_value(sheet, r, at(c), value, &styles.value[i % 2])?;
        }
    }
    let names = rows.iter().map(|(row, ..)| row.name.as_str());
    sheet.set_column_width(0, text_width(names, 14.0, 60))?;
    let units = rows.iter().map(|(row, ..)| row.unit.as_str());
    sheet.set_column_width(1, text_width(units, 10.0, 30))?;
    let methods = methods.iter().map(String::as_str);
    sheet.set_column_width(2, text_width(methods, 18.0, 40))?;
    sheet.set_freeze_panes(FIRST_VALUE_ROW + 1, FIRST_VALUE_COLUMN)?;
    sheet.set_landscape();
    sheet.set_repeat_rows(0, FIRST_VALUE_ROW)?;
    sheet.set_repeat_columns(0, FIRST_VALUE_COLUMN - 1)?;
    write_indices(sheet, r + 2, columns, styles)
}

/// The name each parameter takes in the index: the one that has a limit, when
/// the reports print it under several.
fn limit_names(columns: &[Column]) -> BTreeMap<(String, String, String), String> {
    let limits: BTreeSet<String> = default_limits()
        .iter()
        .flat_map(|l| l.aliases.iter().chain([&l.parameter]))
        .map(|name| limit_key(name))
        .collect();
    let mut out: BTreeMap<(String, String, String), String> = BTreeMap::new();
    for row in columns.iter().flat_map(|c| &c.well.rows) {
        let limited = row.names.iter().find(|n| limits.contains(&limit_key(n)));
        match limited {
            Some(name) => {
                let current = out.entry(row.key.clone()).or_insert_with(|| name.clone());
                if !limits.contains(&limit_key(current)) {
                    *current = name.clone();
                }
            }
            None => {
                out.entry(row.key.clone())
                    .or_insert_with(|| row.name.clone());
            }
        }
    }
    out
}

/// The reading and its unit in the unit of the limits: the engine takes a
/// single unit per parameter and the samples may differ.
fn in_limit_unit(value: &str, unit: &str) -> (String, String) {
    let factor = unit_factor(unit);
    let (condition, raw) = split_condition(value);
    match parse_measurement(raw) {
        Some(x) if factor != 1.0 => {
            let converted = (x * factor).to_string().replace('.', ",");
            (format!("{condition}{converted}"), "mg/L".to_string())
        }
        _ => (value.to_string(), unit.to_string()),
    }
}

/// The samples of one quarter as the engine expects them, each with a unique
/// id (the sample code when it has one).
fn wqi_group(columns: &[Column]) -> (TableGroup, Vec<String>) {
    let names = limit_names(columns);
    let mut taken = BTreeSet::new();
    let mut ids = Vec::new();
    let mut entries = Vec::new();
    for column in columns {
        let base = match column.sample().sample_id.trim() {
            "" => column.sample().date.clone(),
            id => id.to_string(),
        };
        let mut id = base.clone();
        let mut n = 1;
        while !taken.insert(id.clone()) {
            n += 1;
            id = format!("{base} ({n})");
        }
        for row in &column.well.rows {
            let value = &row.values[column.index];
            if !value.is_empty() {
                let (value, unit) = in_limit_unit(value, &row.unit);
                entries.push(GroupEntry {
                    metadata: vec![("Código Muestra".to_string(), id.clone())],
                    row: vec![names[&row.key].clone(), unit, value],
                });
            }
        }
        ids.push(id);
    }
    let header = ["VARIABLE", "UNIDADES", "RESULTADO"].map(String::from);
    let group = TableGroup {
        signature: header.iter().map(|h| h.to_lowercase()).collect(),
        header: header.to_vec(),
        metadata_keys: vec!["Código Muestra".to_string()],
        is_result: true,
        entries,
    };
    (group, ids)
}

fn wqi_blocks(group: &TableGroup, ids: &[String]) -> Vec<ProfileBlock> {
    let output = OutputConfig {
        id: "bc_wqi".to_string(),
        profile: "bc_wqi".to_string(),
        enabled: true,
        params: serde_json::json!({
            "column_order": ids,
            "pivot": { "row_header_label": "Parámetro" },
        }),
    };
    build_profile(
        group,
        &TableConfig::default(),
        &output,
        &ExtractionSettings::default(),
    )
}

/// BC WQI of each quarter over all its wells, one calculation under the other.
fn write_wqi(
    sheet: &mut Worksheet,
    year: i32,
    columns: &[Column],
    styles: &Styles,
) -> Result<(), AnlaError> {
    let mut row = 0u32;
    let mut widest = 0u16;
    for (first, last) in runs(columns, |a, b| a.quarter == b.quarter) {
        let columns = &columns[first..=last];
        let (group, ids) = wqi_group(columns);
        let title = format!("ÍNDICE BC WQI {}° TRIMESTRE {year}", columns[0].quarter);
        write_span(sheet, row, (0, 5), Span::Text(&title), &styles.title)?;
        row += 2;
        // The first block repeats every parameter, already in the year sheet.
        for block in wqi_blocks(&group, &ids).into_iter().skip(1) {
            let title = block.title.unwrap_or_default();
            sheet.write_with_format(row, 0, title, &Format::new().set_bold())?;
            row += 1;
            let samples: Vec<Option<&Column>> = block
                .columns
                .iter()
                .map(|name| ids.iter().position(|id| id == name).map(|i| &columns[i]))
                .collect();
            if samples.iter().any(Option::is_some) {
                for (c, column) in (0u16..).zip(&samples) {
                    let name = column.map(|c| c.well.name.as_str()).unwrap_or("");
                    let date = column.map(|c| c.sample().date.as_str()).unwrap_or("");
                    sheet.write_with_format(row, c, name, &styles.header)?;
                    write_date(sheet, row + 1, c, date, styles)?;
                }
                sheet.set_row_height(row, 30)?;
                row += 2;
            }
            for (c, name) in (0u16..).zip(&block.columns) {
                sheet.write_with_format(row, c, name.as_str(), &styles.header)?;
                widest = widest.max(c);
            }
            row += 1;
            for (i, cells) in block.rows.iter().enumerate() {
                for (c, value) in cells.iter().enumerate() {
                    let exceeded = block
                        .highlights
                        .get(i)
                        .and_then(|flags| flags.get(c))
                        .is_some_and(|flag| *flag);
                    let format = if exceeded {
                        &styles.exceeded
                    } else if c == 0 {
                        &styles.label[i % 2]
                    } else {
                        &styles.value[i % 2]
                    };
                    write_value(sheet, row, c as u16, value, format)?;
                }
                row += 1;
            }
            row += 1;
        }
        row += 1;
    }
    sheet.set_column_width(0, 52)?;
    for c in 1..=widest {
        sheet.set_column_width(c, 14)?;
    }
    sheet.set_freeze_panes(0, 1)?;
    sheet.set_landscape();
    Ok(())
}

/// Writes the workbook in the layout of the yearly consolidated file: a sheet
/// per year (the hazardous-waste wells, «Respel», in their own), parameters in
/// rows and, per quarter, the wells side by side with their sampling dates; the
/// ICOMO and ICOSUS indices go below and the BC WQI in a sheet of its own.
pub fn write_history(wells: &[WellHistory], path: &Path) -> Result<(), AnlaError> {
    let mut workbook = Workbook::new();
    let styles = Styles::new();
    let mut order: Vec<&WellHistory> = wells.iter().collect();
    order.sort_by_cached_key(|w| natural_key(&w.name));
    let mut sheets: BTreeMap<(i32, bool), Vec<Column>> = BTreeMap::new();
    for well in order {
        let respel = fold(&well.name).contains("RESPEL");
        for (index, sample) in well.samples.iter().enumerate() {
            if let Some(d) = date::parse(&sample.date) {
                let quarter = d.value.month0() / 3 + 1;
                sheets
                    .entry((d.value.year(), respel))
                    .or_default()
                    .push(Column {
                        quarter,
                        well,
                        index,
                    });
            }
        }
    }
    if sheets.is_empty() {
        workbook.add_worksheet().write(0, 0, "Sin resultados")?;
    }
    for ((year, respel), mut columns) in sheets {
        columns.sort_by_key(|c| c.quarter);
        let suffix = if respel { " RESPEL" } else { "" };
        let sheet = workbook.add_worksheet();
        sheet.set_name(format!("{year}{suffix}"))?;
        write_results(sheet, year, &columns, &styles)?;
        let sheet = workbook.add_worksheet();
        sheet.set_name(format!("{year}_BC_WQI{suffix}"))?;
        write_wqi(sheet, year, &columns, &styles)?;
    }
    workbook.save(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build_history, ProjectInfo, Report, ReportHeader, ResultRow};
    use calamine::{open_workbook_auto, Data, Range, Reader};

    type Results<'a> = &'a [(&'a str, &'a str)];

    fn report(well: &str, sample: &str, date: &str, results: Results) -> Report {
        Report {
            file: format!("{sample}.pdf"),
            client_ref: well.into(),
            sample_id: sample.into(),
            header: ReportHeader {
                sample_date: date.into(),
                report_number: format!("9{sample}"),
                ..Default::default()
            },
            results: results
                .iter()
                .map(|(name, value)| ResultRow {
                    name: name.to_string(),
                    unit: "mg/L".to_string(),
                    method: "Fotometría".to_string(),
                    reference: String::new(),
                    value: value.to_string(),
                })
                .collect(),
            skipped_tables: 0,
            identityless_tables: 0,
            other_samples: Vec::new(),
        }
    }

    fn written(name: &str, reports: &[Report]) -> Vec<(String, Range<Data>)> {
        written_with(name, reports, &ProjectInfo::default())
    }

    fn written_with(
        name: &str,
        reports: &[Report],
        info: &ProjectInfo,
    ) -> Vec<(String, Range<Data>)> {
        let (wells, _) = build_history(reports, info);
        let path = std::env::temp_dir().join(format!("{name}-{}.xlsx", std::process::id()));
        write_history(&wells, &path).unwrap();
        let sheets = open_workbook_auto(&path).unwrap().worksheets();
        std::fs::remove_file(path).unwrap();
        sheets
    }

    fn text(range: &Range<Data>, row: u32, column: u32) -> String {
        match range.get_value((row, column)) {
            Some(Data::String(s)) => s.clone(),
            Some(Data::Float(x)) => format!("{}", (x * 1000.0).round() / 1000.0),
            _ => String::new(),
        }
    }

    fn line(range: &Range<Data>, label: &str, width: u32) -> Vec<String> {
        let row = (0..range.height() as u32)
            .find(|r| text(range, *r, 0) == label)
            .unwrap_or_else(|| panic!("no row {label}"));
        (3..3 + width).map(|c| text(range, row, c)).collect()
    }

    #[test]
    fn a_sheet_per_year_with_quarters_and_the_wells_side_by_side() {
        let sheets = written(
            "history-layout",
            &[
                report("Pozo 11", "5", "2026-04-13", &[("SULFATOS", "5")]),
                report("Pozo 2", "4", "2026-04-14", &[("SULFATOS", "<4")]),
                report("Pozo 2", "3", "2026-04-13", &[("SULFATOS", "3,5")]),
                report("Pozo 2", "6", "2026-09-01", &[("SULFATOS", "6")]),
                report("Pozo 1 Respel", "2", "2026-03-31", &[("SULFATOS", "2")]),
                report("Pozo 2", "1", "2025-04-13", &[("CLORUROS", "1")]),
            ],
        );
        let names: Vec<&str> = sheets.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            [
                "2025",
                "2025_BC_WQI",
                "2026",
                "2026_BC_WQI",
                "2026 RESPEL",
                "2026_BC_WQI RESPEL"
            ]
        );
        let range = &sheets[2].1;
        let row = |r| (3..7).map(|c| text(range, r, c)).collect::<Vec<_>>();
        assert_eq!(row(0), ["2° TRIMESTRE 2026", "", "", "3° TRIMESTRE 2026"]);
        assert_eq!(row(1), ["Pozo 2", "", "Pozo 11", "Pozo 2"]);
        assert_eq!(line(range, "INFORME No.", 4), ["93", "94", "95", "96"]);
        assert_eq!(line(range, "ID MUESTRA", 4), ["3", "4", "5", "6"]);
        assert_eq!(line(range, "SULFATOS", 4), ["3.5", "<4", "5", "6"]);
        assert_eq!(text(range, 7, 2), "Fotometría");
        assert_eq!(text(&sheets[4].1, 0, 3), "1° TRIMESTRE 2026");
    }

    #[test]
    fn the_quarter_average_weighs_every_well_the_same() {
        let sst = "SOLIDOS SUSPENDIDOS TOTALES";
        let sheets = written(
            "history-indices",
            &[
                report("Pozo 1", "1", "2026-04-13", &[(sst, "110")]),
                report("Pozo 1", "2", "2026-04-14", &[(sst, "210")]),
                report("Pozo 2", "3", "2026-04-13", &[(sst, "<5")]),
                report("Pozo 2", "4", "2026-04-14", &[]),
            ],
        );
        let range = &sheets[0].1;
        assert_eq!(line(range, "Índice ICOSUS", 4), ["0.31", "0.61", "0", ""]);
        assert_eq!(
            line(range, "ICOSUS PROMEDIO POR POZO", 4),
            ["0.46", "", "0", ""]
        );
        assert_eq!(
            line(range, "ICOSUS PROMEDIO DEL TRIMESTRE", 4),
            ["0.23", "", "", ""]
        );
        assert_eq!(line(range, "ICOMO PROMEDIO POR POZO", 4), ["", "", "", ""]);
    }

    #[test]
    fn icomo_matches_the_values_of_the_model() {
        let sheets = written(
            "history-icomo",
            &[report(
                "Pozo 1",
                "1",
                "2026-03-09",
                &[
                    ("DBO5", "4,4"),
                    ("COLIFORMES TOTALES", "13000"),
                    ("OXIGENO DISUELTO", "3,41"),
                ],
            )],
        );
        let range = &sheets[0].1;
        assert_eq!(line(range, "Índice DBO", 1), ["0.4"]);
        assert_eq!(line(range, "Índice coliformes totales", 1), ["0.864"]);
        assert_eq!(line(range, "Índice oxígeno", 1), ["0.574"]);
        assert_eq!(line(range, "Índice ICOMO", 1), ["0.613"]);
    }

    #[test]
    fn the_wqi_is_calculated_per_quarter() {
        let sheets = written(
            "history-wqi",
            &[
                report("Pozo 1", "1", "2026-03-09", &[("HIERRO TOTAL", "10")]),
                report("Pozo 1", "2", "2026-06-09", &[("HIERRO TOTAL", "1")]),
            ],
        );
        let range = &sheets[1].1;
        let ratings: Vec<String> = (0..range.height() as u32)
            .filter(|r| text(range, *r, 0) == "Clasificación")
            .map(|r| text(range, r, 1))
            .collect();
        assert_eq!(ratings, ["POBRE", "EXCELENTE"]);
    }

    fn concept(range: &Range<Data>, label: &str) -> String {
        (0..range.height() as u32)
            .find(|r| text(range, *r, 0) == label)
            .map(|r| text(range, r, 1))
            .unwrap()
    }

    #[test]
    fn a_renamed_parameter_still_counts_in_the_indices() {
        let mut info = ProjectInfo::default();
        for (alias, name) in [("PRUEBA F", "HIERRO TOTAL"), ("PRUEBA S", "SST")] {
            info.param_aliases.insert(alias.into(), name.into());
        }
        let mut reports = [
            report(
                "Pozo 1",
                "1",
                "2026-01-09",
                &[("PRUEBA F", "10"), ("PRUEBA S", "110")],
            ),
            report("Pozo 1", "2", "2026-02-09", &[("HIERRO TOTAL", "10")]),
        ];
        for report in &mut reports {
            for result in &mut report.results {
                if result.value == "10" {
                    result.unit = "mg Fe/L".into();
                }
            }
        }
        let sheets = written_with("history-renamed", &reports, &info);
        assert_eq!(line(&sheets[0].1, "Índice ICOSUS", 1), ["0.31"]);
        assert_eq!(concept(&sheets[1].1, "OM: objetivos medidos"), "1");
        assert_eq!(
            concept(&sheets[1].1, "m: veces que se superó el límite"),
            "2"
        );
    }

    #[test]
    fn the_wqi_converts_each_reading_with_its_own_unit() {
        let mut reports = [
            report("Pozo 1", "1", "2026-01-09", &[("HIERRO TOTAL", "1")]),
            report("Pozo 1", "2", "2026-02-09", &[("HIERRO TOTAL", "1000")]),
            report("Pozo 1", "3", "2026-02-10", &[("HIERRO TOTAL", "<6000")]),
        ];
        reports[1].results[0].unit = "µg/L".into();
        reports[2].results[0].unit = "µg/L".into();
        let sheets = written("history-units", &reports);
        let range = &sheets[1].1;
        assert_eq!(concept(range, "m: veces que se superó el límite"), "0");
        assert_eq!(concept(range, "M: veces que se midió"), "2");
    }
}
