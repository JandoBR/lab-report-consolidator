use std::collections::{BTreeMap, BTreeSet};

use regex::Regex;

use crate::mapping::ot_label;
use crate::validate::{Issue, Severity};
use crate::Tables;

const MISSING_REASON: &str = "los informes del laboratorio no traen este dato";
const PROJECT_REASON: &str = "no está en los informes ni en los datos del proyecto";

/// Fields the project data can fill in: the reports never carry them, but they
/// are not out of reach either.
fn not_in_reports_nor_project(field: &str) -> bool {
    field.starts_with("COOR_")
        || matches!(
            field,
            "EXPEDIENTE"
                | "OPERADOR"
                | "PROYECTO"
                | "LABORAT"
                | "COD_LAB"
                | "NUM_ACT_AD"
                | "FEC_ACT_AD"
                | "ART_ACT_AD"
                | "DEPTO"
                | "MUNICIPIO"
                | "CAR"
                | "TIPO_PUNTO"
                | "FC_MON_SUB"
                | "T_MUEST"
                | "VEREDA"
                | "ID_RELACIO"
                | "COTA"
        )
}

fn missing_reason(field: &str) -> &'static str {
    if not_in_reports_nor_project(field) {
        PROJECT_REASON
    } else {
        MISSING_REASON
    }
}

fn missing_count(message: &str) -> usize {
    let digits: String = message
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().unwrap_or(0)
}

fn section(out: &mut String, title: &str, lines: &[String]) {
    out.push_str(title);
    out.push('\n');
    if lines.is_empty() {
        out.push_str("   (ninguno)\n");
    }
    for line in lines {
        out.push_str("   ");
        out.push_str(line);
        out.push('\n');
    }
    out.push('\n');
}

pub(crate) fn render(tables: &Tables, issues: &[Issue]) -> String {
    let mut out = String::new();
    out.push_str("LEAME\n");
    out.push_str("Tablas ANLA de aguas subterráneas\n\n");
    out.push_str(
        "Este archivo reúne, agrupado, lo que los informes del laboratorio no traen, \
los parámetros que van como Otro (1081), las conversiones aplicadas y los valores \
derivados por el consolidador. El número de filas afectadas va entre paréntesis.\n\n",
    );

    let mut missing: BTreeSet<String> = BTreeSet::new();
    for issue in issues {
        if issue.severity != Severity::Pending
            || !issue.message.starts_with("campo obligatorio vacío")
        {
            continue;
        }
        missing.insert(format!(
            "{} · {}: {} fila(s); {}",
            issue.table,
            issue.field,
            missing_count(&issue.message),
            missing_reason(&issue.field)
        ));
    }
    let lines: Vec<String> = missing.into_iter().collect();
    section(&mut out, "1. Campos obligatorios vacíos", &lines);

    let mut reasons: BTreeMap<String, String> = BTreeMap::new();
    for issue in issues {
        if issue.severity != Severity::Pending || issue.field != "PARAMETRO" {
            continue;
        }
        let (Some(name), Some(unit)) = (issue.name.as_deref(), issue.unit.as_deref()) else {
            continue;
        };
        let reason = if issue.message.contains("no coincide con la de la regla") {
            "la unidad del informe no coincide con la del código"
        } else if issue.message.contains("no tiene código") {
            "el diccionario no tiene un código propio; se conserva la unidad del informe"
        } else {
            continue;
        };
        reasons.insert(ot_label(name, unit), reason.to_string());
    }
    let mut otro: BTreeMap<String, (usize, BTreeSet<String>)> = BTreeMap::new();
    for row in &tables.param.rows {
        if tables.param.get(row, "PARAMETRO") != "1081" {
            continue;
        }
        let label = tables.param.get(row, "OT_PARAM").to_string();
        let entry = otro.entry(label).or_default();
        entry.0 += 1;
        entry
            .1
            .insert(tables.param.get(row, "ID_MUESTRA").to_string());
    }
    let mut lines = Vec::new();
    for (label, (rows, samples)) in otro {
        let reason = reasons.get(&label).cloned().unwrap_or_else(|| {
            "el diccionario no tiene un código propio; se conserva la unidad del informe"
                .to_string()
        });
        lines.push(format!(
            "«{label}»: {rows} fila(s) en {} muestra(s); {reason}",
            samples.len()
        ));
    }
    section(&mut out, "2. Parámetros enviados como Otro (1081)", &lines);

    let conversion = Regex::new(r"«([^»]+)» \(([^)]*)\): .* ×([0-9.]+) \(([^)]*)\)$").unwrap();
    let mut conversions: BTreeMap<String, usize> = BTreeMap::new();
    for issue in issues {
        if issue.severity != Severity::Info {
            continue;
        }
        if let Some(captures) = conversion.captures(&issue.message) {
            let line = format!(
                "«{}» ({}): ×{}; {}",
                &captures[1], &captures[2], &captures[3], &captures[4]
            );
            *conversions.entry(line).or_insert(0) += 1;
        }
    }
    let lines: Vec<String> = conversions
        .into_iter()
        .map(|(line, rows)| format!("{line} — {rows} fila(s)"))
        .collect();
    section(&mut out, "3. Conversiones aplicadas", &lines);

    let not_detected = Regex::new(r"«([^»]+)»: no detectado").unwrap();
    let mut nd: BTreeMap<String, usize> = BTreeMap::new();
    for issue in issues {
        if issue.severity != Severity::Pending {
            continue;
        }
        if let Some(captures) = not_detected.captures(&issue.message) {
            *nd.entry(captures[1].to_string()).or_insert(0) += 1;
        }
    }
    let omitted = Regex::new(r"«([^»]+)»: no detectado \(ND\); la fila no se incluye").unwrap();
    let mut skipped: BTreeMap<String, usize> = BTreeMap::new();
    for issue in issues {
        if let Some(captures) = omitted.captures(&issue.message) {
            *skipped.entry(captures[1].to_string()).or_insert(0) += 1;
        }
    }
    let mut lines: Vec<String> = nd
        .into_iter()
        .map(|(name, rows)| {
            format!(
                "«{name}»: {rows} fila(s); el informe no trae el límite, VALOR_MED y LIM_DETECC quedan vacíos"
            )
        })
        .collect();
    lines.extend(skipped.into_iter().map(|(name, rows)| {
        format!(
            "«{name}»: {rows} resultado(s) ND sin límite en el informe; esas filas no se incluyen"
        )
    }));
    section(&mut out, "4. Resultados ND (no detectado)", &lines);

    let mut merges: BTreeMap<String, usize> = BTreeMap::new();
    for issue in issues {
        if issue.severity != Severity::Info || !issue.message.starts_with("informe complementario ")
        {
            continue;
        }
        *merges.entry(issue.message.clone()).or_insert(0) += 1;
    }
    let lines: Vec<String> = merges
        .into_iter()
        .map(|(message, times)| {
            if times > 1 {
                format!("{message} (×{times})")
            } else {
                message
            }
        })
        .collect();
    section(&mut out, "5. Informes complementarios sumados", &lines);

    let derived = Regex::new(r"ID_PUNTO_M «([^»]+)» derivado del nombre «([^»]+)»").unwrap();
    let mut ids: BTreeMap<(String, String), usize> = BTreeMap::new();
    for issue in issues {
        if issue.severity != Severity::Info || !issue.message.contains("derivado del nombre") {
            continue;
        }
        if let Some(captures) = derived.captures(&issue.message) {
            *ids.entry((captures[1].to_string(), captures[2].to_string()))
                .or_insert(0) += 1;
        }
    }
    let lines: Vec<String> = ids
        .into_iter()
        .map(|((id, reference), reports)| {
            format!(
                "ID_PUNTO_M «{id}» derivado del nombre «{reference}»; confírmalo — {reports} informe(s)"
            )
        })
        .collect();
    section(&mut out, "6. ID_PUNTO_M derivados del nombre", &lines);

    let mut errors: BTreeMap<String, usize> = BTreeMap::new();
    for issue in issues.iter().filter(|i| i.severity == Severity::Error) {
        let place = match (issue.table.as_str(), issue.field.as_str()) {
            ("", field) => field.to_string(),
            (table, "") => table.to_string(),
            (table, field) => format!("{table} · {field}"),
        };
        *errors
            .entry(format!("{place}: {}", issue.message))
            .or_insert(0) += 1;
    }
    if !errors.is_empty() {
        let lines: Vec<String> = errors
            .into_iter()
            .map(|(line, times)| {
                if times > 1 {
                    format!("{line} (×{times})")
                } else {
                    line
                }
            })
            .collect();
        section(
            &mut out,
            "7. Datos por corregir (un valor que no se puede leer queda vacío)",
            &lines,
        );
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::{build_tables, ProjectInfo, Report, ResultRow};
    use crate::header::ReportHeader;
    use crate::validate::validate;
    use crate::Schemas;

    fn row(name: &str, unit: &str, value: &str) -> ResultRow {
        ResultRow {
            name: name.into(),
            unit: unit.into(),
            method: "x".into(),
            reference: String::new(),
            value: value.into(),
        }
    }

    fn report(sample: &str, results: Vec<ResultRow>) -> Report {
        Report {
            file: "a.pdf".into(),
            client_ref: "Pozo 1".into(),
            sample_id: sample.into(),
            header: ReportHeader {
                sample_date: "2026-03-09".into(),
                sample_time: "08:45".into(),
                ..Default::default()
            },
            results,
            skipped_tables: 0,
            identityless_tables: 0,
            other_samples: Vec::new(),
        }
    }

    fn leame(tables: &Tables, issues: &[Issue]) -> String {
        let mut all = issues.to_vec();
        all.extend(validate(tables, &Schemas::embedded()));
        render(tables, &all)
    }

    #[test]
    fn groups_missing_fields_conversions_and_other_parameters() {
        let schemas = Schemas::embedded();
        let reports = vec![
            report("100", vec![row("NITRATO", "mg N-NO3/L", "0,61")]),
            report("200", vec![row("NITRATO", "mg N-NO3/L", "1,23")]),
            report(
                "300",
                vec![
                    row("CARBONATOS", "mg CaCO3/L", "ND"),
                    row("SULFATOS", "mg/L", "ND"),
                ],
            ),
            report("400", vec![row("AMONIACO", "mg NH3/L", "11,0")]),
        ];
        let (tables, issues) = build_tables(&reports, &ProjectInfo::default(), &schemas);
        let text = leame(&tables, &issues);
        assert!(text.starts_with("LEAME\n"));
        assert!(text.contains("los informes del laboratorio no traen este dato"));
        assert!(text.contains(
            "MuestreoFisicoquimSubterTB · LABORAT: 4 fila(s); no está en los informes ni en los datos del proyecto"
        ));
        assert!(!text.contains("ERRO_ANALI"));
        assert!(text.contains(
            "PuntoMuestreoAguaSubter · COOR_ESTE: 1 fila(s); no está en los informes ni en los datos del proyecto"
        ));
        assert!(text.contains("«NITRATO» (mg N-NO3/L): ×4.4268; mg N-NO3/L a mg NO3/L — 2 fila(s)"));
        assert!(
            text.contains(
                "«Amoníaco, mg NH3/L»: 1 fila(s) en 1 muestra(s); el diccionario no tiene un código propio"
            )
        );
        assert!(text.contains("«SULFATOS»: 1 fila(s); el informe no trae el límite"));
        assert!(text.contains(
            "«CARBONATOS»: 1 resultado(s) ND sin límite en el informe; esas filas no se incluyen"
        ));
        assert!(text.contains(
            "ID_PUNTO_M «POZO_1» derivado del nombre «Pozo 1»; confírmalo — 4 informe(s)"
        ));
    }

    #[test]
    fn explains_why_an_other_parameter_was_not_mapped() {
        let schemas = Schemas::embedded();
        let reports = vec![
            report("100", vec![row("SULFATOSS", "mg/L", "10")]),
            report("200", vec![row("ALCALINIDAD", "mg/L", "10")]),
        ];
        let (tables, issues) = build_tables(&reports, &ProjectInfo::default(), &schemas);
        let text = leame(&tables, &issues);
        assert!(
            text.contains(
                "«SULFATOSS, mg/L»: 1 fila(s) en 1 muestra(s); el diccionario no tiene un código propio; se conserva la unidad del informe"
            ),
            "{text}"
        );
        assert!(
            text.contains(
                "«ALCALINIDAD, mg/L»: 1 fila(s) en 1 muestra(s); la unidad del informe no coincide con la del código"
            ),
            "{text}"
        );
        assert!(!text.contains("«ALCALINIDAD, mg/L»: 1 fila(s) en 1 muestra(s); el diccionario"));
    }

    #[test]
    fn lists_municipio_as_a_project_field() {
        let schemas = Schemas::embedded();
        let reports = vec![report("100", vec![row("NITRATO", "mg N-NO3/L", "0,61")])];
        let (tables, issues) = build_tables(&reports, &ProjectInfo::default(), &schemas);
        let text = leame(&tables, &issues);
        assert!(
            text.contains(
                "PuntoMuestreoAguaSubter · MUNICIPIO: 1 fila(s); no está en los informes ni en los datos del proyecto"
            ),
            "{text}"
        );
    }

    #[test]
    fn lists_the_supplementary_merges() {
        let schemas = Schemas::embedded();
        let mut main = report("100", vec![row("NITRATO", "mg N-NO3/L", "0,61")]);
        main.file = "a.pdf".into();
        let mut extra = report("100", vec![row("SULFATOS", "mg/L", "30")]);
        extra.file = "b.pdf".into();
        extra.header.sample_date = String::new();
        let (tables, issues) = build_tables(&[main, extra], &ProjectInfo::default(), &schemas);
        let text = leame(&tables, &issues);
        assert!(text.contains(
            "informe complementario b.pdf de la muestra 100: se agregan 1 lectura(s) a a.pdf"
        ));
    }

    #[test]
    fn errors_are_listed_only_when_there_are_any() {
        let schemas = Schemas::embedded();
        let reports = vec![report("100", vec![row("NITRATO", "mg N-NO3/L", "0,61")])];
        let (tables, _) = build_tables(&reports, &ProjectInfo::default(), &schemas);
        assert!(!render(&tables, &[]).contains("7. Datos por corregir"));
        let error = Issue {
            table: "Tabla".into(),
            row: Some(1),
            field: "COTA".into(),
            severity: Severity::Error,
            message: "no es un número".into(),
            name: None,
            unit: None,
            suggestion: None,
        };
        let text = render(&tables, &[error.clone(), error]);
        assert!(
            text.contains("Tabla · COTA: no es un número (×2)"),
            "{text}"
        );
    }
}
