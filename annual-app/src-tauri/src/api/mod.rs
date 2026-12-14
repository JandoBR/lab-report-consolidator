pub mod anla_subterranea;
pub mod projects;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tauri::Manager;

/// Section id in `proyecto.json`; mirrors `SECTIONS` in the frontend.
pub const ANLA_SUBTERRANEA: &str = "anla-subterranea";

const COMMON_KEYS: [&str; 5] = ["expediente", "operador", "proyecto", "laborat", "cod_lab"];

#[derive(Default)]
pub struct AppState {
    pub anla_subterranea: anla_subterranea::AnlaSubterraneaState,
    pub project: std::sync::Mutex<Option<projects::ProjectMeta>>,
}

/// `{ common: {...}, sections: { "<id>": {...} } }`.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectFile {
    pub common: Map<String, Value>,
    pub sections: BTreeMap<String, Map<String, Value>>,
}

/// `<dir>` if it holds at least one `.pdf` among its direct children.
fn folder_with_pdfs(dir: &Path) -> Vec<String> {
    let has_pdf = std::fs::read_dir(dir)
        .map(|entries| {
            entries.flatten().any(|entry| {
                entry.path().is_file()
                    && entry
                        .file_name()
                        .to_string_lossy()
                        .to_lowercase()
                        .ends_with(".pdf")
            })
        })
        .unwrap_or(false);
    if has_pdf {
        vec![dir.to_string_lossy().into_owned()]
    } else {
        Vec::new()
    }
}

/// Folder the launch script fills with PDFs, so they load without a dialog.
#[tauri::command]
pub fn startup_folder(app: tauri::AppHandle) -> Vec<String> {
    app.path()
        .app_data_dir()
        .map(|dir| folder_with_pdfs(&dir.join("informes")))
        .unwrap_or_default()
}

/// Folder holding `path`; the current folder when it has none.
fn folder_of(path: &Path) -> PathBuf {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn launch(path: &str) -> Result<(), String> {
    if !Path::new(path).is_file() {
        return Err("El archivo ya no está disponible.".to_string());
    }

    #[cfg(target_os = "windows")]
    let spawned = std::process::Command::new("cmd")
        .args(["/C", "start", "", path])
        .spawn();

    #[cfg(target_os = "macos")]
    let spawned = std::process::Command::new("open").arg(path).spawn();

    #[cfg(all(unix, not(target_os = "macos")))]
    // On NixOS the xdg-open portal sometimes does not launch the default app;
    // the app is not sandboxed, so open directly and fall back to `gio`.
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

/// Opens an exported file with its default application.
#[tauri::command]
pub fn open_path(path: String) -> Result<(), String> {
    launch(&path)
}

/// Opens the folder holding an exported file.
#[tauri::command]
pub fn reveal_path(path: String) -> Result<(), String> {
    let file = PathBuf::from(&path);
    if !file.exists() {
        return Err("El archivo ya no está disponible.".to_string());
    }
    let dir = folder_of(&file).to_string_lossy().into_owned();

    #[cfg(target_os = "windows")]
    let spawned = std::process::Command::new("explorer").arg(&dir).spawn();

    #[cfg(target_os = "macos")]
    let spawned = std::process::Command::new("open").arg(&dir).spawn();

    #[cfg(all(unix, not(target_os = "macos")))]
    let spawned = std::process::Command::new("xdg-open")
        .arg(&dir)
        .env_remove("NIXOS_XDG_OPEN_USE_PORTAL")
        .spawn()
        .or_else(|_| {
            std::process::Command::new("gio")
                .args(["open", &dir])
                .spawn()
        });

    spawned
        .map(|_| ())
        .map_err(|e| format!("No se pudo abrir la carpeta: {e}"))
}

/// Accepts the old flat `proyecto.json` and splits it into common and section data.
fn migrate(value: Value) -> Result<ProjectFile, String> {
    if value.get("common").is_some() || value.get("sections").is_some() {
        return serde_json::from_value(value)
            .map_err(|e| format!("El archivo del proyecto no tiene el formato esperado: {e}."));
    }
    let Value::Object(mut flat) = value else {
        return Err("El archivo del proyecto no tiene el formato esperado.".into());
    };
    let mut common = Map::new();
    for key in COMMON_KEYS {
        if let Some(field) = flat.remove(key) {
            common.insert(key.to_string(), field);
        }
    }
    let mut sections = BTreeMap::new();
    if !flat.is_empty() {
        sections.insert(ANLA_SUBTERRANEA.to_string(), flat);
    }
    Ok(ProjectFile { common, sections })
}

/// Keeps a copy of an unreadable `proyecto.json` next to it and describes where
/// it went, so the message the frontend shows can point at it.
fn backup(path: &Path) -> String {
    let bak = path.with_extension("json.bak");
    match std::fs::copy(path, &bak) {
        Ok(_) => format!("Se guardó una copia en {}.", bak.display()),
        Err(e) => format!("No se pudo guardar una copia en {}: {e}.", bak.display()),
    }
}

/// Name of the optional file holding the values the project always starts with.
const SEED_NAME: &str = "proyecto.seed.json";

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.trim().is_empty(),
        _ => false,
    }
}

/// Fills keys the stored object lacks or holds empty; never replaces a value.
fn fill_fields(seed: &Map<String, Value>, stored: &mut Map<String, Value>) {
    for (key, value) in seed {
        if key == "points" {
            fill_points(value, stored.entry(key).or_insert(Value::Null));
            continue;
        }
        let fill = match stored.get(key) {
            Some(current) => is_empty(current),
            None => true,
        };
        if fill {
            stored.insert(key.clone(), value.clone());
        }
    }
}

/// Adds the points the stored section lacks and fills, per point and per field,
/// only the values that are missing or empty.
fn fill_points(seed: &Value, stored: &mut Value) {
    let Value::Object(seed_points) = seed else {
        return;
    };
    if !stored.is_object() {
        if is_empty(stored) {
            *stored = seed.clone();
        }
        return;
    }
    let Value::Object(stored_points) = stored else {
        return;
    };
    for (id, seed_point) in seed_points {
        match stored_points.get_mut(id) {
            None => {
                stored_points.insert(id.clone(), seed_point.clone());
            }
            Some(Value::Object(stored_fields)) => {
                let Value::Object(seed_fields) = seed_point else {
                    continue;
                };
                fill_fields(seed_fields, stored_fields);
            }
            Some(_) => {}
        }
    }
}

fn fill_from_seed(mut project: ProjectFile, seed: ProjectFile) -> ProjectFile {
    fill_fields(&seed.common, &mut project.common);
    for (id, fields) in seed.sections {
        fill_fields(&fields, project.sections.entry(id).or_default());
    }
    project
}

/// Reads a seed file. Missing is normal; unreadable or invalid only warns, the
/// app still works.
fn read_seed_file(path: &Path) -> Option<ProjectFile> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            eprintln!(
                "Aviso: no se pudo leer {}: {e}. Se ignoran los valores iniciales.",
                path.display()
            );
            return None;
        }
    };
    match serde_json::from_str::<ProjectFile>(&text) {
        Ok(seed) => Some(seed),
        Err(e) => {
            eprintln!(
                "Aviso: {} no es JSON válido: {e}. Se ignoran los valores iniciales.",
                path.display()
            );
            None
        }
    }
}

/// First readable seed: the manual override in the app data dir, then the one
/// shipped as a resource by the installer.
fn read_seed(dirs: &[PathBuf]) -> Option<ProjectFile> {
    dirs.iter()
        .find_map(|dir| read_seed_file(&dir.join(SEED_NAME)))
}

/// Seed of this installation, if there is one.
pub(super) fn app_seed(app: &tauri::AppHandle) -> Option<ProjectFile> {
    let dirs: Vec<PathBuf> = [
        app.path().app_data_dir().ok(),
        app.path().resource_dir().ok(),
    ]
    .into_iter()
    .flatten()
    .collect();
    read_seed(&dirs)
}

fn load_file(path: &Path, seed: Option<ProjectFile>) -> Result<ProjectFile, String> {
    let seed = seed.unwrap_or_default();
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(fill_from_seed(ProjectFile::default(), seed))
        }
        Err(e) => {
            return Err(format!(
                "No se pudo leer {}: {e}. {}",
                path.display(),
                backup(path)
            ))
        }
    };
    let value = match serde_json::from_str::<Value>(&text) {
        Ok(value) => value,
        Err(e) => {
            return Err(format!(
                "{} no es JSON válido: {e}. {}",
                path.display(),
                backup(path)
            ))
        }
    };
    let project = migrate(value).map_err(|e| format!("{e} {}", backup(path)))?;
    Ok(fill_from_seed(project, seed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static NEXT: AtomicU32 = AtomicU32::new(0);

    fn scratch_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "consucaribe-annual-api-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn missing_folder_is_skipped() {
        let dir = scratch_dir().join("informes");
        assert!(folder_with_pdfs(&dir).is_empty());
    }

    #[test]
    fn folder_without_pdf_is_skipped() {
        let dir = scratch_dir();
        std::fs::write(dir.join("notas.txt"), "").unwrap();
        std::fs::create_dir(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub").join("informe.pdf"), "").unwrap();
        assert!(folder_with_pdfs(&dir).is_empty());
    }

    #[test]
    fn folder_with_pdf_is_returned() {
        let dir = scratch_dir();
        std::fs::write(dir.join("INFORME.PDF"), "").unwrap();
        assert_eq!(
            folder_with_pdfs(&dir),
            vec![dir.to_string_lossy().into_owned()]
        );
    }

    #[test]
    fn folder_of_uses_the_parent() {
        assert_eq!(
            folder_of(Path::new("/tmp/salida/LEAME.txt")),
            PathBuf::from("/tmp/salida")
        );
        assert_eq!(folder_of(Path::new("LEAME.txt")), PathBuf::from("."));
    }

    fn seed_project() -> ProjectFile {
        let seed = r#"{
            "common": { "expediente": "100000", "operador": "OPERADOR", "proyecto": "PROYECTO" },
            "sections": { "anla-subterranea": { "num_act_ad": "49", "t_muest": "110501" } }
        }"#;
        serde_json::from_str(seed).unwrap()
    }

    #[test]
    fn seed_fills_empty_values() {
        let stored: ProjectFile = serde_json::from_str(
            r#"{
                "common": { "expediente": "", "cod_lab": "007" },
                "sections": { "anla-subterranea": { "num_act_ad": "  ", "car": "1029" } }
            }"#,
        )
        .unwrap();
        let merged = fill_from_seed(stored, seed_project());
        assert_eq!(merged.common["expediente"], "100000");
        assert_eq!(merged.common["operador"], "OPERADOR");
        assert_eq!(merged.common["cod_lab"], "007");
        let section = &merged.sections[ANLA_SUBTERRANEA];
        assert_eq!(section["num_act_ad"], "49");
        assert_eq!(section["t_muest"], "110501");
        assert_eq!(section["car"], "1029");
        assert_eq!(merged.sections["anla-subterranea"].len(), 3);
    }

    #[test]
    fn seed_keeps_stored_values() {
        let stored: ProjectFile = serde_json::from_str(
            r#"{
                "common": { "expediente": "999", "laborat": "OTRO" },
                "sections": { "anla-subterranea": { "num_act_ad": "77", "car": "1029" } }
            }"#,
        )
        .unwrap();
        let merged = fill_from_seed(stored, seed_project());
        assert_eq!(merged.common["expediente"], "999");
        assert_eq!(merged.common["laborat"], "OTRO");
        assert_eq!(merged.common["operador"], "OPERADOR");
        assert_eq!(merged.sections[ANLA_SUBTERRANEA]["num_act_ad"], "77");
        assert_eq!(merged.sections[ANLA_SUBTERRANEA]["car"], "1029");
    }

    #[test]
    fn seed_keeps_unknown_keys_and_stored_points() {
        let stored: ProjectFile = serde_json::from_str(
            r#"{
                "common": { "extra": "guardado" },
                "sections": { "anla-subterranea": {
                    "vereda": "",
                    "points": { "Pozo 1": { "nombre": "Pozo 1", "cota": "5" } }
                } }
            }"#,
        )
        .unwrap();
        let seed: ProjectFile = serde_json::from_str(
            r#"{
                "common": { "extra": "semilla" },
                "sections": { "anla-subterranea": {
                    "vereda": "SEMILLA",
                    "points": { "Pozo 1": { "id_punto_m": "P1", "nombre": "OTRO" } }
                } }
            }"#,
        )
        .unwrap();
        let merged = fill_from_seed(stored, seed);
        assert_eq!(merged.common["extra"], "guardado");
        assert_eq!(merged.sections[ANLA_SUBTERRANEA]["vereda"], "SEMILLA");
        let point = &merged.sections[ANLA_SUBTERRANEA]["points"]["Pozo 1"];
        assert_eq!(point["nombre"], "Pozo 1");
        assert_eq!(point["cota"], "5");
        assert_eq!(point["id_punto_m"], "P1");
    }

    #[test]
    fn seed_adds_missing_points() {
        let stored: ProjectFile = serde_json::from_str(
            r#"{
                "common": {},
                "sections": { "anla-subterranea": {
                    "points": { "Pozo 1": { "id_punto_m": "XX", "nombre": "Pozo 1" } }
                } }
            }"#,
        )
        .unwrap();
        let seed: ProjectFile = serde_json::from_str(
            r#"{
                "common": {},
                "sections": { "anla-subterranea": {
                    "points": {
                        "Pozo 1": { "id_punto_m": "P1", "nombre": "Pozo 1" },
                        "Pozo 2 Norte": { "id_punto_m": "P2N", "nombre": "Pozo 2 Norte" }
                    }
                } }
            }"#,
        )
        .unwrap();
        let merged = fill_from_seed(stored, seed);
        let points = &merged.sections[ANLA_SUBTERRANEA]["points"];
        assert_eq!(points.as_object().unwrap().len(), 2);
        assert_eq!(points["Pozo 1"]["id_punto_m"], "XX");
        assert_eq!(points["Pozo 2 Norte"]["id_punto_m"], "P2N");
        assert_eq!(points["Pozo 2 Norte"]["nombre"], "Pozo 2 Norte");
        assert_eq!(points["Pozo 2 Norte"].as_object().unwrap().len(), 2);
    }

    #[test]
    fn seed_fills_empty_point_fields() {
        let stored: ProjectFile = serde_json::from_str(
            r#"{
                "common": {},
                "sections": { "anla-subterranea": {
                    "points": { "Pozo 13": {
                        "id_punto_m": "",
                        "nombre": "Pozo 13",
                        "vereda": "LA PLAYA"
                    } }
                } }
            }"#,
        )
        .unwrap();
        let seed: ProjectFile = serde_json::from_str(
            r#"{
                "common": {},
                "sections": { "anla-subterranea": {
                    "points": { "Pozo 13": { "id_punto_m": "P13", "nombre": "Pozo 13" } }
                } }
            }"#,
        )
        .unwrap();
        let merged = fill_from_seed(stored, seed);
        let point = &merged.sections[ANLA_SUBTERRANEA]["points"]["Pozo 13"];
        assert_eq!(point["id_punto_m"], "P13");
        assert_eq!(point["vereda"], "LA PLAYA");
    }

    #[test]
    fn seed_keeps_written_point_id() {
        let stored: ProjectFile = serde_json::from_str(
            r#"{
                "common": {},
                "sections": { "anla-subterranea": {
                    "points": { "Pozo 3 Norte": { "id_punto_m": "P3-NORTE" } }
                } }
            }"#,
        )
        .unwrap();
        let seed: ProjectFile = serde_json::from_str(
            r#"{
                "common": {},
                "sections": { "anla-subterranea": {
                    "points": { "Pozo 3 Norte": { "id_punto_m": "P3N", "nombre": "Pozo 3 Norte" } }
                } }
            }"#,
        )
        .unwrap();
        let merged = fill_from_seed(stored, seed);
        let point = &merged.sections[ANLA_SUBTERRANEA]["points"]["Pozo 3 Norte"];
        assert_eq!(point["id_punto_m"], "P3-NORTE");
        assert_eq!(point["nombre"], "Pozo 3 Norte");
    }

    #[test]
    fn seed_lookup_prefers_app_data_and_falls_back_to_the_resource() {
        let base = scratch_dir();
        let app_data = base.join("app-data");
        let resource = base.join("resource");
        std::fs::create_dir_all(&app_data).unwrap();
        std::fs::create_dir_all(&resource).unwrap();
        let dirs = [app_data.clone(), resource.clone()];

        assert!(read_seed(&dirs).is_none());

        std::fs::write(
            resource.join(SEED_NAME),
            r#"{"common":{"expediente":"recurso"},"sections":{}}"#,
        )
        .unwrap();
        let seed = read_seed(&dirs).unwrap();
        assert_eq!(seed.common["expediente"], "recurso");

        std::fs::write(
            app_data.join(SEED_NAME),
            r#"{"common":{"expediente":"app"},"sections":{}}"#,
        )
        .unwrap();
        let seed = read_seed(&dirs).unwrap();
        assert_eq!(seed.common["expediente"], "app");

        std::fs::write(app_data.join(SEED_NAME), "{ esto no es json").unwrap();
        let seed = read_seed(&dirs).unwrap();
        assert_eq!(seed.common["expediente"], "recurso");
    }

    #[test]
    fn missing_project_file_uses_seed() {
        let dir = scratch_dir();
        let project = dir.join("proyecto.json");
        std::fs::write(
            dir.join(SEED_NAME),
            r#"{
                "common": { "expediente": "100000" },
                "sections": { "anla-subterranea": { "num_act_ad": "49" } }
            }"#,
        )
        .unwrap();
        let loaded = load_file(&project, read_seed(&[dir])).unwrap();
        assert_eq!(loaded.common["expediente"], "100000");
        assert_eq!(loaded.sections[ANLA_SUBTERRANEA]["num_act_ad"], "49");
    }

    #[test]
    fn missing_seed_file_is_ignored() {
        let dir = scratch_dir();
        let project = dir.join("proyecto.json");
        std::fs::write(&project, r#"{"common":{"expediente":"1"},"sections":{}}"#).unwrap();
        let loaded = load_file(&project, read_seed(&[dir])).unwrap();
        assert_eq!(loaded.common.len(), 1);
        assert_eq!(loaded.common["expediente"], "1");
        assert!(loaded.sections.is_empty());
    }

    #[test]
    fn malformed_seed_file_is_ignored() {
        let dir = scratch_dir();
        let project = dir.join("proyecto.json");
        std::fs::write(&project, r#"{"common":{"expediente":""},"sections":{}}"#).unwrap();
        std::fs::write(dir.join(SEED_NAME), "{ esto no es json").unwrap();
        assert!(read_seed(std::slice::from_ref(&dir)).is_none());
        let loaded = load_file(&project, read_seed(std::slice::from_ref(&dir))).unwrap();
        assert_eq!(loaded.common["expediente"], "");

        std::fs::write(dir.join(SEED_NAME), "[]").unwrap();
        let loaded = load_file(&project, read_seed(&[dir])).unwrap();
        assert_eq!(loaded.common["expediente"], "");
    }

    #[test]
    fn old_flat_file_still_migrates_and_takes_seed() {
        let dir = scratch_dir();
        let project = dir.join("proyecto.json");
        std::fs::write(
            &project,
            r#"{"expediente":"1","cod_lab":"007","car":"0636","num_act_ad":""}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join(SEED_NAME),
            r#"{
                "common": { "expediente": "100000", "operador": "OPERADOR" },
                "sections": { "anla-subterranea": { "num_act_ad": "49" } }
            }"#,
        )
        .unwrap();
        let loaded = load_file(&project, read_seed(&[dir])).unwrap();
        assert_eq!(loaded.common["expediente"], "1");
        assert_eq!(loaded.common["cod_lab"], "007");
        assert_eq!(loaded.common["operador"], "OPERADOR");
        assert_eq!(loaded.sections[ANLA_SUBTERRANEA]["car"], "0636");
        assert_eq!(loaded.sections[ANLA_SUBTERRANEA]["num_act_ad"], "49");
    }
}
