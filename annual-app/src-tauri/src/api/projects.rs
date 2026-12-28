use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{Manager, State};

use super::anla_subterranea::{self, FileError, ReportView};
use super::{load_file, AppState, ProjectFile};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectMeta {
    pub id: String,
    pub name: String,
    pub output: String,
    pub created: u64,
    pub updated: u64,
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// Name of a project turned into a single folder name.
fn sanitise(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '-'
            } else {
                c
            }
        })
        .collect();
    let mut text = String::new();
    for c in cleaned.chars() {
        if c.is_whitespace() {
            if !text.is_empty() && !text.ends_with(' ') {
                text.push(' ');
            }
        } else if c == '-' && text.ends_with('-') {
            continue;
        } else {
            text.push(c);
        }
    }
    let text = text
        .trim()
        .trim_matches(|c: char| c == '.' || c == '-' || c == ' ')
        .to_string();
    if text.is_empty() {
        "Informe anual".to_string()
    } else {
        text
    }
}

fn default_output_in(documents: &Path, name: &str) -> PathBuf {
    documents.join("Consucaribe").join(sanitise(name))
}

/// Folder the export folder field starts with when a project is created.
#[tauri::command]
pub fn default_output_for(name: String, app: tauri::AppHandle) -> Result<String, String> {
    let documents = app
        .path()
        .document_dir()
        .map_err(|e| format!("No se encontró la carpeta de documentos: {e}"))?;
    Ok(default_output_in(&documents, &name)
        .to_string_lossy()
        .into_owned())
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

fn dir_for(root: &Path, id: &str) -> Result<PathBuf, String> {
    if id.is_empty() || id.contains('/') || id.contains('\\') || id.contains("..") {
        return Err("Proyecto no válido".to_string());
    }
    let dir = root.join(id);
    if !dir.is_dir() {
        return Err("Proyecto no encontrado".to_string());
    }
    Ok(dir)
}

/// Folder of an existing project of the app.
pub fn dir(app: &tauri::AppHandle, id: &str) -> Result<PathBuf, String> {
    dir_for(&root(app)?, id)
}

pub fn informes_dir(dir: &Path) -> PathBuf {
    dir.join("informes")
}

fn meta_path(dir: &Path) -> PathBuf {
    dir.join("project.json")
}

fn file_path(dir: &Path) -> PathBuf {
    dir.join("proyecto.json")
}

fn write_meta(dir: &Path, meta: &ProjectMeta) -> Result<(), String> {
    let text = serde_json::to_string_pretty(meta).map_err(|e| e.to_string())?;
    fs::write(meta_path(dir), text).map_err(|e| e.to_string())
}

fn read_meta(dir: &Path) -> Result<ProjectMeta, String> {
    let text = fs::read_to_string(meta_path(dir))
        .map_err(|e| format!("No se pudo leer el proyecto: {e}"))?;
    serde_json::from_str(&text)
        .map_err(|e| format!("El proyecto no tiene el formato esperado: {e}"))
}

fn create_in(
    root: &Path,
    id: &str,
    name: &str,
    output: &str,
    seed: Option<ProjectFile>,
) -> Result<ProjectMeta, String> {
    let dir = root.join(id);
    fs::create_dir_all(informes_dir(&dir)).map_err(|e| e.to_string())?;
    let stamp = now();
    let meta = ProjectMeta {
        id: id.to_string(),
        name: name.trim().to_string(),
        output: output.trim().to_string(),
        created: stamp,
        updated: stamp,
    };
    write_meta(&dir, &meta)?;
    if let Some(seed) = seed {
        save_file(&dir, &super::fill_from_seed(ProjectFile::default(), seed))?;
    }
    Ok(meta)
}

fn list_in(root: &Path) -> Result<Vec<ProjectMeta>, String> {
    if !root.is_dir() {
        return Ok(Vec::new());
    }
    let mut projects: Vec<ProjectMeta> = fs::read_dir(root)
        .map_err(|e| e.to_string())?
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            if !path.is_dir() {
                return None;
            }
            read_meta(&path).ok()
        })
        .collect();
    projects.sort_by_key(|project| std::cmp::Reverse(project.updated));
    Ok(projects)
}

fn delete_in(root: &Path, id: &str) -> Result<(), String> {
    let dir = dir_for(root, id)?;
    fs::remove_dir_all(dir).map_err(|e| format!("No se pudo borrar el proyecto: {e}"))
}

fn read_file(dir: &Path, seed: Option<ProjectFile>) -> Result<ProjectFile, String> {
    load_file(&file_path(dir), seed)
}

fn save_file(dir: &Path, file: &ProjectFile) -> Result<(), String> {
    let path = file_path(dir);
    let text = serde_json::to_string_pretty(file).map_err(|e| e.to_string())?;
    let temp = path.with_extension("json.tmp");
    fs::write(&temp, text).map_err(|e| format!("No se pudo guardar el proyecto: {e}"))?;
    fs::rename(&temp, &path).map_err(|e| {
        let _ = fs::remove_file(&temp);
        format!("No se pudo guardar el proyecto: {e}")
    })
}

fn touch(dir: &Path) -> Result<(), String> {
    let mut meta = read_meta(dir)?;
    let stamp = now();
    if meta.updated == stamp {
        return Ok(());
    }
    meta.updated = stamp;
    write_meta(dir, &meta)
}

/// Paths of the PDF copies of a project, sorted by name.
pub fn report_paths(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let informes = informes_dir(dir);
    if !informes.is_dir() {
        return Ok(Vec::new());
    }
    let mut paths: Vec<PathBuf> = fs::read_dir(&informes)
        .map_err(|e| e.to_string())?
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let is_pdf = path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"));
            if is_pdf && path.is_file() {
                Some(path)
            } else {
                None
            }
        })
        .collect();
    paths.sort();
    Ok(paths)
}

/// The copies made and the sources that could not be copied, with the reason.
pub type Copied = (Vec<PathBuf>, Vec<(PathBuf, String)>);

/// Copies the PDFs into `informes/` of the project; the same name replaces. One
/// that fails keeps its previous copy and does not stop the others.
pub fn copy_reports(dir: &Path, sources: &[PathBuf]) -> Result<Copied, String> {
    let target = informes_dir(dir);
    fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    let mut copies = Vec::new();
    let mut failed = Vec::new();
    for source in sources {
        let name = source
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .ok_or_else(|| format!("Ruta inválida: {}", source.display()))?;
        let copy = target.join(&name);
        let temp = target.join(".copia.tmp");
        if let Err(e) = fs::copy(source, &temp).and_then(|_| fs::rename(&temp, &copy)) {
            let _ = fs::remove_file(&temp);
            failed.push((source.clone(), format!("{name}: no se pudo copiar ({e})")));
            continue;
        }
        if !copies.contains(&copy) {
            copies.push(copy);
        }
    }
    Ok((copies, failed))
}

/// Deletes every PDF copy of the project.
pub fn clear_reports(dir: &Path) -> Result<(), String> {
    for path in report_paths(dir)? {
        fs::remove_file(path).map_err(|e| format!("No se pudieron borrar los informes: {e}"))?;
    }
    Ok(())
}

/// The project that is open, if any.
pub fn current(state: &AppState) -> Result<ProjectMeta, String> {
    state
        .project
        .lock()
        .unwrap()
        .clone()
        .ok_or_else(|| "No hay un proyecto abierto".to_string())
}

#[derive(Serialize)]
pub struct OpenResult {
    project: ProjectMeta,
    file: ProjectFile,
    reports: Vec<ReportView>,
    errors: Vec<FileError>,
    #[serde(skip_serializing_if = "Option::is_none")]
    file_error: Option<String>,
}

#[tauri::command]
pub fn list_projects(app: tauri::AppHandle) -> Result<Vec<ProjectMeta>, String> {
    list_in(&root(&app)?)
}

#[tauri::command]
pub fn create_project(
    name: String,
    output: String,
    app: tauri::AppHandle,
) -> Result<ProjectMeta, String> {
    if name.trim().is_empty() {
        return Err("Escribe un nombre para el proyecto.".to_string());
    }
    create_in(
        &root(&app)?,
        &new_id(),
        &name,
        &output,
        super::app_seed(&app),
    )
}

#[tauri::command]
pub fn delete_project(
    id: String,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    delete_in(&root(&app)?, &id)?;
    let open = state.project.lock().unwrap().take();
    if open.is_some_and(|project| project.id == id) {
        state.anla_subterranea.reset();
    }
    Ok(())
}

#[tauri::command]
pub async fn open_project(
    id: String,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<OpenResult, String> {
    let _adding = state.anla_subterranea.adding.lock().await;
    let dir = dir_for(&root(&app)?, &id)?;
    let project = read_meta(&dir)?;
    let paths = report_paths(&dir)?;
    let (file, file_error) = match read_file(&dir, super::app_seed(&app)) {
        Ok(file) => (file, None),
        Err(message) => (ProjectFile::default(), Some(message)),
    };
    state.anla_subterranea.reset();
    let cache_dir = dir.clone();
    let parsed = tauri::async_runtime::spawn_blocking(move || {
        anla_subterranea::parse_reports_cached(&cache_dir, paths, anla_subterranea::parse_one)
    })
    .await
    .map_err(|e| format!("No se pudieron leer los informes: {e}"))?;
    let (reports, errors) = state.anla_subterranea.apply(parsed);
    *state.project.lock().unwrap() = Some(project.clone());
    Ok(OpenResult {
        project,
        file,
        reports,
        errors,
        file_error,
    })
}

#[tauri::command]
pub fn close_project(state: State<'_, AppState>) {
    state.project.lock().unwrap().take();
    state.anla_subterranea.reset();
}

#[tauri::command]
pub fn load_project(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<ProjectFile, String> {
    let project = current(&state)?;
    let dir = dir_for(&root(&app)?, &project.id)?;
    read_file(&dir, super::app_seed(&app))
}

#[tauri::command]
pub fn save_project(
    file: ProjectFile,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let project = current(&state)?;
    let dir = dir_for(&root(&app)?, &project.id)?;
    save_file(&dir, &file)?;
    touch(&dir)
}

/// Folder the export starts in: the one saved with the project.
#[tauri::command]
pub fn default_export_dir(state: State<'_, AppState>) -> Result<String, String> {
    Ok(current(&state)?.output)
}

#[tauri::command]
pub fn set_project_output(
    output: String,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<ProjectMeta, String> {
    let mut open = state.project.lock().unwrap();
    let project = open
        .as_mut()
        .ok_or_else(|| "No hay un proyecto abierto".to_string())?;
    project.output = output.trim().to_string();
    project.updated = now();
    let dir = dir_for(&root(&app)?, &project.id)?;
    write_meta(&dir, project)?;
    Ok(project.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static NEXT: AtomicU32 = AtomicU32::new(0);

    fn scratch_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "consucaribe-annual-projects-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn project_file(value: &str) -> ProjectFile {
        serde_json::from_str(&format!(
            r#"{{ "common": {{ "expediente": "{value}" }}, "sections": {{}} }}"#
        ))
        .unwrap()
    }

    fn seed_file() -> Option<ProjectFile> {
        Some(
            serde_json::from_str(
                r#"{
                    "common": {
                        "expediente": "100000",
                        "operador": "OPERADOR",
                        "proyecto": "PROYECTO",
                        "num_act_ad": "11",
                        "fec_act_ad": "2020-01-01",
                        "art_act_ad": "2",
                        "depto": "05",
                        "municipio": "05001",
                        "car": "1001"
                    },
                    "sections": { "anla-subterranea": {
                        "laborat": "LABORATORIO",
                        "cod_lab": "001",
                        "tipo_punto": "7002",
                        "t_muest": "110501",
                        "fc_mon_sub": "90100"
                    } }
                }"#,
            )
            .unwrap(),
        )
    }

    #[test]
    fn creates_lists_and_deletes() {
        let base = scratch_dir();
        let root = base.join("projects");
        let one = create_in(&root, "uno", "Informe 2025", "/tmp/salida-2025", None).unwrap();
        let two = create_in(&root, "dos", "Informe 2026", "/tmp/salida-2026", None).unwrap();

        let list = list_in(&root).unwrap();
        assert_eq!(list.len(), 2);
        assert!(list
            .iter()
            .any(|p| p.id == one.id && p.name == "Informe 2025" && p.output == "/tmp/salida-2025"));
        assert!(list.iter().any(|p| p.id == two.id));

        delete_in(&root, &two.id).unwrap();
        assert_eq!(list_in(&root).unwrap().len(), 1);
        assert!(delete_in(&root, &two.id).is_err());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn deleting_removes_the_project_folder() {
        let base = scratch_dir();
        let root = base.join("projects");
        let meta = create_in(&root, "uno", "Informe 2026", "/tmp/salida", None).unwrap();
        let dir = root.join(&meta.id);
        fs::create_dir_all(informes_dir(&dir)).unwrap();
        fs::write(informes_dir(&dir).join("informe.pdf"), b"pdf").unwrap();

        delete_in(&root, &meta.id).unwrap();
        assert!(!dir.exists());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn sanitises_names_for_a_folder() {
        assert_eq!(sanitise("Informe anual 2026"), "Informe anual 2026");
        assert_eq!(
            sanitise("  2026 / primer semestre "),
            "2026 - primer semestre"
        );
        assert_eq!(sanitise("a:b*c?\"d<e>f|g\\h"), "a-b-c-d-e-f-g-h");
        assert_eq!(sanitise("2026\n2025"), "2026-2025");
        assert_eq!(sanitise("..."), "Informe anual");
        assert_eq!(sanitise("   "), "Informe anual");
        assert_eq!(
            default_output_in(Path::new("/home/jando/Documentos"), "Informe 2026/1"),
            PathBuf::from("/home/jando/Documentos/Consucaribe/Informe 2026-1")
        );
    }

    #[test]
    fn ids_are_unique() {
        let mut ids = std::collections::HashSet::new();
        for _ in 0..100 {
            assert!(ids.insert(new_id()));
        }
    }

    #[test]
    fn copying_a_report_replaces_the_same_name() {
        let base = scratch_dir();
        let root = base.join("projects");
        let meta = create_in(&root, "uno", "Informe 2026", "/tmp/salida", None).unwrap();
        let dir = root.join(&meta.id);
        let first = base.join("primero");
        let second = base.join("segundo");
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        fs::write(first.join("informe.pdf"), b"primero").unwrap();
        fs::write(second.join("informe.pdf"), b"segundo").unwrap();

        copy_reports(&dir, &[first.join("informe.pdf")]).unwrap();
        copy_reports(&dir, &[second.join("informe.pdf")]).unwrap();

        let copies = report_paths(&dir).unwrap();
        assert_eq!(copies.len(), 1);
        assert_eq!(fs::read(&copies[0]).unwrap(), b"segundo");

        clear_reports(&dir).unwrap();
        assert!(report_paths(&dir).unwrap().is_empty());

        let _ = fs::remove_dir_all(&base);
    }

    fn stored_project(dir: &Path) -> ProjectFile {
        serde_json::from_str(&fs::read_to_string(file_path(dir)).unwrap()).unwrap()
    }

    #[test]
    fn a_new_project_starts_with_the_seed() {
        let base = scratch_dir();
        let root = base.join("projects");
        let one = create_in(&root, "uno", "Informe 2026", "/tmp/salida", seed_file()).unwrap();
        let two = create_in(&root, "dos", "Informe 2025", "/tmp/salida", None).unwrap();

        let stored = stored_project(&root.join(&one.id));
        assert_eq!(stored.common["expediente"], "100000");
        assert_eq!(stored.common["num_act_ad"], "11");
        assert!(stored.sections["anla-subterranea"].get("num_act_ad").is_none());

        let other = read_file(&root.join(&two.id), None).unwrap();
        assert!(other.common.get("expediente").is_none());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn saving_and_loading_is_per_project() {
        let base = scratch_dir();
        let root = base.join("projects");
        let one = create_in(&root, "uno", "Informe 2025", "/tmp/salida", None).unwrap();
        let two = create_in(&root, "dos", "Informe 2026", "/tmp/salida", None).unwrap();
        let one_dir = root.join(&one.id);
        let two_dir = root.join(&two.id);

        save_file(&one_dir, &project_file("111")).unwrap();
        save_file(&two_dir, &project_file("222")).unwrap();

        assert_eq!(
            read_file(&one_dir, None).unwrap().common["expediente"],
            "111"
        );
        assert_eq!(
            read_file(&two_dir, None).unwrap().common["expediente"],
            "222"
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn opening_fills_only_the_empty_values_from_the_seed() {
        let base = scratch_dir();
        let root = base.join("projects");
        let meta = create_in(&root, "uno", "Informe 2026", "/tmp/salida", None).unwrap();
        let dir = root.join(&meta.id);
        save_file(&dir, &project_file("777")).unwrap();

        let opened = read_file(&dir, seed_file()).unwrap();
        assert_eq!(opened.common["expediente"], "777");
        assert_eq!(opened.common["operador"], "OPERADOR");
        assert_eq!(opened.common["num_act_ad"], "11");
        assert!(opened.sections["anla-subterranea"].get("num_act_ad").is_none());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn opening_an_old_layout_project_migrates_it() {
        let base = scratch_dir();
        let root = base.join("projects");
        let meta = create_in(&root, "uno", "Informe 2026", "/tmp/salida", None).unwrap();
        let dir = root.join(&meta.id);
        fs::write(
            file_path(&dir),
            r#"{
                "common": { "laborat": "LAB", "cod_lab": "007" },
                "sections": { "anla-subterranea": { "num_act_ad": "49", "car": "1029" } }
            }"#,
        )
        .unwrap();

        let opened = read_file(&dir, None).unwrap();
        assert_eq!(opened.common["num_act_ad"], "49");
        assert_eq!(opened.common["car"], "1029");
        assert!(opened.common.get("laborat").is_none());
        assert_eq!(opened.sections["anla-subterranea"]["laborat"], "LAB");
        assert_eq!(opened.sections["anla-subterranea"]["cod_lab"], "007");
        assert!(opened.sections["anla-subterranea"].get("num_act_ad").is_none());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_new_seed_project_has_every_required_field_filled() {
        let base = scratch_dir();
        let root = base.join("projects");
        let meta = create_in(&root, "uno", "Informe 2026", "/tmp/salida", seed_file()).unwrap();
        let stored = stored_project(&root.join(&meta.id));
        for key in [
            "expediente",
            "operador",
            "proyecto",
            "num_act_ad",
            "fec_act_ad",
            "art_act_ad",
            "depto",
            "municipio",
            "car",
        ] {
            let value = stored.common.get(key).and_then(|v| v.as_str()).unwrap_or("");
            assert!(!value.trim().is_empty(), "common.{key} está vacío");
        }
        let section = &stored.sections["anla-subterranea"];
        for key in ["laborat", "cod_lab", "t_muest", "tipo_punto"] {
            let value = section.get(key).and_then(|v| v.as_str()).unwrap_or("");
            assert!(!value.trim().is_empty(), "section.{key} está vacío");
        }
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_report_that_cannot_be_copied_does_not_stop_the_others() {
        let dir = std::env::temp_dir().join(format!("anual-copia-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let good = dir.join("bueno.pdf");
        fs::write(&good, "x").unwrap();
        let gone = dir.join("borrado.pdf");
        let project = dir.join("proyecto");
        let (copies, failed) = copy_reports(&project, &[gone.clone(), good]).unwrap();
        assert_eq!(copies.len(), 1);
        assert_eq!(failed[0].0, gone);
        assert_eq!(fs::read_dir(informes_dir(&project)).unwrap().count(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }
}
