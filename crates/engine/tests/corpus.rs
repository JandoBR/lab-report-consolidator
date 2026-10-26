use std::path::{Path, PathBuf};

use calamine::{open_workbook_auto, Data, DataType, Reader};
use consucaribe_engine::{
    build_profile, consolidate, extract_document, is_result_table, limit_summary, maybe_number,
    merge_by_signature, program_of_signature, signature_key, supplement_values, wqi_summary,
    write_workbook, ExportMode, ExtractionSettings, OutputConfig, TableConfig, TableConfigs,
};

/// Carpeta de las muestras de aguas subterráneas (pozos del relleno y The reference sample).
fn muestras() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("muestras")
        .join("muestras-aguas-subterraneas")
}

/// Informe de biogás (varias tablas, sin código de muestra).
fn biogas() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("muestras")
        .join("muestras-biogas")
        .join("Monitoreo Biogas Junio 2026.pdf")
}

/// Carpeta de las muestras de aguas superficiales (The surface-water point y Arroyo The stream).
fn superficiales() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("muestras")
        .join("muestras-aguas-superficiales")
}

/// Carpeta de las muestras de lixiviado (salida de la planta de osmosis).
fn lixiviado() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("muestras")
        .join("muestras-lixiviado")
}

/// Carpeta de las muestras de los colectores del relleno.
fn colectores() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("muestras")
        .join("muestras-colectores")
}

fn lab_files() -> [PathBuf; 3] {
    let m = muestras();
    [
        superficiales().join("2026-03-10 The surface-water point The surface-water point 436634.pdf"),
        m.join("2026-04-13 Pozo 1 441542.pdf"),
        m.join("2026-04-13 Pozo 2 441543.pdf"),
    ]
}

#[test]
fn lab_document_table_count() {
    let settings = ExtractionSettings::default();
    let tables = extract_document(&lab_files()[2], &settings).unwrap();
    assert_eq!(tables.len(), 28);
    assert!(tables.iter().all(|t| t.is_result));
    assert_eq!(tables[0].header[..2], ["ACREDITACIÓN", "MÉTODO"][..]);
    assert_eq!(tables[0].rows[0][0], "IDEAM");
}

/// El molibdeno lo mide otro laboratorio, en un informe aparte que titula la
/// columna del resultado con la muestra. Se empareja por `Código Muestra`.
#[test]
fn second_lab_report_fills_molybdenum_in_the_matrix() {
    let settings = ExtractionSettings::default();
    let m = muestras();
    let mut tables = extract_document(&lab_files()[1], &settings).unwrap();
    let molybdenum = extract_document(
        &m.join("R 425523 Relleno Sanitario Los The landfill Pozo 1 Código 441542.pdf"),
        &settings,
    )
    .unwrap();
    let result = molybdenum.iter().find(|t| t.is_result).unwrap();
    assert_eq!(result.header.last().unwrap(), "Resultado");
    assert!(result
        .metadata
        .contains(&("Código Muestra".to_string(), "441542".to_string())));
    tables.extend(molybdenum);

    let groups = consolidate(&tables, &settings);
    let lab = groups
        .iter()
        .find(|g| g.header.iter().any(|h| h == "VARIABLE"))
        .unwrap();
    let mut config = TableConfig::default();
    let mut output = OutputConfig::new("bc_wqi", "bc_wqi");
    let found = supplement_values(lab, &output, &groups);
    output.params = serde_json::json!({ "supplement": found });
    let blocks = build_profile(lab, &config, &output, &settings);
    let row = blocks[1]
        .rows
        .iter()
        .find(|row| row[0].to_lowercase().contains("molibdeno"))
        .expect("fila de molibdeno entre los parámetros con restricción");
    // Parámetro, límite y el valor de la muestra 441542.
    assert_eq!(row[1], "0,01");
    assert_eq!(row[2], "<0,00500");
}

/// Texto de una celda del libro modelo (los números, como los escribe Rust).
fn model_cell(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::Float(number) => number.to_string(),
        other => other.to_string(),
    }
}

/// El semestre completo (21 muestras de los pozos del relleno y 15 de los
/// pozos The reference sample, más los informes de molibdeno) da lo mismo que el libro
/// modelo `CONSOLIDADO THE LANDFILL 2026.xlsx`, hoja `BC_WQI`: las mismas muestras
/// en el mismo orden, los mismos valores y los mismos conteos del índice.
#[test]
fn full_semester_matches_the_model_workbook() {
    let settings = ExtractionSettings::default();
    let mut files: Vec<PathBuf> = std::fs::read_dir(muestras())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            name.ends_with(".pdf") && name.contains("Pozo")
        })
        .collect();
    // Como en un proyecto: los archivos entran ordenados por nombre.
    files.sort();
    assert_eq!(files.len(), 57);
    let mut tables = Vec::new();
    for path in &files {
        let extracted = extract_document(path, &settings).unwrap();
        tables.extend(merge_by_signature(&extracted, &settings));
    }
    let groups = consolidate(&tables, &settings);
    let lab = groups
        .iter()
        .filter(|g| program_of_signature(&g.signature).as_deref() == Some("agua_subterranea"))
        .find(|g| g.header.iter().any(|h| h == "VARIABLE"))
        .unwrap();
    let mut config = TableConfig::default();
    let mut output = OutputConfig::new("bc_wqi", "bc_wqi");
    let found = supplement_values(lab, &output, &groups);
    output.params = serde_json::json!({ "supplement": found });
    let blocks = build_profile(lab, &config, &output, &settings);
    let matrix = &blocks[0];

    let workbook = muestras()
        .parent()
        .unwrap()
        .join("attachments")
        .join("CONSOLIDADO THE LANDFILL 2026.xlsx");
    let mut workbook = open_workbook_auto(workbook).unwrap();
    let sheet = workbook.worksheet_range("BC_WQI").unwrap();
    let rows: Vec<Vec<String>> = sheet
        .rows()
        .map(|row| row.iter().map(model_cell).collect())
        .collect();

    // Mismas muestras y en el mismo orden (P1, P2, P3, P11, P13 por día y,
    // al final, los pozos The reference sample).
    let codes = rows
        .iter()
        .find(|row| row[1] == "ID MUESTRA")
        .map(|row| row[2..38].to_vec())
        .unwrap();
    assert_eq!(matrix.columns[2..], codes[..]);
    assert_eq!(matrix.tinted_columns, (23..38).collect::<Vec<usize>>());

    // Tabla "solo parámetros con restricciones": un valor por muestra. El
    // modelo escribe los «menor que» como su límite de detección.
    let name_key = |name: &str| name.trim_start_matches('*').to_lowercase();
    let number = |cell: &str| maybe_number(cell.trim().trim_start_matches('<'));
    let start = rows.iter().position(|row| row[0] == "VARIABLE").unwrap() + 1;
    let mut compared = 0;
    for model in rows[start..].iter().take_while(|row| !row[0].is_empty()) {
        // El molibdeno llega de otro laboratorio y solo para los pozos del
        // relleno; el modelo lo llena a mano para todos.
        if model[0] == "MOLIBDENO" {
            continue;
        }
        let row = matrix
            .rows
            .iter()
            .find(|row| name_key(&row[0]) == name_key(&model[0]))
            .unwrap_or_else(|| panic!("falta {} en la matriz", model[0]));
        for sample in 0..36 {
            let expected: f64 = model[sample + 2].parse().unwrap();
            let actual = number(&row[sample + 2]).unwrap();
            assert!(
                (expected - actual).abs() < 1e-9,
                "{} de {}: {} en el modelo, {} en la matriz",
                model[0],
                codes[sample],
                expected,
                row[sample + 2]
            );
            compared += 1;
        }
    }
    assert_eq!(compared, 22 * 36);

    // Los conteos del índice, como en el modelo. `M` es menor (828 allá)
    // porque no hay informe de molibdeno de los 15 pozos The reference sample.
    let summary = wqi_summary(lab, &output, &settings).unwrap();
    assert_eq!(summary.failed, 11);
    assert_eq!(summary.measured, 23);
    assert_eq!(summary.exceedances, 158);
    assert_eq!(summary.tests, 828 - 15);
    assert!((summary.f3 - 0.9967661611098535).abs() < 1e-9);
    assert_eq!(summary.rating, "ACEPTABLE");
}

#[test]
fn biogas_has_non_result_tables() {
    let settings = ExtractionSettings::default();
    let path = biogas();
    let tables = extract_document(&path, &settings).unwrap();
    assert_eq!(tables.len(), 14);
    assert!(tables.iter().any(|t| !t.is_result));
}

#[test]
fn result_classification() {
    let lab = [
        "ACREDITACIÓN",
        "MÉTODO",
        "VARIABLE",
        "TECNICA",
        "UNIDADES",
        "RESULTADO",
    ]
    .map(String::from);
    assert!(is_result_table(&lab));
    let other = ["Fases", "Respiración", "Edad del relleno", "Gas producido"].map(String::from);
    assert!(!is_result_table(&other));
}

#[test]
fn lab_programs_stay_separate_but_same_program_merges() {
    let settings = ExtractionSettings::default();
    let mut tables = Vec::new();
    for path in lab_files() {
        tables.extend(extract_document(&path, &settings).unwrap());
    }
    let groups = consolidate(&tables, &settings);
    let lab: Vec<_> = groups
        .iter()
        .filter(|g| g.header.join(" ").contains("RESULTADO"))
        .collect();
    // The surface-water point (agua superficial) y los pozos (agua subterránea) son programas
    // distintos aunque compartan encabezado: no se fusionan.
    assert_eq!(lab.len(), 2);
    let sup = lab
        .iter()
        .find(|g| g.signature.iter().any(|s| s.contains("agua_superficial")))
        .expect("grupo de agua superficial");
    let sub = lab
        .iter()
        .find(|g| g.signature.iter().any(|s| s.contains("agua_subterranea")))
        .expect("grupo de agua subterránea");
    assert_eq!(sup.sources().len(), 1);
    assert_eq!(sub.sources().len(), 2);
    // Los dos pozos del mismo programa sí se fusionan.
    assert_eq!(sup.row_count() + sub.row_count(), 148);
}

#[test]
fn merge_disabled_keeps_tables_separate() {
    let settings = ExtractionSettings {
        merge_same_headers: false,
        ..Default::default()
    };
    let mut tables = Vec::new();
    for path in lab_files() {
        tables.extend(extract_document(&path, &ExtractionSettings::default()).unwrap());
    }
    let groups = consolidate(&tables, &settings);
    assert_eq!(groups.len(), tables.len());
}

#[test]
fn writes_workbook_with_per_file_and_type_sheets() {
    let settings = ExtractionSettings::default();
    let mut tables = Vec::new();
    for path in lab_files() {
        tables.extend(extract_document(&path, &settings).unwrap());
    }
    let groups = consolidate(&tables, &settings);
    let out = std::env::temp_dir().join("consucaribe_test_both.xlsx");
    write_workbook(
        &tables,
        &groups,
        &out,
        &settings,
        ExportMode::Both,
        &TableConfigs::new(),
    )
    .unwrap();

    let mut workbook = open_workbook_auto(&out).unwrap();
    let names = workbook.sheet_names().to_vec();
    assert!(names.iter().any(|n| n == "Indice"));
    assert!(names.iter().any(|n| n.contains("Pozo 1")));
    assert!(names
        .iter()
        .any(|n| n.to_uppercase().contains("ACREDITACI")));
}

#[test]
fn one_group_can_export_two_profile_sheets() {
    let settings = ExtractionSettings::default();
    let tables = extract_document(&lab_files()[1], &settings).unwrap();
    let groups = consolidate(&tables, &settings);
    let lab = groups
        .iter()
        .find(|group| group.header.iter().any(|header| header == "VARIABLE"))
        .unwrap();

    let mut configs = TableConfigs::new();
    let mut disabled_default = OutputConfig::new("default", "default");
    disabled_default.enabled = false;
    configs.insert(
        signature_key(&lab.signature),
        TableConfig {
            outputs: vec![
                OutputConfig::new("bc_wqi", "bc_wqi"),
                OutputConfig::new("ccme_wqi", "ccme_wqi"),
                disabled_default,
            ],
            ..TableConfig::default()
        },
    );

    let out = std::env::temp_dir().join("consucaribe_test_multiple_profiles.xlsx");
    write_workbook(
        &tables,
        &groups,
        &out,
        &settings,
        ExportMode::ByType,
        &configs,
    )
    .unwrap();

    let mut workbook = open_workbook_auto(&out).unwrap();
    let names = workbook.sheet_names().to_vec();
    assert!(
        names.iter().any(|name| name.contains("BC-WQI")),
        "{names:?}"
    );
    assert!(
        names.iter().any(|name| name.contains("CCME-WQI")),
        "{names:?}"
    );
    assert!(!names
        .iter()
        .any(|name| name.contains("Lista-de-mediciones")));
}

#[test]
fn parse_numbers_writes_numeric_cells() {
    let settings = ExtractionSettings {
        parse_numbers: true,
        ..Default::default()
    };
    let tables = extract_document(&lab_files()[2], &settings).unwrap();
    let groups = consolidate(&tables, &settings);
    let out = std::env::temp_dir().join("consucaribe_test_numbers.xlsx");
    write_workbook(
        &tables,
        &groups,
        &out,
        &settings,
        ExportMode::ByType,
        &TableConfigs::new(),
    )
    .unwrap();

    let mut workbook = open_workbook_auto(&out).unwrap();
    let name = workbook
        .sheet_names()
        .iter()
        .find(|n| n.to_uppercase().contains("ACREDITACI"))
        .unwrap()
        .clone();
    let range = workbook.worksheet_range(&name).unwrap();
    let has_number = range
        .rows()
        .flat_map(|r| r.iter())
        .any(|c| c.is_float() || c.is_int());
    assert!(has_number, "se esperaban celdas numéricas");
}

#[test]
fn only_result_tables_filters_non_results() {
    let settings = ExtractionSettings::default();
    let path = biogas();
    let tables = extract_document(&path, &settings).unwrap();
    let groups = consolidate(&tables, &settings);
    let out = std::env::temp_dir().join("consucaribe_test_results.xlsx");
    write_workbook(
        &tables,
        &groups,
        &out,
        &settings,
        ExportMode::ByType,
        &TableConfigs::new(),
    )
    .unwrap();
    let mut workbook = open_workbook_auto(&out).unwrap();
    let names = workbook.sheet_names().to_vec();
    assert!(!names.iter().any(|n| n.contains("Fases")));

    let all = ExtractionSettings {
        only_result_tables: false,
        ..Default::default()
    };
    let out2 = std::env::temp_dir().join("consucaribe_test_all.xlsx");
    write_workbook(
        &tables,
        &groups,
        &out2,
        &all,
        ExportMode::ByType,
        &TableConfigs::new(),
    )
    .unwrap();
    let mut workbook2 = open_workbook_auto(&out2).unwrap();
    assert!(workbook2.sheet_names().iter().any(|n| n.contains("Fases")));
}

#[test]
fn merges_page_split_tables_within_a_document() {
    use consucaribe_engine::merge_by_signature;
    let settings = ExtractionSettings::default();
    let path = biogas();
    let tables = extract_document(&path, &settings).unwrap();
    let merged = merge_by_signature(&tables, &settings);

    // Las mediciones mg/m3 se parten en varias páginas y deben quedar en una.
    let mg: Vec<_> = merged
        .iter()
        .filter(|t| t.header.join(" ").contains("mg/m3"))
        .collect();
    assert_eq!(mg.len(), 1);
    assert!(mg[0].rows.len() > 40);
    assert!(mg[0].pages_end > mg[0].page);
}

#[test]
fn biogas_profile_writes_the_matrix_and_the_gei_calculation() {
    let settings = ExtractionSettings::default();
    let path = biogas();
    let tables = extract_document(&path, &settings).unwrap();
    let groups = consolidate(&tables, &settings);

    // El grupo de las mediciones en masa (mg/m3).
    let mg = groups
        .iter()
        .find(|g| g.is_result && g.header.join(" ").contains("mg/m3"))
        .expect("grupo mg/m3");

    let output = OutputConfig::new("biogas", "biogas");
    let blocks = build_profile(mg, &TableConfig::default(), &output, &settings);
    assert_eq!(blocks.len(), 2, "matriz + emisiones");
    let gei = &blocks[1];
    // Una fila por chimenea más el total.
    assert_eq!(gei.rows.len(), mg.row_count() + 1);
    assert_eq!(gei.rows.last().unwrap()[0], "TOTAL");
    // CHIMENEA 1 del informe de junio: 54.721,9 mg/m3 de CO2 a 2,50 m3/h.
    let first = gei.rows.iter().find(|row| row[0] == "CHIMENEA 1").unwrap();
    let gei_value = maybe_number(&first[7]).unwrap();
    assert!((gei_value - 13.3882).abs() < 0.01, "{gei_value}");

    // El perfil se elige por firma; con una sola salida la hoja trae los dos
    // bloques apilados (matriz + cálculo).
    let mut configs = TableConfigs::new();
    configs.insert(
        signature_key(&mg.signature),
        TableConfig {
            outputs: vec![OutputConfig::new("biogas", "biogas")],
            ..TableConfig::default()
        },
    );
    let out = std::env::temp_dir().join("consucaribe_biogas_gei.xlsx");
    write_workbook(
        &tables,
        &groups,
        &out,
        &settings,
        ExportMode::ByType,
        &configs,
    )
    .unwrap();

    let mut workbook = open_workbook_auto(&out).unwrap();
    let names = workbook.sheet_names().to_vec();
    let with_gei: Vec<String> = names
        .iter()
        .filter(|name| {
            workbook
                .worksheet_range(name)
                .map(|range| {
                    range.rows().flat_map(|r| r.iter()).any(
                        |c| matches!(c, Data::String(s) if s.contains("Cálculo de emisiones GEI")),
                    )
                })
                .unwrap_or(false)
        })
        .cloned()
        .collect();
    assert_eq!(with_gei.len(), 1, "una sola hoja con el cálculo: {names:?}");
}

#[test]
fn the reference sample_biogas_mass_table_is_a_result_and_aligns() {
    let settings = ExtractionSettings::default();
    let path = biogas().parent().unwrap().join("BIOGÁS_THE REFERENCE SAMPLE_TRIM II.pdf");
    let tables = extract_document(&path, &settings).unwrap();
    // La Tabla 5 (mg/m3) tiene encabezado de varias líneas: se reconoce como
    // resultado y su encabezado queda alineado con los datos (sin fantasmas).
    let mg = tables
        .iter()
        .find(|t| t.is_result && t.header.iter().any(|h| h.contains("mg/m")))
        .expect("tabla mg/m3 del The reference sample");
    assert_eq!(mg.header.len(), 10);
    assert_eq!(mg.rows.len(), 9, "una fila por chimenea");
    let ch4 = mg.header.iter().position(|h| h.contains("CH")).unwrap();
    let co2 = mg.header.iter().position(|h| h.contains("CO")).unwrap();
    let caudal = mg.header.iter().position(|h| h.contains("Caudal")).unwrap();
    assert!(ch4 < co2 && co2 < caudal, "{:?}", mg.header);
    for row in &mg.rows {
        assert_eq!(maybe_number(&row[ch4]), Some(0.0), "{row:?}");
        assert_eq!(maybe_number(&row[co2]), Some(0.0), "{row:?}");
    }
}

#[test]
fn multi_row_header_names_empty_columns_only() {
    let settings = ExtractionSettings::default();
    let path = biogas();
    let tables = extract_document(&path, &settings).unwrap();
    let merged = merge_by_signature(&tables, &settings);
    let mg = merged
        .iter()
        .find(|t| t.header.iter().any(|h| h.contains("CH mg/m3")))
        .expect("tabla mg/m3");
    assert_eq!(mg.header[0], "Fuentes");
    assert!(mg.metadata.is_empty(), "no debe quedar metadato espurio");
}

#[test]
fn lab_metadata_and_header_preserved() {
    let settings = ExtractionSettings::default();
    let tables = extract_document(&lab_files()[2], &settings).unwrap();
    let merged = merge_by_signature(&tables, &settings);
    let table = &merged[0];
    assert_eq!(table.header[0], "ACREDITACIÓN");
    assert!(table
        .metadata
        .iter()
        .any(|(k, v)| k == "Código Muestra" && v == "441543"));
}

#[test]
fn sectioned_table_gets_section_column() {
    let settings = ExtractionSettings::default();
    let path = biogas();
    let tables = extract_document(&path, &settings).unwrap();
    let merged = merge_by_signature(&tables, &settings);
    let lel = merged
        .iter()
        .find(|t| t.header.iter().any(|h| h.contains("% LEL")))
        .expect("tabla LEL");
    assert_eq!(lel.header[0], "Sección");
    // La sección distingue los dos bloques (misma tabla, distinta instalación).
    assert!(lel
        .rows
        .iter()
        .any(|row| row[0].contains("Relleno Sanitario")));
    assert!(lel.rows.iter().any(|row| row[0] == "Campo Abierto"));
    // No queda ninguna fila que sea sólo una etiqueta suelta.
    assert!(!lel
        .rows
        .iter()
        .any(|row| row.iter().filter(|c| !c.is_empty()).count() == 1));
    // Laboratorio: sin secciones.
    let lab = extract_document(&lab_files()[2], &settings).unwrap();
    let lab = merge_by_signature(&lab, &settings);
    assert!(!lab[0].header.iter().any(|h| h == "Sección"));
}

/// El grupo de The surface-water point (agua superficial, perfil de matriz).
fn the surface-water point<'a>(groups: &'a [consucaribe_engine::TableGroup]) -> &'a consucaribe_engine::TableGroup {
    groups
        .iter()
        .find(|g| g.header.iter().any(|h| h == "VARIABLE"))
        .expect("grupo de laboratorio")
}

#[test]
fn pivot_renames_rows_and_sorts_them() {
    let settings = ExtractionSettings::default();
    let tables = extract_document(&lab_files()[0], &settings).unwrap();
    let groups = consolidate(&tables, &settings);
    let group = the surface-water point(&groups);
    let config = TableConfig::default();
    let output = OutputConfig {
        id: "pivote".to_string(),
        profile: "pivote".to_string(),
        enabled: true,
        params: serde_json::json!({
            "row_renames": { "ALCALINIDAD": "Alcalinidad Total", "ALUMINIO TOTAL": "Aluminio" }
        }),
    };
    let blocks = build_profile(group, &config, &output, &settings);
    let block = &blocks[0];
    let labels: Vec<&str> = block.rows.iter().map(|r| r[0].as_str()).collect();
    assert!(labels.contains(&"Alcalinidad Total"), "{labels:?}");
    assert!(labels.contains(&"Aluminio"), "{labels:?}");
    assert!(
        !labels.contains(&"ALCALINIDAD"),
        "no debe quedar el nombre crudo"
    );
    // Ordenadas por la etiqueta renombrada: "Alcalinidad Total" < "Aluminio".
    let alcalinidad = labels
        .iter()
        .position(|l| *l == "Alcalinidad Total")
        .unwrap();
    let aluminio = labels.iter().position(|l| *l == "Aluminio").unwrap();
    assert!(alcalinidad < aluminio, "{labels:?}");
}

#[test]
fn compose_stacks_outputs_in_one_sheet() {
    let settings = ExtractionSettings::default();
    let tables = extract_document(&lab_files()[0], &settings).unwrap();
    let groups = consolidate(&tables, &settings);
    let group = the surface-water point(&groups);
    let mut configs = TableConfigs::new();
    configs.insert(
        signature_key(&group.signature),
        TableConfig {
            compose: true,
            outputs: vec![
                OutputConfig::new("pivote", "pivote"),
                OutputConfig::new("icomo", "icomo"),
                OutputConfig::new("icosus", "icosus"),
            ],
            ..TableConfig::default()
        },
    );
    let out = std::env::temp_dir().join("consucaribe_test_compose.xlsx");
    write_workbook(
        &tables,
        &groups,
        &out,
        &settings,
        ExportMode::ByType,
        &configs,
    )
    .unwrap();

    let mut workbook = open_workbook_auto(&out).unwrap();
    let names = workbook.sheet_names().to_vec();
    // Una sola hoja de datos (además del índice).
    assert_eq!(names.len(), 2, "{names:?}");
    let sheet = names.iter().find(|n| *n != "Indice").unwrap();
    let range = workbook.worksheet_range(sheet).unwrap();
    let text: Vec<String> = range
        .rows()
        .flat_map(|row| row.iter())
        .map(|cell| cell.to_string())
        .collect();
    assert!(
        text.iter().any(|c| c.contains("ICOMO")),
        "falta el bloque ICOMO"
    );
    assert!(
        text.iter().any(|c| c.contains("ICOSUS")),
        "falta el bloque ICOSUS"
    );
    assert!(
        text.iter().any(|c| c.contains("ALCALINIDAD")),
        "falta la matriz"
    );
    // La matriz la comparten las salidas: se escribe una sola vez (dedup).
    let turbidez = text.iter().filter(|c| c.as_str() == "TURBIDEZ").count();
    assert_eq!(turbidez, 1, "la matriz no debe repetirse: {turbidez}");
}

/// Un índice es autocontenido: trae delante la matriz completa y luego su bloque
/// (como BC WQI), sin que el usuario tenga que juntar nada.
#[test]
fn index_profile_includes_the_matrix() {
    let settings = ExtractionSettings::default();
    let tables = extract_document(&lab_files()[0], &settings).unwrap();
    let groups = consolidate(&tables, &settings);
    let group = the surface-water point(&groups);
    let config = TableConfig::default();
    let output = OutputConfig::new("icomo", "icomo");
    let blocks = build_profile(group, &config, &output, &settings);
    assert_eq!(blocks.len(), 2, "matriz + bloque del índice");
    assert!(
        blocks[0].rows.iter().any(|row| row[0] == "TURBIDEZ"),
        "la matriz completa va delante"
    );
    assert!(
        blocks[1].rows.iter().any(|row| row[0] == "Indice ICOMO"),
        "y después el índice"
    );
}

/// Al componer BC WQI + CCME WQI, la matriz base se escribe una sola vez, pero
/// las tablas intermedias de cada índice (restricción, incumplimiento,
/// excursiones, resumen, cálculo) se conservan: no heredan la marca de dedup.
#[test]
fn composed_wqi_keeps_the_intermediate_tables() {
    let settings = ExtractionSettings::default();
    let mut tables = Vec::new();
    for name in [
        "2026-04-13 Pozo 1 441542.pdf",
        "2026-04-13 Pozo 2 441543.pdf",
    ] {
        tables.extend(extract_document(&muestras().join(name), &settings).unwrap());
    }
    let groups = consolidate(&tables, &settings);
    let lab = groups
        .iter()
        .find(|g| g.header.iter().any(|h| h == "VARIABLE"))
        .expect("grupo de laboratorio");
    let mut configs = TableConfigs::new();
    configs.insert(
        signature_key(&lab.signature),
        TableConfig {
            compose: true,
            outputs: vec![
                OutputConfig::new("bc_wqi", "bc_wqi"),
                OutputConfig::new("ccme_wqi", "ccme_wqi"),
            ],
            ..TableConfig::default()
        },
    );
    let out = std::env::temp_dir().join("consucaribe_test_wqi_compose.xlsx");
    write_workbook(
        &tables,
        &groups,
        &out,
        &settings,
        ExportMode::ByType,
        &configs,
    )
    .unwrap();

    let mut workbook = open_workbook_auto(&out).unwrap();
    let names = workbook.sheet_names().to_vec();
    assert_eq!(names.len(), 2, "{names:?}");
    let sheet = names.iter().find(|n| *n != "Indice").unwrap();
    let range = workbook.worksheet_range(sheet).unwrap();
    let text: Vec<String> = range
        .rows()
        .flat_map(|row| row.iter())
        .map(|cell| cell.to_string())
        .collect();
    // Las tablas derivadas de los dos índices siguen ahí.
    assert!(
        text.iter()
            .any(|c| c.contains("Parámetros con incumplimiento")),
        "falta la tabla de incumplimiento del BC WQI"
    );
    assert!(
        text.iter().any(|c| c.contains("Excursiones")),
        "falta la tabla de excursiones del CCME WQI"
    );
    assert!(
        text.iter()
            .any(|c| c.contains("Cálculo del índice CCME WQI")),
        "falta el cálculo del CCME WQI"
    );
    // La matriz base, en cambio, aparece una sola vez.
    let alcalinidad = text.iter().filter(|c| c.as_str() == "ALCALINIDAD").count();
    assert_eq!(alcalinidad, 1, "la matriz debe aparecer una sola vez");
}

/// El pivote puede mostrar la columna «Límite» del Decreto 1076, con la misma
/// norma que los índices; sin pedirlo, la matriz sale como siempre.
#[test]
fn pivot_can_show_the_legal_limit_column() {
    let settings = ExtractionSettings::default();
    let tables = extract_document(&lab_files()[0], &settings).unwrap();
    let groups = consolidate(&tables, &settings);
    let group = the surface-water point(&groups);
    let config = TableConfig::default();

    let plain = OutputConfig::new("pivote", "pivote");
    let blocks = build_profile(group, &config, &plain, &settings);
    assert!(blocks[0].limit_columns.is_empty());
    assert!(!blocks[0].columns.iter().any(|c| c == "Límite"));

    let output = OutputConfig {
        id: "pivote".to_string(),
        profile: "pivote".to_string(),
        enabled: true,
        params: serde_json::json!({ "show_limits": true }),
    };
    let blocks = build_profile(group, &config, &output, &settings);
    let block = &blocks[0];
    assert_eq!(block.columns[1], "Límite");
    assert_eq!(block.limit_columns, vec![1]);
    assert_eq!(block.highlights.len(), block.rows.len());
    let row = block
        .rows
        .iter()
        .find(|row| row[0] == "ALUMINIO TOTAL")
        .expect("fila de aluminio");
    assert_eq!(row[1], "5", "el límite del aluminio es 5,0");
}

/// La salida de la planta de osmosis se clasifica como lixiviado y se puede
/// comparar contra las normas de vertimiento (Res. 631/15 art. 14) y de reúso
/// (Decreto 1076 + Res. 1256/21 art. 5) a la vez, en dos columnas «Límite».
#[test]
fn osmosis_sample_is_classified_as_lixiviado() {
    let settings = ExtractionSettings::default();
    let path = lixiviado().join("2026-04-16 Salida Planta de Osmosis 441907.pdf");
    let tables = extract_document(&path, &settings).unwrap();
    let groups = consolidate(&tables, &settings);
    let group = groups
        .iter()
        .find(|group| {
            group
                .entries
                .iter()
                .any(|entry| entry.metadata.iter().any(|(_, v)| v == "441907"))
        })
        .expect("grupo de la muestra 441907");
    assert_eq!(
        program_of_signature(&group.signature).as_deref(),
        Some("agua_lixiviado")
    );

    let config = TableConfig::default();
    let output = OutputConfig {
        id: "pivote".to_string(),
        profile: "pivote".to_string(),
        enabled: true,
        params: serde_json::json!({
            "limit_norms": ["vertimiento_art14", "reuso_riego"]
        }),
    };
    let blocks = build_profile(group, &config, &output, &settings);
    let block = &blocks[0];
    assert_eq!(block.limit_columns, vec![1, 2]);
    let row = |label: &str| {
        block
            .rows
            .iter()
            .find(|row| row[0] == label)
            .unwrap_or_else(|| panic!("falta la fila {label}"))
    };
    // El resultado del informe (columna 3) y las dos cotas (1 y 2).
    assert_eq!(row("CLORUROS")[3], "84,2");
    assert_eq!(row("DBO5")[3], "2,85");
    assert_eq!(row("CLORUROS")[1], "500", "art. 14");
    assert_eq!(row("CLORUROS")[2], "300", "reúso (Res. 1256/21)");
    // El DBO5 solo tiene cota de vertimiento; el reúso no lo regula.
    assert_eq!(row("DBO5")[1], "800", "art. 14");
    assert_eq!(row("DBO5")[2], "", "el reúso no fija DBO5");
    // Mercurio: el reúso pide 0,001 (más estricto que el 0,01 del art. 14).
    assert_eq!(row("MERCURIO TOTAL")[1], "0,01", "art. 14");
    assert_eq!(row("MERCURIO TOTAL")[2], "0,001", "reúso (Res. 1256/21)");
    // Ningún resultado de esta muestra supera ninguna de las dos normas.
    assert!(
        block
            .highlights
            .iter()
            .all(|row| row.iter().all(|cell| !cell)),
        "no debería haber celdas resaltadas"
    );
}

/// Los colectores del relleno comparten formato con The stream, pero se catalogan
/// aparte (su `Referencia Cliente` es «Colector …»).
#[test]
fn colectores_and_the stream_are_separate_programs() {
    let settings = ExtractionSettings::default();
    let mut tables = extract_document(
        &colectores().join("2026-04-22 Colector Central 443719.pdf"),
        &settings,
    )
    .unwrap();
    tables.extend(
        extract_document(
            &superficiales().join("2026-04-22 The stream 100m Aguas Abajo 443723.pdf"),
            &settings,
        )
        .unwrap(),
    );
    let groups = consolidate(&tables, &settings);
    let program = |code: &str| {
        groups
            .iter()
            .find(|group| {
                group
                    .entries
                    .iter()
                    .any(|entry| entry.metadata.iter().any(|(_, v)| v == code))
            })
            .and_then(|group| program_of_signature(&group.signature))
    };
    assert_eq!(program("443719").as_deref(), Some("agua_colector"));
    assert_eq!(program("443723").as_deref(), Some("agua_escorrentia"));
}

/// El editor de normas usa la misma lista de límites en el pivote y en los
/// índices: es la parte compartida.
#[test]
fn limit_summary_is_shared_by_pivot_and_wqi() {
    let settings = ExtractionSettings::default();
    let tables = extract_document(&lab_files()[0], &settings).unwrap();
    let groups = consolidate(&tables, &settings);
    let group = the surface-water point(&groups);

    // Sin columnas de límite activas, el pivote no tiene nada que editar.
    let empty = limit_summary(group, &OutputConfig::new("pivote", "pivote"), &settings);
    assert!(empty.is_empty());

    let pivot_output = OutputConfig {
        id: "pivote".to_string(),
        profile: "pivote".to_string(),
        enabled: true,
        params: serde_json::json!({ "limit_norms": ["agricola"] }),
    };
    let pivot = limit_summary(group, &pivot_output, &settings);
    let wqi = limit_summary(group, &OutputConfig::new("bc_wqi", "bc_wqi"), &settings);
    assert!(!pivot.is_empty());
    assert_eq!(
        pivot.len(),
        wqi.len(),
        "el pivote usa la norma, sin los extras del CCME"
    );
    assert!(pivot
        .iter()
        .any(|limit| limit.parameter == "ALUMINIO TOTAL"));
}

/// Los índices y el pivote traen las variables en orden alfabético.
#[test]
fn index_profiles_sort_the_variables_alphabetically() {
    let settings = ExtractionSettings::default();
    let tables = extract_document(&lab_files()[0], &settings).unwrap();
    let groups = consolidate(&tables, &settings);
    let group = the surface-water point(&groups);
    let config = TableConfig::default();

    let pivot = build_profile(
        group,
        &config,
        &OutputConfig::new("pivote", "pivote"),
        &settings,
    );
    let expected: Vec<String> = pivot[0].rows.iter().map(|row| row[0].clone()).collect();
    // El pivote va alfabético (sin marcas de nota ni mayúsculas).
    let mut sorted = expected.clone();
    sorted.sort_by_key(|label| {
        label
            .to_lowercase()
            .trim_start_matches(|c: char| !c.is_alphanumeric())
            .to_string()
    });
    assert_eq!(expected, sorted, "el pivote debe ir alfabético");

    for profile in ["icomo", "icosus", "ica", "bc_wqi", "ccme_wqi"] {
        let blocks = build_profile(
            group,
            &config,
            &OutputConfig::new(profile, profile),
            &settings,
        );
        let labels: Vec<String> = blocks[0].rows.iter().map(|row| row[0].clone()).collect();
        assert_eq!(labels, expected, "{profile}");
    }
}

/// La fila del valor del índice se destaca (dorado), como el libro modelo; el
/// resto del bloque no.
#[test]
fn index_profiles_accent_the_index_row() {
    let settings = ExtractionSettings::default();
    let tables = extract_document(&lab_files()[0], &settings).unwrap();
    let groups = consolidate(&tables, &settings);
    let group = the surface-water point(&groups);
    let config = TableConfig::default();
    for (profile, label) in [
        ("icomo", "Indice ICOMO"),
        ("icosus", "Indice ICOSUS"),
        ("ica", "Indice ICA"),
    ] {
        let blocks = build_profile(
            group,
            &config,
            &OutputConfig::new(profile, profile),
            &settings,
        );
        let index = &blocks[1];
        let position = index
            .rows
            .iter()
            .position(|row| row[0] == label)
            .unwrap_or_else(|| panic!("{profile}: falta {label}"));
        assert_eq!(index.accent_rows, vec![position], "{profile}");
    }
}
