use std::collections::BTreeSet;

use crate::schema::Schemas;
use crate::{AnlaTable, Tables};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// The table breaks the dictionary (size, domain, key, type).
    Error,
    /// A mandatory field that the reports cannot provide: stays empty.
    Pending,
    Info,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Issue {
    pub table: String,
    /// 1-based row of the data, without the header.
    pub row: Option<usize>,
    pub field: String,
    pub severity: Severity,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
}

fn issue(table: &AnlaTable, row: usize, field: &str, severity: Severity, message: String) -> Issue {
    Issue {
        table: table.schema.table.clone(),
        row: Some(row + 1),
        field: field.into(),
        severity,
        message,
        name: None,
        unit: None,
        suggestion: None,
    }
}

fn is_date(text: &str) -> bool {
    crate::date::parse(text).is_some()
}

fn check_table(table: &AnlaTable, schemas: &Schemas, issues: &mut Vec<Issue>) {
    let mut missing: Vec<(String, usize)> = Vec::new();
    for (r, row) in table.rows.iter().enumerate() {
        for (c, field) in table.schema.fields.iter().enumerate() {
            let value = row[c].trim();
            if value.is_empty() {
                if field.is_required() {
                    match missing.iter_mut().find(|(n, _)| *n == field.name) {
                        Some((_, n)) => *n += 1,
                        None => missing.push((field.name.clone(), 1)),
                    }
                }
                continue;
            }
            if field.kind == "String" {
                if let Some(size) = field.size {
                    if value.chars().count() > size as usize {
                        let shown: String = value.chars().take(80).collect();
                        let more = if shown.len() < value.len() { "…" } else { "" };
                        issues.push(issue(
                            table,
                            r,
                            &field.name,
                            Severity::Error,
                            format!("«{shown}{more}» supera los {size} caracteres"),
                        ));
                    }
                }
            }
            if field.is_numeric() && value.replace(',', ".").parse::<f64>().is_err() {
                issues.push(issue(
                    table,
                    r,
                    &field.name,
                    Severity::Error,
                    format!("«{value}» no es un número"),
                ));
            }
            if field.is_integer() {
                if let Ok(n) = value.replace(',', ".").parse::<f64>() {
                    if n.fract() != 0.0 {
                        issues.push(issue(
                            table,
                            r,
                            &field.name,
                            Severity::Error,
                            format!("«{value}» no es un entero"),
                        ));
                    }
                }
            }
            if field.kind == "Date" && !is_date(value) {
                issues.push(issue(
                    table,
                    r,
                    &field.name,
                    Severity::Error,
                    format!("«{value}» no es una fecha"),
                ));
            }
            if let Some(domain) = &field.domain {
                let known = schemas
                    .domains
                    .get(domain)
                    .is_some_and(|d| d.iter().any(|v| v.code == value));
                if !known {
                    issues.push(issue(
                        table,
                        r,
                        &field.name,
                        Severity::Error,
                        format!("«{value}» no está en {domain}"),
                    ));
                }
            }
        }
    }
    for (field, count) in missing {
        issues.push(Issue {
            table: table.schema.table.clone(),
            row: None,
            field: field.clone(),
            severity: Severity::Pending,
            message: format!("campo obligatorio vacío en {count} fila(s)"),
            name: None,
            unit: None,
            suggestion: None,
        });
    }
}

fn values(table: &AnlaTable, field: &str) -> BTreeSet<String> {
    table
        .rows
        .iter()
        .map(|r| table.get(r, field).to_string())
        .filter(|v| !v.is_empty())
        .collect()
}

pub fn validate_other_acts(acts: &[crate::Act]) -> Vec<Issue> {
    let mut first: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    let mut reported: BTreeSet<String> = BTreeSet::new();
    let mut issues = Vec::new();
    for act in acts {
        let trimmed = act.num_act_ad.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = trimmed.to_lowercase();
        if let Some(original) = first.get(&key) {
            if reported.insert(key) {
                issues.push(Issue {
                    table: "PuntoMuestreoAguaSubter".into(),
                    row: None,
                    field: "NUM_ACT_AD".into(),
                    severity: Severity::Error,
                    message: format!("hay dos actos con el número «{original}»; cambia uno"),
                    name: None,
                    unit: None,
                    suggestion: None,
                });
            }
        } else {
            first.insert(key, trimmed.to_string());
        }
    }
    issues
}

/// Checks the dictionary rules and the keys between the three tables.
pub fn validate(tables: &Tables, schemas: &Schemas) -> Vec<Issue> {
    let mut issues = Vec::new();
    for table in [&tables.punto, &tables.muestreo, &tables.param] {
        check_table(table, schemas, &mut issues);
    }

    let points = values(&tables.punto, "ID_PUNTO_M");
    let samples = values(&tables.muestreo, "ID_MUESTRA");
    let with_params = values(&tables.param, "ID_MUESTRA");
    for (r, row) in tables.muestreo.rows.iter().enumerate() {
        let point = tables.muestreo.get(row, "ID_PUNTO_M");
        if !points.contains(point) {
            issues.push(issue(
                &tables.muestreo,
                r,
                "ID_PUNTO_M",
                Severity::Error,
                format!("«{point}» no existe en PuntoMuestreoAguaSubter"),
            ));
        }
        let sample = tables.muestreo.get(row, "ID_MUESTRA");
        if !with_params.contains(sample) {
            issues.push(issue(
                &tables.muestreo,
                r,
                "ID_MUESTRA",
                Severity::Error,
                format!("la muestra «{sample}» no tiene parámetros"),
            ));
        }
    }
    for (r, row) in tables.param.rows.iter().enumerate() {
        let sample = tables.param.get(row, "ID_MUESTRA");
        if !samples.contains(sample) {
            issues.push(issue(
                &tables.param,
                r,
                "ID_MUESTRA",
                Severity::Error,
                format!("«{sample}» no existe en MuestreoFisicoquimSubterTB"),
            ));
        }
    }
    let mut seen = BTreeSet::new();
    for (r, row) in tables.punto.rows.iter().enumerate() {
        if !seen.insert(tables.punto.get(row, "ID_PUNTO_M").to_string()) {
            issues.push(issue(
                &tables.punto,
                r,
                "ID_PUNTO_M",
                Severity::Error,
                format!(
                    "ID_PUNTO_M repetido: «{}»",
                    tables.punto.get(row, "ID_PUNTO_M")
                ),
            ));
        }
    }
    let mut seen = BTreeSet::new();
    for (r, row) in tables.muestreo.rows.iter().enumerate() {
        if !seen.insert(tables.muestreo.get(row, "ID_MUESTRA").to_string()) {
            issues.push(issue(
                &tables.muestreo,
                r,
                "ID_MUESTRA",
                Severity::Error,
                "muestra repetida".into(),
            ));
        }
    }
    let mut seen = BTreeSet::new();
    for (r, row) in tables.param.rows.iter().enumerate() {
        let key = format!(
            "{}|{}|{}",
            tables.param.get(row, "ID_MUESTRA"),
            tables.param.get(row, "PARAMETRO"),
            tables.param.get(row, "OT_PARAM")
        );
        if !seen.insert(key) {
            issues.push(issue(
                &tables.param,
                r,
                "PARAMETRO",
                Severity::Error,
                "parámetro repetido en la muestra".into(),
            ));
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::{build_tables, Act, ProjectInfo, Report, ResultRow};
    use crate::header::ReportHeader;

    fn tables(sample: &str, unit: &str) -> Tables {
        let report = Report {
            file: "a.pdf".into(),
            client_ref: "Pozo 1".into(),
            sample_id: sample.into(),
            header: ReportHeader {
                sample_date: "2026-03-09".into(),
                ..Default::default()
            },
            results: vec![ResultRow {
                name: "SULFATOS".into(),
                unit: unit.into(),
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

    #[test]
    fn complete_keys_have_no_errors() {
        let issues = validate(&tables("1", "mg/L"), &Schemas::embedded());
        assert!(
            !issues.iter().any(|i| i.severity == Severity::Error),
            "{issues:?}"
        );
        assert!(issues.iter().any(
            |i| i.severity == Severity::Pending && i.field == "EXPEDIENTE" || i.field == "OPERADOR"
        ));
    }

    #[test]
    fn orphans_and_bad_domains_are_errors() {
        let schemas = Schemas::embedded();
        let mut t = tables("1", "mg/L");
        let (sample, parameter) = (t.param.col("ID_MUESTRA"), t.param.col("PARAMETRO"));
        t.param.rows[0][sample] = "999".into();
        t.param.rows[0][parameter] = "9999".into();
        let issues = validate(&t, &schemas);
        let text: Vec<&str> = issues.iter().map(|i| i.message.as_str()).collect();
        assert!(text
            .iter()
            .any(|m| m.contains("no existe en MuestreoFisicoquimSubterTB")));
        assert!(text.iter().any(|m| m.contains("no tiene parámetros")));
        assert!(text.iter().any(|m| m.contains("no está en Dom_Parametro")));
    }

    #[test]
    fn a_repeated_point_id_is_an_error() {
        let schemas = Schemas::embedded();
        let mut t = tables("1", "mg/L");
        let row = t.punto.rows[0].clone();
        t.punto.rows.push(row);
        let issues = validate(&t, &schemas);
        assert!(issues.iter().any(|i| i.severity == Severity::Error
            && i.field == "ID_PUNTO_M"
            && i.message.contains("repetido")));
    }

    #[test]
    fn issues_serialize_the_optional_parameter_fields_only_when_set() {
        let plain = Issue {
            table: "ParamFisicoquimSubterTB".into(),
            row: None,
            field: "PARAMETRO".into(),
            severity: Severity::Pending,
            message: "m".into(),
            name: None,
            unit: None,
            suggestion: None,
        };
        let value = serde_json::to_value(&plain).unwrap();
        assert!(value.get("name").is_none());
        assert!(value.get("unit").is_none());
        assert!(value.get("suggestion").is_none());
        let detailed = Issue {
            name: Some("SULFATOSS".into()),
            unit: Some("mg/L".into()),
            suggestion: Some("SULFATOS".into()),
            ..plain
        };
        let value = serde_json::to_value(&detailed).unwrap();
        assert_eq!(value["name"], "SULFATOSS");
        assert_eq!(value["unit"], "mg/L");
        assert_eq!(value["suggestion"], "SULFATOS");
    }

    #[test]
    fn duplicate_other_act_numbers_are_reported_once_trimmed_and_case_insensitive() {
        let acts = vec![
            Act {
                num_act_ad: "816".into(),
                ..Default::default()
            },
            Act {
                num_act_ad: " 816 ".into(),
                ..Default::default()
            },
            Act {
                num_act_ad: "ABC".into(),
                ..Default::default()
            },
            Act {
                num_act_ad: "abc".into(),
                ..Default::default()
            },
            Act {
                num_act_ad: "  816".into(),
                ..Default::default()
            },
        ];
        let issues = validate_other_acts(&acts);
        assert_eq!(issues.len(), 2, "{issues:?}");
        assert_eq!(issues[0].table, "PuntoMuestreoAguaSubter");
        assert_eq!(issues[0].row, None);
        assert_eq!(issues[0].field, "NUM_ACT_AD");
        assert_eq!(issues[0].severity, Severity::Error);
        assert_eq!(
            issues[0].message,
            "hay dos actos con el número «816»; cambia uno"
        );
        assert_eq!(
            issues[1].message,
            "hay dos actos con el número «ABC»; cambia uno"
        );

        let info = ProjectInfo {
            otros_actos: acts,
            ..Default::default()
        };
        let (_, built) = build_tables(&[], &info, &Schemas::embedded());
        let found: Vec<_> = built
            .iter()
            .filter(|i| i.message.starts_with("hay dos actos"))
            .collect();
        assert_eq!(found.len(), 2, "{built:?}");
        assert!(found.iter().all(|i| i.severity == Severity::Error
            && i.table == "PuntoMuestreoAguaSubter"
            && i.row.is_none()
            && i.field == "NUM_ACT_AD"));
    }

    #[test]
    fn dates_accept_the_same_formats_as_the_writer() {
        let schemas = Schemas::embedded();
        let mut t = tables("1", "mg/L");
        let analysis = t.muestreo.col("FEC_ANALIS");
        let taken = t.muestreo.col("FEC_TOM");
        t.muestreo.rows[0][analysis] = "2026-03-10 08:45:12".into();
        t.muestreo.rows[0][taken] = "8:45".into();
        let issues = validate(&t, &schemas);
        assert!(
            !issues.iter().any(|i| i.message.contains("no es una fecha")),
            "{issues:?}"
        );
    }
}
