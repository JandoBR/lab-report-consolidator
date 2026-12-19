use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use consucaribe_anla::{
    build_tables, read_report, validate, write_tables, AnlaTable, DomainValue, Issue, ProjectInfo,
    Report, Schemas, Severity, Tables,
};
use serde::Serialize;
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

#[derive(Serialize)]
pub struct BuildResult {
    tables: Vec<TableView>,
    issues: Vec<Issue>,
    /// Names the reports print (`Referencia Cliente`), one per point.
    points: Vec<String>,
    errors: usize,
}

#[derive(Serialize)]
#[serde(tag = "code", rename_all = "camelCase")]
pub enum ExportError {
    Exists { files: Vec<String> },
    Message { message: String },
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

/// Reads the PDFs into reports; a broken file comes back as an error instead of
/// stopping the whole batch.
pub(super) fn parse_reports(paths: Vec<PathBuf>) -> Vec<(PathBuf, Result<Report, String>)> {
    paths
        .into_iter()
        .map(|path| {
            let result = read_report(&path).map_err(|e| e.to_string());
            (path, result)
        })
        .collect()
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
    for path in &paths {
        pdfs_in(Path::new(path), 0, &mut files);
    }
    files.sort();
    files.dedup();
    if files.is_empty() {
        return Ok(AddResult {
            reports: views(&state.anla_subterranea),
            errors: Vec::new(),
        });
    }
    let copies = super::projects::copy_reports(&dir, &files)?;
    let generation = state.anla_subterranea.lock().generation;
    let parsed = tauri::async_runtime::spawn_blocking(move || parse_reports(copies))
        .await
        .map_err(|e| format!("No se pudieron leer los informes: {e}"))?;
    let (reports, errors) = if state.anla_subterranea.lock().generation == generation {
        state.anla_subterranea.apply(parsed)
    } else {
        (views(&state.anla_subterranea), Vec::new())
    };
    Ok(AddResult { reports, errors })
}

#[tauri::command]
pub fn anla_subterranea_reports(state: State<'_, AppState>) -> Vec<ReportView> {
    views(&state.anla_subterranea)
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
    let removed = {
        let mut reports = state.anla_subterranea.lock();
        let index = reports.items.iter().position(|s| s.id == id);
        index.map(|index| reports.items.remove(index))
    };
    if let Some(stored) = removed {
        if stored.path.parent() == Some(informes.as_path()) {
            match std::fs::remove_file(&stored.path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("No se pudo borrar el informe: {e}")),
            }
        }
    }
    Ok(views(&state.anla_subterranea))
}

#[tauri::command]
pub fn anla_subterranea_clear_reports(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let project = super::projects::current(&state)?;
    let dir = super::projects::dir(&app, &project.id)?;
    {
        let mut reports = state.anla_subterranea.lock();
        reports.items.clear();
        reports.generation += 1;
    }
    super::projects::clear_reports(&dir)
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
    let mut points: BTreeMap<String, ()> = BTreeMap::new();
    for report in reports {
        if !report.client_ref.is_empty() {
            points.insert(report.client_ref.clone(), ());
        }
    }
    (tables, issues, points.into_keys().collect())
}

#[tauri::command]
pub async fn anla_subterranea_build(
    info: ProjectInfo,
    state: State<'_, AppState>,
) -> Result<BuildResult, String> {
    let reports = reports_of(&state.anla_subterranea);
    tauri::async_runtime::spawn_blocking(move || {
        let (tables, issues, points) = run(&reports, &info);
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
            errors,
        }
    })
    .await
    .map_err(|e| format!("No se pudieron construir las tablas: {e}"))
}

/// Writes the three files into `dir`. Refuses while the tables have errors and
/// reports the target files that already exist unless `overwrite` is set.
#[tauri::command]
pub async fn anla_subterranea_export(
    info: ProjectInfo,
    dir: String,
    overwrite: bool,
    state: State<'_, AppState>,
) -> Result<Vec<String>, ExportError> {
    let reports = reports_of(&state.anla_subterranea);
    tauri::async_runtime::spawn_blocking(move || {
        let (tables, issues, _) = run(&reports, &info);
        let errors = issues
            .iter()
            .filter(|i| i.severity == Severity::Error)
            .count();
        if errors > 0 {
            return Err(ExportError::Message {
                message: format!("Hay {errors} error(es) por corregir antes de exportar."),
            });
        }
        let dir = PathBuf::from(dir);
        if !overwrite {
            let existing: Vec<String> = [&tables.punto, &tables.muestreo, &tables.param]
                .iter()
                .map(|t| format!("{}.xlsx", t.schema.table))
                .chain(std::iter::once("LEAME.txt".to_string()))
                .filter(|name| dir.join(name).exists())
                .collect();
            if !existing.is_empty() {
                return Err(ExportError::Exists { files: existing });
            }
        }
        let paths = write_tables(&tables, &issues, &dir).map_err(|e| ExportError::Message {
            message: e.to_string(),
        })?;
        Ok(paths
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect())
    })
    .await
    .map_err(|e| ExportError::Message {
        message: format!("No se pudo exportar: {e}"),
    })?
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
    use super::first_sentence;
    use consucaribe_anla::{Issue, ProjectInfo, Severity};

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
