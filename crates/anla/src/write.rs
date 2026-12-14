use std::path::{Path, PathBuf};

use rust_xlsxwriter::{ExcelDateTime, Format, Workbook};

use crate::date::{self, Precision};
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

fn write_table(table: &AnlaTable, path: &Path) -> Result<(), AnlaError> {
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.set_name(&table.schema.table)?;
    let date = Format::new().set_num_format("yyyy-mm-dd");
    let date_time = Format::new().set_num_format("yyyy-mm-dd hh:mm");
    let date_time_s = Format::new().set_num_format("yyyy-mm-dd hh:mm:ss");
    let time = Format::new().set_num_format("hh:mm");
    let time_s = Format::new().set_num_format("hh:mm:ss");
    for (c, field) in table.schema.fields.iter().enumerate() {
        sheet.write(0, c as u16, field.name.as_str())?;
    }
    for (r, row) in table.rows.iter().enumerate() {
        let r = r as u32 + 1;
        for (c, field) in table.schema.fields.iter().enumerate() {
            let value = row[c].trim();
            let c = c as u16;
            if value.is_empty() {
                continue;
            }
            if field.is_numeric() {
                match value.replace(',', ".").parse::<f64>() {
                    Ok(n) => sheet.write(r, c, n)?,
                    Err(_) => sheet.write(r, c, value)?,
                };
            } else if field.kind == "Date" {
                match excel_date(value) {
                    Some((d, format)) => {
                        let format = match format {
                            DateFmt::Date => &date,
                            DateFmt::Minutes => &date_time,
                            DateFmt::Seconds => &date_time_s,
                            DateFmt::Time => &time,
                            DateFmt::TimeSeconds => &time_s,
                        };
                        sheet.write_with_format(r, c, &d, format)?
                    }
                    None => sheet.write(r, c, value)?,
                };
            } else {
                sheet.write(r, c, value)?;
            }
        }
    }
    workbook.save(path)?;
    Ok(())
}

/// Writes one `.xlsx` per table plus `LEAME.txt`, named after the table, into
/// `dir`. Every file is staged first and only then put in place, so a failure
/// leaves the previous files as they were.
pub fn write_tables(
    tables: &Tables,
    issues: &[Issue],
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
    use crate::build::{build_tables, ProjectInfo, Report, ResultRow};
    use crate::header::ReportHeader;
    use crate::Schemas;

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
    fn a_path_that_is_not_a_directory_is_an_error() {
        let dir = temp_dir("file");
        std::fs::write(&dir, b"x").unwrap();
        let error = write_tables(&tables(), &[], &dir).unwrap_err().to_string();
        std::fs::remove_file(&dir).ok();
        assert!(error.contains("no es un directorio"), "{error}");
    }

    #[test]
    fn every_table_and_the_leame_are_written_and_no_temp_file_is_left() {
        let dir = temp_dir("out");
        let schemas = Schemas::embedded();
        let tables = tables();
        let issues = crate::validate::validate(&tables, &schemas);
        let paths = write_tables(&tables, &issues, &dir).unwrap();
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
        assert!(leame.contains("los informes del laboratorio no traen este dato"));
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
}
