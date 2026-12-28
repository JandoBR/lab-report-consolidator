//! Read-only demo: applies the `pivote` profile to the laboratory group of the
//! given PDFs and shows how the matrix comes out (BC_WQI).
//!
//!   cargo run -p consucaribe-engine --example pivot_demo -- REPORT.pdf...

use consucaribe_engine::{
    consolidate, extract_document, ExtractionSettings, OutputConfig, TableConfig, TableConfigs,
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
    println!("header = {:?}", lab.header);

    let output = OutputConfig {
        id: "pivote".to_string(),
        profile: "pivote".to_string(),
        enabled: true,
        params: serde_json::json!({
            "row_key": "VARIABLE",
            "value": "RESULTADO",
            "column_key": [{"from": "meta", "key": "Código Muestra"}],
            "row_header_label": "PARÁMETROS",
            "header_levels": [
                {"label": "FECHA", "source": {"from": "filename_date"}},
                {"label": "SITIO", "source": {"from": "meta", "key": "Referencia Cliente"}},
                {"label": "ID MUESTRA", "source": {"from": "meta", "key": "Código Muestra"}}
            ]
        }),
    };
    let mut config = TableConfig::default();
    config.outputs = vec![output];

    let mut configs = TableConfigs::new();
    // The real signature of the group is the key the config is looked up with.
    configs.insert(lab.signature.join("\u{1f}"), config);

    let out = std::env::temp_dir().join("consucaribe_pivot_demo.xlsx");
    consucaribe_engine::write_workbook(
        &tables,
        &groups,
        &out,
        &settings,
        consucaribe_engine::ExportMode::ByType,
        &configs,
    )
    .unwrap();
    println!("escrito: {}", out.display());
}
