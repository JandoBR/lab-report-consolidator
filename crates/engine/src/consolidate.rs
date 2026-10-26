use std::collections::HashMap;

use crate::models::{header_signature, normalize_text, GroupEntry, Table, TableGroup};
use crate::settings::{ExtractionSettings, GroupRule};

/// Marca que separa, dentro de la firma de grupo, el programa asignado.
pub const PROGRAM_SEPARATOR: &str = "#prog:";

/// Encabezados distintos con que un laboratorio entrega el **mismo** tipo de
/// tabla (variante → nombre habitual). Solo vale el encabezado completo: una
/// columna `DESCRIPCIÓN` suelta en otra tabla no se toca.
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

/// Si `header` es una variante conocida de otro encabezado, devuelve el
/// habitual (mismas columnas, en el mismo orden, con otros nombres).
pub fn canonical_header(header: &[String]) -> Option<Vec<String>> {
    let signature = header_signature(header, true);
    HEADER_VARIANTS.iter().find_map(|(variant, usual)| {
        let variant: Vec<String> = variant.iter().map(|cell| cell.to_string()).collect();
        (header_signature(&variant, true) == signature)
            .then(|| usual.iter().map(|cell| cell.to_string()).collect())
    })
}

/// Etiqueta de programa de una muestra, según las reglas de `rules`. Se busca en
/// `Referencia Cliente` y en el nombre del archivo. Devuelve `""` si ninguna
/// regla coincide (en cuyo caso el grupo no se separa por programa).
pub fn program_for(source: &str, metadata: &[(String, String)], rules: &[GroupRule]) -> String {
    if rules.is_empty() {
        return String::new();
    }
    let referencia = metadata
        .iter()
        .find(|(key, _)| key == "Referencia Cliente")
        .map(|(_, value)| value.as_str())
        .unwrap_or("");
    let haystack = normalize_text(&format!("{referencia} {source}"), true);
    for rule in rules {
        let needle = normalize_text(&rule.contains, true);
        if !needle.is_empty() && haystack.contains(&needle) {
            return rule.program.clone();
        }
    }
    String::new()
}

/// Programa asignado a una firma de grupo (el token `#prog:<programa>`), si lo
/// hay. Sirve para agrupar/etiquetar en la interfaz.
pub fn program_of_signature(signature: &[String]) -> Option<String> {
    signature.iter().find_map(|part| {
        part.strip_prefix(PROGRAM_SEPARATOR)
            .filter(|program| !program.is_empty())
            .map(|program| program.to_string())
    })
}

/// Firma de grupo: el encabezado normalizado (el habitual, si llegó una
/// variante) más el programa, si lo hay. Así dos tablas con el mismo encabezado
/// pero de programas distintos no se fusionan.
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
            let program = program_for(&table.source, &table.metadata, &settings.group_rules);
            group_signature(&table.header, &program, settings)
        } else {
            vec![format!("#{position}")]
        };
        let group_index = match index.get(&key) {
            Some(&i) => i,
            None => {
                groups.push(TableGroup {
                    signature: key.clone(),
                    // Con el encabezado habitual, la hoja y la configuración
                    // no dependen de qué informe llegó primero.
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

/// Combina, dentro de un mismo documento, las tablas que comparten encabezado
/// (por ejemplo, una tabla que se parte en varias páginas). La firma incluye el
/// programa: dos tablas con el mismo encabezado pero de programas distintos
/// (otra `Referencia Cliente`) no se funden.
pub fn merge_by_signature(tables: &[Table], settings: &ExtractionSettings) -> Vec<Table> {
    if !settings.merge_same_headers {
        return tables.to_vec();
    }
    let mut merged: Vec<Table> = Vec::new();
    let mut index: HashMap<Vec<String>, usize> = HashMap::new();

    for table in tables {
        let program = program_for(&table.source, &table.metadata, &settings.group_rules);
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
            table("a.pdf", &variant, "Pozo 1 The reference sample"),
            table("b.pdf", &usual, "Pozo 1"),
            // Una columna suelta con el mismo nombre no cambia de tipo.
            table("c.pdf", &["Serial", "Descripción"], "Pozo 1"),
        ];
        let groups = consolidate(&tables, &settings);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].sources().len(), 2);
        assert_eq!(groups[0].header, usual);
        assert_eq!(groups[1].header, vec!["Serial", "Descripción"]);
    }

    #[test]
    fn the stream_is_its_own_escorrentia_program() {
        let rules = crate::settings::default_group_rules();
        let program = program_for(
            "2026-04-22 The stream 100m Aguas Abajo 443723.pdf",
            &[],
            &rules,
        );
        assert_eq!(program, "agua_escorrentia");
        // No se confunde con los pozos ni con The surface-water point.
        assert_eq!(
            program_for("2026-04-13 Pozo 1 441542.pdf", &[], &rules),
            "agua_subterranea"
        );
        assert_eq!(
            program_for("2026-03-10 The surface-water point The surface-water point 436634.pdf", &[], &rules),
            "agua_superficial"
        );
    }

    #[test]
    fn biogas_reports_are_their_own_program() {
        let rules = crate::settings::default_group_rules();
        assert_eq!(
            program_for("Monitoreo Biogas Junio 2026.pdf", &[], &rules),
            "biogas"
        );
        // Con tilde y en mayúsculas (el nombre del informe The reference sample).
        assert_eq!(
            program_for("BIOGÁS_THE REFERENCE SAMPLE_TRIM II.pdf", &[], &rules),
            "biogas"
        );
    }
}
