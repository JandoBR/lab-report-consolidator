pub mod anla_subterranea;
pub mod export;
pub mod plan_manejo;
pub mod projects;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tauri::Manager;

/// Section id in `proyecto.json`; the frontend uses the same one.
pub const ANLA_SUBTERRANEA: &str = "anla-subterranea";

const COMMON_KEYS: [&str; 10] = [
    "expediente",
    "operador",
    "proyecto",
    "num_act_ad",
    "fec_act_ad",
    "art_act_ad",
    "depto",
    "municipio",
    "vereda",
    "car",
];

const SECTION_MOVED_TO_COMMON: [&str; 7] = [
    "num_act_ad",
    "fec_act_ad",
    "art_act_ad",
    "depto",
    "municipio",
    "car",
    "vereda",
];

const COMMON_MOVED_TO_SECTION: [&str; 2] = ["laborat", "cod_lab"];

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
        Value::Array(items) => items.is_empty(),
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

fn fill_from_seed(project: ProjectFile, seed: ProjectFile) -> ProjectFile {
    let mut project = normalize_layout(project);
    let seed = normalize_layout(seed);
    fill_fields(&seed.common, &mut project.common);
    for (id, fields) in seed.sections {
        fill_fields(&fields, project.sections.entry(id).or_default());
    }
    project
}

/// Moves project/licence fields into `common`, section fields into
/// `anla-subterranea`, and lifts a shared point municipality to `common`.
fn normalize_layout(mut project: ProjectFile) -> ProjectFile {
    if let Some(section) = project.sections.get_mut(ANLA_SUBTERRANEA) {
        for key in SECTION_MOVED_TO_COMMON {
            if let Some(value) = section.remove(key) {
                if project.common.get(key).map_or(true, is_empty) {
                    project.common.insert(key.to_string(), value);
                }
            }
        }
    }
    for key in COMMON_MOVED_TO_SECTION {
        if let Some(value) = project.common.remove(key) {
            let section = project
                .sections
                .entry(ANLA_SUBTERRANEA.to_string())
                .or_default();
            if section.get(key).map_or(true, is_empty) {
                section.insert(key.to_string(), value);
            }
        }
    }
    lift_shared_municipio(&mut project);
    migrate_point_acts(&mut project);
    project
}

fn text_field(map: &Map<String, Value>, key: &str) -> String {
    map.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string()
}

fn clear_point_acts(point: &mut Map<String, Value>) {
    for key in ["num_act_ad", "fec_act_ad", "art_act_ad"] {
        point.insert(key.to_string(), Value::String(String::new()));
    }
}

fn upsert_other_act(common: &mut Map<String, Value>, num: &str, fec: &str, art: &str) -> bool {
    let acts = common
        .entry("otros_actos".to_string())
        .or_insert_with(|| Value::Array(Vec::new()));
    if !acts.is_array() {
        *acts = Value::Array(Vec::new());
    }
    let Value::Array(acts) = acts else {
        return false;
    };
    let existing = acts.iter_mut().find_map(|act| {
        let object = act.as_object_mut()?;
        (text_field(object, "num_act_ad") == num).then_some(object)
    });
    if let Some(existing) = existing {
        let current_fec = text_field(existing, "fec_act_ad");
        let current_art = text_field(existing, "art_act_ad");
        let compatible = |current: &str, incoming: &str| {
            current.is_empty() || incoming.is_empty() || current == incoming
        };
        if !compatible(&current_fec, fec) || !compatible(&current_art, art) {
            return false;
        }
        if current_fec.is_empty() && !fec.is_empty() {
            existing.insert("fec_act_ad".to_string(), Value::String(fec.to_string()));
        }
        if current_art.is_empty() && !art.is_empty() {
            existing.insert("art_act_ad".to_string(), Value::String(art.to_string()));
        }
        return true;
    }
    let mut act = Map::new();
    act.insert("num_act_ad".into(), Value::String(num.to_string()));
    act.insert("fec_act_ad".into(), Value::String(fec.to_string()));
    act.insert("art_act_ad".into(), Value::String(art.to_string()));
    acts.push(Value::Object(act));
    true
}

fn migrate_point_acts(project: &mut ProjectFile) {
    let main = [
        text_field(&project.common, "num_act_ad"),
        text_field(&project.common, "fec_act_ad"),
        text_field(&project.common, "art_act_ad"),
    ];
    let ProjectFile { common, sections } = project;
    let Some(points) = sections
        .get_mut(ANLA_SUBTERRANEA)
        .and_then(|section| section.get_mut("points"))
        .and_then(Value::as_object_mut)
    else {
        return;
    };
    for point in points.values_mut() {
        let Some(point) = point.as_object_mut() else {
            continue;
        };
        let num = text_field(point, "num_act_ad");
        let fec = text_field(point, "fec_act_ad");
        let art = text_field(point, "art_act_ad");
        if num.is_empty() && fec.is_empty() && art.is_empty() {
            continue;
        }
        if num.is_empty() {
            continue;
        }
        if num == main[0] && fec == main[1] && art == main[2] {
            point.insert("acto".to_string(), Value::String(String::new()));
            clear_point_acts(point);
        } else if upsert_other_act(common, &num, &fec, &art) {
            point.insert("acto".to_string(), Value::String(num));
            clear_point_acts(point);
        } else {
            point.insert("acto".to_string(), Value::String(String::new()));
        }
    }
}

fn lift_shared_municipio(project: &mut ProjectFile) {
    let common_empty = project.common.get("municipio").map_or(true, is_empty);
    let mut common_value = project
        .common
        .get("municipio")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let mut shared: Option<String> = None;
    let mut distinct = false;
    if let Some(points) = project
        .sections
        .get(ANLA_SUBTERRANEA)
        .and_then(|section| section.get("points"))
        .and_then(Value::as_object)
    {
        for point in points.values() {
            let Some(point) = point.as_object() else {
                continue;
            };
            match point.get("municipio") {
                None | Some(Value::Null) => continue,
                Some(Value::String(text)) => {
                    let value = text.trim();
                    if value.is_empty() {
                        continue;
                    }
                    match &shared {
                        None => shared = Some(value.to_string()),
                        Some(current) if current == value => {}
                        Some(_) => {
                            distinct = true;
                            break;
                        }
                    }
                }
                Some(_) => {
                    distinct = true;
                    break;
                }
            }
        }
    }
    if common_empty && !distinct {
        if let Some(municipio) = shared {
            project
                .common
                .insert("municipio".to_string(), Value::String(municipio.clone()));
            common_value = Some(municipio);
        }
    }
    let Some(points) = project
        .sections
        .get_mut(ANLA_SUBTERRANEA)
        .and_then(|section| section.get_mut("points"))
        .and_then(Value::as_object_mut)
    else {
        return;
    };
    for point in points.values_mut() {
        let Some(point) = point.as_object_mut() else {
            continue;
        };
        let Some(value) = point
            .get("municipio")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
        else {
            continue;
        };
        if common_value.as_deref() == Some(value) {
            point.insert("municipio".to_string(), Value::String(String::new()));
        }
    }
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
        Ok(seed) => Some(normalize_layout(seed)),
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
            "common": {
                "expediente": "100000",
                "operador": "OPERADOR",
                "proyecto": "PROYECTO",
                "num_act_ad": "49"
            },
            "sections": { "anla-subterranea": { "t_muest": "110501" } }
        }"#;
        serde_json::from_str(seed).unwrap()
    }

    #[test]
    fn seed_fills_empty_values() {
        let stored: ProjectFile = serde_json::from_str(
            r#"{
                "common": { "expediente": "", "car": "1029" },
                "sections": { "anla-subterranea": { "num_act_ad": "  ", "cod_lab": "007" } }
            }"#,
        )
        .unwrap();
        let merged = fill_from_seed(stored, seed_project());
        assert_eq!(merged.common["expediente"], "100000");
        assert_eq!(merged.common["operador"], "OPERADOR");
        assert_eq!(merged.common["num_act_ad"], "49");
        assert_eq!(merged.common["car"], "1029");
        assert!(merged.common.get("cod_lab").is_none());
        let section = &merged.sections[ANLA_SUBTERRANEA];
        assert_eq!(section["cod_lab"], "007");
        assert_eq!(section["t_muest"], "110501");
        assert!(section.get("num_act_ad").is_none());
        assert!(section.get("car").is_none());
        assert_eq!(section.len(), 2);
    }

    #[test]
    fn seed_keeps_stored_values() {
        let stored: ProjectFile = serde_json::from_str(
            r#"{
                "common": { "expediente": "999", "num_act_ad": "77", "car": "1029" },
                "sections": { "anla-subterranea": { "laborat": "OTRO" } }
            }"#,
        )
        .unwrap();
        let merged = fill_from_seed(stored, seed_project());
        assert_eq!(merged.common["expediente"], "999");
        assert_eq!(merged.common["num_act_ad"], "77");
        assert_eq!(merged.common["car"], "1029");
        assert_eq!(merged.common["operador"], "OPERADOR");
        assert_eq!(merged.common["proyecto"], "PROYECTO");
        assert!(merged.common.get("laborat").is_none());
        assert_eq!(merged.sections[ANLA_SUBTERRANEA]["laborat"], "OTRO");
        assert_eq!(merged.sections[ANLA_SUBTERRANEA]["t_muest"], "110501");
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
        assert_eq!(merged.common["vereda"], "SEMILLA");
        assert!(merged.sections[ANLA_SUBTERRANEA].get("vereda").is_none());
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
        assert_eq!(loaded.common["num_act_ad"], "49");
        assert!(loaded.sections[ANLA_SUBTERRANEA].get("num_act_ad").is_none());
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
        assert_eq!(loaded.common["operador"], "OPERADOR");
        assert_eq!(loaded.common["car"], "0636");
        assert_eq!(loaded.common["num_act_ad"], "49");
        assert!(loaded.common.get("cod_lab").is_none());
        assert!(loaded.sections[ANLA_SUBTERRANEA].get("car").is_none());
        assert!(loaded.sections[ANLA_SUBTERRANEA]
            .get("num_act_ad")
            .is_none());
        assert_eq!(loaded.sections[ANLA_SUBTERRANEA]["cod_lab"], "007");
    }

    #[test]
    fn section_municipio_moves_to_common_and_different_point_values_are_kept() {
        let file: ProjectFile = serde_json::from_str(
            r#"{
                "common": {},
                "sections": { "anla-subterranea": {
                    "municipio": "08296",
                    "points": {
                        "Pozo 1": { "nombre": "Pozo 1", "municipio": "08001" }
                    }
                } }
            }"#,
        )
        .unwrap();
        let migrated = normalize_layout(file);
        assert_eq!(migrated.common["municipio"], "08296");
        let section = &migrated.sections[ANLA_SUBTERRANEA];
        assert!(section.get("municipio").is_none());
        assert_eq!(section["points"]["Pozo 1"]["municipio"], "08001");
    }

    #[test]
    fn old_layout_file_migrates_to_new_layout() {
        let old: ProjectFile = serde_json::from_str(
            r#"{
                "common": { "expediente": "1", "laborat": "LAB", "cod_lab": "007" },
                "sections": { "anla-subterranea": {
                    "num_act_ad": "49",
                    "fec_act_ad": "2007-02-22",
                    "art_act_ad": "1",
                    "depto": "08",
                    "car": "1029",
                    "vereda": "VEREDA",
                    "tipo_punto": "7002",
                    "t_muest": "110501",
                    "fc_mon_sub": "90100",
                    "points": {
                        "Pozo 1": { "id_punto_m": "P1", "nombre": "Pozo 1", "municipio": "08296" }
                    }
                } }
            }"#,
        )
        .unwrap();
        let new = normalize_layout(old);
        for key in ["expediente", "num_act_ad", "fec_act_ad", "art_act_ad", "depto", "car", "vereda"] {
            assert!(new.common.contains_key(key), "falta common.{key}");
        }
        assert!(new.common.get("laborat").is_none());
        assert!(new.common.get("cod_lab").is_none());
        let section = &new.sections[ANLA_SUBTERRANEA];
        for key in SECTION_MOVED_TO_COMMON {
            assert!(section.get(key).is_none(), "sobra section.{key}");
        }
        assert_eq!(section["laborat"], "LAB");
        assert_eq!(section["cod_lab"], "007");
        assert_eq!(section["tipo_punto"], "7002");
        assert_eq!(section["t_muest"], "110501");
        assert_eq!(section["fc_mon_sub"], "90100");
        assert_eq!(new.common["municipio"], "08296");
        assert_eq!(section["points"]["Pozo 1"]["municipio"], "");
        assert_eq!(section["points"]["Pozo 1"]["id_punto_m"], "P1");
    }

    #[test]
    fn new_layout_file_is_unchanged_by_migration() {
        let file: ProjectFile = serde_json::from_str(
            r#"{
                "common": {
                    "expediente": "1",
                    "operador": "OPERADOR",
                    "proyecto": "PROYECTO",
                    "num_act_ad": "49",
                    "fec_act_ad": "2007-02-22",
                    "art_act_ad": "1",
                    "otros_actos": [
                        {
                            "num_act_ad": "50",
                            "fec_act_ad": "2008-03-01",
                            "art_act_ad": "2"
                        }
                    ],
                    "depto": "08",
                    "municipio": "08296",
                    "vereda": "VEREDA",
                    "car": "1029"
                },
                "sections": { "anla-subterranea": {
                    "laborat": "LAB",
                    "cod_lab": "007",
                    "tipo_punto": "7002",
                    "t_muest": "110501",
                    "fc_mon_sub": "90100",
                    "points": {
                        "Pozo 1": {
                            "id_punto_m": "P1",
                            "nombre": "Pozo 1",
                            "acto": "50"
                        }
                    }
                } }
            }"#,
        )
        .unwrap();
        let before = serde_json::to_value(&file).unwrap();
        let once = serde_json::to_value(normalize_layout(file)).unwrap();
        assert_eq!(before, once);
        let reparsed: ProjectFile = serde_json::from_value(once.clone()).unwrap();
        let twice = serde_json::to_value(normalize_layout(reparsed)).unwrap();
        assert_eq!(once, twice);
    }

    #[test]
    fn point_acts_merge_into_other_acts_by_number() {
        let file: ProjectFile = serde_json::from_str(
            r#"{
                "common": {
                    "num_act_ad": "49",
                    "fec_act_ad": "2007-02-22",
                    "art_act_ad": "1"
                },
                "sections": { "anla-subterranea": { "points": {
                    "Pozo 1": {
                        "nombre": "Pozo 1",
                        "num_act_ad": "816",
                        "fec_act_ad": "2011-05-04",
                        "art_act_ad": "2"
                    },
                    "Pozo 2": { "nombre": "Pozo 2", "num_act_ad": "816" }
                } } }
            }"#,
        )
        .unwrap();
        let migrated = normalize_layout(file);
        let others = migrated.common["otros_actos"].as_array().unwrap();
        assert_eq!(others.len(), 1);
        assert_eq!(others[0]["num_act_ad"], "816");
        assert_eq!(others[0]["fec_act_ad"], "2011-05-04");
        assert_eq!(others[0]["art_act_ad"], "2");
        let points = &migrated.sections[ANLA_SUBTERRANEA]["points"];
        for key in ["Pozo 1", "Pozo 2"] {
            let point = &points[key];
            assert_eq!(point["acto"], "816");
            assert_eq!(point["num_act_ad"], "");
            assert_eq!(point["fec_act_ad"], "");
            assert_eq!(point["art_act_ad"], "");
        }
    }

    #[test]
    fn point_act_equal_to_the_project_act_is_cleared() {
        let file: ProjectFile = serde_json::from_str(
            r#"{
                "common": {
                    "num_act_ad": "49",
                    "fec_act_ad": "2007-02-22",
                    "art_act_ad": "1"
                },
                "sections": { "anla-subterranea": { "points": {
                    "Pozo 1": {
                        "nombre": "Pozo 1",
                        "num_act_ad": "49",
                        "fec_act_ad": "2007-02-22",
                        "art_act_ad": "1"
                    }
                } } }
            }"#,
        )
        .unwrap();
        let migrated = normalize_layout(file);
        assert!(migrated.common.get("otros_actos").is_none());
        let point = &migrated.sections[ANLA_SUBTERRANEA]["points"]["Pozo 1"];
        assert_eq!(point["acto"], "");
        assert_eq!(point["num_act_ad"], "");
        assert_eq!(point["fec_act_ad"], "");
        assert_eq!(point["art_act_ad"], "");
    }

    #[test]
    fn existing_other_act_keeps_its_values_and_fills_empty_fields() {
        let file: ProjectFile = serde_json::from_str(
            r#"{
                "common": {
                    "otros_actos": [
                        {
                            "num_act_ad": "816",
                            "fec_act_ad": "",
                            "art_act_ad": "9"
                        }
                    ]
                },
                "sections": { "anla-subterranea": { "points": {
                    "Pozo 1": {
                        "num_act_ad": "816",
                        "fec_act_ad": "2011-05-04",
                        "art_act_ad": "9"
                    }
                } } }
            }"#,
        )
        .unwrap();
        let migrated = normalize_layout(file);
        let others = migrated.common["otros_actos"].as_array().unwrap();
        assert_eq!(others.len(), 1);
        assert_eq!(others[0]["fec_act_ad"], "2011-05-04");
        assert_eq!(others[0]["art_act_ad"], "9");
        let point = &migrated.sections[ANLA_SUBTERRANEA]["points"]["Pozo 1"];
        assert_eq!(point["acto"], "816");
        assert_eq!(point["num_act_ad"], "");
        assert_eq!(point["fec_act_ad"], "");
        assert_eq!(point["art_act_ad"], "");
    }

    #[test]
    fn conflicting_point_acts_with_the_same_number_are_not_merged_and_export_per_point() {
        let file: ProjectFile = serde_json::from_str(
            r#"{
                "common": {
                    "num_act_ad": "49",
                    "fec_act_ad": "2007-02-22",
                    "art_act_ad": "1"
                },
                "sections": { "anla-subterranea": { "points": {
                    "Pozo 1": {
                        "nombre": "Pozo 1",
                        "num_act_ad": "816",
                        "fec_act_ad": "2011-05-04",
                        "art_act_ad": "2"
                    },
                    "Pozo 2": {
                        "nombre": "Pozo 2",
                        "num_act_ad": "816",
                        "fec_act_ad": "2012-06-05",
                        "art_act_ad": "2"
                    }
                } } }
            }"#,
        )
        .unwrap();
        let migrated = normalize_layout(file);
        let others = migrated.common["otros_actos"].as_array().unwrap();
        assert_eq!(others.len(), 1);
        assert_eq!(others[0]["num_act_ad"], "816");
        assert_eq!(others[0]["fec_act_ad"], "2011-05-04");
        assert_eq!(others[0]["art_act_ad"], "2");
        let points = &migrated.sections[ANLA_SUBTERRANEA]["points"];
        let first = &points["Pozo 1"];
        assert_eq!(first["acto"], "816");
        assert_eq!(first["num_act_ad"], "");
        assert_eq!(first["fec_act_ad"], "");
        assert_eq!(first["art_act_ad"], "");
        let second = &points["Pozo 2"];
        assert_eq!(second["acto"], "");
        assert_eq!(second["num_act_ad"], "816");
        assert_eq!(second["fec_act_ad"], "2012-06-05");
        assert_eq!(second["art_act_ad"], "2");

        let mut info_json = migrated.common.clone();
        if let Some(section) = migrated.sections.get(ANLA_SUBTERRANEA) {
            for (key, value) in section {
                info_json.insert(key.clone(), value.clone());
            }
        }
        let info: consucaribe_anla::ProjectInfo =
            serde_json::from_value(Value::Object(info_json)).unwrap();
        let report = |file: &str, reference: &str, sample: &str| consucaribe_anla::Report {
            file: file.into(),
            client_ref: reference.into(),
            sample_id: sample.into(),
            header: Default::default(),
            results: vec![consucaribe_anla::ResultRow {
                name: "pH".into(),
                unit: "unidades".into(),
                method: String::new(),
                reference: String::new(),
                value: "7".into(),
            }],
            skipped_tables: 0,
            identityless_tables: 0,
            other_samples: Vec::new(),
        };
        let schemas = consucaribe_anla::Schemas::embedded();
        let (tables, issues) = consucaribe_anla::build_tables(
            &[
                report("a.pdf", "Pozo 1", "1"),
                report("b.pdf", "Pozo 2", "2"),
            ],
            &info,
            &schemas,
        );
        assert!(
            !issues
                .iter()
                .any(|i| i.message.starts_with("hay dos actos")),
            "{issues:?}"
        );
        assert_eq!(tables.punto.rows.len(), 2);
        for (name, fec) in [("Pozo 1", "2011-05-04"), ("Pozo 2", "2012-06-05")] {
            let row = tables
                .punto
                .rows
                .iter()
                .find(|row| tables.punto.get(row, "NOMBRE") == name)
                .unwrap_or_else(|| panic!("falta el punto {name}"));
            assert_eq!(tables.punto.get(row, "NUM_ACT_AD"), "816");
            assert_eq!(tables.punto.get(row, "FEC_ACT_AD"), fec);
            assert_eq!(tables.punto.get(row, "ART_ACT_AD"), "2");
        }
    }

    #[test]
    fn point_act_without_number_is_left_untouched() {
        let file: ProjectFile = serde_json::from_str(
            r#"{
                "common": {},
                "sections": { "anla-subterranea": { "points": {
                    "Pozo 1": {
                        "num_act_ad": "",
                        "fec_act_ad": "2011-05-04",
                        "art_act_ad": "2"
                    }
                } } }
            }"#,
        )
        .unwrap();
        let migrated = normalize_layout(file);
        assert!(migrated.common.get("otros_actos").is_none());
        let point = &migrated.sections[ANLA_SUBTERRANEA]["points"]["Pozo 1"];
        assert_eq!(point["fec_act_ad"], "2011-05-04");
        assert_eq!(point["art_act_ad"], "2");
        assert!(point.get("acto").is_none());
    }

    #[test]
    fn point_act_migration_is_idempotent() {
        let file: ProjectFile = serde_json::from_str(
            r#"{
                "common": {
                    "num_act_ad": "49",
                    "fec_act_ad": "2007-02-22",
                    "art_act_ad": "1"
                },
                "sections": { "anla-subterranea": { "points": {
                    "Pozo 1": {
                        "num_act_ad": "49",
                        "fec_act_ad": "2007-02-22",
                        "art_act_ad": "1"
                    },
                    "Pozo 2": {
                        "num_act_ad": "816",
                        "fec_act_ad": "2011-05-04",
                        "art_act_ad": "2"
                    },
                    "Pozo 3": { "num_act_ad": "816" }
                } } }
            }"#,
        )
        .unwrap();
        let once = serde_json::to_value(normalize_layout(file)).unwrap();
        let reparsed: ProjectFile = serde_json::from_value(once.clone()).unwrap();
        let twice = serde_json::to_value(normalize_layout(reparsed)).unwrap();
        assert_eq!(once, twice);
    }

    #[test]
    fn old_shape_seed_merges_other_acts_and_point_acto() {
        let stored: ProjectFile = serde_json::from_str(
            r#"{
                "common": { "expediente": "777" },
                "sections": { "anla-subterranea": { "points": {} } }
            }"#,
        )
        .unwrap();
        let seed: ProjectFile = serde_json::from_str(
            r#"{
                "common": {
                    "expediente": "100000",
                    "num_act_ad": "49",
                    "fec_act_ad": "2007-02-22",
                    "art_act_ad": "1"
                },
                "sections": { "anla-subterranea": { "points": {
                    "Pozo 1": {
                        "nombre": "Pozo 1",
                        "num_act_ad": "816",
                        "fec_act_ad": "2011-05-04",
                        "art_act_ad": "2"
                    }
                } } }
            }"#,
        )
        .unwrap();
        let merged = fill_from_seed(stored, seed);
        assert_eq!(merged.common["expediente"], "777");
        let others = merged.common["otros_actos"].as_array().unwrap();
        assert_eq!(others.len(), 1);
        assert_eq!(others[0]["num_act_ad"], "816");
        assert_eq!(others[0]["fec_act_ad"], "2011-05-04");
        assert_eq!(others[0]["art_act_ad"], "2");
        let point = &merged.sections[ANLA_SUBTERRANEA]["points"]["Pozo 1"];
        assert_eq!(point["nombre"], "Pozo 1");
        assert_eq!(point["acto"], "816");
        assert_eq!(point["num_act_ad"], "");
        assert_eq!(point["fec_act_ad"], "");
        assert_eq!(point["art_act_ad"], "");
    }

    #[test]
    fn seed_other_acts_are_used_only_when_the_stored_list_is_empty() {
        let seed: ProjectFile = serde_json::from_str(
            r#"{
                "common": { "otros_actos": [
                    { "num_act_ad": "816", "fec_act_ad": "2011-05-04", "art_act_ad": "2" }
                ] },
                "sections": {}
            }"#,
        )
        .unwrap();
        let empty: ProjectFile = serde_json::from_str(
            r#"{
                "common": { "otros_actos": [] },
                "sections": {}
            }"#,
        )
        .unwrap();
        let filled = fill_from_seed(empty, seed.clone());
        assert_eq!(filled.common["otros_actos"].as_array().unwrap().len(), 1);
        assert_eq!(filled.common["otros_actos"][0]["num_act_ad"], "816");

        let stored: ProjectFile = serde_json::from_str(
            r#"{
                "common": { "otros_actos": [
                    { "num_act_ad": "50", "fec_act_ad": "2008-03-01", "art_act_ad": "1" }
                ] },
                "sections": {}
            }"#,
        )
        .unwrap();
        let kept = fill_from_seed(stored, seed);
        assert_eq!(kept.common["otros_actos"].as_array().unwrap().len(), 1);
        assert_eq!(kept.common["otros_actos"][0]["num_act_ad"], "50");
    }

    #[test]
    fn old_layout_seed_merges_into_a_new_layout_project() {
        let stored: ProjectFile = serde_json::from_str(
            r#"{
                "common": { "expediente": "777" },
                "sections": { "anla-subterranea": { "points": {} } }
            }"#,
        )
        .unwrap();
        let seed: ProjectFile = serde_json::from_str(
            r#"{
                "common": {
                    "expediente": "100000",
                    "operador": "OPERADOR",
                    "proyecto": "PROYECTO",
                    "laborat": "LAB",
                    "cod_lab": "007"
                },
                "sections": { "anla-subterranea": {
                    "num_act_ad": "49",
                    "fec_act_ad": "2007-02-22",
                    "art_act_ad": "1",
                    "depto": "08",
                    "car": "1029",
                    "tipo_punto": "7002",
                    "t_muest": "110501",
                    "points": {
                        "Pozo 1": { "id_punto_m": "P1", "nombre": "Pozo 1", "municipio": "08296" }
                    }
                } }
            }"#,
        )
        .unwrap();
        let merged = fill_from_seed(stored, seed);
        assert_eq!(merged.common["expediente"], "777");
        assert_eq!(merged.common["operador"], "OPERADOR");
        assert_eq!(merged.common["proyecto"], "PROYECTO");
        assert_eq!(merged.common["num_act_ad"], "49");
        assert_eq!(merged.common["fec_act_ad"], "2007-02-22");
        assert_eq!(merged.common["art_act_ad"], "1");
        assert_eq!(merged.common["depto"], "08");
        assert_eq!(merged.common["car"], "1029");
        assert_eq!(merged.common["municipio"], "08296");
        assert!(merged.common.get("laborat").is_none());
        assert!(merged.common.get("cod_lab").is_none());
        let section = &merged.sections[ANLA_SUBTERRANEA];
        assert_eq!(section["laborat"], "LAB");
        assert_eq!(section["cod_lab"], "007");
        assert_eq!(section["tipo_punto"], "7002");
        assert_eq!(section["t_muest"], "110501");
        assert_eq!(section["points"]["Pozo 1"]["municipio"], "");
        for key in SECTION_MOVED_TO_COMMON {
            assert!(section.get(key).is_none());
        }
    }

    #[test]
    fn shared_point_municipio_lifts_to_common() {
        let file: ProjectFile = serde_json::from_str(
            r#"{
                "common": {},
                "sections": { "anla-subterranea": { "points": {
                    "Pozo 1": { "nombre": "Pozo 1", "municipio": "08296" },
                    "Pozo 2": { "nombre": "Pozo 2", "municipio": " 08296 " },
                    "Pozo 3": { "nombre": "Pozo 3" }
                } } }
            }"#,
        )
        .unwrap();
        let migrated = normalize_layout(file);
        assert_eq!(migrated.common["municipio"], "08296");
        let points = &migrated.sections[ANLA_SUBTERRANEA]["points"];
        assert_eq!(points["Pozo 1"]["municipio"], "");
        assert_eq!(points["Pozo 2"]["municipio"], "");
        assert!(points["Pozo 3"].get("municipio").is_none());
    }

    #[test]
    fn different_point_municipios_do_not_lift_and_are_kept() {
        let file: ProjectFile = serde_json::from_str(
            r#"{
                "common": {},
                "sections": { "anla-subterranea": { "points": {
                    "Pozo 1": { "nombre": "Pozo 1", "municipio": "08296" },
                    "Pozo 2": { "nombre": "Pozo 2", "municipio": "08001" }
                } } }
            }"#,
        )
        .unwrap();
        let migrated = normalize_layout(file);
        assert!(migrated.common.get("municipio").is_none());
        let points = &migrated.sections[ANLA_SUBTERRANEA]["points"];
        assert_eq!(points["Pozo 1"]["municipio"], "08296");
        assert_eq!(points["Pozo 2"]["municipio"], "08001");
    }

    #[test]
    fn common_municipio_is_kept_and_only_matching_point_values_are_cleared() {
        let file: ProjectFile = serde_json::from_str(
            r#"{
                "common": { "municipio": "08296" },
                "sections": { "anla-subterranea": { "points": {
                    "Pozo 1": { "nombre": "Pozo 1", "municipio": "08296" },
                    "Pozo 2": { "nombre": "Pozo 2", "municipio": "08001" },
                    "Pozo 3": { "nombre": "Pozo 3" }
                } } }
            }"#,
        )
        .unwrap();
        let migrated = normalize_layout(file);
        assert_eq!(migrated.common["municipio"], "08296");
        let points = &migrated.sections[ANLA_SUBTERRANEA]["points"];
        assert_eq!(points["Pozo 1"]["municipio"], "");
        assert_eq!(points["Pozo 2"]["municipio"], "08001");
        assert!(points["Pozo 3"].get("municipio").is_none());
    }

    #[test]
    fn old_layout_project_file_on_disk_loads_migrated() {
        let dir = scratch_dir();
        let project = dir.join("proyecto.json");
        std::fs::write(
            &project,
            r#"{
                "common": { "expediente": "1", "laborat": "LAB", "cod_lab": "007" },
                "sections": { "anla-subterranea": { "car": "1029" } }
            }"#,
        )
        .unwrap();
        let loaded = load_file(&project, None).unwrap();
        assert_eq!(loaded.common["car"], "1029");
        assert!(loaded.common.get("laborat").is_none());
        assert!(loaded.sections[ANLA_SUBTERRANEA].get("car").is_none());
        assert_eq!(loaded.sections[ANLA_SUBTERRANEA]["laborat"], "LAB");
        assert_eq!(loaded.sections[ANLA_SUBTERRANEA]["cod_lab"], "007");
    }
}
