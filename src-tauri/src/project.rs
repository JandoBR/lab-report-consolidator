//! Projects that accumulate reports over time (see
//! `docs/decisiones/0001-proyectos-acumulativos.md`).
//!
//! Each project lives in `<app_data>/projects/<id>/`:
//! - `project.json`: name, path of the output `.xlsx` and dates.
//! - `sources/`: copy of the PDFs.
//! - `cache.json`: accumulated extracted tables + fingerprint of the settings
//!   and of each source, to reuse what did not change.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::hash::Hasher;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use consucaribe_engine::{
    default_expected_programs, default_group_rules, default_program_labels,
    extract_raw_cancellable, extract_stability, header_signature, merge_by_signature, process_raw,
    EngineError, ExtractionSettings, GroupRule, ManualEntry, Table,
};
use serde::{Deserialize, Serialize};
use tauri::Manager;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectMeta {
    pub id: String,
    pub name: String,
    pub output: String,
    pub created: u64,
    pub updated: u64,
}

/// Hand-written values in a project: table signature → parameter → values. It
/// lives in `manual.json`, inside the project folder.
pub type ManualStore = HashMap<String, BTreeMap<String, ManualEntry>>;

/// What the user left out of the Excel file in a project. It is stored with
/// keys that do not depend on position, so it survives adding or removing
/// reports. It lives in `selection.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Selection {
    /// Unchecked tables (table key: file, page and type).
    #[serde(default)]
    pub tables: Vec<String>,
    /// Unchecked table types (consolidated).
    #[serde(default)]
    pub groups: Vec<String>,
    /// Unchecked rows of a table: table key → row indices.
    #[serde(default)]
    pub table_rows: BTreeMap<String, Vec<usize>>,
    /// Unchecked rows of a consolidated table: type → (table key, row).
    #[serde(default)]
    pub group_rows: BTreeMap<String, Vec<(String, usize)>>,
}

/// Everything needed to work with an open project.
pub struct Opened {
    pub meta: ProjectMeta,
    pub data: ProjectData,
    /// Paths of the project's source copies.
    pub paths: Vec<String>,
    pub manual: ManualStore,
    pub selection: Selection,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SourceEntry {
    name: String,
    hash: String,
    /// Why the file could not be read (if it failed). It is remembered so it is
    /// not retried on every open nor blocks the project.
    #[serde(default)]
    error: Option<String>,
}

/// A source of the project as the interface lists it. `note` explains why it
/// contributes no tables (unreadable, duplicate or without tables).
#[derive(Debug, Clone, Serialize)]
pub struct SourceInfo {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// What is accumulated in a project: the deduplicated tables and all their
/// sources.
pub struct ProjectData {
    pub tables: Vec<Table>,
    pub sources: Vec<SourceInfo>,
}

/// Bumped when the format/semantics of the cache change: it forces a
/// re-extraction, so old caches (e.g. from before a fix) regenerate by
/// themselves.
///
/// v5: the tables include the field measurements (DO, conductivity, pH) that the
/// report carries as text.
/// v7: the stability `.xlsx` annexes are part of the ingestion.
const CACHE_VERSION: u32 = 7;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct Cache {
    #[serde(default)]
    version: u32,
    fingerprint: String,
    sources: Vec<SourceEntry>,
    tables: Vec<Table>,
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn app_settings_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("settings.json"))
}

/// Active program rules: `<app_data>/rules.json` when present, otherwise the
/// list bundled with the binary. Accepts either a bare array or
/// `{ "rules": [ ... ] }`; an unreadable or invalid file falls back to the
/// bundled list instead of breaking classification.
/// First valid `rules.json` among the app data dir (manual override) and the
/// resource dir (shipped by an installer). `None` when neither exists.
fn rules_value(app: &tauri::AppHandle) -> Option<serde_json::Value> {
    let dirs = [
        app.path().app_data_dir().ok(),
        app.path().resource_dir().ok(),
    ];
    dirs.into_iter().flatten().find_map(|dir| {
        let text = fs::read_to_string(dir.join("rules.json")).ok()?;
        serde_json::from_str(&text).ok()
    })
}

pub fn app_group_rules(app: &tauri::AppHandle) -> Vec<GroupRule> {
    let bundled = default_group_rules();
    let Some(value) = rules_value(app) else {
        return bundled;
    };
    let rules = value.get("rules").cloned().unwrap_or(value);
    serde_json::from_value(rules).unwrap_or(bundled)
}

/// Active program display labels: `labels` from the site `rules.json`, otherwise
/// the bundled defaults.
pub fn app_program_labels(app: &tauri::AppHandle) -> BTreeMap<String, String> {
    let bundled = default_program_labels();
    let Some(value) = rules_value(app) else {
        return bundled;
    };
    value
        .get("labels")
        .cloned()
        .and_then(|labels| serde_json::from_value(labels).ok())
        .unwrap_or(bundled)
}

/// Active expected-program list: `expected_programs` from the site
/// `rules.json`, otherwise the bundled defaults.
pub fn app_expected_programs(app: &tauri::AppHandle) -> Vec<String> {
    let bundled = default_expected_programs();
    let Some(value) = rules_value(app) else {
        return bundled;
    };
    value
        .get("expected_programs")
        .cloned()
        .and_then(|programs| serde_json::from_value(programs).ok())
        .unwrap_or(bundled)
}

/// Settings shared by all projects (options, size and the per-table-type
/// configuration). `None` if nothing has been saved yet.
pub fn read_app_settings(app: &tauri::AppHandle) -> Result<Option<serde_json::Value>, String> {
    let path = app_settings_path(app)?;
    if !path.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    Ok(serde_json::from_str(&text).ok())
}

pub fn write_app_settings(
    app: &tauri::AppHandle,
    settings: &serde_json::Value,
) -> Result<(), String> {
    let path = app_settings_path(app)?;
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    // To a temporary file and then replaced: an interruption halfway does not
    // leave the file half written.
    let temp = path.with_extension("json.tmp");
    fs::write(&temp, text).map_err(|e| e.to_string())?;
    fs::rename(&temp, &path).map_err(|e| e.to_string())
}

pub fn root(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("projects");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn dir_for(app: &tauri::AppHandle, id: &str) -> Result<PathBuf, String> {
    // The id is generated by the app (uuid), but we guard against malicious
    // paths.
    if id.is_empty() || id.contains('/') || id.contains('\\') || id.contains("..") {
        return Err("Proyecto no válido".to_string());
    }
    let dir = root(app)?.join(id);
    if !dir.is_dir() {
        return Err("Proyecto no encontrado".to_string());
    }
    Ok(dir)
}

fn meta_path(dir: &Path) -> PathBuf {
    dir.join("project.json")
}

fn cache_path(dir: &Path) -> PathBuf {
    dir.join("cache.json")
}

fn sources_dir(dir: &Path) -> PathBuf {
    dir.join("sources")
}

fn write_meta(dir: &Path, meta: &ProjectMeta) -> Result<(), String> {
    let text = serde_json::to_string_pretty(meta).map_err(|e| e.to_string())?;
    fs::write(meta_path(dir), text).map_err(|e| e.to_string())
}

pub fn meta(app: &tauri::AppHandle, id: &str) -> Result<ProjectMeta, String> {
    let dir = dir_for(app, id)?;
    let text = fs::read_to_string(meta_path(&dir)).map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

fn read_cache(dir: &Path) -> Cache {
    fs::read_to_string(cache_path(dir))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn write_cache(dir: &Path, cache: &Cache) -> Result<(), String> {
    let text = serde_json::to_string(cache).map_err(|e| e.to_string())?;
    fs::write(cache_path(dir), text).map_err(|e| e.to_string())
}

/// Fingerprint of the settings that change the extracted tables. Those that
/// only affect the view or the Excel file (numbers, metadata, results filter,
/// program rules) do not invalidate the cache.
fn settings_fingerprint(settings: &ExtractionSettings) -> String {
    let defaults = ExtractionSettings::default();
    let relevant = ExtractionSettings {
        parse_numbers: defaults.parse_numbers,
        include_metadata: defaults.include_metadata,
        only_result_tables: defaults.only_result_tables,
        ..settings.clone()
    };
    serde_json::to_string(&relevant).unwrap_or_default()
}

fn file_hash(path: &Path) -> Result<String, String> {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut buffer = [0u8; 16 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if read == 0 {
            break;
        }
        hasher.write(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finish()))
}

pub fn list(app: &tauri::AppHandle) -> Result<Vec<ProjectMeta>, String> {
    let root = root(app)?;
    let mut projects = Vec::new();
    for entry in fs::read_dir(&root).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if !entry.path().is_dir() {
            continue;
        }
        if let Ok(text) = fs::read_to_string(meta_path(&entry.path())) {
            if let Ok(meta) = serde_json::from_str::<ProjectMeta>(&text) {
                projects.push(meta);
            }
        }
    }
    projects.sort_by(|a, b| b.updated.cmp(&a.updated));
    Ok(projects)
}

fn manual_path(dir: &Path) -> PathBuf {
    dir.join("manual.json")
}

fn read_manual(dir: &Path) -> ManualStore {
    fs::read_to_string(manual_path(dir))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn selection_path(dir: &Path) -> PathBuf {
    dir.join("selection.json")
}

fn read_selection(dir: &Path) -> Selection {
    fs::read_to_string(selection_path(dir))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn write_selection(
    app: &tauri::AppHandle,
    id: &str,
    selection: &Selection,
) -> Result<(), String> {
    let dir = dir_for(app, id)?;
    let text = serde_json::to_string_pretty(selection).map_err(|e| e.to_string())?;
    fs::write(selection_path(&dir), text).map_err(|e| e.to_string())
}

pub fn write_manual(app: &tauri::AppHandle, id: &str, manual: &ManualStore) -> Result<(), String> {
    let dir = dir_for(app, id)?;
    let text = serde_json::to_string_pretty(manual).map_err(|e| e.to_string())?;
    fs::write(manual_path(&dir), text).map_err(|e| e.to_string())
}

pub fn create(app: &tauri::AppHandle, name: String, output: String) -> Result<ProjectMeta, String> {
    let id = uuid::Uuid::new_v4().simple().to_string();
    let dir = root(app)?.join(&id);
    fs::create_dir_all(sources_dir(&dir)).map_err(|e| e.to_string())?;
    let stamp = now();
    let meta = ProjectMeta {
        id,
        name,
        output,
        created: stamp,
        updated: stamp,
    };
    write_meta(&dir, &meta)?;
    Ok(meta)
}

pub fn delete(app: &tauri::AppHandle, id: &str) -> Result<(), String> {
    let dir = dir_for(app, id)?;
    fs::remove_dir_all(dir).map_err(|e| e.to_string())
}

fn is_source_file(path: &Path) -> bool {
    path.extension()
        .map(|ext| ext.eq_ignore_ascii_case("pdf") || ext.eq_ignore_ascii_case("xlsx"))
        .unwrap_or(false)
}

/// Names of the project's source copies (PDF and stability `.xlsx`, sorted).
fn source_names(dir: &Path) -> Result<Vec<String>, String> {
    let sources = sources_dir(dir);
    if !sources.is_dir() {
        return Ok(Vec::new());
    }
    let mut names: Vec<String> = fs::read_dir(&sources)
        .map_err(|e| e.to_string())?
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            if is_source_file(&path) {
                path.file_name().map(|n| n.to_string_lossy().to_string())
            } else {
                None
            }
        })
        .collect();
    names.sort();
    Ok(names)
}

/// Does the list of sources on disk match the one in the cache? If a source was
/// added or removed (even if a re-extraction failed), it has to be rebuilt.
fn sources_match(dir: &Path, cache: &Cache) -> bool {
    let disk = match source_names(dir) {
        Ok(names) => names,
        Err(_) => return false,
    };
    let mut cached: Vec<String> = cache.sources.iter().map(|s| s.name.clone()).collect();
    cached.sort();
    disk == cached
}

/// Paths of the project's source copies (sorted).
pub fn source_paths(app: &tauri::AppHandle, id: &str) -> Result<Vec<String>, String> {
    let dir = dir_for(app, id)?;
    let sources = sources_dir(&dir);
    Ok(source_names(&dir)?
        .into_iter()
        .map(|name| sources.join(name).to_string_lossy().to_string())
        .collect())
}

/// Copies the given source files into `sources/` (the same name replaces).
/// Returns the names of the copies it created, so a batch that is cancelled or
/// fails later can remove exactly what it added.
pub fn copy_sources(
    app: &tauri::AppHandle,
    id: &str,
    paths: &[String],
) -> Result<Vec<String>, String> {
    let dir = dir_for(app, id)?;
    let target = sources_dir(&dir);
    fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    copy_sources_into(&target, paths)
}

/// Existing entry of `target` with the same name, ignoring case (Windows).
fn entry_named(target: &Path, name: &str) -> Option<PathBuf> {
    let wanted = name.to_lowercase();
    fs::read_dir(target)
        .ok()?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .find(|path| {
            path.file_name()
                .map(|candidate| candidate.to_string_lossy().to_lowercase() == wanted)
                .unwrap_or(false)
        })
}

fn copy_sources_into(target: &Path, paths: &[String]) -> Result<Vec<String>, String> {
    let mut created: Vec<String> = Vec::new();
    match copy_batch(target, paths, &mut created) {
        Ok(()) => Ok(created),
        Err(error) => {
            remove_created(target, &created);
            Err(error)
        }
    }
}

fn copy_batch(target: &Path, paths: &[String], created: &mut Vec<String>) -> Result<(), String> {
    let mut taken: HashSet<String> = HashSet::new();
    for item in paths {
        let source = Path::new(item);
        let name = source
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .ok_or_else(|| format!("Ruta inválida: {item}"))?;
        // A second file with the same name in the same batch would overwrite
        // the first one silently: it is skipped instead.
        if !taken.insert(name.to_lowercase()) {
            continue;
        }
        let existing = entry_named(target, &name);
        let created_now = existing.is_none();
        let dest = existing.unwrap_or_else(|| target.join(&name));
        fs::copy(source, &dest).map_err(|e| e.to_string())?;
        if created_now {
            created.push(name);
        }
    }
    Ok(())
}

fn remove_created(target: &Path, names: &[String]) {
    for name in names {
        let path = target.join(name);
        if path.is_file() {
            let _ = fs::remove_file(path);
        }
    }
}

pub fn remove_source(app: &tauri::AppHandle, id: &str, name: &str) -> Result<(), String> {
    remove_sources(app, id, &[name.to_string()])
}

/// Removes several PDF copies from the project in one pass.
pub fn remove_sources(app: &tauri::AppHandle, id: &str, names: &[String]) -> Result<(), String> {
    let dir = dir_for(app, id)?;
    for name in names {
        let path = sources_dir(&dir).join(name);
        if path.is_file() {
            fs::remove_file(path).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Opens a project: its tables (re-extracting the new ones if `refresh`) and
/// its hand-written values.
pub fn open(
    app: &tauri::AppHandle,
    id: &str,
    settings: &ExtractionSettings,
    cancel: &AtomicBool,
    refresh: bool,
    progress: &dyn Fn(usize, usize, &str),
) -> Result<Opened, String> {
    let meta = meta(app, id)?;
    let dir = dir_for(app, id)?;
    let data = if refresh {
        rebuild_dir(&dir, settings, cancel, progress)?
    } else {
        load(app, id, settings, cancel)?
    };
    Ok(Opened {
        meta,
        data,
        paths: source_paths(app, id)?,
        manual: read_manual(&dir),
        selection: read_selection(&dir),
    })
}

fn sample_code(table: &Table) -> Option<String> {
    table
        .metadata
        .iter()
        .find(|(key, _)| key == "Código Muestra")
        .map(|(_, value)| value.clone())
        .filter(|value| !value.trim().is_empty())
}

/// Identity of a report for duplicate detection: the sample and the table type
/// that carries it. Two reports of the same sample with different tables (e.g.
/// the one from the main laboratory and the molybdenum one from another
/// laboratory) are not duplicates: they complement each other.
fn report_identity(table: &Table) -> Option<String> {
    let code = sample_code(table)?;
    let header = header_signature(&table.header, true).join("\u{1f}");
    Some(format!("{code}\u{1e}{header}"))
}

/// Removes duplicate reports: if two files bring the same sample
/// (`Código Muestra`) in the same table type, the last one wins. Files without
/// a code are always kept (they cannot be identified as duplicates), so a
/// report with several tables is not collapsed. It also returns which file
/// replaced each of the discarded ones.
fn dedup_samples(tables: Vec<Table>) -> (Vec<Table>, HashMap<String, String>) {
    // Groups by source file, keeping the order of appearance.
    let mut order: Vec<String> = Vec::new();
    let mut by_source: HashMap<String, Vec<Table>> = HashMap::new();
    for table in tables {
        if !by_source.contains_key(&table.source) {
            order.push(table.source.clone());
        }
        by_source
            .entry(table.source.clone())
            .or_default()
            .push(table);
    }

    // Sample code per file (the first non-empty one among its tables).
    let mut code_of: HashMap<String, String> = HashMap::new();
    for source in &order {
        if let Some(code) = by_source
            .get(source)
            .and_then(|tables| tables.iter().find_map(report_identity))
        {
            code_of.insert(source.clone(), code);
        }
    }

    // The last occurrence of each code wins.
    let mut winner: HashMap<String, String> = HashMap::new();
    for source in &order {
        if let Some(code) = code_of.get(source) {
            winner.insert(code.clone(), source.clone());
        }
    }

    let mut result = Vec::new();
    let mut replaced: HashMap<String, String> = HashMap::new();
    for source in &order {
        let kept_by = code_of.get(source).and_then(|code| winner.get(code));
        match kept_by {
            Some(other) if other != source => {
                replaced.insert(source.clone(), other.clone());
            }
            _ => result.extend(by_source.remove(source).unwrap_or_default()),
        }
    }
    (result, replaced)
}

/// Deduplicates the cache tables and describes each source. The cache keeps the
/// tables of **all** the sources: that way, when the winning report is removed,
/// the duplicate reappears without re-extracting.
fn project_data(cache: Cache) -> ProjectData {
    let with_tables: HashSet<String> = cache
        .tables
        .iter()
        .map(|table| table.source.clone())
        .collect();
    let (tables, replaced) = dedup_samples(cache.tables);
    let sources = cache
        .sources
        .into_iter()
        .map(|entry| {
            let note = if let Some(error) = entry.error {
                Some(format!("No se pudo leer: {error}"))
            } else if let Some(other) = replaced.get(&entry.name) {
                Some(format!("Misma muestra que {other}; se usa ese informe"))
            } else if !with_tables.contains(&entry.name) {
                Some("No se encontraron tablas".to_string())
            } else {
                None
            };
            SourceInfo {
                name: entry.name,
                note,
            }
        })
        .collect();
    ProjectData { tables, sources }
}

/// Loads the accumulated tables; if the settings fingerprint does not match, it
/// re-extracts.
pub fn load(
    app: &tauri::AppHandle,
    id: &str,
    settings: &ExtractionSettings,
    cancel: &AtomicBool,
) -> Result<ProjectData, String> {
    let dir = dir_for(app, id)?;
    let cache = read_cache(&dir);
    if cache.version == CACHE_VERSION
        && !cache.fingerprint.is_empty()
        && cache.fingerprint == settings_fingerprint(settings)
        && sources_match(&dir, &cache)
        && cache.sources.iter().all(|source| !source.hash.is_empty())
    {
        return Ok(project_data(cache));
    }
    rebuild_dir(&dir, settings, cancel, &|_, _, _| {})
}

/// Extracts the tables of a PDF. An unreadable file (or one that crashes the
/// reader) returns `Ok(Err(reason))` instead of aborting the whole project.
fn extract_source(
    path: &Path,
    settings: &ExtractionSettings,
    cancel: &AtomicBool,
) -> Result<Result<Vec<Table>, String>, String> {
    let is_xlsx = path
        .extension()
        .map(|ext| ext.eq_ignore_ascii_case("xlsx"))
        .unwrap_or(false);
    if is_xlsx {
        let outcome =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| extract_stability(path)));
        return match outcome {
            Ok(Ok(tables)) => Ok(Ok(merge_by_signature(&tables, settings))),
            Ok(Err(error)) => Ok(Err(error.to_string())),
            Err(_) => Ok(Err(
                "el archivo está dañado o no es un Excel válido".to_string()
            )),
        };
    }
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        extract_raw_cancellable(path, &settings.table_strategy, cancel)
    }));
    match outcome {
        Ok(Ok(raw)) => Ok(Ok(merge_by_signature(
            &process_raw(&raw, settings),
            settings,
        ))),
        Ok(Err(EngineError::Cancelled)) => Err("cancelado".to_string()),
        Ok(Err(error)) => Ok(Err(error.to_string())),
        Err(_) => Ok(Err(
            "el archivo está dañado o no es un PDF válido".to_string()
        )),
    }
}

/// Re-extracts what changed (or everything, if the settings changed) and saves
/// the cache. `progress(current, total, file)` is called when each source
/// finishes.
fn rebuild_dir(
    dir: &Path,
    settings: &ExtractionSettings,
    cancel: &AtomicBool,
    progress: &dyn Fn(usize, usize, &str),
) -> Result<ProjectData, String> {
    let dir = dir.to_path_buf();
    let sources = sources_dir(&dir);
    let cache = read_cache(&dir);
    let fingerprint = settings_fingerprint(settings);
    let reuse = cache.version == CACHE_VERSION && cache.fingerprint == fingerprint;

    let mut files: Vec<(String, String, Option<String>)> = Vec::new();
    if sources.is_dir() {
        for entry in fs::read_dir(&sources).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if !is_source_file(&path) {
                continue;
            }
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            // A file that cannot be read is listed with its reason instead of
            // aborting the project; its empty hash makes the next open retry it.
            match file_hash(&path) {
                Ok(hash) => files.push((name, hash, None)),
                Err(error) => files.push((name, String::new(), Some(error))),
            }
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut tables: Vec<Table> = Vec::new();
    let mut entries: Vec<SourceEntry> = Vec::new();
    for (index, (name, hash, read_error)) in files.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelado".to_string());
        }
        let error = if let Some(error) = read_error {
            Some(error.clone())
        } else {
            let cached = cache
                .sources
                .iter()
                .find(|s| reuse && &s.name == name && &s.hash == hash);
            match cached {
                Some(entry) => {
                    tables.extend(cache.tables.iter().filter(|t| &t.source == name).cloned());
                    entry.error.clone()
                }
                None => match extract_source(&sources.join(name), settings, cancel)? {
                    Ok(extracted) => {
                        tables.extend(extracted);
                        None
                    }
                    Err(message) => Some(message),
                },
            }
        };
        entries.push(SourceEntry {
            name: name.clone(),
            hash: hash.clone(),
            error,
        });
        progress(index + 1, files.len(), name);
    }

    // The tables of all the sources are saved; deduplication is applied on
    // read (see `project_data`).
    let cache = Cache {
        version: CACHE_VERSION,
        fingerprint,
        sources: entries,
        tables,
    };
    write_cache(&dir, &cache)?;
    Ok(project_data(cache))
}

pub fn touch(app: &tauri::AppHandle, id: &str) -> Result<(), String> {
    let mut meta = meta(app, id)?;
    meta.updated = now();
    let dir = dir_for(app, id)?;
    write_meta(&dir, &meta)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn muestras(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("tests/fixtures")
            .join(name)
    }

    #[test]
    fn rebuild_accumulates_and_dedups_by_sample() {
        let dir = std::env::temp_dir().join(format!("consucaribe-project-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(sources_dir(&dir)).unwrap();

        let pdf = muestras("lab-01.pdf");
        // The same report under two names: same `Código Muestra` → it is
        // deduplicated and a single sample remains.
        fs::copy(&pdf, sources_dir(&dir).join("a.pdf")).unwrap();
        fs::copy(&pdf, sources_dir(&dir).join("b.pdf")).unwrap();

        let settings = ExtractionSettings::default();
        let cancel = AtomicBool::new(false);
        let tables = rebuild_dir(&dir, &settings, &cancel, &|_, _, _| {})
            .unwrap()
            .tables;
        assert!(!tables.is_empty(), "must extract tables");
        let codes: std::collections::HashSet<String> =
            tables.iter().filter_map(sample_code).collect();
        assert_eq!(codes.len(), 1, "a single sample after deduplication");

        // A second pass with the same settings: the same result (cache).
        let again = rebuild_dir(&dir, &settings, &cancel, &|_, _, _| {})
            .unwrap()
            .tables;
        assert_eq!(tables.len(), again.len());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rebuild_keeps_all_tables_of_a_multi_table_report() {
        // The biogas report carries no `Código Muestra` and has many tables
        // with the same source file: none of them may be collapsed.
        let dir = std::env::temp_dir().join(format!("consucaribe-biogas-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(sources_dir(&dir)).unwrap();
        fs::copy(
            muestras("biogas-01.pdf"),
            sources_dir(&dir).join("biogas.pdf"),
        )
        .unwrap();

        let settings = ExtractionSettings::default();
        let cancel = AtomicBool::new(false);
        let tables = rebuild_dir(&dir, &settings, &cancel, &|_, _, _| {})
            .unwrap()
            .tables;
        assert!(
            tables.len() > 1,
            "a multi-table report must keep them all (got {})",
            tables.len()
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rebuild_reads_a_stability_xlsx() {
        let dir =
            std::env::temp_dir().join(format!("consucaribe-stability-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(sources_dir(&dir)).unwrap();
        fs::copy(
            muestras("stability-01.xlsx"),
            sources_dir(&dir).join("stability.xlsx"),
        )
        .unwrap();

        let settings = ExtractionSettings::default();
        let cancel = AtomicBool::new(false);
        let tables = rebuild_dir(&dir, &settings, &cancel, &|_, _, _| {})
            .unwrap()
            .tables;
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].header[0], "Tipo");
        assert!(tables[0].rows.iter().any(|row| row[0] == "Malla"));
        assert!(tables[0].rows.iter().any(|row| row[0] == "Piezómetro"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rebuild_drops_removed_sources() {
        let dir = std::env::temp_dir().join(format!("consucaribe-remove-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(sources_dir(&dir)).unwrap();
        fs::copy(muestras("lab-01.pdf"), sources_dir(&dir).join("pozo1.pdf")).unwrap();
        fs::copy(muestras("lab-02.pdf"), sources_dir(&dir).join("pozo2.pdf")).unwrap();

        let settings = ExtractionSettings::default();
        let cancel = AtomicBool::new(false);
        let before = rebuild_dir(&dir, &settings, &cancel, &|_, _, _| {})
            .unwrap()
            .tables;
        let names_before: std::collections::HashSet<String> =
            before.iter().map(|t| t.source.clone()).collect();
        assert!(names_before.contains("pozo1.pdf"));
        assert!(names_before.contains("pozo2.pdf"));

        // Removing a source: its tables disappear from the result.
        fs::remove_file(sources_dir(&dir).join("pozo2.pdf")).unwrap();
        let after = rebuild_dir(&dir, &settings, &cancel, &|_, _, _| {})
            .unwrap()
            .tables;
        let names_after: std::collections::HashSet<String> =
            after.iter().map(|t| t.source.clone()).collect();
        assert!(names_after.contains("pozo1.pdf"));
        assert!(!names_after.contains("pozo2.pdf"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn removing_the_winning_duplicate_restores_the_other() {
        let dir = std::env::temp_dir().join(format!("consucaribe-dupwin-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(sources_dir(&dir)).unwrap();
        let pdf = muestras("lab-01.pdf");
        fs::copy(&pdf, sources_dir(&dir).join("a.pdf")).unwrap();
        fs::copy(&pdf, sources_dir(&dir).join("b.pdf")).unwrap();

        let settings = ExtractionSettings::default();
        let cancel = AtomicBool::new(false);
        let data = rebuild_dir(&dir, &settings, &cancel, &|_, _, _| {}).unwrap();
        assert!(data.tables.iter().all(|t| t.source == "b.pdf"));
        // The duplicate is still listed, with its explanation.
        let loser = data.sources.iter().find(|s| s.name == "a.pdf").unwrap();
        assert!(loser.note.is_some());

        // When the winning one is removed, the sample does not disappear.
        fs::remove_file(sources_dir(&dir).join("b.pdf")).unwrap();
        let data = rebuild_dir(&dir, &settings, &cancel, &|_, _, _| {}).unwrap();
        assert!(!data.tables.is_empty());
        assert!(data.tables.iter().all(|t| t.source == "a.pdf"));
        assert!(data.sources.iter().all(|s| s.note.is_none()));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reports_of_two_labs_for_one_sample_are_both_kept() {
        let dir = std::env::temp_dir().join(format!("consucaribe-two-labs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(sources_dir(&dir)).unwrap();
        // The same sample (441542): the main report and the molybdenum one.
        fs::copy(muestras("lab-01.pdf"), sources_dir(&dir).join("pozo1.pdf")).unwrap();
        fs::copy(
            muestras("lab-01-extra.pdf"),
            sources_dir(&dir).join("molibdeno.pdf"),
        )
        .unwrap();

        let settings = ExtractionSettings::default();
        let cancel = AtomicBool::new(false);
        let data = rebuild_dir(&dir, &settings, &cancel, &|_, _, _| {}).unwrap();
        for name in ["pozo1.pdf", "molibdeno.pdf"] {
            assert!(
                data.tables.iter().any(|t| t.source == name),
                "missing {name}"
            );
        }
        assert!(data.sources.iter().all(|s| s.note.is_none()));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unreadable_pdf_is_reported_without_failing_the_project() {
        let dir = std::env::temp_dir().join(format!("consucaribe-broken-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(sources_dir(&dir)).unwrap();
        fs::copy(muestras("lab-01.pdf"), sources_dir(&dir).join("pozo1.pdf")).unwrap();
        fs::write(sources_dir(&dir).join("roto.pdf"), b"esto no es un pdf").unwrap();

        let settings = ExtractionSettings::default();
        let cancel = AtomicBool::new(false);
        let data = rebuild_dir(&dir, &settings, &cancel, &|_, _, _| {}).unwrap();
        assert!(data.tables.iter().all(|t| t.source == "pozo1.pdf"));
        assert!(!data.tables.is_empty());
        let broken = data.sources.iter().find(|s| s.name == "roto.pdf").unwrap();
        assert!(broken.note.is_some());
        // It stays in the cache: opening again does not force a rebuild.
        assert!(sources_match(&dir, &read_cache(&dir)));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unreadable_source_does_not_abort_the_project() {
        let dir =
            std::env::temp_dir().join(format!("consucaribe-unreadable-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(sources_dir(&dir)).unwrap();
        fs::copy(muestras("lab-01.pdf"), sources_dir(&dir).join("pozo1.pdf")).unwrap();
        // A directory with a source extension cannot be read as a file.
        fs::create_dir(sources_dir(&dir).join("roto.pdf")).unwrap();

        let settings = ExtractionSettings::default();
        let cancel = AtomicBool::new(false);
        let data = rebuild_dir(&dir, &settings, &cancel, &|_, _, _| {}).unwrap();
        assert!(data.tables.iter().all(|t| t.source == "pozo1.pdf"));
        assert!(!data.tables.is_empty());
        let broken = data.sources.iter().find(|s| s.name == "roto.pdf").unwrap();
        assert!(broken.note.is_some());
        assert!(sources_match(&dir, &read_cache(&dir)));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn copy_sources_keeps_only_the_first_of_two_equal_names() {
        let root = std::env::temp_dir().join(format!("consucaribe-copy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let target = sources_dir(&root);
        fs::create_dir_all(&target).unwrap();
        let first = root.join("a");
        let second = root.join("b");
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        fs::write(first.join("informe.pdf"), b"primero").unwrap();
        fs::write(second.join("informe.pdf"), b"segundo").unwrap();

        let copied = copy_sources_into(
            &target,
            &[
                first.join("informe.pdf").to_string_lossy().to_string(),
                second.join("informe.pdf").to_string_lossy().to_string(),
            ],
        )
        .unwrap();
        assert_eq!(copied, vec!["informe.pdf"]);
        assert_eq!(fs::read(target.join("informe.pdf")).unwrap(), b"primero");
        assert_eq!(fs::read_dir(&target).unwrap().count(), 1);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn copy_sources_removes_what_it_copied_when_a_file_fails() {
        let root =
            std::env::temp_dir().join(format!("consucaribe-copy-fail-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let target = sources_dir(&root);
        fs::create_dir_all(&target).unwrap();
        let good = root.join("informe.pdf");
        fs::write(&good, b"contenido").unwrap();
        let missing = root.join("no-existe.pdf").to_string_lossy().to_string();

        let result = copy_sources_into(&target, &[good.to_string_lossy().to_string(), missing]);
        assert!(result.is_err());
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn fingerprint_ignores_display_only_settings() {
        let settings = ExtractionSettings::default();
        let other = ExtractionSettings {
            parse_numbers: !settings.parse_numbers,
            only_result_tables: !settings.only_result_tables,
            ..settings.clone()
        };
        assert_eq!(
            settings_fingerprint(&settings),
            settings_fingerprint(&other)
        );
    }

    #[test]
    fn sources_match_detects_changes_on_disk() {
        let dir = std::env::temp_dir().join(format!("consucaribe-match-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(sources_dir(&dir)).unwrap();
        fs::copy(muestras("lab-01.pdf"), sources_dir(&dir).join("pozo1.pdf")).unwrap();

        let settings = ExtractionSettings::default();
        let cancel = AtomicBool::new(false);
        rebuild_dir(&dir, &settings, &cancel, &|_, _, _| {}).unwrap();
        let cache = read_cache(&dir);
        assert!(sources_match(&dir, &cache));

        // Adding a PDF from outside the app invalidates the match.
        fs::copy(muestras("lab-02.pdf"), sources_dir(&dir).join("pozo2.pdf")).unwrap();
        assert!(!sources_match(&dir, &cache));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fingerprint_reuse_matches_only_same_settings() {
        let settings = ExtractionSettings::default();
        let fingerprint = settings_fingerprint(&settings);
        assert_eq!(fingerprint, settings_fingerprint(&settings));
        let other = ExtractionSettings {
            min_rows: 3,
            ..settings.clone()
        };
        assert_ne!(fingerprint, settings_fingerprint(&other));
    }
}
