use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;

use consucaribe_engine::{
    build_profile, consolidate, correct_table, dot_to_comma, group_signature, limit_summary,
    list_norms, list_profiles, maybe_number, meta_get, program_for, program_of_signature,
    supplement_values, tables_by_document, wqi_summary, write_workbook, ExportMode,
    ExtractionSettings, GroupEntry, LimitStatus, ManualEntry, NormInfo, OutputConfig, ProfileBlock,
    ProfileInfo, SettingsField, Table, TableConfig, TableConfigs, TableGroup, WqiSummary,
};
use serde::Serialize;
use tauri::Emitter;

use crate::project::{ManualStore, Opened, ProjectData, Selection, SourceInfo};

struct Job {
    settings: ExtractionSettings,
    /// Rutas de las copias de los PDF del proyecto.
    paths: Vec<String>,
    /// Las tablas tal como se extrajeron, antes de las correcciones a mano.
    base_tables: Vec<Table>,
    tables: Vec<Table>,
    groups: Vec<TableGroup>,
    hidden_tables: HashSet<String>,
    hidden_groups: HashSet<String>,
    configs: TableConfigs,
    hidden_rows: HashMap<String, Vec<usize>>,
    /// Fuentes del proyecto, incluidas las que no aportan tablas.
    sources: Vec<SourceInfo>,
    /// Valores escritos a mano en este proyecto.
    manual: ManualStore,
    project_id: String,
    /// Ruta del `.xlsx` de salida del proyecto.
    output: String,
}

#[derive(Default)]
pub struct AppState {
    jobs: Mutex<HashMap<String, Job>>,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

#[derive(Clone, Serialize)]
struct ExtractProgress {
    current: usize,
    total: usize,
    file: String,
}

#[derive(Serialize)]
pub struct SettingsDefaults {
    pub values: ExtractionSettings,
    pub fields: Vec<SettingsField>,
    pub labels: std::collections::BTreeMap<String, String>,
}

#[derive(Serialize)]
pub struct DocumentInfo {
    pub id: String,
    pub name: String,
    pub table_count: usize,
    pub tables: Vec<TableInfo>,
}

#[derive(Serialize)]
pub struct TableInfo {
    pub id: String,
    pub signature: String,
    pub source: String,
    pub page: usize,
    pub title: String,
    pub header: Vec<String>,
    pub metadata: HashMap<String, String>,
    pub is_result: bool,
    pub hidden: bool,
    pub row_count: usize,
}

#[derive(Serialize)]
pub struct GroupInfo {
    pub id: String,
    pub signature: String,
    pub header: Vec<String>,
    pub metadata_keys: Vec<String>,
    pub sources: Vec<String>,
    pub row_count: usize,
    pub is_result: bool,
    pub hidden: bool,
    /// Programa del grupo (p. ej. `agua_subterranea`), si se clasificó.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
}

#[derive(Serialize)]
pub struct ExtractResult {
    pub job_id: String,
    pub settings: ExtractionSettings,
    pub documents: Vec<DocumentInfo>,
    pub groups: Vec<GroupInfo>,
    /// Todas las fuentes del proyecto, incluidas las que no aportan tablas.
    pub sources: Vec<SourceInfo>,
    /// Lo que está desmarcado (ids de tabla y de grupo) y las filas ocultas
    /// por id: el estado que la interfaz debe mostrar.
    pub hidden_tables: Vec<String>,
    pub hidden_groups: Vec<String>,
    pub hidden_rows: HashMap<String, Vec<usize>>,
}

#[derive(Serialize)]
pub struct RowsResult {
    pub id: String,
    pub columns: Vec<String>,
    /// Cuántas columnas iniciales son procedencia/metadatos (no datos).
    pub data_start: usize,
    pub rows: Vec<Vec<serde_json::Value>>,
    /// Identificador estable de cada fila de `rows` para ocultarla (en un
    /// grupo, su posición entre todas las entradas). Vacío = usar el índice.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub row_ids: Vec<usize>,
    pub row_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Bloques del perfil de consolidación. Sólo se llena en `get_group`;
    /// para el perfil `default` es un único bloque equivalente a la tabla larga.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<BlockRows>,
    /// El cálculo del índice (perfiles `bc_wqi` y `ccme_wqi`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wqi: Option<WqiSummary>,
    /// Límites del decreto que aplican a esta tabla (pivote con columna de
    /// límite, o índices WQI), para el editor de normas.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub limits: Vec<LimitStatus>,
    /// Valores escritos a mano en este proyecto para esta tabla.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub manual: BTreeMap<String, ManualEntry>,
}

/// Un bloque de la hoja consolidada tal como lo verá la vista previa.
#[derive(Serialize)]
pub struct BlockRows {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Filas de cabecera multinivel por encima de `columns`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub header_rows: Vec<Vec<serde_json::Value>>,
    pub columns: Vec<String>,
    pub data_start: usize,
    pub rows: Vec<Vec<serde_json::Value>>,
    pub row_count: usize,
    /// Celdas resaltadas (valores que no cumplen), con la forma de `rows`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub highlights: Vec<Vec<bool>>,
    /// Columnas de límite (en amarillo).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub limit_columns: Vec<usize>,
    /// Celdas escritas a mano, con la forma de `rows`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub manual: Vec<Vec<bool>>,
    /// Incumplimientos que son un "menor que" por encima del límite legal.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub below_detection: Vec<Vec<bool>>,
    /// Columnas de muestras que van en otro color (pozos The reference sample).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tinted_columns: Vec<usize>,
    /// Filas con color de acento (p. ej. el valor del índice).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub accent_rows: Vec<usize>,
}

fn block_rows(block: ProfileBlock, settings: &ExtractionSettings) -> BlockRows {
    let data_start = block.data_start;
    BlockRows {
        title: block.title,
        header_rows: block
            .extra_header_rows
            .into_iter()
            .map(|row| values(row, settings.parse_numbers, data_start))
            .collect(),
        columns: block.columns,
        data_start,
        row_count: block.rows.len(),
        highlights: block.highlights,
        limit_columns: block.limit_columns,
        manual: block.manual,
        below_detection: block.below_detection,
        tinted_columns: block.tinted_columns,
        accent_rows: block.accent_rows,
        rows: block
            .rows
            .into_iter()
            .map(|row| values(row, settings.parse_numbers, data_start))
            .collect(),
    }
}

// ---------------------------------------------------------------------------
// Visibilidad (ocultar tablas / columnas, de forma global entre vistas)
// ---------------------------------------------------------------------------

fn signature_key(signature: &[String]) -> String {
    signature.join("\u{1f}")
}

fn table_signature(table: &Table, settings: &ExtractionSettings) -> Vec<String> {
    let program = program_for(&table.source, &table.metadata, &settings.group_rules);
    group_signature(&table.header, &program, settings)
}

fn parse_id(id: &str, prefix: &str) -> Option<usize> {
    id.strip_prefix(prefix).and_then(|value| value.parse().ok())
}

struct Visibility {
    hidden_signatures: HashSet<String>,
    hidden_sources: HashMap<String, HashSet<String>>,
}

fn compute_visibility(
    settings: &ExtractionSettings,
    tables: &[Table],
    groups: &[TableGroup],
    hidden_tables: &HashSet<String>,
    hidden_groups: &HashSet<String>,
) -> Visibility {
    let mut hidden_signatures = HashSet::new();
    let mut hidden_sources: HashMap<String, HashSet<String>> = HashMap::new();

    for id in hidden_groups {
        if let Some(index) = parse_id(id, "g-") {
            if let Some(group) = groups.get(index) {
                hidden_signatures.insert(signature_key(&group.signature));
            }
        }
    }
    for id in hidden_tables {
        if let Some(index) = parse_id(id, "t-") {
            if let Some(table) = tables.get(index) {
                let signature = signature_key(&table_signature(table, settings));
                hidden_sources
                    .entry(signature)
                    .or_default()
                    .insert(table.source.clone());
            }
        }
    }

    Visibility {
        hidden_signatures,
        hidden_sources,
    }
}

fn source_of(entry: &GroupEntry) -> String {
    meta_get(&entry.metadata, "Archivo")
}

/// Entradas visibles del grupo junto con su posición entre todas las entradas.
fn visible_indexed<'a>(
    group: &'a TableGroup,
    visibility: &Visibility,
) -> Vec<(usize, &'a GroupEntry)> {
    let signature = signature_key(&group.signature);
    if visibility.hidden_signatures.contains(&signature) {
        return Vec::new();
    }
    let excluded = visibility.hidden_sources.get(&signature);
    group
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| !excluded.map_or(false, |set| set.contains(&source_of(entry))))
        .collect()
}

fn visible_entries<'a>(group: &'a TableGroup, visibility: &Visibility) -> Vec<&'a GroupEntry> {
    visible_indexed(group, visibility)
        .into_iter()
        .map(|(_, entry)| entry)
        .collect()
}

/// El grupo tal como se consolida: solo entradas visibles y sin las filas
/// ocultas. `hidden_rows` son posiciones entre **todas** las entradas, así que
/// ocultar otra tabla no cambia a qué filas se refieren.
fn group_for_output(
    group: &TableGroup,
    visibility: &Visibility,
    hidden_rows: Option<&Vec<usize>>,
) -> TableGroup {
    let hidden: HashSet<usize> = hidden_rows
        .map(|rows| rows.iter().copied().collect())
        .unwrap_or_default();
    TableGroup {
        entries: visible_indexed(group, visibility)
            .into_iter()
            .filter(|(index, _)| !hidden.contains(index))
            .map(|(_, entry)| entry.clone())
            .collect(),
        ..group.clone()
    }
}

/// Un grupo oculto no genera su propia hoja, pero sigue aportando mediciones
/// suplementarias a otros perfiles. Sí se respetan los informes y filas que
/// el usuario haya ocultado dentro de ese grupo.
fn group_for_supplement(
    group: &TableGroup,
    visibility: &Visibility,
    hidden_rows: Option<&Vec<usize>>,
) -> TableGroup {
    let source_visibility = Visibility {
        hidden_signatures: HashSet::new(),
        hidden_sources: visibility.hidden_sources.clone(),
    };
    group_for_output(group, &source_visibility, hidden_rows)
}

// ---------------------------------------------------------------------------
// Construcción de DTOs
// ---------------------------------------------------------------------------

/// Convierte a número solo las columnas de datos (`index >= data_start`); la
/// procedencia y los identificadores se conservan como texto.
fn values(row: Vec<String>, parse_numbers: bool, data_start: usize) -> Vec<serde_json::Value> {
    row.into_iter()
        .enumerate()
        .map(
            |(index, cell)| match (parse_numbers && index >= data_start, maybe_number(&cell)) {
                (true, Some(number)) => serde_json::Value::from(number),
                _ => serde_json::Value::from(cell),
            },
        )
        .collect()
}

/// La vista del trabajo para la interfaz: documentos, grupos y lo desmarcado.
fn job_result(job_id: String, job: &Job) -> ExtractResult {
    let (settings, tables, groups) = (job.settings.clone(), &job.tables, &job.groups);
    let hidden_tables = &job.hidden_tables;
    let visibility = &compute_visibility(
        &job.settings,
        tables,
        groups,
        hidden_tables,
        &job.hidden_groups,
    );
    let mut documents = Vec::new();
    let mut global = 0usize;
    for (di, (name, doc_tables)) in tables_by_document(tables).into_iter().enumerate() {
        let mut infos = Vec::new();
        for table in doc_tables {
            let id = format!("t-{global}");
            let signature = signature_key(&table_signature(table, &settings));
            let hidden =
                hidden_tables.contains(&id) || visibility.hidden_signatures.contains(&signature);
            infos.push(TableInfo {
                id,
                signature,
                source: table.source.clone(),
                page: table.page,
                title: table.title.clone(),
                header: table.header.clone(),
                metadata: table.metadata.iter().cloned().collect(),
                is_result: table.is_result,
                hidden,
                row_count: table.rows.len(),
            });
            global += 1;
        }
        documents.push(DocumentInfo {
            id: format!("doc-{di}"),
            name,
            table_count: infos.len(),
            tables: infos,
        });
    }

    let group_infos = groups
        .iter()
        .enumerate()
        .map(|(gi, group)| {
            let signature = signature_key(&group.signature);
            let entries = visible_entries(group, visibility);
            let hidden = entries.is_empty();
            GroupInfo {
                id: format!("g-{gi}"),
                signature,
                header: group.header.clone(),
                metadata_keys: group.metadata_keys.clone(),
                sources: group.sources(),
                row_count: entries.len(),
                is_result: group.is_result,
                hidden,
                program: program_of_signature(&group.signature),
            }
        })
        .collect();

    ExtractResult {
        job_id,
        settings,
        documents,
        groups: group_infos,
        sources: job.sources.clone(),
        hidden_tables: sorted(&job.hidden_tables),
        hidden_groups: sorted(&job.hidden_groups),
        hidden_rows: job.hidden_rows.clone(),
    }
}

// ---------------------------------------------------------------------------
// Configuración por firma (columnas + perfil)
// ---------------------------------------------------------------------------

fn configs_map(value: Option<serde_json::Value>) -> TableConfigs {
    value
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

fn sorted(ids: &HashSet<String>) -> Vec<String> {
    let mut list: Vec<String> = ids.iter().cloned().collect();
    list.sort();
    list
}

/// Clave de una tabla que no depende de su posición: archivo, página y tipo.
fn table_key(table: &Table, settings: &ExtractionSettings) -> String {
    format!(
        "{}\u{1f}{}\u{1f}{}",
        table.source,
        table.page,
        signature_key(&table_signature(table, settings))
    )
}

/// Clave estable de cada grupo: su firma o, si no se combinan tablas (un grupo
/// por tabla), la clave de su tabla.
fn group_keys(job: &Job) -> Vec<String> {
    job.groups
        .iter()
        .enumerate()
        .map(|(index, group)| {
            if job.settings.merge_same_headers {
                signature_key(&group.signature)
            } else {
                job.tables
                    .get(index)
                    .map(|table| table_key(table, &job.settings))
                    .unwrap_or_default()
            }
        })
        .collect()
}

/// De qué tabla y fila sale cada entrada de cada grupo, en el mismo orden en
/// que `consolidate` las apila.
fn group_origins(job: &Job) -> Vec<Vec<(String, usize)>> {
    let keys = group_keys(job);
    let mut origins: Vec<Vec<(String, usize)>> = vec![Vec::new(); job.groups.len()];
    for (position, table) in job.tables.iter().enumerate() {
        let key = table_key(table, &job.settings);
        let group = if job.settings.merge_same_headers {
            let signature = signature_key(&table_signature(table, &job.settings));
            keys.iter().position(|candidate| candidate == &signature)
        } else {
            Some(position)
        };
        if let Some(group) = group.filter(|&group| group < origins.len()) {
            origins[group].extend((0..table.rows.len()).map(|row| (key.clone(), row)));
        }
    }
    origins
}

/// Lo desmarcado, con claves que no dependen de la posición (para guardarlo).
fn capture_selection(job: &Job) -> Selection {
    let table_keys: Vec<String> = job
        .tables
        .iter()
        .map(|table| table_key(table, &job.settings))
        .collect();
    let group_keys = group_keys(job);
    let origins = group_origins(job);
    let mut selection = Selection::default();
    for id in sorted(&job.hidden_tables) {
        if let Some(key) = parse_id(&id, "t-").and_then(|index| table_keys.get(index)) {
            selection.tables.push(key.clone());
        }
    }
    for id in sorted(&job.hidden_groups) {
        if let Some(key) = parse_id(&id, "g-").and_then(|index| group_keys.get(index)) {
            selection.groups.push(key.clone());
        }
    }
    for (id, rows) in &job.hidden_rows {
        if rows.is_empty() {
            continue;
        }
        if let Some(index) = parse_id(id, "t-") {
            if let Some(key) = table_keys.get(index) {
                selection.table_rows.insert(key.clone(), rows.clone());
            }
        } else if let Some(index) = parse_id(id, "g-") {
            if let (Some(key), Some(origin)) = (group_keys.get(index), origins.get(index)) {
                let rows = rows
                    .iter()
                    .filter_map(|&row| origin.get(row).cloned())
                    .collect();
                selection.group_rows.insert(key.clone(), rows);
            }
        }
    }
    selection
}

/// Vuelve a aplicar lo que se había desmarcado a las tablas de ahora. Lo que
/// ya no existe (un informe quitado) simplemente no se encuentra.
fn restore_selection(job: &mut Job, selection: &Selection) {
    let table_keys: Vec<String> = job
        .tables
        .iter()
        .map(|table| table_key(table, &job.settings))
        .collect();
    let group_keys = group_keys(job);
    let origins = group_origins(job);
    let table_id = |key: &String| {
        table_keys
            .iter()
            .position(|candidate| candidate == key)
            .map(|index| format!("t-{index}"))
    };
    let group_index = |key: &String| group_keys.iter().position(|candidate| candidate == key);

    job.hidden_tables = selection.tables.iter().filter_map(table_id).collect();
    job.hidden_groups = selection
        .groups
        .iter()
        .filter_map(|key| group_index(key).map(|index| format!("g-{index}")))
        .collect();
    job.hidden_rows = HashMap::new();
    for (key, rows) in &selection.table_rows {
        if let Some(id) = table_id(key) {
            job.hidden_rows.insert(id, rows.clone());
        }
    }
    for (key, rows) in &selection.group_rows {
        if let Some(index) = group_index(key) {
            let positions: Vec<usize> = rows
                .iter()
                .filter_map(|row| origins[index].iter().position(|origin| origin == row))
                .collect();
            if !positions.is_empty() {
                job.hidden_rows.insert(format!("g-{index}"), positions);
            }
        }
    }
}

/// ¿El perfil arma una matriz parámetro × muestra (y admite valores a mano)?
/// Son todos los perfiles salvo la lista de mediciones `default`: el pivote,
/// los dos WQI y los índices de contaminación (ICOMO/ICOSUS/ICA).
fn is_matrix_profile(profile: &str) -> bool {
    matches!(
        profile,
        "pivote" | "bc_wqi" | "ccme_wqi" | "icomo" | "icosus" | "ica"
    )
}

/// Las tablas extraídas tal como las usa el resto de la app: con los números
/// en coma decimal (si el tipo de tabla los trae con punto) y con las
/// correcciones hechas a mano, para que todas las hojas muestren lo mismo.
fn corrected_tables(job: &Job) -> Vec<Table> {
    job.base_tables
        .iter()
        .map(|table| {
            let signature = signature_key(&table_signature(table, &job.settings));
            let config = job.configs.get(&signature).cloned().unwrap_or_default();
            let mut table = table.clone();
            if config.decimal_point {
                for cell in table.rows.iter_mut().flatten() {
                    if let Some(converted) = dot_to_comma(cell) {
                        *cell = converted;
                    }
                }
            }
            if let Some(entries) = job.manual.get(&signature) {
                // Aplicar correcciones para cada salida de matriz.
                for output in &config.outputs {
                    if is_matrix_profile(&output.profile) {
                        correct_table(&mut table, output, entries);
                    }
                }
            }
            table
        })
        .collect()
}

/// Tipos de tabla marcados como "números con punto decimal".
fn decimal_point_signatures(configs: &TableConfigs) -> HashSet<&String> {
    configs
        .iter()
        .filter(|(_, config)| config.decimal_point)
        .map(|(signature, _)| signature)
        .collect()
}

/// Recalcula las tablas corregidas y sus grupos (al abrir o al cambiar un
/// valor a mano). No cambia cuántas tablas ni filas hay, solo valores.
fn refresh_tables(job: &mut Job) {
    job.tables = corrected_tables(job);
    job.groups = consolidate(&job.tables, &job.settings);
}

/// La configuración de una tabla con los valores a mano del proyecto. Solo
/// los perfiles de matriz los usan.
fn with_manual(config: &TableConfig, signature: &str, manual: &ManualStore) -> TableConfig {
    let mut config = config.clone();
    for output in &mut config.outputs {
        if !output.enabled || !is_matrix_profile(&output.profile) {
            continue;
        }
        let mut params = match &output.params {
            serde_json::Value::Object(map) => map.clone(),
            _ => serde_json::Map::new(),
        };
        params.insert(
            "manual".to_string(),
            serde_json::to_value(manual.get(signature).cloned().unwrap_or_default())
                .unwrap_or_default(),
        );
        output.params = serde_json::Value::Object(params);
    }
    config
}

/// Añade a la configuración de una matriz las mediciones de sus muestras que
/// vienen en otros tipos de informe (`others`: los demás grupos, ya sin lo
/// oculto). Así el molibdeno de otro laboratorio entra solo.
fn with_supplement(
    mut config: TableConfig,
    group: &TableGroup,
    others: &[TableGroup],
) -> TableConfig {
    for output in &mut config.outputs {
        if !output.enabled || !is_matrix_profile(&output.profile) {
            continue;
        }
        let found = supplement_values(group, output, others);
        if found.is_empty() {
            continue;
        }
        let mut params = match &output.params {
            serde_json::Value::Object(map) => map.clone(),
            _ => serde_json::Map::new(),
        };
        params.insert(
            "supplement".to_string(),
            serde_json::to_value(found).unwrap_or_default(),
        );
        output.params = serde_json::Value::Object(params);
    }
    config
}

fn hidden_rows_map(value: Option<serde_json::Value>) -> HashMap<String, Vec<usize>> {
    value
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

fn drop_table_rows(table: &Table, hidden: &[usize]) -> Table {
    if hidden.is_empty() {
        return table.clone();
    }
    let set: HashSet<usize> = hidden.iter().copied().collect();
    Table {
        rows: table
            .rows
            .iter()
            .enumerate()
            .filter(|(index, _)| !set.contains(index))
            .map(|(_, row)| row.clone())
            .collect(),
        ..table.clone()
    }
}

// ---------------------------------------------------------------------------
// Comandos
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn settings_defaults(app: tauri::AppHandle) -> SettingsDefaults {
    let mut values = ExtractionSettings::default();
    values.group_rules = crate::project::app_group_rules(&app);
    SettingsDefaults {
        values,
        fields: ExtractionSettings::describe(),
        labels: crate::project::app_program_labels(&app),
    }
}

/// Perfiles de consolidación disponibles (activos y archivados).
#[tauri::command]
pub fn profiles() -> Vec<ProfileInfo> {
    list_profiles()
}

/// Normas de criterios de calidad por uso del agua (Decreto 1076).
#[tauri::command]
pub fn norms() -> Vec<NormInfo> {
    list_norms()
}

#[tauri::command]
pub fn cancel_extract(state: tauri::State<'_, AppState>) {
    state
        .cancel
        .store(true, std::sync::atomic::Ordering::SeqCst);
}

fn processing_changed(a: &ExtractionSettings, b: &ExtractionSettings) -> bool {
    a.min_rows != b.min_rows
        || a.min_cols != b.min_cols
        || a.header_scan_limit != b.header_scan_limit
        || a.detect_running_headers != b.detect_running_headers
        || a.running_header_min_pages != b.running_header_min_pages
        || a.group_ignore_accents != b.group_ignore_accents
        || a.merge_same_headers != b.merge_same_headers
        || a.drop_empty_rows_cols != b.drop_empty_rows_cols
        || a.table_strategy != b.table_strategy
}

#[tauri::command]
pub async fn apply_settings(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    job_id: String,
    settings: serde_json::Value,
    configs: Option<serde_json::Value>,
) -> Result<ExtractResult, String> {
    let settings =
        serde_json::from_value::<ExtractionSettings>(settings).map_err(|e| e.to_string())?;
    let configs = configs_map(configs);

    let (stored, project_id) = {
        let jobs = state.jobs.lock().unwrap();
        let job = jobs
            .get(&job_id)
            .ok_or_else(|| "Trabajo no encontrado".to_string())?;
        (job.settings.clone(), job.project_id.clone())
    };

    if !processing_changed(&stored, &settings) {
        // Las tablas no cambian: se conserva lo que el usuario había ocultado.
        let mut jobs = state.jobs.lock().unwrap();
        let job = jobs
            .get_mut(&job_id)
            .ok_or_else(|| "Trabajo no encontrado".to_string())?;
        job.settings = settings;
        // Cambiar cómo se leen los números de un tipo de tabla cambia sus valores.
        let reread = decimal_point_signatures(&configs) != decimal_point_signatures(&job.configs);
        job.configs = configs;
        if reread {
            refresh_tables(job);
        }
        return Ok(job_result(job_id, job));
    }

    // Cambió cómo se leen las tablas: el proyecto se regenera desde sus
    // copias de los PDF.
    let settings_for_task = settings.clone();
    state
        .cancel
        .store(false, std::sync::atomic::Ordering::SeqCst);
    let cancel = state.cancel.clone();
    let opened = tauri::async_runtime::spawn_blocking(move || {
        crate::project::open(
            &app,
            &project_id,
            &settings_for_task,
            &cancel,
            true,
            &|_, _, _| {},
        )
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(register_project_job(&state, opened, settings, configs).result)
}

#[tauri::command]
pub fn set_visibility(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    job_id: String,
    hidden_tables: Vec<String>,
    hidden_groups: Vec<String>,
    configs: Option<serde_json::Value>,
    hidden_rows: Option<serde_json::Value>,
) -> Result<ExtractResult, String> {
    let mut jobs = state.jobs.lock().unwrap();
    let job = jobs
        .get_mut(&job_id)
        .ok_or_else(|| "Trabajo no encontrado".to_string())?;
    job.hidden_tables = hidden_tables.into_iter().collect();
    job.hidden_groups = hidden_groups.into_iter().collect();
    let configs = configs_map(configs);
    // Cambiar cómo se leen los números de un tipo de tabla cambia sus valores.
    let reread = decimal_point_signatures(&configs) != decimal_point_signatures(&job.configs);
    job.configs = configs;
    if reread {
        refresh_tables(job);
    }
    job.hidden_rows = hidden_rows_map(hidden_rows);
    // Lo desmarcado se recuerda en el proyecto.
    crate::project::write_selection(&app, &job.project_id, &capture_selection(job))?;
    Ok(job_result(job_id, job))
}

#[tauri::command]
pub fn get_group(
    state: tauri::State<'_, AppState>,
    job_id: String,
    group_id: String,
    output_id: Option<String>,
) -> Result<RowsResult, String> {
    let jobs = state.jobs.lock().unwrap();
    let job = jobs
        .get(&job_id)
        .ok_or_else(|| "Trabajo no encontrado".to_string())?;
    let index = parse_id(&group_id, "g-").ok_or_else(|| "Tabla no encontrada".to_string())?;
    let group = job
        .groups
        .get(index)
        .ok_or_else(|| "Tabla no encontrada".to_string())?;

    let visibility = compute_visibility(
        &job.settings,
        &job.tables,
        &job.groups,
        &job.hidden_tables,
        &job.hidden_groups,
    );
    let entries = visible_indexed(group, &visibility);

    // Igual que en el Excel: sin "datos de la muestra" solo queda la
    // procedencia básica (archivo y página).
    let provenance: Vec<String> = group
        .metadata_keys
        .iter()
        .filter(|key| job.settings.include_metadata || *key == "Archivo" || *key == "Pagina")
        .cloned()
        .collect();
    let mut columns = provenance.clone();
    columns.extend(group.header.iter().cloned());

    let rows = entries
        .iter()
        .map(|(_, entry)| {
            let mut row: Vec<String> = provenance
                .iter()
                .map(|key| meta_get(&entry.metadata, key))
                .collect();
            row.extend(entry.row.iter().cloned());
            values(row, job.settings.parse_numbers, provenance.len())
        })
        .collect();

    let signature = signature_key(&group.signature);
    let config = with_manual(
        &job.configs.get(&signature).cloned().unwrap_or_default(),
        &signature,
        &job.manual,
    );
    let filtered = group_for_output(group, &visibility, job.hidden_rows.get(&group_id));
    // Seleccionar la salida por id (si se pide) o la primera.
    let selected = output_id
        .as_ref()
        .and_then(|id| config.outputs.iter().find(|o| o.enabled && o.id == *id))
        .or_else(|| config.outputs.iter().find(|o| o.enabled))
        .cloned()
        .unwrap_or_else(|| OutputConfig::new("default", "default"));

    // Mediciones de las mismas muestras en otros informes (otro laboratorio):
    // llenan las celdas que el informe principal no trae.
    let others: Vec<TableGroup> = job
        .groups
        .iter()
        .enumerate()
        .filter(|(other, _)| *other != index)
        .map(|(other, group)| {
            group_for_supplement(
                group,
                &visibility,
                job.hidden_rows.get(&format!("g-{other}")),
            )
        })
        .collect();
    let with_supplement = |output: &OutputConfig| -> OutputConfig {
        if !is_matrix_profile(&output.profile) {
            return output.clone();
        }
        let mut enriched = output.clone();
        let found = supplement_values(&filtered, output, &others);
        if !found.is_empty() {
            let mut params = match &output.params {
                serde_json::Value::Object(map) => map.clone(),
                _ => serde_json::Map::new(),
            };
            params.insert(
                "supplement".to_string(),
                serde_json::to_value(found).unwrap_or_default(),
            );
            enriched.params = serde_json::Value::Object(params);
        }
        enriched
    };

    // Con `compose`, la vista previa muestra todas las salidas habilitadas
    // apiladas, igual que la hoja compuesta del Excel.
    let enabled: Vec<OutputConfig> = config
        .outputs
        .iter()
        .filter(|output| output.enabled)
        .cloned()
        .collect();
    let outputs: Vec<OutputConfig> = if config.compose && enabled.len() > 1 {
        enabled
    } else {
        vec![selected.clone()]
    };
    let output = with_supplement(&selected);
    let mut seen: HashSet<String> = HashSet::new();
    let mut blocks = Vec::new();
    for output in &outputs {
        for block in build_profile(&filtered, &config, &with_supplement(output), &job.settings) {
            // La matriz la comparten varias salidas: se muestra una sola vez.
            if let Some(key) = &block.dedup_key {
                if !seen.insert(key.clone()) {
                    continue;
                }
            }
            blocks.push(block_rows(block, &job.settings));
        }
    }
    let wqi = wqi_summary(&filtered, &output, &job.settings);
    let limits = limit_summary(&filtered, &output, &job.settings);

    Ok(RowsResult {
        id: group_id,
        columns,
        data_start: provenance.len(),
        rows,
        row_ids: entries.iter().map(|(index, _)| *index).collect(),
        row_count: entries.len(),
        title: None,
        blocks,
        wqi,
        limits,
        manual: if is_matrix_profile(&output.profile) {
            job.manual.get(&signature).cloned().unwrap_or_default()
        } else {
            BTreeMap::new()
        },
    })
}

#[tauri::command]
pub fn get_table(
    state: tauri::State<'_, AppState>,
    job_id: String,
    table_id: String,
) -> Result<RowsResult, String> {
    let jobs = state.jobs.lock().unwrap();
    let job = jobs
        .get(&job_id)
        .ok_or_else(|| "Trabajo no encontrado".to_string())?;
    let index = parse_id(&table_id, "t-").ok_or_else(|| "Tabla no encontrada".to_string())?;
    let table = job
        .tables
        .get(index)
        .ok_or_else(|| "Tabla no encontrada".to_string())?;

    let mut columns = vec!["Pagina".to_string()];
    if job.settings.include_metadata {
        for (k, _) in &table.metadata {
            if k != "Archivo" && k != "Pagina" {
                columns.push(k.clone());
            }
        }
    }
    columns.extend(table.header.iter().cloned());

    let data_start = columns.len() - table.header.len();
    let rows = table
        .rows
        .iter()
        .map(|row| {
            let mut expanded: Vec<String> = vec![table.page.to_string()];
            if job.settings.include_metadata {
                for (k, _) in &table.metadata {
                    if k != "Archivo" && k != "Pagina" {
                        expanded.push(meta_get(&table.metadata, k));
                    }
                }
            }
            expanded.extend(row.iter().cloned());
            values(expanded, job.settings.parse_numbers, data_start)
        })
        .collect();

    Ok(RowsResult {
        id: table_id,
        columns,
        data_start,
        rows,
        row_ids: Vec::new(),
        row_count: table.rows.len(),
        title: Some(table.title.clone()),
        blocks: Vec::new(),
        wqi: None,
        limits: Vec::new(),
        manual: BTreeMap::new(),
    })
}

// ---------------------------------------------------------------------------
// Proyectos acumulativos
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct ProjectView {
    pub project: crate::project::ProjectMeta,
    pub result: ExtractResult,
}

fn parse_settings(value: Option<serde_json::Value>) -> ExtractionSettings {
    value
        .and_then(|value| serde_json::from_value::<ExtractionSettings>(value).ok())
        .unwrap_or_default()
}

/// Registra (o reemplaza) el trabajo del proyecto y devuelve su vista.
fn register_project_job(
    state: &tauri::State<'_, AppState>,
    opened: Opened,
    settings: ExtractionSettings,
    configs: TableConfigs,
) -> ProjectView {
    let Opened {
        meta,
        data: ProjectData { tables, sources },
        paths,
        manual,
        selection,
    } = opened;
    let groups = consolidate(&tables, &settings);
    let job_id = format!("project-{}", meta.id);
    let mut job = Job {
        settings,
        paths,
        base_tables: tables.clone(),
        tables,
        groups,
        hidden_tables: HashSet::new(),
        hidden_groups: HashSet::new(),
        configs,
        hidden_rows: HashMap::new(),
        sources,
        manual,
        project_id: meta.id.clone(),
        output: meta.output.clone(),
    };
    refresh_tables(&mut job);
    restore_selection(&mut job, &selection);
    let result = job_result(job_id.clone(), &job);
    state.jobs.lock().unwrap().insert(job_id, job);
    ProjectView {
        project: meta,
        result,
    }
}

/// Ejecuta `before` sobre el proyecto, lo abre en segundo plano
/// (re-extrayendo lo nuevo si `refresh`) y lo deja como trabajo activo.
async fn open_as_job(
    app: tauri::AppHandle,
    state: &tauri::State<'_, AppState>,
    id: String,
    settings: Option<serde_json::Value>,
    configs: Option<serde_json::Value>,
    refresh: bool,
    before: impl FnOnce(&tauri::AppHandle, &str) -> Result<(), String> + Send + 'static,
) -> Result<ProjectView, String> {
    let settings = parse_settings(settings);
    let configs = configs_map(configs);
    let settings_for_task = settings.clone();
    state
        .cancel
        .store(false, std::sync::atomic::Ordering::SeqCst);
    let cancel = state.cancel.clone();
    let opened = tauri::async_runtime::spawn_blocking(move || {
        before(&app, &id)?;
        crate::project::open(
            &app,
            &id,
            &settings_for_task,
            &cancel,
            refresh,
            &|current, total, file| {
                let _ = app.emit(
                    "extract-progress",
                    ExtractProgress {
                        current,
                        total,
                        file: file.to_string(),
                    },
                );
            },
        )
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(register_project_job(state, opened, settings, configs))
}

/// Ajustes compartidos por todos los proyectos, guardados en la app.
#[tauri::command]
pub fn load_app_settings(app: tauri::AppHandle) -> Result<Option<serde_json::Value>, String> {
    crate::project::read_app_settings(&app)
}

#[tauri::command]
pub fn save_app_settings(app: tauri::AppHandle, settings: serde_json::Value) -> Result<(), String> {
    crate::project::write_app_settings(&app, &settings)
}

#[tauri::command]
pub fn list_projects(app: tauri::AppHandle) -> Result<Vec<crate::project::ProjectMeta>, String> {
    crate::project::list(&app)
}

#[tauri::command]
pub fn create_project(
    app: tauri::AppHandle,
    name: String,
    output: String,
) -> Result<crate::project::ProjectMeta, String> {
    crate::project::create(&app, name, output)
}

#[tauri::command]
pub fn delete_project(app: tauri::AppHandle, id: String) -> Result<(), String> {
    crate::project::delete(&app, &id)
}

#[tauri::command]
pub async fn open_project(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    id: String,
    settings: Option<serde_json::Value>,
    configs: Option<serde_json::Value>,
) -> Result<ProjectView, String> {
    open_as_job(app, &state, id, settings, configs, false, |_, _| Ok(())).await
}

#[tauri::command]
pub async fn add_sources(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    id: String,
    paths: Vec<String>,
    settings: Option<serde_json::Value>,
    configs: Option<serde_json::Value>,
) -> Result<ProjectView, String> {
    open_as_job(app, &state, id, settings, configs, true, move |app, id| {
        crate::project::copy_sources(app, id, &paths)?;
        crate::project::touch(app, id)
    })
    .await
}

#[tauri::command]
pub async fn remove_source(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    id: String,
    name: String,
    settings: Option<serde_json::Value>,
    configs: Option<serde_json::Value>,
) -> Result<ProjectView, String> {
    open_as_job(app, &state, id, settings, configs, true, move |app, id| {
        crate::project::remove_source(app, id, &name)?;
        crate::project::touch(app, id)
    })
    .await
}

/// Guarda los valores escritos a mano de una tabla en el proyecto abierto.
#[tauri::command]
pub fn set_manual(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    job_id: String,
    signature: String,
    manual: BTreeMap<String, ManualEntry>,
) -> Result<(), String> {
    let mut jobs = state.jobs.lock().unwrap();
    let job = jobs
        .get_mut(&job_id)
        .ok_or_else(|| "Trabajo no encontrado".to_string())?;
    let project_id = job.project_id.clone();
    if manual.is_empty() {
        job.manual.remove(&signature);
    } else {
        job.manual.insert(signature, manual);
    }
    refresh_tables(job);
    crate::project::write_manual(&app, &project_id, &job.manual)
}

#[tauri::command]
pub async fn export_all(
    state: tauri::State<'_, AppState>,
    job_id: String,
    mode: String,
    path: String,
) -> Result<(), String> {
    let (tables, groups, settings, hidden_tables, hidden_groups, mut configs, hidden_rows, output) = {
        let jobs = state.jobs.lock().unwrap();
        let job = jobs
            .get(&job_id)
            .ok_or_else(|| "Trabajo no encontrado".to_string())?;
        (
            job.tables.clone(),
            job.groups.clone(),
            job.settings.clone(),
            job.hidden_tables.clone(),
            job.hidden_groups.clone(),
            job.configs
                .iter()
                .map(|(signature, config)| {
                    (
                        signature.clone(),
                        with_manual(config, signature, &job.manual),
                    )
                })
                .collect::<TableConfigs>(),
            job.hidden_rows.clone(),
            job.output.clone(),
        )
    };

    // La salida es la del proyecto; si el cliente pide una ruta concreta
    // (p. ej. al exportar en dos archivos), se respeta.
    let target = if path.trim().is_empty() { output } else { path };

    let visibility =
        compute_visibility(&settings, &tables, &groups, &hidden_tables, &hidden_groups);

    let filtered_tables: Vec<Table> = tables
        .iter()
        .enumerate()
        .filter(|(index, table)| {
            let id = format!("t-{index}");
            let signature = signature_key(&table_signature(table, &settings));
            !(hidden_tables.contains(&id) || visibility.hidden_signatures.contains(&signature))
        })
        .map(|(index, table)| {
            let id = format!("t-{index}");
            match hidden_rows.get(&id) {
                Some(rows) => drop_table_rows(table, rows),
                None => table.clone(),
            }
        })
        .collect();

    let filtered_groups: Vec<TableGroup> = groups
        .iter()
        .enumerate()
        .filter_map(|(index, group)| {
            let signature = signature_key(&group.signature);
            if visibility.hidden_signatures.contains(&signature) {
                return None;
            }
            if visible_entries(group, &visibility).is_empty() {
                return None;
            }
            let id = format!("g-{index}");
            Some(group_for_output(group, &visibility, hidden_rows.get(&id)))
        })
        .collect();

    // Las matrices pueden usar grupos ocultos como fuente de mediciones aunque
    // esos grupos no generen su propia hoja en el Excel.
    let supplement_groups: Vec<TableGroup> = groups
        .iter()
        .enumerate()
        .map(|(index, group)| {
            group_for_supplement(group, &visibility, hidden_rows.get(&format!("g-{index}")))
        })
        .collect();
    for group in &filtered_groups {
        let signature = signature_key(&group.signature);
        let config = configs.get(&signature).cloned().unwrap_or_default();
        configs.insert(
            signature,
            with_supplement(config, group, &supplement_groups),
        );
    }

    let target = PathBuf::from(target);
    tauri::async_runtime::spawn_blocking(move || {
        let mode = ExportMode::from_str(&mode);
        // La salida de un proyecto se regenera completa. Se escribe a un
        // temporal junto al destino y se reemplaza al final: si algo falla, el
        // Excel anterior queda intacto.
        let stem = target
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let temp = target.with_file_name(format!("{stem}.tmp.xlsx"));
        if let Err(error) = write_workbook(
            &filtered_tables,
            &filtered_groups,
            &temp,
            &settings,
            mode,
            &configs,
        ) {
            let _ = std::fs::remove_file(&temp);
            return Err(error.to_string());
        }
        // El destino quedó de solo lectura en el export anterior: hay que
        // devolverle la escritura para poder reemplazarlo (en Windows).
        set_readonly(&target, false);
        let replaced = std::fs::rename(&temp, &target);
        if replaced.is_err() {
            let _ = std::fs::remove_file(&temp);
        }
        // Queda de solo lectura: editar obliga a "Guardar como" una copia y no
        // se pierde al regenerar.
        set_readonly(&target, true);
        replaced.map_err(|e| {
            format!("No se pudo reemplazar el Excel (¿está abierto en otro programa?): {e}")
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Marca o desmarca un archivo como de solo lectura (atributo del sistema).
fn set_readonly(path: &std::path::Path, readonly: bool) {
    if let Ok(metadata) = std::fs::metadata(path) {
        let mut permissions = metadata.permissions();
        permissions.set_readonly(readonly);
        let _ = std::fs::set_permissions(path, permissions);
    }
}

fn launch_path(path: &str) -> Result<(), String> {
    let file = PathBuf::from(path);
    if !file.is_file() {
        return Err("El archivo ya no está disponible".to_string());
    }

    #[cfg(target_os = "windows")]
    let spawned = std::process::Command::new("cmd")
        .args(["/C", "start", "", path])
        .spawn();

    #[cfg(target_os = "macos")]
    let spawned = std::process::Command::new("open").arg(path).spawn();

    #[cfg(all(unix, not(target_os = "macos")))]
    // En NixOS `xdg.portal.xdgOpenUsePortal = true` hace que `xdg-open` pase
    // por el portal, que a veces no lanza la app por defecto. La app no está
    // en sandbox, así que abrimos directamente; si no hay `xdg-open`, `gio`.
    let spawned = std::process::Command::new("xdg-open")
        .arg(path)
        .env_remove("NIXOS_XDG_OPEN_USE_PORTAL")
        .spawn()
        .or_else(|_| {
            std::process::Command::new("gio")
                .args(["open", path])
                .spawn()
        });

    spawned
        .map(|_| ())
        .map_err(|e| format!("No se pudo abrir el archivo: {e}"))
}

/// Abre el PDF de origen por su nombre con la aplicación por defecto del
/// sistema. El archivo es la copia guardada en el proyecto, así que el frontend
/// no conoce la ruta; la resolvemos desde las fuentes del trabajo.
#[tauri::command]
pub fn open_source(
    state: tauri::State<'_, AppState>,
    job_id: String,
    name: String,
) -> Result<(), String> {
    let path = {
        let jobs = state.jobs.lock().unwrap();
        let job = jobs
            .get(&job_id)
            .ok_or_else(|| "Trabajo no encontrado".to_string())?;
        job.paths
            .iter()
            .find(|path| {
                PathBuf::from(path)
                    .file_name()
                    .map(|file| file.to_string_lossy() == name.as_str())
                    .unwrap_or(false)
            })
            .cloned()
    };
    let path = path.ok_or_else(|| "No se encontró el PDF de origen".to_string())?;
    launch_path(&path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(source: &str, rows: &[&str]) -> Table {
        Table {
            source: source.to_string(),
            page: 1,
            pages_end: 1,
            header: vec!["VARIABLE".to_string(), "RESULTADO".to_string()],
            rows: rows
                .iter()
                .map(|name| vec![name.to_string(), "1".to_string()])
                .collect(),
            metadata: Vec::new(),
            is_result: true,
            title: String::new(),
        }
    }

    fn job(tables: Vec<Table>) -> Job {
        let settings = ExtractionSettings::default();
        let groups = consolidate(&tables, &settings);
        Job {
            settings,
            paths: Vec::new(),
            base_tables: tables.clone(),
            tables,
            groups,
            hidden_tables: HashSet::new(),
            hidden_groups: HashSet::new(),
            configs: TableConfigs::new(),
            hidden_rows: HashMap::new(),
            sources: Vec::new(),
            manual: ManualStore::new(),
            project_id: String::new(),
            output: String::new(),
        }
    }

    #[test]
    fn unchecked_supplement_group_still_feeds_index_outputs() {
        let main = TableGroup {
            signature: vec!["variable".into(), "resultado".into()],
            header: vec!["Variable".into(), "Resultado".into()],
            metadata_keys: vec!["Archivo".into(), "Código Muestra".into()],
            is_result: true,
            entries: vec![GroupEntry {
                metadata: vec![
                    ("Archivo".into(), "principal.pdf".into()),
                    ("Código Muestra".into(), "441542".into()),
                ],
                row: vec!["pH".into(), "7".into()],
            }],
        };
        let molybdenum = TableGroup {
            signature: vec!["metodo molibdeno".into(), "resultado".into()],
            header: vec!["Variable".into(), "Resultado".into()],
            metadata_keys: vec!["Archivo".into(), "Código Muestra".into()],
            is_result: true,
            entries: vec![GroupEntry {
                metadata: vec![
                    ("Archivo".into(), "molibdeno.pdf".into()),
                    ("Código Muestra".into(), "441542".into()),
                ],
                row: vec!["MOLIBDENO".into(), "0,005".into()],
            }],
        };
        let mut hidden_signatures = HashSet::new();
        hidden_signatures.insert(signature_key(&molybdenum.signature));
        let visibility = Visibility {
            hidden_signatures,
            hidden_sources: HashMap::new(),
        };

        assert!(group_for_output(&molybdenum, &visibility, None)
            .entries
            .is_empty());
        let available_for_supplement = group_for_supplement(&molybdenum, &visibility, None);
        let output = OutputConfig::new("bc_wqi", "bc_wqi");
        let supplements = supplement_values(&main, &output, &[available_for_supplement]);
        assert_eq!(supplements["MOLIBDENO"]["441542"], "0,005");
    }

    #[test]
    fn selection_survives_adding_a_report() {
        let mut before = job(vec![
            table("b.pdf", &["pH", "DQO"]),
            table("c.pdf", &["pH"]),
        ]);
        before.hidden_tables.insert("t-1".to_string());
        before.hidden_rows.insert("t-0".to_string(), vec![1]);
        // En el consolidado: la fila "DQO" de b.pdf (posición 1 de 3).
        before.hidden_rows.insert("g-0".to_string(), vec![1]);
        let selection = capture_selection(&before);

        // Llega a.pdf, que queda primero: todo se corre una posición.
        let mut after = job(vec![
            table("a.pdf", &["pH", "DQO"]),
            table("b.pdf", &["pH", "DQO"]),
            table("c.pdf", &["pH"]),
        ]);
        restore_selection(&mut after, &selection);
        assert_eq!(sorted(&after.hidden_tables), vec!["t-2"]);
        assert_eq!(after.hidden_rows.get("t-1"), Some(&vec![1]));
        assert_eq!(after.hidden_rows.get("g-0"), Some(&vec![3]));
        assert!(after.hidden_groups.is_empty());
    }

    #[test]
    fn manual_reaches_the_index_profiles_too() {
        // El pivote, los dos WQI y los índices de contaminación comparten la
        // matriz, así que todos admiten valores a mano (la interfaz los deja
        // editar).
        for profile in ["pivote", "bc_wqi", "ccme_wqi", "icomo", "icosus", "ica"] {
            assert!(is_matrix_profile(profile), "{profile} debe ser editable");
        }
        assert!(!is_matrix_profile("default"));

        let mut manual: ManualStore = ManualStore::new();
        manual.insert(
            "sig".to_string(),
            [(
                "DBO5".to_string(),
                ManualEntry {
                    all: Some("10".to_string()),
                    filled: vec!["1".to_string()],
                    samples: Default::default(),
                },
            )]
            .into_iter()
            .collect(),
        );
        for profile in ["icomo", "icosus", "ica"] {
            let config = TableConfig {
                outputs: vec![OutputConfig::new(profile, profile)],
                ..TableConfig::default()
            };
            let enriched = with_manual(&config, "sig", &manual);
            assert!(
                !enriched.outputs[0].params.is_null(),
                "{profile} debe recibir los valores a mano"
            );
        }
    }
}
