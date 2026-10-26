//! Read-only diagnostics: shows which headers and metadata the extraction
//! produces, so the profiles (pivot) can be designed against real data.
//!
//! Usage:
//!   cargo run -p consucaribe-engine --example inspect -- [pdf ...]
//!
//! Without arguments it uses the PDFs in `muestras/Muestras/`.

use std::collections::BTreeSet;
use std::path::PathBuf;

use consucaribe_engine::{
    consolidate, extract_document, merge_by_signature, meta_get, ExtractionSettings, Table,
    TableGroup,
};

fn muestras_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("muestras")
        .join("Muestras")
}

fn default_paths() -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(muestras_dir())
        .map(|entries| {
            entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().map(|x| x == "pdf").unwrap_or(false))
                .collect()
        })
        .unwrap_or_default();
    paths.sort();
    paths
}

fn tokens(name: &str) -> Vec<String> {
    name.split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(|t| t.to_string())
        .collect()
}

fn describe_table(label: &str, table: &Table) {
    println!(
        "  {label}: result={} rows={} págs {}-{} header={:?}",
        table.is_result,
        table.rows.len(),
        table.page,
        table.pages_end,
        table.header
    );
    if !table.metadata.is_empty() {
        let meta: Vec<String> = table
            .metadata
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        println!("      meta: {}", meta.join(" | "));
    }
}

fn describe_group(index: usize, group: &TableGroup) {
    println!(
        "\n[g-{index}] result={} filas={} fuentes={:?}",
        group.is_result,
        group.row_count(),
        group.sources()
    );
    println!("  header        = {:?}", group.header);
    println!("  metadata_keys = {:?}", group.metadata_keys);

    for key in &group.metadata_keys {
        let values: BTreeSet<String> = group
            .entries
            .iter()
            .map(|e| meta_get(&e.metadata, key))
            .collect();
        println!("    · {key} ({} únicos): {:?}", values.len(), values);
    }

    println!("  -- primeras 4 entradas --");
    for entry in group.entries.iter().take(4) {
        let meta: Vec<String> = entry
            .metadata
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        println!("    meta[{}] row={:?}", meta.join(", "), entry.row);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let paths: Vec<PathBuf> = if args.is_empty() {
        default_paths()
    } else {
        args.iter().map(PathBuf::from).collect()
    };

    if paths.is_empty() {
        eprintln!("No hay PDFs para inspeccionar.");
        return;
    }

    let settings = ExtractionSettings::default();
    let mut all_tables: Vec<Table> = Vec::new();

    for path in &paths {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        println!("\n================ {name} ================");
        println!("  tokens de nombre: {:?}", tokens(&name));

        let tables = match extract_document(path, &settings) {
            Ok(tables) => tables,
            Err(err) => {
                println!("  ERROR: {err}");
                continue;
            }
        };
        println!("  -- tablas crudas ({}) --", tables.len());
        for table in &tables {
            describe_table("cruda", table);
        }

        let merged = merge_by_signature(&tables, &settings);
        println!("  -- fusionadas ({}) --", merged.len());
        for table in &merged {
            describe_table("fusionada", table);
        }

        all_tables.extend(tables);
    }

    let groups = consolidate(&all_tables, &settings);
    println!(
        "\n\n########## GRUPOS CONSOLIDADOS ({}) ##########",
        groups.len()
    );
    for (index, group) in groups.iter().enumerate() {
        describe_group(index, group);
    }
}
