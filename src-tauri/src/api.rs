use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;

use consucaribe_engine::{
    build_profile, config_key, consolidate, correct_table, dot_to_comma, is_contracted_source,
    limit_summary, list_norms, list_profiles, maybe_number, meta_get, program_of_signature,
    supplement_values, table_group_signature, tables_by_document, wqi_summary, write_workbook,
    ExportMode, ExtractionSettings, GroupEntry, LimitStatus, ManualEntry, NormInfo, OutputConfig,
    ProfileBlock, ProfileInfo, ProfileStatus, SettingsField, Table, TableConfig, TableConfigs,
    TableGroup, WqiSummary,
};
use serde::Serialize;
use tauri::Emitter;

use crate::project::{ManualStore, Opened, ProjectData, Selection, SourceInfo};

struct Job {
    settings: ExtractionSettings,
    /// Paths of the project's PDF copies.
    paths: Vec<String>,
    /// The tables as they were extracted, before the hand-written corrections.
    base_tables: Vec<Table>,
    tables: Vec<Table>,
    groups: Vec<TableGroup>,
    hidden_tables: HashSet<String>,
    hidden_groups: HashSet<String>,
    configs: TableConfigs,
    hidden_rows: HashMap<String, Vec<usize>>,
    /// Sources of the project, including those that contribute no tables.
    sources: Vec<SourceInfo>,
    /// Hand-written values in this project.
    manual: ManualStore,
    project_id: String,
    /// Path of the project's output `.xlsx`.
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
    pub expected_programs: Vec<String>,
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
    /// Key of the per-type configuration (the parameter does not change it).
    pub config_signature: String,
    pub source: String,
    pub page: usize,
    pub title: String,
    pub header: Vec<String>,
    pub metadata: HashMap<String, String>,
    pub is_result: bool,
    pub hidden: bool,
    pub row_count: usize,
}

fn is_contracted_group(sources: &[String]) -> bool {
    !sources.is_empty() && sources.iter().all(|source| is_contracted_source(source))
}

#[derive(Serialize)]
pub struct GroupInfo {
    pub id: String,
    pub signature: String,
    /// Key of the per-type configuration (the parameter does not change it).
    pub config_signature: String,
    pub header: Vec<String>,
    pub metadata_keys: Vec<String>,
    pub sources: Vec<String>,
    pub row_count: usize,
    pub is_result: bool,
    pub hidden: bool,
    /// Program of the group (e.g. `agua_subterranea`), if it was classified.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    /// Name of a subcontracted table («ID Muestras», «Molibdeno», …).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contracted_title: Option<String>,
    /// Caption shared by the tables of the group, without the numbering.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
}

#[derive(Serialize)]
pub struct ExtractResult {
    pub job_id: String,
    pub settings: ExtractionSettings,
    pub documents: Vec<DocumentInfo>,
    pub groups: Vec<GroupInfo>,
    /// All the sources of the project, including those that contribute no
    /// tables.
    pub sources: Vec<SourceInfo>,
    /// What is unchecked (table and group ids) and the hidden rows by id: the
    /// state the interface must show.
    pub hidden_tables: Vec<String>,
    pub hidden_groups: Vec<String>,
    pub hidden_rows: HashMap<String, Vec<usize>>,
}

#[derive(Serialize)]
pub struct RowsResult {
    pub id: String,
    pub columns: Vec<String>,
    /// How many leading columns are provenance/metadata (not data).
    pub data_start: usize,
    pub rows: Vec<Vec<serde_json::Value>>,
    /// Stable identifier of each `rows` row for hiding it (in a group, its
    /// position among all the entries). Empty = use the index.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub row_ids: Vec<usize>,
    pub row_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Blocks of the consolidation profile. It is only filled in `get_group`;
    /// for the `default` profile it is a single block equivalent to the long
    /// table.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<BlockRows>,
    /// The index calculation (`bc_wqi` and `ccme_wqi` profiles).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wqi: Option<WqiSummary>,
    /// Decree limits that apply to this table (pivot with a limit column, or
    /// WQI indices), for the standard editor.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub limits: Vec<LimitStatus>,
    /// Hand-written values in this project for this table.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub manual: BTreeMap<String, ManualEntry>,
}

/// A block of the consolidated sheet as the preview will see it.
#[derive(Serialize)]
pub struct BlockRows {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Multi-level header rows above `columns`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub header_rows: Vec<Vec<serde_json::Value>>,
    pub columns: Vec<String>,
    pub data_start: usize,
    pub rows: Vec<Vec<serde_json::Value>>,
    pub row_count: usize,
    /// Highlighted cells (values that do not comply), with the shape of `rows`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub highlights: Vec<Vec<bool>>,
    /// Limit columns (in yellow).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub limit_columns: Vec<usize>,
    /// Hand-written cells, with the shape of `rows`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub manual: Vec<Vec<bool>>,
    /// Violations that are a "less than" above the legal limit.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub below_detection: Vec<Vec<bool>>,
    /// Sample columns shown in another colour (reference samples).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tinted_columns: Vec<usize>,
    /// Rows with the accent colour (e.g. the index value).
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
// Visibility (hiding tables / columns, globally across views)
// ---------------------------------------------------------------------------

fn signature_key(signature: &[String]) -> String {
    signature.join("\u{1f}")
}

fn table_signature(table: &Table, settings: &ExtractionSettings) -> Vec<String> {
    table_group_signature(table, settings)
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

/// Visible entries of the group together with their position among all the
/// entries.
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

/// The group as it is consolidated: only visible entries and without the hidden
/// rows. `hidden_rows` are positions among **all** the entries, so hiding
/// another table does not change which rows they refer to.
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

/// A hidden group does not generate its own sheet, but it still supplies
/// supplementary measurements to other profiles. The reports and rows the user
/// hid inside that group are respected.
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
// DTO construction
// ---------------------------------------------------------------------------

/// Converts only the data columns to numbers (`index >= data_start`);
/// provenance and identifiers stay as text.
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

/// The work view for the interface: documents, groups and what is unchecked.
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
                config_signature: config_key(&table_signature(table, &settings)),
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
                config_signature: config_key(&group.signature),
                signature,
                header: group.header.clone(),
                metadata_keys: group.metadata_keys.clone(),
                sources: group.sources(),
                row_count: entries.len(),
                is_result: group.is_result,
                hidden,
                program: program_of_signature(&group.signature),
                contracted_title: is_contracted_group(&group.sources())
                    .then(|| consucaribe_engine::contracted_title(group)),
                caption: consucaribe_engine::group_caption(group),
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
// Configuration per signature (columns + profile)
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

/// Key of a table that does not depend on its position: file, page and type.
fn table_key(table: &Table, settings: &ExtractionSettings) -> String {
    format!(
        "{}\u{1f}{}\u{1f}{}",
        table.source,
        table.page,
        signature_key(&table_signature(table, settings))
    )
}

/// Stable key of each group: its signature.
fn group_keys(job: &Job) -> Vec<String> {
    job.groups
        .iter()
        .map(|group| signature_key(&group.signature))
        .collect()
}

/// From which table and row each entry of each group comes, in the same order in
/// which `consolidate` stacks them.
fn group_origins(job: &Job) -> Vec<Vec<(String, usize)>> {
    let keys = group_keys(job);
    let mut origins: Vec<Vec<(String, usize)>> = vec![Vec::new(); job.groups.len()];
    for table in &job.tables {
        let key = table_key(table, &job.settings);
        let signature = signature_key(&table_signature(table, &job.settings));
        let group = keys.iter().position(|candidate| candidate == &signature);
        if let Some(group) = group.filter(|&group| group < origins.len()) {
            origins[group].extend((0..table.rows.len()).map(|row| (key.clone(), row)));
        }
    }
    origins
}

/// What is unchecked, with keys that do not depend on position (for saving).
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

/// Key saved before the subcontracted parameters were split into one group
/// each: the parameter token is dropped so old selections still apply.
fn without_parameter(key: &str) -> String {
    let needle = format!(
        "\u{1f}{}",
        consucaribe_engine::consolidate::PARAMETER_SEPARATOR
    );
    match key.find(&needle) {
        Some(index) => key[..index].to_string(),
        None => key.to_string(),
    }
}

/// Positions of the saved key, or of every key it covers when it predates the
/// parameter split.
fn key_indices(keys: &[String], key: &str) -> Vec<usize> {
    let exact: Vec<usize> = keys
        .iter()
        .enumerate()
        .filter(|(_, candidate)| candidate.as_str() == key)
        .map(|(index, _)| index)
        .collect();
    if !exact.is_empty() || without_parameter(key) != key {
        return exact;
    }
    let legacy = without_parameter(key);
    keys.iter()
        .enumerate()
        .filter(|(_, candidate)| without_parameter(candidate) == legacy)
        .map(|(index, _)| index)
        .collect()
}

/// Re-applies what was unchecked to the current tables. What no longer exists
/// (a removed report) is simply not found.
fn restore_selection(job: &mut Job, selection: &Selection) {
    let table_keys: Vec<String> = job
        .tables
        .iter()
        .map(|table| table_key(table, &job.settings))
        .collect();
    let group_keys = group_keys(job);
    let origins = group_origins(job);

    job.hidden_tables = selection
        .tables
        .iter()
        .flat_map(|key| key_indices(&table_keys, key))
        .map(|index| format!("t-{index}"))
        .collect();
    job.hidden_groups = selection
        .groups
        .iter()
        .flat_map(|key| key_indices(&group_keys, key))
        .map(|index| format!("g-{index}"))
        .collect();
    job.hidden_rows = HashMap::new();
    for (key, rows) in &selection.table_rows {
        for index in key_indices(&table_keys, key) {
            job.hidden_rows.insert(format!("t-{index}"), rows.clone());
        }
    }
    for (key, rows) in &selection.group_rows {
        for index in key_indices(&group_keys, key) {
            let positions: Vec<usize> = rows
                .iter()
                .filter_map(|row| {
                    origins[index].iter().position(|origin| {
                        origin.1 == row.1
                            && (origin.0 == row.0
                                || (without_parameter(&row.0) == row.0
                                    && without_parameter(&origin.0) == row.0))
                    })
                })
                .collect();
            if !positions.is_empty() {
                job.hidden_rows.insert(format!("g-{index}"), positions);
            }
        }
    }
}

/// Does the profile build a parameter × sample matrix (and accept hand-written
/// values)? All profiles except the `default` measurement list: the pivot, the
/// two WQI and the pollution indices (ICOMO/ICOSUS/ICA).
fn is_matrix_profile(profile: &str) -> bool {
    matches!(
        profile,
        "pivote" | "bc_wqi" | "ccme_wqi" | "icomo" | "icosus" | "ica"
    )
}

/// The extracted tables as the rest of the app uses them: with the numbers in
/// decimal comma (if the table type brings them with a dot) and with the
/// hand-written corrections, so that all the sheets show the same.
fn corrected_tables(job: &Job) -> Vec<Table> {
    job.base_tables
        .iter()
        .map(|table| {
            let signature = config_key(&table_signature(table, &job.settings));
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
                // Apply corrections for each matrix output.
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

/// Table types marked as "numbers with a decimal dot".
fn decimal_point_signatures(configs: &TableConfigs) -> HashSet<&String> {
    configs
        .iter()
        .filter(|(_, config)| config.decimal_point)
        .map(|(signature, _)| signature)
        .collect()
}

/// Recalculates the corrected tables and their groups (when opening or when a
/// hand-written value changes). It does not change how many tables or rows there
/// are, only values.
/// Configuration the engine declares for a program (the same profiles the
/// interface activates by itself: e.g. `agua_subterranea` → BC/CCME WQI,
/// `material_particulado` → material particulado).
fn auto_config(program: &str) -> Option<TableConfig> {
    let profiles: Vec<ProfileInfo> = list_profiles()
        .into_iter()
        .filter(|profile| {
            profile.status == ProfileStatus::Active
                && profile.programs.iter().any(|item| item == program)
        })
        .collect();
    if profiles.is_empty() {
        return None;
    }
    Some(TableConfig {
        outputs: profiles
            .into_iter()
            .map(|profile| OutputConfig::new(profile.id.clone(), profile.id))
            .collect(),
        // The model workbook stacks the surface-water and runoff indices.
        compose: program == "agua_superficial" || program == "agua_escorrentia",
        ..TableConfig::default()
    })
}

/// Gives every group without a saved configuration the profiles its program
/// activates by itself. Without this the backend preview/export would fall back
/// to `default` while the interface already shows the profile as selected.
fn add_auto_configs(job: &mut Job) {
    for group in &job.groups {
        let signature = config_key(&group.signature);
        if job.configs.contains_key(&signature) {
            continue;
        }
        if !group.is_result || is_contracted_group(&group.sources()) {
            continue;
        }
        let program = program_of_signature(&group.signature).unwrap_or_default();
        if let Some(config) = auto_config(&program) {
            job.configs.insert(signature, config);
        }
    }
}

fn refresh_tables(job: &mut Job) {
    job.tables = corrected_tables(job);
    job.groups = consolidate(&job.tables, &job.settings);
    add_auto_configs(job);
}

/// The configuration of a table with the project's hand-written values. Only
/// the matrix profiles use them.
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

/// Adds to the configuration of a matrix the measurements of its samples that
/// come in other report types (`others`: the other groups, already without the
/// hidden part). That way the molybdenum from another laboratory comes in by
/// itself.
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
// Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn settings_defaults(app: tauri::AppHandle) -> SettingsDefaults {
    let mut values = ExtractionSettings::default();
    values.group_rules = crate::project::app_group_rules(&app);
    values.program_labels = crate::project::app_program_labels(&app);
    SettingsDefaults {
        values,
        fields: ExtractionSettings::describe(),
        labels: crate::project::app_program_labels(&app),
        expected_programs: crate::project::app_expected_programs(&app),
    }
}

/// Available consolidation profiles (active and archived).
#[tauri::command]
pub fn profiles() -> Vec<ProfileInfo> {
    list_profiles()
}

/// Standards of quality criteria by water use (Decreto 1076).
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
        // The tables do not change: what the user had hidden is kept.
        let mut jobs = state.jobs.lock().unwrap();
        let job = jobs
            .get_mut(&job_id)
            .ok_or_else(|| "Trabajo no encontrado".to_string())?;
        job.settings = settings;
        // Changing how the numbers of a table type are read changes its values.
        let reread = decimal_point_signatures(&configs) != decimal_point_signatures(&job.configs);
        job.configs = configs;
        if reread {
            refresh_tables(job);
        }
        add_auto_configs(job);
        return Ok(job_result(job_id, job));
    }

    // How the tables are read changed: the project is rebuilt from its PDF
    // copies.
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
    // Changing how the numbers of a table type are read changes its values.
    let reread = decimal_point_signatures(&configs) != decimal_point_signatures(&job.configs);
    job.configs = configs;
    if reread {
        refresh_tables(job);
    }
    add_auto_configs(job);
    job.hidden_rows = hidden_rows_map(hidden_rows);
    // What is unchecked is remembered in the project.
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

    // As in the Excel file: without "sample data" only the basic provenance
    // (file and page) remains.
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

    let signature = config_key(&group.signature);
    let program = program_of_signature(&group.signature).unwrap_or_default();
    let config = with_manual(
        &job.configs
            .get(&signature)
            .cloned()
            .or_else(|| auto_config(&program))
            .unwrap_or_default(),
        &signature,
        &job.manual,
    );
    let filtered = group_for_output(group, &visibility, job.hidden_rows.get(&group_id));
    // Select the output by id (if requested) or the first one.
    let selected = output_id
        .as_ref()
        .and_then(|id| config.outputs.iter().find(|o| o.enabled && o.id == *id))
        .or_else(|| config.outputs.iter().find(|o| o.enabled))
        .cloned()
        .unwrap_or_else(|| OutputConfig::new("default", "default"));

    // Measurements of the same samples in other reports (another laboratory):
    // they fill the cells the main report does not carry. Only a matrix profile
    // looks at them, so the list is built the first time one is asked for.
    let others: std::cell::OnceCell<Vec<TableGroup>> = std::cell::OnceCell::new();
    let with_supplement = |output: &OutputConfig| -> OutputConfig {
        if !is_matrix_profile(&output.profile) {
            return output.clone();
        }
        let others = others.get_or_init(|| {
            job.groups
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
                .collect()
        });
        let mut enriched = output.clone();
        let found = supplement_values(&filtered, output, others);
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

    // With `compose`, the preview shows all the enabled outputs stacked, just
    // like the composite Excel sheet.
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
            // The matrix is shared by several outputs: it is shown only once.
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
// Accumulative projects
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

/// Registers (or replaces) the project's job and returns its view.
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

/// Runs `before` on the project, opens it in the background (re-extracting the
/// new part if `refresh`) and leaves it as the active job. `before` returns the
/// copies it created: if the open is cancelled or fails they are removed, so a
/// failed batch leaves nothing behind.
async fn open_as_job(
    app: tauri::AppHandle,
    state: &tauri::State<'_, AppState>,
    id: String,
    settings: Option<serde_json::Value>,
    configs: Option<serde_json::Value>,
    refresh: bool,
    before: impl FnOnce(&tauri::AppHandle, &str) -> Result<Vec<String>, String> + Send + 'static,
) -> Result<ProjectView, String> {
    let settings = parse_settings(settings);
    let configs = configs_map(configs);
    let settings_for_task = settings.clone();
    state
        .cancel
        .store(false, std::sync::atomic::Ordering::SeqCst);
    let cancel = state.cancel.clone();
    let opened = tauri::async_runtime::spawn_blocking(move || {
        let copied = before(&app, &id)?;
        let opened = crate::project::open(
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
        );
        // A cancelled or failed batch does not enter the project: its files
        // go back to the pending list in the interface. What was already
        // extracted stays in the partial cache, so adding them again reuses it.
        if opened.is_err() {
            let _ = crate::project::remove_sources(&app, &id, &copied);
        }
        opened
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(register_project_job(state, opened, settings, configs))
}

/// Settings shared by all projects, saved in the app.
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
    open_as_job(app, &state, id, settings, configs, false, |_, _| {
        Ok(Vec::new())
    })
    .await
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
        let copied = crate::project::copy_sources(app, id, &paths)?;
        if let Err(error) = crate::project::touch(app, id) {
            let _ = crate::project::remove_sources(app, id, &copied);
            return Err(error);
        }
        Ok(copied)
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
        crate::project::touch(app, id)?;
        Ok(Vec::new())
    })
    .await
}

#[tauri::command]
pub async fn remove_sources(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    id: String,
    names: Vec<String>,
    settings: Option<serde_json::Value>,
    configs: Option<serde_json::Value>,
) -> Result<ProjectView, String> {
    open_as_job(app, &state, id, settings, configs, true, move |app, id| {
        crate::project::remove_sources(app, id, &names)?;
        crate::project::touch(app, id)?;
        Ok(Vec::new())
    })
    .await
}

/// Saves the hand-written values of a table in the open project.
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

    // The output is the project's; if the client asks for a specific path (e.g.
    // when exporting into two files), it is respected.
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

    // The matrices can use hidden groups as a source of measurements even if
    // those groups do not generate their own sheet in the Excel file.
    let supplement_groups: Vec<TableGroup> = groups
        .iter()
        .enumerate()
        .map(|(index, group)| {
            group_for_supplement(group, &visibility, hidden_rows.get(&format!("g-{index}")))
        })
        .collect();
    for group in &filtered_groups {
        let signature = config_key(&group.signature);
        let config = configs.get(&signature).cloned().unwrap_or_default();
        configs.insert(
            signature,
            with_supplement(config, group, &supplement_groups),
        );
    }

    let target = PathBuf::from(target);
    tauri::async_runtime::spawn_blocking(move || {
        let mode = ExportMode::from_str(&mode);
        // The output of a project is regenerated completely. It is written to a
        // temporary file next to the destination and replaced at the end: if
        // something fails, the previous Excel file stays intact.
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
        // The destination was left read-only by the previous export: it has to
        // be made writable again to replace it (on Windows).
        set_readonly(&target, false);
        let replaced = std::fs::rename(&temp, &target);
        if replaced.is_err() {
            let _ = std::fs::remove_file(&temp);
        }
        // It is left read-only: editing forces a "Save as" copy and it is not
        // lost on regeneration.
        set_readonly(&target, true);
        replaced.map_err(|e| {
            format!("No se pudo reemplazar el Excel (¿está abierto en otro programa?): {e}")
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Marks or unmarks a file as read-only (system attribute).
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
    // On NixOS `xdg.portal.xdgOpenUsePortal = true` makes `xdg-open` go through
    // the portal, which sometimes does not launch the default app. The app is
    // not sandboxed, so we open directly; if there is no `xdg-open`, `gio`.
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

fn collect_sources(path: &std::path::Path, out: &mut Vec<String>, depth: usize) {
    if path.is_dir() {
        if depth > 8 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(path) else {
            return;
        };
        let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        children.sort();
        for child in children {
            let hidden = child
                .file_name()
                .map(|n| {
                    n.to_string_lossy().starts_with('.') || n.to_string_lossy().starts_with("~$")
                })
                .unwrap_or(false);
            if !hidden {
                collect_sources(&child, out, depth + 1);
            }
        }
    } else if path
        .extension()
        .map(|ext| {
            ["pdf", "xlsx", "docx"]
                .iter()
                .any(|k| ext.eq_ignore_ascii_case(k))
        })
        .unwrap_or(false)
    {
        out.push(path.to_string_lossy().to_string());
    }
}

/// Expands folders into the PDF and `.xlsx` files they contain (recursively).
/// Plain files pass through unchanged.
#[tauri::command]
pub fn expand_paths(paths: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for path in paths {
        collect_sources(std::path::Path::new(&path), &mut out, 0);
    }
    out
}

/// Opens an exported file with the default application.
#[tauri::command]
pub fn open_exported(path: String) -> Result<(), String> {
    launch_path(&path)
}

/// Shows the folder of an exported file in the file manager (selecting the
/// file where the platform supports it).
#[tauri::command]
pub fn reveal_exported(path: String) -> Result<(), String> {
    let file = PathBuf::from(&path);
    if !file.exists() {
        return Err("El archivo ya no está disponible".to_string());
    }

    #[cfg(target_os = "windows")]
    let spawned = std::process::Command::new("explorer")
        .arg(format!("/select,{path}"))
        .spawn();

    #[cfg(target_os = "macos")]
    let spawned = std::process::Command::new("open")
        .args(["-R", &path])
        .spawn();

    #[cfg(all(unix, not(target_os = "macos")))]
    let spawned = {
        let dir = file
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| ".".to_string());
        std::process::Command::new("xdg-open")
            .arg(&dir)
            .env_remove("NIXOS_XDG_OPEN_USE_PORTAL")
            .spawn()
            .or_else(|_| {
                std::process::Command::new("gio")
                    .args(["open", &dir])
                    .spawn()
            })
    };

    spawned
        .map(|_| ())
        .map_err(|e| format!("No se pudo abrir la carpeta: {e}"))
}

/// Opens the source PDF by its name with the system default application. The
/// file is the copy saved in the project, so the frontend does not know the
/// path; we resolve it from the job's sources.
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
    let path = path.ok_or_else(|| "No se encontró el archivo de origen".to_string())?;
    launch_path(&path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_keys_saved_before_the_split_cover_every_parameter() {
        let keys = vec![
            "item\u{1f}parametro\u{1f}#param:molibdeno".to_string(),
            "item\u{1f}parametro\u{1f}#param:mercurio".to_string(),
        ];
        assert_eq!(key_indices(&keys, "item\u{1f}parametro"), vec![0, 1]);
        assert_eq!(
            key_indices(&keys, "item\u{1f}parametro\u{1f}#param:mercurio"),
            vec![1]
        );
        assert!(key_indices(&keys, "item\u{1f}parametro\u{1f}#param:cadmio").is_empty());
    }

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
        // In the consolidated table: the "DQO" row of b.pdf (position 1 of 3).
        before.hidden_rows.insert("g-0".to_string(), vec![1]);
        let selection = capture_selection(&before);

        // a.pdf arrives and comes first: everything shifts one position.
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
        // The pivot, the two WQI and the pollution indices share the matrix, so
        // all of them accept hand-written values (the interface lets you edit
        // them).
        for profile in ["pivote", "bc_wqi", "ccme_wqi", "icomo", "icosus", "ica"] {
            assert!(is_matrix_profile(profile), "{profile} must be editable");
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
                "{profile} must receive the hand-written values"
            );
        }
    }

    #[test]
    fn auto_config_uses_the_profiles_of_the_program() {
        let air = auto_config("material_particulado").expect("air profiles");
        assert_eq!(air.outputs.len(), 1);
        assert_eq!(air.outputs[0].profile, "material_particulado");
        assert!(!air.compose);

        let runoff = auto_config("agua_escorrentia").expect("runoff profiles");
        assert!(runoff.compose);
        assert!(runoff
            .outputs
            .iter()
            .any(|output| output.profile == "icomo"));

        assert!(auto_config("sin-perfil").is_none());
    }
}
