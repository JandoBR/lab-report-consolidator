use serde::{Deserialize, Serialize};
use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

/// Colapsa cualquier espacio en blanco (incluidos saltos de línea) a un espacio.
pub fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn strip_accents(text: &str) -> String {
    text.nfd().filter(|c| !is_combining_mark(*c)).collect()
}

pub fn normalize_text(value: &str, ignore_accents: bool) -> String {
    let collapsed = collapse(value).to_lowercase();
    if ignore_accents {
        strip_accents(&collapsed)
    } else {
        collapsed
    }
}

pub fn header_signature(header: &[String], ignore_accents: bool) -> Vec<String> {
    let mut cells: Vec<String> = header
        .iter()
        .map(|c| normalize_text(c, ignore_accents))
        .collect();
    while cells.last().map(|c| c.is_empty()).unwrap_or(false) {
        cells.pop();
    }
    cells
}

/// Clave estable de una firma, usada para asociar columnas ocultas por tipo.
pub fn signature_key(signature: &[String]) -> String {
    signature.join("\u{1f}")
}

pub fn meta_get(meta: &[(String, String)], key: &str) -> String {
    meta.iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.clone())
        .unwrap_or_default()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Table {
    pub source: String,
    pub page: usize,
    pub pages_end: usize,
    pub header: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub metadata: Vec<(String, String)>,
    pub is_result: bool,
    pub title: String,
}

#[derive(Debug, Clone)]
pub struct GroupEntry {
    pub metadata: Vec<(String, String)>,
    pub row: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct TableGroup {
    pub signature: Vec<String>,
    pub header: Vec<String>,
    pub metadata_keys: Vec<String>,
    pub is_result: bool,
    pub entries: Vec<GroupEntry>,
}

impl TableGroup {
    pub fn row_count(&self) -> usize {
        self.entries.len()
    }

    pub fn sources(&self) -> Vec<String> {
        let mut seen: Vec<String> = Vec::new();
        for entry in &self.entries {
            let name = meta_get(&entry.metadata, "Archivo");
            if !name.is_empty() && !seen.contains(&name) {
                seen.push(name);
            }
        }
        seen
    }

    pub fn columns(&self) -> Vec<String> {
        let mut cols = self.metadata_keys.clone();
        cols.extend(self.header.iter().cloned());
        cols
    }

    pub fn iter_rows(&self) -> Vec<Vec<String>> {
        self.entries
            .iter()
            .map(|entry| {
                let mut row: Vec<String> = self
                    .metadata_keys
                    .iter()
                    .map(|key| meta_get(&entry.metadata, key))
                    .collect();
                row.extend(entry.row.iter().cloned());
                row
            })
            .collect()
    }
}
