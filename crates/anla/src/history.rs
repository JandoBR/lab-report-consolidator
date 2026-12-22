use std::collections::{BTreeMap, BTreeSet};

use consucaribe_engine::parameter_key;

use crate::build::{merge_samples, reading_key};
use crate::mapping::unit_key;
use crate::schema::fold;
use crate::{date, Issue, Mapping, ProjectInfo, Report, ResultRow, Severity};

/// One monitoring of a well: a column of its table.
#[derive(Debug, Clone, PartialEq)]
pub struct HistorySample {
    pub date: String,
    pub time: String,
    pub report_number: String,
    pub sample_id: String,
}

/// One parameter: the values follow the order of the samples, empty when the
/// report of that date does not have it.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryRow {
    /// Identifies the same parameter and unit across wells.
    pub key: (String, String, String),
    pub name: String,
    /// Every name of the parameter: the printed ones and the one the project
    /// gives it.
    pub names: Vec<String>,
    pub unit: String,
    /// Analytical methods the reports print for it.
    pub methods: Vec<String>,
    pub values: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WellHistory {
    pub name: String,
    pub samples: Vec<HistorySample>,
    pub rows: Vec<HistoryRow>,
}

fn error(message: String) -> Issue {
    Issue {
        table: String::new(),
        row: None,
        field: String::new(),
        severity: Severity::Error,
        message,
        name: None,
        unit: None,
        suggestion: None,
    }
}

/// One table per well, parameters in rows and sampling dates in columns, with
/// the values and units as the reports print them. The same parameter in
/// another unit gets its own row: values are never converted here.
pub fn build_history(reports: &[Report], info: &ProjectInfo) -> (Vec<WellHistory>, Vec<Issue>) {
    let mapping = Mapping::groundwater();
    let mut issues = Vec::new();
    let mut samples = Vec::new();
    for report in merge_samples(reports, &mut issues) {
        let file = &report.file;
        if report.skipped_tables > 0 || report.identityless_tables > 0 {
            issues.push(error(format!(
                "{file}: tiene tablas de resultados que no se pudieron leer"
            )));
        }
        if !report.other_samples.is_empty() {
            issues.push(error(format!(
                "{file}: trae resultados de otras muestras, que no se incluyen"
            )));
        }
        if report.client_ref.trim().is_empty() {
            issues.push(error(format!(
                "{file}: no dice de qué pozo es; no se incluye"
            )));
        } else if !date::parse(&report.header.sample_date).is_some_and(|d| d.has_date) {
            issues.push(error(format!(
                "{file}: no trae la fecha de muestreo; no se incluye"
            )));
        } else {
            samples.push(report);
        }
    }

    let group_of = |result: &ResultRow| {
        let mapped = mapping.map_with_aliases(&result.name, &result.unit, &info.param_aliases);
        let group = if mapped.unmapped {
            parameter_key(&result.name)
        } else {
            format!("{} {}", mapped.code, mapped.ot_param)
        };
        (group, unit_key(&result.unit))
    };
    // Two names with the same code are one parameter renamed between reports,
    // unless a single report prints both: then they are different tests.
    let mut separate: BTreeSet<(String, String)> = BTreeSet::new();
    for report in &samples {
        let mut names: BTreeMap<(String, String), String> = BTreeMap::new();
        for result in &report.results {
            let own = parameter_key(&result.name);
            let first = names.entry(group_of(result)).or_insert_with(|| own.clone());
            if *first != own {
                separate.insert(group_of(result));
            }
        }
    }

    let mut wells: BTreeMap<String, (String, Vec<Report>)> = BTreeMap::new();
    for report in samples {
        let point = info.points.get(&report.client_ref);
        let or_printed = |value: Option<&String>| {
            value
                .map(|v| v.trim())
                .filter(|v| !v.is_empty())
                .unwrap_or(report.client_ref.trim())
                .to_string()
        };
        let id = or_printed(point.map(|p| &p.id_punto_m));
        let name = or_printed(point.map(|p| &p.nombre));
        wells
            .entry(id)
            .or_insert_with(|| (name, Vec::new()))
            .1
            .push(report);
    }

    let mut histories = Vec::new();
    for (name, mut reports) in wells.into_values() {
        reports.sort_by_cached_key(|r| {
            (
                date::parse(&r.header.sample_date).map(|d| d.value),
                date::parse(&r.header.sample_time).map(|d| d.value),
                r.sample_id.clone(),
            )
        });
        let mut rows: BTreeMap<(String, String, String), HistoryRow> = BTreeMap::new();
        for (column, report) in reports.iter().enumerate() {
            for result in &report.results {
                let shared = group_of(result);
                let own = if separate.contains(&shared) {
                    parameter_key(&result.name)
                } else {
                    String::new()
                };
                let mut names = vec![result.name.trim_start_matches('*').trim().to_string()];
                if own.is_empty() {
                    let printed = parameter_key(&result.name);
                    let given = info
                        .param_aliases
                        .iter()
                        .find(|(name, _)| parameter_key(name) == printed);
                    names.extend(given.map(|(_, target)| target.clone()));
                }
                let key = (shared.0, shared.1, own);
                let row = rows.entry(key.clone()).or_insert_with(|| HistoryRow {
                    key,
                    name: names[0].clone(),
                    names: Vec::new(),
                    unit: result.unit.trim().to_string(),
                    methods: Vec::new(),
                    values: vec![String::new(); reports.len()],
                });
                for name in names {
                    if !row.names.contains(&name) {
                        row.names.push(name);
                    }
                }
                let method = result.method.trim();
                if !method.is_empty() && !row.methods.iter().any(|m| fold(m) == fold(method)) {
                    row.methods.push(method.to_string());
                }
                let value = &mut row.values[column];
                if value.is_empty() {
                    *value = result.value.trim().to_string();
                } else if !result.value.trim().is_empty()
                    && reading_key(value) != reading_key(&result.value)
                {
                    issues.push(error(format!(
                        "{}: «{}» tiene dos valores («{}» y «{}»); se conserva el primero",
                        report.file, result.name, value, result.value
                    )));
                }
            }
        }
        let mut rows: Vec<HistoryRow> = rows.into_values().collect();
        rows.sort_by_cached_key(|row| (fold(&row.name), unit_key(&row.unit)));
        histories.push(WellHistory {
            name,
            samples: reports
                .iter()
                .map(|r| HistorySample {
                    date: r.header.sample_date.clone(),
                    time: r.header.sample_time.clone(),
                    report_number: r.header.report_number.clone(),
                    sample_id: r.sample_id.clone(),
                })
                .collect(),
            rows,
        });
    }
    (histories, issues)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ReportHeader;

    fn report(well: &str, sample: &str, date: &str, results: &[(&str, &str, &str)]) -> Report {
        Report {
            file: format!("{sample}.pdf"),
            client_ref: well.into(),
            sample_id: sample.into(),
            header: ReportHeader {
                sample_date: date.into(),
                ..Default::default()
            },
            results: results
                .iter()
                .map(|(name, unit, value)| ResultRow {
                    name: name.to_string(),
                    unit: unit.to_string(),
                    method: String::new(),
                    reference: String::new(),
                    value: value.to_string(),
                })
                .collect(),
            skipped_tables: 0,
            identityless_tables: 0,
            other_samples: Vec::new(),
        }
    }

    fn history(reports: &[Report]) -> (Vec<WellHistory>, Vec<Issue>) {
        build_history(reports, &ProjectInfo::default())
    }

    #[test]
    fn one_table_per_well_with_dates_in_order_and_values_as_printed() {
        let (wells, issues) = history(&[
            report(
                "Pozo 1",
                "2",
                "2026-04-13",
                &[("ALUMINIO TOTAL", "mg Al/L", "1,713")],
            ),
            report(
                "Pozo 1",
                "1",
                "2025-03-26",
                &[
                    ("ALUMINIO TOTAL", "mg Al/L", "<0,300"),
                    ("NITRATO", "mg N-NO3/L", "0,61"),
                ],
            ),
            report(
                "Pozo 2",
                "3",
                "2026-04-13",
                &[("ALUMINIO TOTAL", "mg Al/L", "2")],
            ),
        ]);
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(wells.len(), 2);
        let dates: Vec<&str> = wells[0].samples.iter().map(|s| s.date.as_str()).collect();
        assert_eq!(dates, ["2025-03-26", "2026-04-13"]);
        assert_eq!(wells[0].rows[0].values, ["<0,300", "1,713"]);
        assert_eq!(wells[0].rows[1].values, ["0,61", ""]);
    }

    #[test]
    fn another_unit_gets_its_own_row() {
        let (wells, _) = history(&[
            report(
                "Pozo 1",
                "1",
                "2025-03-26",
                &[("NITRATO", "mg N-NO3/L", "1")],
            ),
            report(
                "Pozo 1",
                "2",
                "2026-03-26",
                &[("NITRATO", "mg NO3/L", "4,4")],
            ),
        ]);
        assert_eq!(wells[0].rows.len(), 2);
    }

    #[test]
    fn names_with_one_code_never_mix_when_a_report_prints_both() {
        let mut info = ProjectInfo::default();
        info.param_aliases
            .insert("PRUEBA B".into(), "SULFATOS".into());
        let a = ("SULFATOS", "mg/L", "1");
        let b = ("PRUEBA B", "mg/L", "2");
        let values = |reports: &[Report]| -> Vec<Vec<String>> {
            let (wells, issues) = build_history(reports, &info);
            assert!(issues.is_empty(), "{issues:?}");
            wells[0].rows.iter().map(|r| r.values.clone()).collect()
        };
        let renamed = [
            report("Pozo 1", "1", "2025-03-26", &[a]),
            report("Pozo 1", "2", "2026-03-26", &[b]),
        ];
        assert_eq!(values(&renamed), [["1", "2"]]);
        let both = [
            report("Pozo 1", "1", "2025-03-26", &[a]),
            report("Pozo 1", "2", "2026-03-26", &[b, a]),
        ];
        assert_eq!(values(&both), [["", "2"], ["1", "1"]]);
    }

    #[test]
    fn two_samples_of_the_same_day_keep_their_columns() {
        let (wells, _) = history(&[
            report("Pozo 1", "1", "2026-03-26", &[("SULFATOS", "mg/L", "1")]),
            report("Pozo 1", "2", "2026-03-26", &[("SULFATOS", "mg/L", "2")]),
        ]);
        assert_eq!(wells[0].rows[0].values, ["1", "2"]);
    }

    #[test]
    fn a_report_without_date_is_an_error_and_is_left_out() {
        let (wells, issues) = history(&[report("Pozo 1", "1", "", &[("SULFATOS", "mg/L", "1")])]);
        assert!(wells.is_empty());
        assert_eq!(issues[0].severity, Severity::Error);
    }

    #[test]
    fn an_empty_cell_never_competes_with_a_value() {
        for values in [["", "5"], ["5", ""]] {
            let results = values.map(|value| ("SULFATOS", "mg/L", value));
            let (wells, issues) = history(&[report("Pozo 1", "1", "2026-03-26", &results)]);
            assert!(issues.is_empty(), "{issues:?}");
            assert_eq!(wells[0].rows[0].values, ["5"]);
        }
    }
}
