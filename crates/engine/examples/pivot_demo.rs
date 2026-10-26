//! Demo de solo lectura: aplica el perfil `pivote` al grupo de laboratorio de
//! los PDF de `muestras/Muestras/` y muestra cómo queda la matriz (BC_WQI).
//!
//!   cargo run -p consucaribe-engine --example pivot_demo

use std::path::PathBuf;

use consucaribe_engine::{
    consolidate, extract_document, OutputConfig, TableConfig, TableConfigs, ExtractionSettings,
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
    // La firma real del grupo es la clave con la que se busca la config.
    configs.insert(
        lab.signature.join("\u{1f}"),
        config,
    );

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
