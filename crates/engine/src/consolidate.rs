use std::collections::HashMap;

use crate::models::{header_signature, normalize_text, GroupEntry, Table, TableGroup};
use crate::settings::{ExtractionSettings, GroupRule};

/// Marker that separates the assigned program inside the group signature.
pub const PROGRAM_SEPARATOR: &str = "#prog:";

/// Marker that separates the parameter of a subcontracted table inside the
/// group signature.
pub const PARAMETER_SEPARATOR: &str = "#param:";

/// Different headers under which a laboratory delivers the **same** kind of
/// table (variant → usual name). Only the full header counts: a lone
/// `DESCRIPCIÓN` column in another table is left alone.
const HEADER_VARIANTS: &[(&[&str], &[&str])] = &[(
    &[
        "ACREDITACIÓN",
        "MÉTODO REFERENCIA",
        "DESCRIPCIÓN",
        "MÉTODO ANALÍTICO",
        "UNIDADES",
        "RESULTADO",
    ],
    &[
        "ACREDITACIÓN",
        "MÉTODO",
        "VARIABLE",
        "TECNICA",
        "UNIDADES",
        "RESULTADO",
    ],
)];

/// If `header` is a known variant of another header, returns the usual one
/// (same columns, in the same order, with other names).
pub fn canonical_header(header: &[String]) -> Option<Vec<String>> {
    let signature = header_signature(header, true);
    HEADER_VARIANTS.iter().find_map(|(variant, usual)| {
        let variant: Vec<String> = variant.iter().map(|cell| cell.to_string()).collect();
        (header_signature(&variant, true) == signature)
            .then(|| usual.iter().map(|cell| cell.to_string()).collect())
    })
}

/// Program label of a sample, according to the `rules`. It is looked up in
/// `Referencia Cliente` and in the file name. Returns `""` if no rule matches
/// (in which case the group is not split by program).
pub fn program_for(source: &str, metadata: &[(String, String)], rules: &[GroupRule]) -> String {
    program_for_table(source, metadata, &[], rules)
}

/// Same as [`program_for`], but also looks at the table header and at the
/// table caption (`_tabla`). Some reports have no `Referencia Cliente` and a
/// generic file name, so the table itself is the only way to classify them.
pub fn program_for_table(
    source: &str,
    metadata: &[(String, String)],
    header: &[String],
    rules: &[GroupRule],
) -> String {
    // The PMA cards are recognised by their own header, so site rules do not
    // need to know about them.
    if header == crate::pma::PMA_HEADER {
        return "pma".to_string();
    }
    if rules.is_empty() {
        return String::new();
    }
    let mut parts = vec![source.to_string()];
    for (key, value) in metadata {
        if key == "Referencia Cliente" || key == "_tabla" {
            parts.push(value.clone());
        }
    }
    if !header.is_empty() {
        parts.push(
            header
                .iter()
                .filter(|cell| !cell.trim().is_empty())
                .cloned()
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    let haystack = normalize_text(&parts.join(" "), true);
    for rule in rules {
        let needle = normalize_text(&rule.contains, true);
        if !needle.is_empty() && haystack.contains(&needle) {
            return rule.program.clone();
        }
    }
    String::new()
}

/// Program assigned to a group signature (the `#prog:<program>` token), if
/// there is one. Used to group/label in the interface.
pub fn program_of_signature(signature: &[String]) -> Option<String> {
    signature.iter().find_map(|part| {
        part.strip_prefix(PROGRAM_SEPARATOR)
            .filter(|program| !program.is_empty())
            .map(|program| program.to_string())
    })
}

/// Reports of the subcontracted series (`R 425522 …`).
pub fn is_contracted_source(name: &str) -> bool {
    let rest = name.trim_start();
    rest.strip_prefix('R')
        .is_some_and(|tail| tail.trim_start().starts_with(|c: char| c.is_ascii_digit()))
}

/// Parameter a subcontracted table is about (`Molibdeno`, `Mercurio`), taken
/// from its first non-empty row. `None` for tables without a `Parámetro`
/// column (e.g. the sample-id list).
pub fn contracted_parameter(header: &[String], rows: &[Vec<String>]) -> Option<String> {
    let column = header
        .iter()
        .position(|cell| normalize_text(cell, true) == "parametro")?;
    let value = rows
        .iter()
        .find_map(|row| row.get(column).filter(|value| !value.trim().is_empty()))?;
    let cleaned = value.replace('*', "");
    let cleaned = cleaned.trim();
    let cleaned = if cleaned.to_lowercase().ends_with("total") {
        cleaned[..cleaned.len() - 5].trim()
    } else {
        cleaned
    };
    let mut chars = cleaned.chars();
    let title = match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase(),
        None => return None,
    };
    (!title.is_empty()).then_some(title)
}

/// Group signature: the normalized header (the usual one, if a variant
/// arrived) plus the program, if there is one. That way two tables with the
/// same header but from different programs are not merged.
pub fn group_signature(
    header: &[String],
    program: &str,
    settings: &ExtractionSettings,
) -> Vec<String> {
    let usual = canonical_header(header);
    let header = usual.as_deref().unwrap_or(header);
    let mut signature = header_signature(header, settings.group_ignore_accents);
    if !program.is_empty() {
        signature.push(format!("{PROGRAM_SEPARATOR}{program}"));
    }
    signature
}

/// Signature of a table: the usual header + program, plus the parameter when
/// it comes from the subcontracted series. Each parameter is then its own
/// group instead of every `R …` table sharing one header being merged.
pub fn table_group_signature(table: &Table, settings: &ExtractionSettings) -> Vec<String> {
    let program = program_for_table(
        &table.source,
        &table.metadata,
        &table.header,
        &settings.group_rules,
    );
    let mut signature = group_signature(&table.header, &program, settings);
    if is_contracted_source(&table.source) {
        if let Some(parameter) = contracted_parameter(&table.header, &table.rows) {
            signature.push(format!(
                "{PARAMETER_SEPARATOR}{}",
                normalize_text(&parameter, true)
            ));
        }
    }
    signature
}

/// Key under which a group's per-type configuration is saved. The parameter
/// is not part of the table type, so every parameter of the subcontracted
/// series shares the configuration (and old saved keys keep working).
pub fn config_key(signature: &[String]) -> String {
    let parts: Vec<String> = signature
        .iter()
        .filter(|part| !part.starts_with(PARAMETER_SEPARATOR))
        .cloned()
        .collect();
    parts.join("\u{1f}")
}

pub fn consolidate(tables: &[Table], settings: &ExtractionSettings) -> Vec<TableGroup> {
    let mut groups: Vec<TableGroup> = Vec::new();
    let mut index: HashMap<Vec<String>, usize> = HashMap::new();

    for table in tables {
        let key = table_group_signature(table, settings);
        let group_index = match index.get(&key) {
            Some(&i) => i,
            None => {
                groups.push(TableGroup {
                    signature: key.clone(),
                    // With the usual header, the sheet and the configuration
                    // do not depend on which report arrived first.
                    header: canonical_header(&table.header).unwrap_or_else(|| table.header.clone()),
                    metadata_keys: Vec::new(),
                    is_result: table.is_result,
                    entries: Vec::new(),
                });
                let i = groups.len() - 1;
                index.insert(key, i);
                i
            }
        };

        let group = &mut groups[group_index];
        group.is_result = group.is_result || table.is_result;

        let mut metadata: Vec<(String, String)> = vec![
            ("Archivo".to_string(), table.source.clone()),
            ("Pagina".to_string(), table.page.to_string()),
        ];
        for (k, v) in &table.metadata {
            metadata.push((k.clone(), v.clone()));
        }
        for (k, _) in &metadata {
            if !group.metadata_keys.iter().any(|existing| existing == k) {
                group.metadata_keys.push(k.clone());
            }
        }
        for row in &table.rows {
            group.entries.push(GroupEntry {
                metadata: metadata.clone(),
                row: row.clone(),
            });
        }
    }

    groups
}

/// Merges, within the same document, the tables that share a header (for
/// example, a table that is split across several pages). The signature includes
/// the program (and the parameter of the subcontracted series).
pub fn merge_by_signature(tables: &[Table], settings: &ExtractionSettings) -> Vec<Table> {
    let mut merged: Vec<Table> = Vec::new();
    let mut index: HashMap<Vec<String>, usize> = HashMap::new();

    for table in tables {
        let key = table_group_signature(table, settings);
        match index.get(&key) {
            Some(&position) => {
                let target = &mut merged[position];
                target.rows.extend(table.rows.clone());
                target.is_result = target.is_result || table.is_result;
                target.pages_end = target.pages_end.max(table.pages_end);
                for (k, v) in &table.metadata {
                    if !target.metadata.iter().any(|(mk, _)| mk == k) {
                        target.metadata.push((k.clone(), v.clone()));
                    }
                }
            }
            None => {
                index.insert(key, merged.len());
                merged.push(table.clone());
            }
        }
    }

    for table in &mut merged {
        if table.pages_end > table.page {
            table.title = format!("Tabla (págs. {}-{})", table.page, table.pages_end);
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(source: &str, header: &[&str], reference: &str) -> Table {
        Table {
            source: source.to_string(),
            page: 1,
            pages_end: 1,
            header: header.iter().map(|cell| cell.to_string()).collect(),
            rows: vec![header.iter().map(|_| "x".to_string()).collect()],
            metadata: vec![("Referencia Cliente".to_string(), reference.to_string())],
            is_result: true,
            title: String::new(),
        }
    }

    #[test]
    fn header_variants_of_one_lab_share_a_group() {
        let settings = ExtractionSettings::default();
        let variant = [
            "ACREDITACIÓN",
            "MÉTODO REFERENCIA",
            "DESCRIPCIÓN",
            "MÉTODO ANALÍTICO",
            "UNIDADES",
            "RESULTADO",
        ];
        let usual = [
            "ACREDITACIÓN",
            "MÉTODO",
            "VARIABLE",
            "TECNICA",
            "UNIDADES",
            "RESULTADO",
        ];
        let tables = vec![
            table("a.pdf", &variant, "Pozo 1 Reference"),
            table("b.pdf", &usual, "Pozo 1"),
            // A lone column with the same name does not change the type.
            table("c.pdf", &["Serial", "Descripción"], "Pozo 1"),
        ];
        let groups = consolidate(&tables, &settings);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].sources().len(), 2);
        assert_eq!(groups[0].header, usual);
        assert_eq!(groups[1].header, vec!["Serial", "Descripción"]);
    }

    #[test]
    fn same_headers_always_merge() {
        let settings = ExtractionSettings::default();
        let header = ["VARIABLE", "UNIDADES", "RESULTADO"];
        let groups = consolidate(
            &[
                table("a.pdf", &header, "Pozo 1"),
                table("b.pdf", &header, "Pozo 1"),
            ],
            &settings,
        );
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].sources().len(), 2);
    }

    fn contracted(source: &str, parameter: &str) -> Table {
        let header = ["Item", "Parámetro", "Resultado", "Colector norte"];
        let row = ["1", parameter, "0,02", ""];
        Table {
            source: source.to_string(),
            page: 1,
            pages_end: 1,
            header: header.iter().map(|cell| cell.to_string()).collect(),
            rows: vec![row.iter().map(|cell| cell.to_string()).collect()],
            metadata: Vec::new(),
            is_result: true,
            title: String::new(),
        }
    }

    fn parameter_of(group: &TableGroup) -> Option<String> {
        group
            .signature
            .iter()
            .find_map(|part| part.strip_prefix(PARAMETER_SEPARATOR).map(str::to_string))
    }

    #[test]
    fn each_contracted_parameter_is_its_own_group() {
        let settings = ExtractionSettings::default();
        let groups = consolidate(
            &[
                contracted("R 433249 Colector norte - 443718.pdf", "MOLIBDENO"),
                contracted("R 433250 Colector norte - 443719.pdf", "Mercurio Total*"),
                contracted("R 433251 Colector norte - 443720.pdf", "Mercurio Total"),
            ],
            &settings,
        );
        assert_eq!(groups.len(), 2);
        assert_eq!(parameter_of(&groups[0]).as_deref(), Some("molibdeno"));
        assert_eq!(parameter_of(&groups[1]).as_deref(), Some("mercurio"));
        assert_eq!(groups[0].sources().len(), 1);
        assert_eq!(groups[1].sources().len(), 2);
    }

    #[test]
    fn other_reports_ignore_the_parameter_column() {
        let settings = ExtractionSettings::default();
        let mut first = contracted("informe.pdf", "MOLIBDENO");
        first.metadata = vec![("Referencia Cliente".to_string(), "Pozo 1".to_string())];
        let mut second = contracted("informe.pdf", "Mercurio");
        second.metadata = vec![("Referencia Cliente".to_string(), "Pozo 1".to_string())];
        let groups = consolidate(&[first, second], &settings);
        assert_eq!(groups.len(), 1);
    }

    #[test]
    fn runoff_report_is_its_own_program() {
        let rules = crate::settings::default_group_rules();
        let program = program_for(
            "2026-04-22 escorrentia 100m downstream 443723.pdf",
            &[],
            &rules,
        );
        assert_eq!(program, "agua_escorrentia");
        // Not confused with groundwater or surface water.
        assert_eq!(
            program_for("2026-04-13 pozo 1 441542.pdf", &[], &rules),
            "agua_subterranea"
        );
        assert_eq!(
            program_for("2026-03-10 superficial 436634.pdf", &[], &rules),
            "agua_superficial"
        );
    }

    #[test]
    fn biogas_reports_are_their_own_program() {
        let rules = crate::settings::default_group_rules();
        assert_eq!(
            program_for("Monitoreo Biogas 2026.pdf", &[], &rules),
            "biogas"
        );
        // Accents and capitals included.
        assert_eq!(program_for("BIOGÁS_TRIM_II.pdf", &[], &rules), "biogas");
    }
}
