use std::collections::HashMap;

use crate::models::{header_signature, normalize_text, GroupEntry, Table, TableGroup};
use crate::settings::{ExtractionSettings, GroupRule};

/// Marker that separates the assigned program inside the group signature.
pub const PROGRAM_SEPARATOR: &str = "#prog:";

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

pub fn consolidate(tables: &[Table], settings: &ExtractionSettings) -> Vec<TableGroup> {
    let mut groups: Vec<TableGroup> = Vec::new();
    let mut index: HashMap<Vec<String>, usize> = HashMap::new();

    for (position, table) in tables.iter().enumerate() {
        let key = if settings.merge_same_headers {
            let program = program_for_table(
                &table.source,
                &table.metadata,
                &table.header,
                &settings.group_rules,
            );
            group_signature(&table.header, &program, settings)
        } else {
            vec![format!("#{position}")]
        };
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
/// the program: two tables with the same header but from different programs
/// (another `Referencia Cliente`) are not merged.
pub fn merge_by_signature(tables: &[Table], settings: &ExtractionSettings) -> Vec<Table> {
    if !settings.merge_same_headers {
        return tables.to_vec();
    }
    let mut merged: Vec<Table> = Vec::new();
    let mut index: HashMap<Vec<String>, usize> = HashMap::new();

    for table in tables {
        let program = program_for_table(
            &table.source,
            &table.metadata,
            &table.header,
            &settings.group_rules,
        );
        let key = group_signature(&table.header, &program, settings);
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
