//! Calculates the BC WQI index over the laboratory group of the given PDFs.
//!
//!   cargo run -p consucaribe-engine --example bc_wqi_demo -- REPORT.pdf...

use consucaribe_engine::{
    build_profile, consolidate, extract_document, ExtractionSettings, OutputConfig, TableConfig,
};

fn main() {
    let settings = ExtractionSettings::default();
    let mut tables = Vec::new();
    for path in std::env::args().skip(1) {
        tables.extend(extract_document(std::path::Path::new(&path), &settings).unwrap());
    }
    let groups = consolidate(&tables, &settings);
    let lab = groups
        .iter()
        .filter(|g| g.header.join(" ").contains("RESULTADO"))
        .max_by_key(|g| g.sources().len())
        .expect("laboratory group");
    println!(
        "Grupo: {} filas, {} fuentes",
        lab.row_count(),
        lab.sources().len()
    );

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
