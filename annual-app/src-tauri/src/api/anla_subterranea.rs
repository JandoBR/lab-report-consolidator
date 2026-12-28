use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use consucaribe_anla::{
    build_history, build_tables, read_report, validate, write_tables, AnlaTable, DomainValue, Issue,
    ProjectInfo, Report, Schemas, Severity, Tables, WellHistory, HISTORY_FILE,
};
use serde::{Deserialize, Serialize};
use tauri::State;

use super::AppState;

const MAX_DEPTH: usize = 8;

struct StoredReport {
    id: u64,
    path: PathBuf,
    report: Report,
}

#[derive(Default)]
struct Reports {
    items: Vec<StoredReport>,
    next_id: u64,
    generation: u64,
}

#[derive(Default)]
pub struct AnlaSubterraneaState {
    reports: Mutex<Reports>,
    /// Holds a whole add (read included) so two adds cannot interleave, and so
    /// opening a project waits for a running add.
    pub(super) adding: tauri::async_runtime::Mutex<()>,
}

impl AnlaSubterraneaState {
    fn lock(&self) -> std::sync::MutexGuard<'_, Reports> {
        self.reports.lock().unwrap()
    }

    /// Forgets every report: the next project starts empty.
    pub(super) fn reset(&self) {
        let mut reports = self.lock();
        reports.items.clear();
        reports.next_id = 0;
        reports.generation += 1;
    }

    /// Adds the parsed copies, replacing the entry of a path that was already
    /// loaded (its file was copied over). Returns the views and the failures.
    pub(super) fn apply(
        &self,
        parsed: Vec<(PathBuf, Result<Report, String>)>,
    ) -> (Vec<ReportView>, Vec<FileError>) {
        let mut errors = Vec::new();
        {
            let mut reports = self.lock();
            for (path, result) in parsed {
                let file = path.to_string_lossy().into_owned();
                match result {
                    Ok(report) if report.results.is_empty() => {
                        reports.items.retain(|s| s.path != path);
                        errors.push(FileError {
                            file,
                            message: format!(
                                "{}: no se encontró ninguna tabla de resultados (¿es un PDF escaneado?)",
                                report.file
                            ),
                        });
                    }
                    Ok(report) => {
                        let id = match reports.items.iter().position(|s| s.path == path) {
                            Some(index) => reports.items.remove(index).id,
                            None => {
                                let id = reports.next_id;
                                reports.next_id += 1;
                                id
                            }
                        };
                        reports.items.push(StoredReport { id, path, report });
                    }
                    Err(message) => {
                        reports.items.retain(|s| s.path != path);
                        errors.push(FileError {
                            file,
                            message: format!("{}: {message}", path.display()),
                        });
                    }
                }
            }
        }
        (views(self), errors)
    }
}

#[derive(Serialize, Clone)]
pub struct ReportView {
    id: u64,
    path: String,
    file: String,
    client_ref: String,
    sample_id: String,
    sample_date: String,
    parameters: usize,
}

#[derive(Serialize)]
pub struct FileError {
    file: String,
    message: String,
}

#[derive(Serialize)]
pub struct AddResult {
    reports: Vec<ReportView>,
    errors: Vec<FileError>,
}

#[derive(Serialize)]
pub struct TableView {
    name: String,
    columns: Vec<String>,
    /// Dictionary description of each column, first sentence only.
    descriptions: Vec<String>,
    required: Vec<bool>,
    rows: Vec<Vec<String>>,
}

/// What the history workbook will hold.
#[derive(Serialize)]
pub struct HistoryView {
    file: String,
    wells: usize,
    samples: usize,
    /// What it leaves out, unless the tables already report it.
    warnings: Vec<String>,
}

#[derive(Serialize)]
pub struct BuildResult {
    tables: Vec<TableView>,
    issues: Vec<Issue>,
    /// Names the reports print (`Referencia Cliente`), one per point.
    points: Vec<String>,
    point_rows: Vec<String>,
    history: HistoryView,
    errors: usize,
}

fn view(stored: &StoredReport) -> ReportView {
    ReportView {
        id: stored.id,
        path: stored.path.to_string_lossy().into_owned(),
        file: stored.report.file.clone(),
        client_ref: stored.report.client_ref.clone(),
        sample_id: stored.report.sample_id.clone(),
        sample_date: stored.report.header.sample_date.clone(),
        parameters: stored.report.results.len(),
    }
}

fn views(state: &AnlaSubterraneaState) -> Vec<ReportView> {
    state.lock().items.iter().map(view).collect()
}

fn reports_of(state: &AnlaSubterraneaState) -> Vec<Report> {
    state
        .lock()
        .items
        .iter()
        .map(|s| s.report.clone())
        .collect()
}

fn is_pdf(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

/// Collects `.pdf` files under `path`. Does not descend into symlinked
/// directories, stops below `MAX_DEPTH` and skips entries it cannot read.
fn pdfs_in(path: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_DEPTH {
        return;
    }
    let Ok(link) = std::fs::symlink_metadata(path) else {
        return;
    };
    if link.is_dir() {
        let Ok(entries) = std::fs::read_dir(path) else {
            return;
        };
        let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok()).map(|e| e.path()).collect();
        paths.sort();
        for entry in paths {
            pdfs_in(&entry, depth + 1, out);
        }
    } else if link.is_file() {
        if is_pdf(path) {
            out.push(path.to_path_buf());
        }
    } else if link.is_symlink()
        && is_pdf(path)
        && std::fs::metadata(path).is_ok_and(|m| m.is_file())
    {
        out.push(path.to_path_buf());
    }
}

/// Must be bumped whenever `read_report` output or the cache format changes, invalidating old caches.
const CACHE_VERSION: u32 = 2;
const CACHE_FILE: &str = "cache.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheEntry {
    name: String,
    size: u64,
    modified: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    report: Option<Report>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Cache {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    reports: Vec<CacheEntry>,
}

fn cache_path(dir: &Path) -> PathBuf {
    dir.join(CACHE_FILE)
}

fn read_cache(dir: &Path) -> Cache {
    fs::read_to_string(cache_path(dir))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn write_cache(dir: &Path, cache: &Cache) -> Result<(), String> {
    let path = cache_path(dir);
    let text = serde_json::to_string(cache).map_err(|e| e.to_string())?;
    let temp = path.with_extension("json.tmp");
    fs::write(&temp, text).map_err(|e| e.to_string())?;
    fs::rename(&temp, &path).map_err(|e| {
        let _ = fs::remove_file(&temp);
        e.to_string()
    })
}

fn file_key(path: &Path) -> Option<(String, u64, u64)> {
    let meta = fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    let stamp = modified
        .as_secs()
        .saturating_mul(1_000_000_000)
        .saturating_add(modified.subsec_nanos() as u64);
    let name = path.file_name()?.to_string_lossy().into_owned();
    Some((name, meta.len(), stamp))
}

fn worker_count(pending: usize) -> usize {
    let cores = std::thread::available_parallelism()
        .map(|cores| cores.get())
        .unwrap_or(1);
    (cores / 2).clamp(1, 2).min(pending)
}

fn parse_in_parallel<F>(paths: &[PathBuf], parse: &F) -> Vec<Result<Report, String>>
where
    F: Fn(&Path) -> Result<Report, String> + Sync,
{
    let mut outcomes: Vec<Option<Result<Report, String>>> = vec![None; paths.len()];
    let workers = worker_count(paths.len());
    if workers <= 1 {
        for (index, path) in paths.iter().enumerate() {
            outcomes[index] = Some(parse(path));
        }
    } else {
        let next = AtomicUsize::new(0);
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            for _ in 0..workers {
                let sender = sender.clone();
                let next = &next;
                scope.spawn(move || loop {
                    let slot = next.fetch_add(1, Ordering::Relaxed);
                    let Some(path) = paths.get(slot) else {
                        return;
                    };
                    let result = parse(path);
                    if sender.send((slot, result)).is_err() {
                        return;
                    }
                });
            }
            drop(sender);
            for (slot, result) in receiver {
                outcomes[slot] = Some(result);
            }
        });
    }
    outcomes
        .into_iter()
        .map(|outcome| outcome.expect("cada informe tiene resultado"))
        .collect()
}

pub(super) fn parse_one(path: &Path) -> Result<Report, String> {
    read_report(path).map_err(|e| e.to_string())
}

pub(super) fn parse_reports_cached<F>(
    dir: &Path,
    paths: Vec<PathBuf>,
    parse: F,
) -> Vec<(PathBuf, Result<Report, String>)>
where
    F: Fn(&Path) -> Result<Report, String> + Sync,
{
    let cache = read_cache(dir);
    let reuse = cache.version == CACHE_VERSION;
    let mut outcomes: Vec<Option<Result<Report, String>>> = Vec::with_capacity(paths.len());
    let mut keys: Vec<Option<(String, u64, u64)>> = Vec::with_capacity(paths.len());
    let mut pending: Vec<usize> = Vec::new();
    for (index, path) in paths.iter().enumerate() {
        let key = file_key(path);
        let known = if reuse {
            key.as_ref()
                .and_then(|(name, size, modified)| {
                    cache.reports.iter().find(|entry| {
                        entry.name == *name && entry.size == *size && entry.modified == *modified
                    })
                })
                .and_then(|entry| match (&entry.report, &entry.error) {
                    (Some(report), _) => Some(Ok(report.clone())),
                    (None, Some(error)) => Some(Err(error.clone())),
                    (None, None) => None,
                })
        } else {
            None
        };
        match known {
            Some(result) => outcomes.push(Some(result)),
            None => {
                pending.push(index);
                outcomes.push(None);
            }
        }
        keys.push(key);
    }

    if !pending.is_empty() {
        let pending_paths: Vec<PathBuf> = pending.iter().map(|&index| paths[index].clone()).collect();
        let parsed = parse_in_parallel(&pending_paths, &parse);
        for (slot, result) in parsed.into_iter().enumerate() {
            outcomes[pending[slot]] = Some(result);
        }
    }

    let entries: Vec<CacheEntry> = paths
        .iter()
        .zip(keys)
        .zip(outcomes.iter())
        .filter_map(|((_path, key), outcome)| {
            let (name, size, modified) = key?;
            let outcome = outcome.as_ref().expect("cada informe tiene resultado");
            Some(match outcome {
                Ok(report) => CacheEntry {
                    name,
                    size,
                    modified,
                    report: Some(report.clone()),
                    error: None,
                },
                Err(error) => CacheEntry {
                    name,
                    size,
                    modified,
                    report: None,
                    error: Some(error.clone()),
                },
            })
        })
        .collect();
    let _ = write_cache(
        dir,
        &Cache {
            version: CACHE_VERSION,
            reports: entries,
        },
    );

    paths
        .into_iter()
        .zip(outcomes)
        .map(|(path, outcome)| (path, outcome.expect("cada informe tiene resultado")))
        .collect()
}

/// Drops cached reports that are no longer in `informes/`.
fn prune_cache(dir: &Path) {
    let Ok(paths) = super::projects::report_paths(dir) else {
        return;
    };
    let names: HashSet<String> = paths
        .iter()
        .filter_map(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .collect();
    let mut cache = read_cache(dir);
    cache.reports.retain(|entry| names.contains(&entry.name));
    let _ = write_cache(dir, &cache);
}

#[tauri::command]
pub async fn anla_subterranea_add_reports(
    paths: Vec<String>,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<AddResult, String> {
    let project = super::projects::current(&state)?;
    let dir = super::projects::dir(&app, &project.id)?;
    let _adding = state.anla_subterranea.adding.lock().await;
    let mut files = Vec::new();
    let mut unread = Vec::new();
    for path in &paths {
        let path = Path::new(path);
        pdfs_in(path, 0, &mut files);
        if !path.exists() {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            unread.push(FileError {
                file: path.to_string_lossy().into_owned(),
                message: format!("{name}: el archivo ya no está disponible"),
            });
        }
    }
    files.sort();
    files.dedup();
    if files.is_empty() {
        return Ok(AddResult {
            reports: views(&state.anla_subterranea),
            errors: unread,
        });
    }
    let (copies, failed) = super::projects::copy_reports(&dir, &files)?;
    unread.extend(failed.into_iter().map(|(path, message)| FileError {
        file: path.to_string_lossy().into_owned(),
        message,
    }));
    let generation = state.anla_subterranea.lock().generation;
    let parse_dir = dir.clone();
    let parsed = tauri::async_runtime::spawn_blocking(move || -> Result<_, String> {
        let paths = super::projects::report_paths(&parse_dir)?;
        let wanted: HashSet<PathBuf> = copies.into_iter().collect();
        Ok(parse_reports_cached(&parse_dir, paths, parse_one)
            .into_iter()
            .filter(|(path, _)| wanted.contains(path))
            .collect::<Vec<_>>())
    })
    .await
    .map_err(|e| format!("No se pudieron leer los informes: {e}"))??;
    let (reports, mut errors) = if state.anla_subterranea.lock().generation == generation {
        state.anla_subterranea.apply(parsed)
    } else {
        (views(&state.anla_subterranea), Vec::new())
    };
    errors.extend(unread);
    Ok(AddResult { reports, errors })
}

#[tauri::command]
pub fn anla_subterranea_reports(state: State<'_, AppState>) -> Vec<ReportView> {
    views(&state.anla_subterranea)
}

fn remove_stored_report(reports: &mut Reports, id: u64, informes: &Path) -> Result<bool, String> {
    let Some(index) = reports.items.iter().position(|s| s.id == id) else {
        return Ok(false);
    };
    let path = reports.items[index].path.clone();
    if path.parent() == Some(informes) {
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("No se pudo borrar el informe: {e}")),
        }
    }
    reports.items.remove(index);
    Ok(true)
}

fn clear_stored_reports(reports: &mut Reports, informes: &Path) -> Result<(), String> {
    let mut first_error: Option<String> = None;
    reports.items.retain(|stored| {
        if stored.path.parent() != Some(informes) {
            return false;
        }
        match std::fs::remove_file(&stored.path) {
            Ok(()) => false,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(e) => {
                if first_error.is_none() {
                    first_error = Some(format!("No se pudieron borrar los informes: {e}"));
                }
                true
            }
        }
    });
    match first_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

#[tauri::command]
pub fn anla_subterranea_remove_report(
    id: u64,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<ReportView>, String> {
    let project = super::projects::current(&state)?;
    let dir = super::projects::dir(&app, &project.id)?;
    let informes = super::projects::informes_dir(&dir);
    {
        let mut reports = state.anla_subterranea.lock();
        remove_stored_report(&mut reports, id, &informes)?;
    }
    prune_cache(&dir);
    Ok(views(&state.anla_subterranea))
}

#[tauri::command]
pub fn anla_subterranea_clear_reports(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let project = super::projects::current(&state)?;
    let dir = super::projects::dir(&app, &project.id)?;
    let informes = super::projects::informes_dir(&dir);
    let stored = {
        let mut reports = state.anla_subterranea.lock();
        reports.generation += 1;
        clear_stored_reports(&mut reports, &informes)
    };
    let files = super::projects::clear_reports(&dir);
    prune_cache(&dir);
    stored.and(files)
}

fn table_view(table: &AnlaTable) -> TableView {
    TableView {
        name: table.schema.table.clone(),
        columns: table.schema.fields.iter().map(|f| f.name.clone()).collect(),
        descriptions: table
            .schema
            .fields
            .iter()
            .map(|f| first_sentence(&f.description))
            .collect(),
        required: table
            .schema
            .fields
            .iter()
            .map(|f| f.is_required())
            .collect(),
        rows: table.rows.clone(),
    }
}

/// The dictionary description up to its first sentence, cut short enough for a
/// column tooltip.
fn first_sentence(text: &str) -> String {
    const MAX: usize = 160;
    let text = text.trim();
    let end = text
        .find(". ")
        .or_else(|| text.find(".\n"))
        .unwrap_or(text.len());
    let sentence = text[..end].trim().trim_end_matches('.').trim();
    if sentence.chars().count() <= MAX {
        return sentence.to_string();
    }
    let mut short: String = sentence.chars().take(MAX - 1).collect();
    if let Some(space) = short.rfind(char::is_whitespace) {
        short.truncate(space);
    }
    short.push('…');
    short
}

fn run(reports: &[Report], info: &ProjectInfo) -> (Tables, Vec<Issue>, Vec<String>) {
    let schemas = Schemas::embedded();
    let (tables, mut issues) = build_tables(reports, info, &schemas);
    issues.extend(validate(&tables, &schemas));
    let points = tables.points.iter().filter(|name| !name.is_empty()).cloned().collect();
    (tables, issues, points)
}

fn history_view(wells: &[WellHistory], found: Vec<Issue>, reported: &[Issue]) -> HistoryView {
    HistoryView {
        file: HISTORY_FILE.to_string(),
        wells: wells.len(),
        samples: wells.iter().map(|w| w.samples.len()).sum(),
        warnings: found
            .into_iter()
            .filter(|i| i.severity == Severity::Error)
            .map(|i| i.message)
            .filter(|message| !reported.iter().any(|i| i.message == *message))
            .collect(),
    }
}

fn build_result(reports: &[Report], info: &ProjectInfo) -> BuildResult {
    let (tables, issues, points) = run(reports, info);
    let (wells, found) = build_history(reports, info);
    let history = history_view(&wells, found, &issues);
    let errors = issues
        .iter()
        .filter(|i| i.severity == Severity::Error)
        .count();
    BuildResult {
        tables: vec![
            table_view(&tables.punto),
            table_view(&tables.muestreo),
            table_view(&tables.param),
        ],
        issues,
        points,
        point_rows: tables.point_rows.clone(),
        history,
        errors,
    }
}

#[tauri::command]
pub async fn anla_subterranea_build(
    info: ProjectInfo,
    state: State<'_, AppState>,
) -> Result<BuildResult, String> {
    let reports = reports_of(&state.anla_subterranea);
    tauri::async_runtime::spawn_blocking(move || build_result(&reports, &info))
        .await
        .map_err(|e| format!("No se pudieron construir las tablas: {e}"))
}

/// The ANLA files and the history workbook, ready to be written. Errors in the
/// tables do not stop them: the screen warns and `LEAME.txt` lists them.
pub(super) struct Export {
    tables: Tables,
    issues: Vec<Issue>,
    wells: Vec<WellHistory>,
}

impl Export {
    fn new(reports: &[Report], info: &ProjectInfo) -> Option<Self> {
        if reports.is_empty() {
            return None;
        }
        let (tables, issues, _) = run(reports, info);
        let (wells, _) = build_history(reports, info);
        Some(Self {
            tables,
            issues,
            wells,
        })
    }

    /// `None` when the project has no reports.
    pub(super) fn prepare(state: &AnlaSubterraneaState, info: &ProjectInfo) -> Option<Self> {
        Self::new(&reports_of(state), info)
    }

    pub(super) fn files(&self) -> Vec<String> {
        [&self.tables.punto, &self.tables.muestreo, &self.tables.param]
            .iter()
            .map(|t| format!("{}.xlsx", t.schema.table))
            .chain(std::iter::once("LEAME.txt".to_string()))
            .chain((!self.wells.is_empty()).then(|| HISTORY_FILE.to_string()))
            .collect()
    }

    /// Whether `dir` keeps a history these reports no longer produce.
    pub(super) fn leaves_old_history(&self, dir: &Path) -> bool {
        self.wells.is_empty() && dir.join(HISTORY_FILE).exists()
    }

    pub(super) fn write(&self, dir: &Path) -> Result<Vec<PathBuf>, String> {
        write_tables(&self.tables, &self.issues, &self.wells, dir).map_err(|e| e.to_string())
    }
}

#[derive(Serialize)]
pub struct Options {
    depto: Vec<DomainValue>,
    car: Vec<DomainValue>,
    municipio: Vec<DomainValue>,
    tipo_punto: Vec<DomainValue>,
    fc_mon_sub: Vec<DomainValue>,
    t_muest: Vec<DomainValue>,
}

/// The domain values the project form offers, straight from the dictionary.
#[tauri::command]
pub fn anla_subterranea_options() -> Options {
    let schemas = Schemas::embedded();
    let get = |name: &str| schemas.domains.get(name).cloned().unwrap_or_default();
    Options {
        depto: get("Dom_Departamento"),
        car: get("Dom_CAR"),
        municipio: get("Dom_Municipio"),
        tipo_punto: get("Dom_PeriodMuest"),
        fc_mon_sub: get("Dom_FC_MonitSub"),
        t_muest: get("Dom_Tipo_Muest"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::projects::informes_dir;
    use consucaribe_anla::{Issue, ProjectInfo, Severity};
    use std::fs;
    use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
    use std::time::{Duration, SystemTime};

    static NEXT_SCRATCH: AtomicU32 = AtomicU32::new(0);

    fn scratch_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "consucaribe-annual-cache-{}-{}",
            std::process::id(),
            NEXT_SCRATCH.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_pdf(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&path, bytes).unwrap();
        path
    }

    fn parsed(name: &str) -> Report {
        Report {
            file: name.to_string(),
            client_ref: format!("ref-{name}"),
            sample_id: format!("sample-{name}"),
            header: Default::default(),
            results: vec![consucaribe_anla::ResultRow {
                name: "pH".to_string(),
                unit: "unidades".to_string(),
                method: String::new(),
                reference: String::new(),
                value: "7".to_string(),
            }],
            skipped_tables: 0,
            identityless_tables: 0,
            other_samples: Vec::new(),
        }
    }

    fn counting_parser(calls: &AtomicUsize) -> impl Fn(&Path) -> Result<Report, String> + Sync + '_ {
        move |path: &Path| {
            calls.fetch_add(1, Ordering::SeqCst);
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            Ok(parsed(&name))
        }
    }

    fn snapshot(results: &[(PathBuf, Result<Report, String>)]) -> Vec<(String, Result<serde_json::Value, String>)> {
        results
            .iter()
            .map(|(path, result)| {
                (
                    path.to_string_lossy().into_owned(),
                    result
                        .as_ref()
                        .map(|report| serde_json::to_value(report).unwrap())
                        .map_err(Clone::clone),
                )
            })
            .collect()
    }

    #[test]
    fn cache_hit_skips_parsing() {
        let dir = scratch_dir();
        let paths = vec![
            write_pdf(&dir, "a.pdf", b"a"),
            write_pdf(&dir, "b.pdf", b"b"),
        ];
        let calls = AtomicUsize::new(0);
        let first = parse_reports_cached(&dir, paths.clone(), counting_parser(&calls));
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        let calls = AtomicUsize::new(0);
        let second = parse_reports_cached(&dir, paths, counting_parser(&calls));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(snapshot(&first), snapshot(&second));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn changed_size_or_mtime_reparses() {
        let dir = scratch_dir();
        let a = write_pdf(&dir, "a.pdf", b"uno");
        let b = write_pdf(&dir, "b.pdf", b"dos");
        let calls = AtomicUsize::new(0);
        parse_reports_cached(&dir, vec![a.clone(), b.clone()], counting_parser(&calls));
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        fs::write(&a, b"uno mas largo").unwrap();
        let calls = AtomicUsize::new(0);
        parse_reports_cached(&dir, vec![a.clone(), b.clone()], counting_parser(&calls));
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let stamp = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        fs::File::options()
            .write(true)
            .open(&b)
            .unwrap()
            .set_modified(stamp)
            .unwrap();
        let calls = AtomicUsize::new(0);
        parse_reports_cached(&dir, vec![a.clone(), b.clone()], counting_parser(&calls));
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let calls = AtomicUsize::new(0);
        parse_reports_cached(&dir, vec![a, b], counting_parser(&calls));
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn version_mismatch_reparses() {
        let dir = scratch_dir();
        let paths = vec![write_pdf(&dir, "a.pdf", b"a")];
        let calls = AtomicUsize::new(0);
        parse_reports_cached(&dir, paths.clone(), counting_parser(&calls));
        let mut cache = read_cache(&dir);
        assert_eq!(cache.version, CACHE_VERSION);
        cache.version = CACHE_VERSION + 1;
        write_cache(&dir, &cache).unwrap();

        let calls = AtomicUsize::new(0);
        parse_reports_cached(&dir, paths, counting_parser(&calls));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(read_cache(&dir).version, CACHE_VERSION);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_cache_is_ignored() {
        let dir = scratch_dir();
        let paths = vec![write_pdf(&dir, "a.pdf", b"a")];
        fs::write(cache_path(&dir), b"{ esto no es json").unwrap();

        let calls = AtomicUsize::new(0);
        let results = parse_reports_cached(&dir, paths, counting_parser(&calls));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(results[0].1.is_ok());
        assert_eq!(read_cache(&dir).version, CACHE_VERSION);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn removed_file_is_dropped_from_cache() {
        let dir = scratch_dir();
        let informes = informes_dir(&dir);
        let a = write_pdf(&informes, "a.pdf", b"a");
        let b = write_pdf(&informes, "b.pdf", b"b");
        let calls = AtomicUsize::new(0);
        parse_reports_cached(&dir, vec![a.clone(), b.clone()], counting_parser(&calls));
        assert_eq!(read_cache(&dir).reports.len(), 2);

        fs::remove_file(&b).unwrap();
        let calls = AtomicUsize::new(0);
        parse_reports_cached(&dir, vec![a.clone()], counting_parser(&calls));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let names: Vec<String> = read_cache(&dir)
            .reports
            .iter()
            .map(|entry| entry.name.clone())
            .collect();
        assert_eq!(names, vec!["a.pdf".to_string()]);

        prune_cache(&dir);
        let cache = read_cache(&dir);
        assert_eq!(cache.reports.len(), 1);
        assert_eq!(cache.reports[0].name, "a.pdf");

        fs::remove_file(&a).unwrap();
        prune_cache(&dir);
        assert!(read_cache(&dir).reports.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parallel_parse_keeps_order() {
        let dir = scratch_dir();
        let names = [
            "z.pdf", "a.pdf", "m.pdf", "b.pdf", "y.pdf", "c.pdf", "x.pdf", "d.pdf",
        ];
        let paths: Vec<PathBuf> = names
            .iter()
            .map(|name| write_pdf(&dir, name, name.as_bytes()))
            .collect();
        let parse = |path: &Path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let position = names.iter().position(|candidate| *candidate == name).unwrap();
            std::thread::sleep(Duration::from_millis(((names.len() - position) * 5) as u64));
            Ok(parsed(&name))
        };
        let results = parse_reports_cached(&dir, paths.clone(), parse);
        let got: Vec<PathBuf> = results.iter().map(|(path, _)| path.clone()).collect();
        assert_eq!(got, paths);
        for (path, (_, result)) in paths.iter().zip(&results) {
            let report = result.as_ref().unwrap();
            assert_eq!(
                report.file,
                path.file_name().unwrap().to_string_lossy()
            );
        }

        let results = parse_reports_cached(&dir, paths.clone(), |_| -> Result<Report, String> {
            Err("no debe parsear".to_string())
        });
        let got: Vec<PathBuf> = results.iter().map(|(path, _)| path.clone()).collect();
        assert_eq!(got, paths);
        for (path, (_, result)) in paths.iter().zip(&results) {
            assert_eq!(
                result.as_ref().unwrap().file,
                path.file_name().unwrap().to_string_lossy()
            );
        }

        let _ = fs::remove_dir_all(&dir);
    }

    fn stored(id: u64, path: PathBuf) -> StoredReport {
        StoredReport {
            id,
            path,
            report: parsed("a.pdf"),
        }
    }

    #[test]
    fn remove_report_keeps_state_when_the_file_cannot_be_deleted() {
        let dir = scratch_dir();
        let informes = informes_dir(&dir);
        fs::create_dir_all(&informes).unwrap();
        let ok = write_pdf(&informes, "a.pdf", b"a");
        let missing = informes.join("missing.pdf");
        let blocked = informes.join("blocked.pdf");
        fs::create_dir_all(&blocked).unwrap();
        let mut reports = Reports {
            items: vec![
                stored(1, ok.clone()),
                stored(2, missing),
                stored(3, blocked.clone()),
            ],
            next_id: 4,
            generation: 0,
        };

        let error = remove_stored_report(&mut reports, 3, &informes).unwrap_err();
        assert!(error.contains("No se pudo borrar el informe"), "{error}");
        assert_eq!(reports.items.len(), 3);
        assert!(reports.items.iter().any(|s| s.id == 3));
        assert!(blocked.is_dir());

        assert!(remove_stored_report(&mut reports, 1, &informes).unwrap());
        assert!(!ok.exists());
        assert!(!reports.items.iter().any(|s| s.id == 1));

        assert!(remove_stored_report(&mut reports, 2, &informes).unwrap());
        assert!(!reports.items.iter().any(|s| s.id == 2));
        assert_eq!(reports.items.len(), 1);
        assert_eq!(reports.items[0].id, 3);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn clear_reports_keeps_the_entries_whose_file_remains() {
        let dir = scratch_dir();
        let informes = informes_dir(&dir);
        fs::create_dir_all(&informes).unwrap();
        let a = write_pdf(&informes, "a.pdf", b"a");
        let blocked = informes.join("blocked.pdf");
        fs::create_dir_all(&blocked).unwrap();
        let mut reports = Reports {
            items: vec![stored(1, a.clone()), stored(2, blocked.clone())],
            next_id: 3,
            generation: 0,
        };

        let error = clear_stored_reports(&mut reports, &informes).unwrap_err();
        assert!(error.contains("No se pudieron borrar"), "{error}");
        assert!(!a.exists());
        assert!(blocked.is_dir());
        assert_eq!(reports.items.len(), 1);
        assert_eq!(reports.items[0].id, 2);
        assert_eq!(reports.items[0].path, blocked);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn first_sentence_keeps_one_sentence() {
        assert_eq!(
            first_sentence("Número de expediente asignado para el licenciamiento. El valor debe coincidir."),
            "Número de expediente asignado para el licenciamiento"
        );
        assert_eq!(
            first_sentence("Primera frase.\nSegunda frase."),
            "Primera frase"
        );
        assert_eq!(first_sentence("Nombre del punto de monitoreo."), "Nombre del punto de monitoreo");
    }

    #[test]
    fn first_sentence_is_short_enough() {
        let long = "palabra ".repeat(60);
        let short = first_sentence(&long);
        assert!(short.chars().count() <= 160);
        assert!(short.ends_with('…'));
    }

    #[test]
    fn project_info_reads_flat_param_aliases_into_the_section() {
        let info: ProjectInfo =
            serde_json::from_str(r#"{"param_aliases":{"NOMBRE RARO":"SULFATOS"}}"#).unwrap();
        assert_eq!(
            info.param_aliases.get("NOMBRE RARO").map(String::as_str),
            Some("SULFATOS")
        );
        let plain: ProjectInfo = serde_json::from_str("{}").unwrap();
        assert!(plain.param_aliases.is_empty());
        assert!(plain.otros_actos.is_empty());
    }

    #[test]
    fn project_info_round_trips_other_acts_and_point_acto() {
        let info: ProjectInfo = serde_json::from_str(
            r#"{
                "expediente": "100000",
                "num_act_ad": "49",
                "fec_act_ad": "2007-02-22",
                "art_act_ad": "1",
                "otros_actos": [
                    {
                        "num_act_ad": "816",
                        "fec_act_ad": "2011-05-04",
                        "art_act_ad": "3"
                    }
                ],
                "points": {
                    "Pozo 1": { "nombre": "Pozo 1", "acto": "816" },
                    "Pozo 2": { "nombre": "Pozo 2", "acto": "" }
                }
            }"#,
        )
        .unwrap();
        assert_eq!(info.otros_actos.len(), 1);
        assert_eq!(info.otros_actos[0].num_act_ad, "816");
        assert_eq!(info.otros_actos[0].fec_act_ad, "2011-05-04");
        assert_eq!(info.otros_actos[0].art_act_ad, "3");
        assert_eq!(info.points["Pozo 1"].acto, "816");
        assert_eq!(info.points["Pozo 2"].acto, "");
        assert_eq!(info.points["Pozo 2"].num_act_ad, "");
        let value = serde_json::to_value(&info).unwrap();
        assert_eq!(value["otros_actos"][0]["num_act_ad"], "816");
        assert_eq!(value["otros_actos"][0]["fec_act_ad"], "2011-05-04");
        assert_eq!(value["otros_actos"][0]["art_act_ad"], "3");
        assert_eq!(value["points"]["Pozo 1"]["acto"], "816");
        assert_eq!(value["points"]["Pozo 2"]["acto"], "");
    }

    #[test]
    fn build_result_exposes_point_rows_per_point_row() {
        let mut first = parsed("a.pdf");
        first.client_ref = "Pozo 1".into();
        first.sample_id = "100".into();
        let mut second = parsed("b.pdf");
        second.client_ref = "Pozo 2".into();
        second.sample_id = "200".into();
        let mut extra = parsed("c.pdf");
        extra.client_ref = "Sitio de Prueba Pozo 1".into();
        extra.sample_id = "100".into();
        let result = build_result(&[first, second, extra], &ProjectInfo::default());
        let value = serde_json::to_value(&result).unwrap();
        assert_eq!(value["point_rows"], serde_json::json!(["Pozo 1", "Pozo 2"]));
        assert_eq!(
            value["point_rows"].as_array().unwrap().len(),
            value["tables"][0]["rows"].as_array().unwrap().len()
        );
    }

    #[test]
    fn the_history_counts_its_samples_and_warns_about_a_report_without_date() {
        let mut dated = parsed("a.pdf");
        dated.client_ref = "Pozo 1".into();
        dated.sample_id = "100".into();
        dated.header.sample_date = "2026-04-13".into();
        let mut undated = parsed("b.pdf");
        undated.client_ref = "Pozo 2".into();
        undated.sample_id = "200".into();
        undated.header.sample_date = String::new();
        let history = build_result(&[dated, undated], &ProjectInfo::default()).history;
        assert_eq!((history.wells, history.samples), (1, 1));
        assert_eq!(history.warnings.len(), 1);
        assert!(history.warnings[0].contains("no trae la fecha de muestreo"));
    }

    #[test]
    fn issue_json_passes_name_unit_and_suggestion() {
        let issue = Issue {
            table: "ParamFisicoquimSubterTB".into(),
            row: None,
            field: "PARAMETRO".into(),
            severity: Severity::Pending,
            message: "«SULFATOSS» (mg/L) no tiene código; se exporta como «Otro»".into(),
            name: Some("SULFATOSS".into()),
            unit: Some("mg/L".into()),
            suggestion: Some("SULFATOS".into()),
        };
        let value = serde_json::to_value(&issue).unwrap();
        assert_eq!(value["field"], "PARAMETRO");
        assert_eq!(value["severity"], "pending");
        assert_eq!(value["name"], "SULFATOSS");
        assert_eq!(value["unit"], "mg/L");
        assert_eq!(value["suggestion"], "SULFATOS");
    }
}
