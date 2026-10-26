//! Calcula el índice BC WQI sobre el grupo de laboratorio de `muestras/Muestras/`.
//!
//!   cargo run -p consucaribe-engine --example bc_wqi_demo

use std::path::PathBuf;

use consucaribe_engine::{
    build_profile, consolidate, extract_document, ExtractionSettings, OutputConfig, TableConfig,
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

fn main() {
    let settings = ExtractionSettings::default();
    let files = [
        "2026-03-10 The surface-water point The surface-water point 436634.pdf",
        "2026-04-13 Pozo 1 441542.pdf",
        "2026-04-13 Pozo 2 441543.pdf",
    ];
    let mut tables = Vec::new();
    for name in files {
        tables.extend(extract_document(&muestras_dir().join(name), &settings).unwrap());
    }
    let groups = consolidate(&tables, &settings);
    let lab = groups
        .iter()
        .filter(|g| g.header.join(" ").contains("RESULTADO"))
        .max_by_key(|g| g.sources().len())
        .expect("grupo de laboratorio");
    println!("Grupo: {} filas, {} fuentes", lab.row_count(), lab.sources().len());

    let config = TableConfig::default();
    let output = OutputConfig::new("bc_wqi", "bc_wqi");
    let blocks = build_profile(lab, &config, &output, &settings);
    for block in &blocks {
        println!("\n### {}", block.title.clone().unwrap_or_default());
        println!("  {}", block.columns.join(" | "));
        for row in block.rows.iter().take(30) {
            println!("  {}", row.join(" | "));
        }
    }
}
