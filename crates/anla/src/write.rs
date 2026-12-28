use std::path::{Path, PathBuf};

use rust_xlsxwriter::{Color, ExcelDateTime, Format, FormatAlign, FormatBorder, Workbook};

use crate::date::{self, Precision};
use crate::history::WellHistory;
use crate::history_write::write_history;
use crate::validate::Issue;
use crate::{AnlaError, AnlaTable, Tables};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DateFmt {
    Date,
    Minutes,
    Seconds,
    Time,
    TimeSeconds,
}

fn excel_date(value: &str) -> Option<(ExcelDateTime, DateFmt)> {
    use chrono::{Datelike, Timelike};
    let parsed = date::parse(value)?;
    let d = parsed.value;
    if !parsed.has_date {
        let time =
            ExcelDateTime::from_hms(d.hour() as u16, d.minute() as u8, d.second() as f64).ok()?;
        let format = if parsed.precision == Precision::Seconds {
            DateFmt::TimeSeconds
        } else {
            DateFmt::Time
        };
        return Some((time, format));
    }
    let excel = ExcelDateTime::from_ymd(d.year() as u16, d.month() as u8, d.day() as u8).ok()?;
    let excel = excel
        .and_hms(d.hour() as u16, d.minute() as u8, d.second() as f64)
        .ok()?;
    let format = match parsed.precision {
        Precision::Date => DateFmt::Date,
        Precision::Minutes => DateFmt::Minutes,
        Precision::Seconds => DateFmt::Seconds,
    };
    Some((excel, format))
}

const MAX_CELL_CHARS: usize = 32_767;

fn write_table(table: &AnlaTable, path: &Path) -> Result<(), AnlaError> {
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.set_name(&table.schema.table)?;
    let grid = Color::RGB(0xD0_D7_E5);
    let header = |fill: u32, font: u32| {
        Format::new()
            .set_bold()
            .set_font_color(Color::RGB(font))
            .set_background_color(Color::RGB(fill))
            .set_align(FormatAlign::Center)
            .set_align(FormatAlign::VerticalCenter)
            .set_border(FormatBorder::Thin)
            .set_border_color(grid)
    };
    let required_header = header(0x1F_4E_79, 0xFF_FF_FF);
    let optional_header = header(0xD9_E1_F2, 0x1F_2D_3D);
    let cell = |band: bool, centered: bool, num: &str| {
        let format = Format::new()
            .set_align(if centered {
                FormatAlign::Center
            } else {
                FormatAlign::Left
            })
            .set_align(FormatAlign::VerticalCenter)
            .set_border(FormatBorder::Thin)
            .set_border_color(grid)
            .set_num_format(num);
        if band {
            format.set_background_color(Color::RGB(0xF3_F6_FB))
        } else {
            format
        }
    };
    let missing = Format::new()
        .set_background_color(Color::RGB(0xFF_EB_9C))
        .set_border(FormatBorder::Thin)
        .set_border_color(grid);
    let formats = |band: bool, centered: bool| {
        [
            cell(band, centered, "General"),
            cell(band, centered, "yyyy-mm-dd"),
            cell(band, centered, "yyyy-mm-dd hh:mm"),
            cell(band, centered, "yyyy-mm-dd hh:mm:ss"),
            cell(band, centered, "hh:mm"),
            cell(band, centered, "hh:mm:ss"),
        ]
    };
    let styles = [
        [formats(false, false), formats(true, false)],
        [formats(false, true), formats(true, true)],
    ];
    let longest: Vec<usize> = (0..table.schema.fields.len())
        .map(|c| {
            table
                .rows
                .iter()
                .map(|row| row[c].trim().chars().count())
                .max()
                .unwrap_or(0)
        })
        .collect();
    for (c, field) in table.schema.fields.iter().enumerate() {
        let format = if field.is_required() {
            &required_header
        } else {
            &optional_header
        };
        sheet.write_with_format(0, c as u16, field.name.as_str(), format)?;
    }
    sheet.set_row_height(0, 22)?;
    for (r, row) in table.rows.iter().enumerate() {
        let band = r % 2;
        let r = r as u32 + 1;
        for (c, field) in table.schema.fields.iter().enumerate() {
            let centered = usize::from(longest[c] <= 20);
            let [general, date, date_time, date_time_s, time, time_s] = &styles[centered][band];
            let value = row[c].trim();
            let c = c as u16;
            if value.is_empty() {
                if field.is_required() {
                    sheet.write_blank(r, c, &missing)?;
                } else {
                    sheet.write_blank(r, c, general)?;
                }
                continue;
            }
            if field.is_numeric() {
                // A value that does not parse is a validation error: the cell
                // stays empty instead of becoming text in a numeric column.
                let Ok(n) = value.replace(',', ".").parse::<f64>() else {
                    sheet.write_blank(r, c, general)?;
                    continue;
                };
                if field.is_integer() && n.fract() == 0.0 && n.abs() < 1.0e18 {
                    sheet.write_with_format(r, c, n as i64, general)?;
                } else {
                    sheet.write_with_format(r, c, n, general)?;
                }
            } else if field.kind == "Date" {
                // Same for a date the schema cannot read: empty, never text.
                let Some((d, format)) = excel_date(value) else {
                    sheet.write_blank(r, c, general)?;
                    continue;
                };
                let format = match format {
                    DateFmt::Date => date,
                    DateFmt::Minutes => date_time,
                    DateFmt::Seconds => date_time_s,
                    DateFmt::Time => time,
                    DateFmt::TimeSeconds => time_s,
                };
                sheet.write_with_format(r, c, &d, format)?;
            } else {
                // Excel rejects longer texts, and with them the whole workbook;
                // the validation already reports the size.
                let text: String = value.chars().take(MAX_CELL_CHARS).collect();
                sheet.write_with_format(r, c, text, general)?;
            }
        }
    }
    let columns = table.schema.fields.len() as u16;
    sheet.set_freeze_panes(1, 0)?;
    sheet.set_landscape();
    sheet.set_print_fit_to_pages(1, 0);
    sheet.set_repeat_rows(0, 0)?;
    if columns > 0 {
        sheet.autofilter(0, 0, table.rows.len() as u32, columns - 1)?;
    }
    for c in 0..columns {
        let name = &table.schema.fields[c as usize].name;
        let header_px = 24 + name.chars().count() as u32 * 9;
        let data_px = (longest[c as usize] as u32 * 8 + 20).min(640);
        sheet.set_column_width_pixels(c, header_px.max(data_px).max(70))?;
    }
    workbook.save(path)?;
    Ok(())
}

/// Name of the workbook with the history per well.
pub const HISTORY_FILE: &str = "Historico_pozos.xlsx";

/// Writes one `.xlsx` per table plus `LEAME.txt`, named after the table, into
/// `dir`, and the history workbook when there are wells for it. Every file is
/// staged first and only then put in place, so a failure
/// leaves the previous files as they were.
pub fn write_tables(
    tables: &Tables,
    issues: &[Issue],
    history: &[WellHistory],
    dir: &Path,
) -> Result<Vec<PathBuf>, AnlaError> {
    if dir.exists() && !dir.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("«{}» existe y no es un directorio", dir.display()),
        )
        .into());
    }
    std::fs::create_dir_all(dir)?;
    let mut staged: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut paths = Vec::new();
    for table in [&tables.punto, &tables.muestreo, &tables.param] {
        let path = dir.join(format!("{}.xlsx", table.schema.table));
        let temp = dir.join(format!(".{}.tmp", table.schema.table));
        if let Err(error) = write_table(table, &temp) {
            let _ = std::fs::remove_file(&temp);
            remove_temps(&staged);
            return Err(error);
        }
        staged.push((temp, path.clone()));
        paths.push(path);
    }
    let leame = dir.join("LEAME.txt");
    let temp = dir.join(".LEAME.txt.tmp");
    if let Err(error) = std::fs::write(&temp, crate::leame::render(tables, issues)) {
        let _ = std::fs::remove_file(&temp);
        remove_temps(&staged);
        return Err(error.into());
    }
    staged.push((temp, leame.clone()));
    paths.push(leame);
    if !history.is_empty() {
        let path = dir.join(HISTORY_FILE);
        let temp = dir.join(format!(".{HISTORY_FILE}.tmp"));
        if let Err(error) = write_history(history, &temp) {
            let _ = std::fs::remove_file(&temp);
            remove_temps(&staged);
            return Err(error);
        }
        staged.push((temp, path.clone()));
        paths.push(path);
    }
    commit(dir, &staged, None)?;
    Ok(paths)
}

fn remove_temps(staged: &[(PathBuf, PathBuf)]) {
    for (temp, _) in staged {
        let _ = std::fs::remove_file(temp);
    }
}

fn backup_path(dir: &Path, target: &Path) -> PathBuf {
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    dir.join(format!(".{name}.bak"))
}

/// Replaces the staged files one by one. Each target that already exists is
/// moved aside first, so a failed `rename` can put everything back.
fn commit(
    dir: &Path,
    staged: &[(PathBuf, PathBuf)],
    fail_at: Option<usize>,
) -> Result<(), AnlaError> {
    let mut done: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    for (i, (temp, target)) in staged.iter().enumerate() {
        let backup = backup_path(dir, target);
        let had = target.exists();
        if had {
            if let Err(error) = std::fs::rename(target, &backup) {
                rollback(&done);
                remove_temps(&staged[i..]);
                return Err(error.into());
            }
        }
        let failed = fail_at == Some(i);
        let renamed = if failed {
            Err(AnlaError::Io(std::io::Error::other(format!(
                "fallo al poner «{}» en su sitio",
                target.display()
            ))))
        } else {
            std::fs::rename(temp, target).map_err(AnlaError::Io)
        };
        if let Err(error) = renamed {
            if had {
                let _ = std::fs::rename(&backup, target);
            }
            rollback(&done);
            remove_temps(&staged[i..]);
            return Err(error);
        }
        done.push((target.clone(), had.then_some(backup)));
    }
    for (_, backup) in &done {
        if let Some(backup) = backup {
            let _ = std::fs::remove_file(backup);
        }
    }
    Ok(())
}

fn rollback(done: &[(PathBuf, Option<PathBuf>)]) {
    for (target, backup) in done.iter().rev() {
        let _ = std::fs::remove_file(target);
        if let Some(backup) = backup {
            let _ = std::fs::rename(backup, target);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::{build_tables, PointInfo, ProjectInfo, Report, ResultRow};
    use crate::header::ReportHeader;
    use crate::{Schemas, Severity};
    use calamine::{open_workbook_auto, Data, DataType, Reader};

    fn tables() -> Tables {
        let report = Report {
            file: "a.pdf".into(),
            client_ref: "Pozo 1".into(),
            sample_id: "100".into(),
            header: ReportHeader {
                sample_date: "2026-03-09".into(),
                sample_time: "08:45".into(),
                analysis_start: "2026-03-10 08:45:12".into(),
                ..Default::default()
            },
            results: vec![ResultRow {
                name: "SULFATOS".into(),
                unit: "mg/L".into(),
                method: "x".into(),
                reference: String::new(),
                value: "10".into(),
            }],
            skipped_tables: 0,
            identityless_tables: 0,
            other_samples: Vec::new(),
        };
        build_tables(&[report], &ProjectInfo::default(), &Schemas::embedded()).0
    }

    fn temp_dir(name: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        std::env::temp_dir().join(format!("anla-{name}-{}-{stamp}", std::process::id()))
    }

    #[test]
    fn dates_and_times_are_written_with_their_own_format() {
        assert_eq!(
            excel_date("2026-03-09").map(|(_, f)| f),
            Some(DateFmt::Date)
        );
        assert_eq!(
            excel_date("2026-03-09 08:45").map(|(_, f)| f),
            Some(DateFmt::Minutes)
        );
        assert_eq!(
            excel_date("2026-03-09 08:45:12").map(|(_, f)| f),
            Some(DateFmt::Seconds)
        );
        assert_eq!(excel_date("8:45").map(|(_, f)| f), Some(DateFmt::Time));
        assert_eq!(
            excel_date("08:45:12").map(|(_, f)| f),
            Some(DateFmt::TimeSeconds)
        );
        assert!(excel_date("sin fecha").is_none());
    }

    #[test]
    fn a_text_longer_than_a_cell_is_reported_and_still_exported() {
        let mut tables = tables();
        let column = tables
            .punto
            .schema
            .fields
            .iter()
            .position(|f| f.name == "NOMBRE")
            .unwrap();
        assert!(!tables.punto.rows.is_empty());
        tables.punto.rows[0][column] = "x".repeat(MAX_CELL_CHARS + 10);
        let issues = crate::validate(&tables, &crate::Schemas::embedded());
        let found = issues
            .iter()
            .find(|i| i.field == "NOMBRE" && i.severity == Severity::Error)
            .unwrap();
        assert!(found.message.chars().count() < 200);
        let dir = temp_dir("largo");
        assert!(write_tables(&tables, &issues, &[], &dir).is_ok());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_path_that_is_not_a_directory_is_an_error() {
        let dir = temp_dir("file");
        std::fs::write(&dir, b"x").unwrap();
        let error = write_tables(&tables(), &[], &[], &dir)
            .unwrap_err()
            .to_string();
        std::fs::remove_file(&dir).ok();
        assert!(error.contains("no es un directorio"), "{error}");
    }

    #[test]
    fn every_table_and_the_leame_are_written_and_no_temp_file_is_left() {
        let dir = temp_dir("out");
        let schemas = Schemas::embedded();
        let tables = tables();
        let issues = crate::validate::validate(&tables, &schemas);
        let paths = write_tables(&tables, &issues, &[], &dir).unwrap();
        assert_eq!(paths.len(), 4);
        assert_eq!(
            paths.last().unwrap().file_name().unwrap(),
            std::ffi::OsStr::new("LEAME.txt")
        );
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "LEAME.txt",
                "MuestreoFisicoquimSubterTB.xlsx",
                "ParamFisicoquimSubterTB.xlsx",
                "PuntoMuestreoAguaSubter.xlsx"
            ]
        );
        let leame = std::fs::read_to_string(dir.join("LEAME.txt")).unwrap();
        assert!(leame.starts_with("LEAME\n"), "{leame}");
        assert!(leame.contains("Campos obligatorios vacíos"));
        assert!(leame.contains("no está en los informes ni en los datos del proyecto"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_failed_rename_restores_the_files_already_replaced() {
        let dir = temp_dir("rollback");
        std::fs::create_dir_all(&dir).unwrap();
        let targets = [
            dir.join("PuntoMuestreoAguaSubter.xlsx"),
            dir.join("MuestreoFisicoquimSubterTB.xlsx"),
        ];
        let temps = [
            dir.join(".PuntoMuestreoAguaSubter.xlsx.tmp"),
            dir.join(".MuestreoFisicoquimSubterTB.xlsx.tmp"),
        ];
        std::fs::write(&targets[0], b"viejo-punto").unwrap();
        std::fs::write(&targets[1], b"viejo-muestreo").unwrap();
        std::fs::write(&temps[0], b"nuevo-punto").unwrap();
        std::fs::write(&temps[1], b"nuevo-muestreo").unwrap();
        let staged = vec![
            (temps[0].clone(), targets[0].clone()),
            (temps[1].clone(), targets[1].clone()),
        ];
        assert!(commit(&dir, &staged, Some(1)).is_err());
        assert_eq!(std::fs::read(&targets[0]).unwrap(), b"viejo-punto");
        assert_eq!(std::fs::read(&targets[1]).unwrap(), b"viejo-muestreo");
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "MuestreoFisicoquimSubterTB.xlsx",
                "PuntoMuestreoAguaSubter.xlsx"
            ]
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    fn typed_report(
        client_ref: &str,
        sample_id: &str,
        date: &str,
        time: &str,
        analysis: &str,
    ) -> Report {
        let result = |name: &str, unit: &str, value: &str| ResultRow {
            name: name.into(),
            unit: unit.into(),
            method: "Fotométria".into(),
            reference: String::new(),
            value: value.into(),
        };
        Report {
            file: format!("{sample_id}.pdf"),
            client_ref: client_ref.into(),
            sample_id: sample_id.into(),
            header: ReportHeader {
                sample_date: date.into(),
                sample_time: time.into(),
                analysis_start: analysis.into(),
                observations: "Agua clara".into(),
                ..Default::default()
            },
            results: vec![
                result("SULFATOS", "mg/L", "10,5"),
                result("pH", "Unidades pH", "7,2"),
                result("NITRATO", "mg N-NO3/L", "ND"),
                result("FOSFORO REACTIVO TOTAL", "mg P-PO4/L", "<0,5"),
            ],
            skipped_tables: 0,
            identityless_tables: 0,
            other_samples: Vec::new(),
        }
    }

    fn typed_tables() -> Tables {
        let mut info = ProjectInfo {
            expediente: "100000".into(),
            operador: "Operador S.A.S.".into(),
            proyecto: "Proyecto".into(),
            num_act_ad: "49".into(),
            fec_act_ad: "2007-02-22".into(),
            art_act_ad: "Artículo 1".into(),
            vereda: "Vereda Centro".into(),
            depto: "08".into(),
            car: "1029".into(),
            laborat: "Laboratorio".into(),
            cod_lab: "007".into(),
            tipo_punto: "7002".into(),
            fc_mon_sub: "90100".into(),
            t_muest: "110501".into(),
            ..Default::default()
        };
        let point = |id: &str, name: &str, cota: &str, este: &str, norte: &str| PointInfo {
            id_punto_m: id.into(),
            nombre: name.into(),
            municipio: "08296".into(),
            vereda: "Vereda Centro".into(),
            id_relacio: format!("REL-{id}"),
            cota: cota.into(),
            coor_este: este.into(),
            coor_norte: norte.into(),
            ..Default::default()
        };
        info.points.insert(
            "Pozo 1".into(),
            point("0074", "Pozo 1", "1200.5", "1000000.25", "2000000.75"),
        );
        info.points.insert(
            "Pozo 2".into(),
            point("0075", "Pozo 2", "1180", "1000500", "2000500"),
        );
        let reports = [
            typed_report(
                "Pozo 1",
                "100",
                "2026-03-09",
                "08:45",
                "2026-03-10 08:45:12",
            ),
            typed_report("Pozo 2", "200", "2026-04-01", "", "2026-04-03"),
        ];
        build_tables(&reports, &info, &Schemas::embedded()).0
    }

    /// Reads one written table back and checks its header and the type of
    /// every non-empty cell against the dictionary schema.
    fn check_cell_types(table: &AnlaTable, path: &Path) {
        let mut workbook = open_workbook_auto(path).unwrap();
        let range = workbook.worksheet_range(&table.schema.table).unwrap();
        let fields = &table.schema.fields;
        assert_eq!(
            range.width(),
            fields.len(),
            "{}: número de columnas",
            table.schema.table
        );
        assert_eq!(
            range.height(),
            table.rows.len() + 1,
            "{}: el encabezado es la fila 1 y no hay fila de tipos",
            table.schema.table
        );
        for (c, field) in fields.iter().enumerate() {
            match range.get((0, c)) {
                Some(Data::String(text)) => assert_eq!(text, &field.name, "columna {c}"),
                other => panic!(
                    "{}: el encabezado {c} no es texto: {other:?}",
                    table.schema.table
                ),
            }
        }
        for (r, row) in table.rows.iter().enumerate() {
            for (c, field) in fields.iter().enumerate() {
                let expected = row[c].trim();
                let cell = range.get((r + 1, c));
                if expected.is_empty() {
                    assert!(
                        matches!(cell, None | Some(Data::Empty)),
                        "{}.{} fila {}: se esperaba vacía y hay {cell:?}",
                        table.schema.table,
                        field.name,
                        r + 2
                    );
                    continue;
                }
                let cell = cell.unwrap_or_else(|| {
                    panic!(
                        "{}.{} fila {}: celda vacía para «{expected}»",
                        table.schema.table,
                        field.name,
                        r + 2
                    )
                });
                let at = format!("{}.{} fila {}", table.schema.table, field.name, r + 2);
                if field.is_numeric() {
                    assert!(
                        matches!(cell, Data::Float(_) | Data::Int(_)),
                        "{at}: número esperado y hay {cell:?}"
                    );
                    let written = cell.get_float().unwrap();
                    let wanted = expected.replace(',', ".").parse::<f64>().unwrap();
                    assert!(
                        (written - wanted).abs() < 1e-9,
                        "{at}: «{expected}» se escribió como {written}"
                    );
                } else if field.kind == "Date" {
                    let Data::DateTime(stamp) = cell else {
                        panic!("{at}: fecha esperada y hay {cell:?}");
                    };
                    let wanted = date::parse(expected).unwrap();
                    assert_eq!(
                        stamp.as_datetime(),
                        Some(wanted.value),
                        "{at}: «{expected}» se escribió como {stamp:?}"
                    );
                } else {
                    match cell {
                        Data::String(text) => assert_eq!(text, expected, "{at}"),
                        other => panic!("{at}: texto esperado y hay {other:?}"),
                    }
                }
            }
        }
    }

    #[test]
    fn every_cell_carries_the_type_its_schema_column_declares() {
        let schemas = Schemas::embedded();
        let tables = typed_tables();
        let issues = crate::validate::validate(&tables, &schemas);
        assert!(
            !issues.iter().any(|i| i.severity == Severity::Error),
            "{issues:?}"
        );
        let dir = temp_dir("types");
        let paths = write_tables(&tables, &issues, &[], &dir).unwrap();
        assert_eq!(paths.len(), 4);
        for table in [&tables.punto, &tables.muestreo, &tables.param] {
            check_cell_types(table, &dir.join(format!("{}.xlsx", table.schema.table)));
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_history_goes_with_the_tables_and_leaves_no_temp_file() {
        let dir = std::env::temp_dir().join(format!("anla-history-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let history = [WellHistory {
            name: "Pozo 1".into(),
            samples: Vec::new(),
            rows: Vec::new(),
        }];
        let paths = write_tables(&tables(), &[], &history, &dir).unwrap();
        assert_eq!(paths.last().unwrap(), &dir.join(HISTORY_FILE));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 5);
        open_workbook_auto(dir.join(HISTORY_FILE)).unwrap();
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn values_the_schema_cannot_read_are_left_empty_not_written_as_text() {
        let schemas = Schemas::embedded();
        let mut tables = typed_tables();
        let value = tables.param.col("VALOR_MED");
        let analyses = tables.muestreo.col("FEC_ANALIS");
        tables.param.rows[0][value] = "Ausencia".into();
        tables.muestreo.rows[0][analyses] = "sin fecha".into();
        let issues = crate::validate::validate(&tables, &schemas);
        assert!(issues.iter().any(|i| i.severity == Severity::Error
            && i.field == "VALOR_MED"
            && i.message.contains("no es un número")));
        assert!(issues.iter().any(|i| i.severity == Severity::Error
            && i.field == "FEC_ANALIS"
            && i.message.contains("no es una fecha")));
        let dir = temp_dir("unreadable");
        write_tables(&tables, &issues, &[], &dir).unwrap();
        let mut param = open_workbook_auto(dir.join("ParamFisicoquimSubterTB.xlsx")).unwrap();
        let range = param.worksheet_range("ParamFisicoquimSubterTB").unwrap();
        assert_eq!(range.get((1, value)), Some(&Data::Empty));
        let mut muestreo = open_workbook_auto(dir.join("MuestreoFisicoquimSubterTB.xlsx")).unwrap();
        let range = muestreo
            .worksheet_range("MuestreoFisicoquimSubterTB")
            .unwrap();
        assert_eq!(range.get((1, analyses)), Some(&Data::Empty));
        std::fs::remove_dir_all(&dir).ok();
    }
}
