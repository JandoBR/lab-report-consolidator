//! Proyectos que acumulan informes en el tiempo (ver
//! `docs/decisiones/0001-proyectos-acumulativos.md`).
//!
//! Cada proyecto vive en `<app_data>/projects/<id>/`:
//! - `project.json`: nombre, ruta del `.xlsx` de salida y fechas.
//! - `sources/`: copia de los PDF.
//! - `cache.json`: tablas extraídas acumuladas + huella de ajustes y de cada
//!   fuente, para reutilizar lo que no cambió.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::hash::Hasher;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use consucaribe_engine::{
    default_group_rules, default_program_labels, extract_raw_cancellable, header_signature,
    merge_by_signature, process_raw, EngineError, ExtractionSettings, GroupRule, ManualEntry,
    Table,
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

/// Valores escritos a mano en un proyecto: firma de la tabla → parámetro →
/// valores. Vive en `manual.json`, dentro de la carpeta del proyecto.
pub type ManualStore = HashMap<String, BTreeMap<String, ManualEntry>>;

/// Lo que el usuario dejó fuera del Excel en un proyecto. Se guarda con claves
/// que no dependen de la posición, para que sobreviva a añadir o quitar
/// informes. Vive en `selection.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Selection {
    /// Tablas desmarcadas (clave de tabla: archivo, página y tipo).
    #[serde(default)]
    pub tables: Vec<String>,
    /// Tipos de tabla (consolidados) desmarcados.
    #[serde(default)]
    pub groups: Vec<String>,
    /// Filas desmarcadas de una tabla: clave de tabla → índices de fila.
    #[serde(default)]
    pub table_rows: BTreeMap<String, Vec<usize>>,
    /// Filas desmarcadas de un consolidado: tipo → (clave de tabla, fila).
    #[serde(default)]
    pub group_rows: BTreeMap<String, Vec<(String, usize)>>,
}

/// Todo lo que hace falta para trabajar con un proyecto abierto.
pub struct Opened {
    pub meta: ProjectMeta,
    pub data: ProjectData,
    /// Rutas de las copias de los PDF.
    pub paths: Vec<String>,
    pub manual: ManualStore,
    pub selection: Selection,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SourceEntry {
    name: String,
    hash: String,
    /// Por qué no se pudo leer el PDF (si falló). Se recuerda para no
    /// reintentar en cada apertura ni bloquear el proyecto.
    #[serde(default)]
    error: Option<String>,
}

/// Una fuente del proyecto tal como la lista la interfaz. `note` explica por
/// qué no aporta tablas (ilegible, duplicada o sin tablas).
#[derive(Debug, Clone, Serialize)]
pub struct SourceInfo {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Lo acumulado en un proyecto: las tablas ya deduplicadas y todas sus fuentes.
pub struct ProjectData {
    pub tables: Vec<Table>,
    pub sources: Vec<SourceInfo>,
}

/// Sube cuando cambia el formato/semántica del cache: obliga a re-extraer, así
/// los caches viejos (p. ej. de antes de un arreglo) se regeneran solos.
///
/// v5: las tablas incluyen las mediciones de campo (OD, conductividad, pH) que
/// el informe trae en texto.
const CACHE_VERSION: u32 = 6;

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
pub fn app_group_rules(app: &tauri::AppHandle) -> Vec<GroupRule> {
    let bundled = default_group_rules();
    let Ok(dir) = app.path().app_data_dir() else {
        return bundled;
    };
    let Ok(text) = fs::read_to_string(dir.join("rules.json")) else {
        return bundled;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return bundled;
    };
    let rules = value.get("rules").cloned().unwrap_or(value);
    serde_json::from_value(rules).unwrap_or(bundled)
}

/// Active program display labels: `labels` from `<app_data>/rules.json` when
/// present, otherwise the bundled defaults.
pub fn app_program_labels(app: &tauri::AppHandle) -> BTreeMap<String, String> {
    let bundled = default_program_labels();
    let Ok(dir) = app.path().app_data_dir() else {
        return bundled;
    };
    let Ok(text) = fs::read_to_string(dir.join("rules.json")) else {
        return bundled;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return bundled;
    };
    value
        .get("labels")
        .cloned()
        .and_then(|labels| serde_json::from_value(labels).ok())
        .unwrap_or(bundled)
}

/// Ajustes compartidos por todos los proyectos (opciones, tamaño y la
/// configuración por tipo de tabla). `None` si todavía no se guardó nada.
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
    // A un temporal y luego se reemplaza: un corte a mitad no deja el archivo
    // a medias.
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
    // El id lo genera la app (uuid), pero nos protegemos de rutas maliciosas.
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

/// Huella de los ajustes que cambian las tablas extraídas. Los que solo
/// afectan a la vista o al Excel (números, metadatos, filtro de resultados,
/// reglas de programa) no invalidan el cache.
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

/// Nombres de las copias de PDF del proyecto (ordenados).
fn source_names(dir: &Path) -> Result<Vec<String>, String> {
    let sources = sources_dir(dir);
    if !sources.is_dir() {
        return Ok(Vec::new());
    }
    let mut names: Vec<String> = fs::read_dir(&sources)
        .map_err(|e| e.to_string())?
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let is_pdf = path
                .extension()
                .map(|ext| ext.eq_ignore_ascii_case("pdf"))
                .unwrap_or(false);
            if is_pdf {
                path.file_name().map(|n| n.to_string_lossy().to_string())
            } else {
                None
            }
        })
        .collect();
    names.sort();
    Ok(names)
}

/// ¿La lista de fuentes en disco coincide con la del cache? Si se agregó o
/// quitó un PDF (aunque haya fallado una re-extracción), hay que regenerar.
fn sources_match(dir: &Path, cache: &Cache) -> bool {
    let disk = match source_names(dir) {
        Ok(names) => names,
        Err(_) => return false,
    };
    let mut cached: Vec<String> = cache.sources.iter().map(|s| s.name.clone()).collect();
    cached.sort();
    disk == cached
}

/// Rutas de las copias de los PDF del proyecto (ordenadas).
pub fn source_paths(app: &tauri::AppHandle, id: &str) -> Result<Vec<String>, String> {
    let dir = dir_for(app, id)?;
    let sources = sources_dir(&dir);
    Ok(source_names(&dir)?
        .into_iter()
        .map(|name| sources.join(name).to_string_lossy().to_string())
        .collect())
}

/// Copia los PDF indicados a `sources/` (mismo nombre reemplaza).
pub fn copy_sources(
    app: &tauri::AppHandle,
    id: &str,
    paths: &[String],
) -> Result<Vec<String>, String> {
    let dir = dir_for(app, id)?;
    let target = sources_dir(&dir);
    fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    let mut copied = Vec::new();
    for item in paths {
        let source = Path::new(item);
        let name = source
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .ok_or_else(|| format!("Ruta inválida: {item}"))?;
        fs::copy(source, target.join(&name)).map_err(|e| e.to_string())?;
        copied.push(name);
    }
    Ok(copied)
}

pub fn remove_source(app: &tauri::AppHandle, id: &str, name: &str) -> Result<(), String> {
    let dir = dir_for(app, id)?;
    let path = sources_dir(&dir).join(name);
    if path.is_file() {
        fs::remove_file(path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Abre un proyecto: sus tablas (re-extrayendo lo nuevo si `refresh`) y sus
/// valores escritos a mano.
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

/// Identidad de un informe para detectar duplicados: la muestra y el tipo de
/// tabla que la trae. Dos informes de la misma muestra con tablas distintas
/// (p. ej. el del laboratorio principal y el de molibdeno de otro
/// laboratorio) no son duplicados: se complementan.
fn report_identity(table: &Table) -> Option<String> {
    let code = sample_code(table)?;
    let header = header_signature(&table.header, true).join("\u{1f}");
    Some(format!("{code}\u{1e}{header}"))
}

/// Quita informes duplicados: si dos archivos traen la misma muestra
/// (`Código Muestra`) en el mismo tipo de tabla, gana el último. Los archivos
/// sin código se conservan siempre (no se pueden identificar como duplicados),
/// de modo que un informe con varias tablas no se colapsa. Devuelve también
/// qué archivo reemplazó a cada uno de los descartados.
fn dedup_samples(tables: Vec<Table>) -> (Vec<Table>, HashMap<String, String>) {
    // Agrupa por archivo de origen, conservando el orden de aparición.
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

    // Código de muestra por archivo (el primero no vacío de sus tablas).
    let mut code_of: HashMap<String, String> = HashMap::new();
    for source in &order {
        if let Some(code) = by_source
            .get(source)
            .and_then(|tables| tables.iter().find_map(report_identity))
        {
            code_of.insert(source.clone(), code);
        }
    }

    // Última aparición de cada código gana.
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

/// Deduplica las tablas del cache y describe cada fuente. El cache guarda las
/// tablas de **todas** las fuentes: así, al quitar el informe que ganaba, el
/// duplicado vuelve a aparecer sin re-extraer.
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

/// Carga las tablas acumuladas; si la huella de ajustes no coincide, re-extrae.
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
    {
        return Ok(project_data(cache));
    }
    rebuild_dir(&dir, settings, cancel, &|_, _, _| {})
}

/// Extrae las tablas de un PDF. Un archivo ilegible (o que hace fallar al
/// lector) devuelve `Ok(Err(motivo))` en vez de abortar todo el proyecto.
fn extract_source(
    path: &Path,
    settings: &ExtractionSettings,
    cancel: &AtomicBool,
) -> Result<Result<Vec<Table>, String>, String> {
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

/// Re-extrae lo que cambió (o todo, si cambiaron los ajustes) y guarda el cache.
/// `progress(actual, total, archivo)` se llama al terminar cada fuente.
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

    let mut files: Vec<(String, String)> = Vec::new();
    if sources.is_dir() {
        for entry in fs::read_dir(&sources).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            let is_pdf = path
                .extension()
                .map(|ext| ext.eq_ignore_ascii_case("pdf"))
                .unwrap_or(false);
            if !is_pdf {
                continue;
            }
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let hash = file_hash(&path)?;
            files.push((name, hash));
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut tables: Vec<Table> = Vec::new();
    let mut entries: Vec<SourceEntry> = Vec::new();
    for (index, (name, hash)) in files.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelado".to_string());
        }
        let cached = cache
            .sources
            .iter()
            .find(|s| reuse && &s.name == name && &s.hash == hash);
        let error = match cached {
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
        };
        entries.push(SourceEntry {
            name: name.clone(),
            hash: hash.clone(),
            error,
        });
        progress(index + 1, files.len(), name);
    }

    // Se guardan las tablas de todas las fuentes; la deduplicación se aplica al
    // leer (ver `project_data`).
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
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("muestras");
        // El biogás está en su subcarpeta; las muestras de pozos, en la suya.
        for dir in ["muestras-aguas-subterraneas", "muestras-biogas"] {
            let path = root.join(dir).join(name);
            if path.is_file() {
                return path;
            }
        }
        root.join(name)
    }

    #[test]
    fn rebuild_accumulates_and_dedups_by_sample() {
        let dir = std::env::temp_dir().join(format!("consucaribe-project-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(sources_dir(&dir)).unwrap();

        let pdf = muestras("2026-04-13 Pozo 1 441542.pdf");
        // El mismo informe con dos nombres: mismo `Código Muestra` → se
        // deduplica y queda una sola muestra.
        fs::copy(&pdf, sources_dir(&dir).join("a.pdf")).unwrap();
        fs::copy(&pdf, sources_dir(&dir).join("b.pdf")).unwrap();

        let settings = ExtractionSettings::default();
        let cancel = AtomicBool::new(false);
        let tables = rebuild_dir(&dir, &settings, &cancel, &|_, _, _| {})
            .unwrap()
            .tables;
        assert!(!tables.is_empty(), "debe extraer tablas");
        let codes: std::collections::HashSet<String> =
            tables.iter().filter_map(sample_code).collect();
        assert_eq!(codes.len(), 1, "una sola muestra tras deduplicar");

        // Segunda pasada con los mismos ajustes: mismo resultado (cache).
        let again = rebuild_dir(&dir, &settings, &cancel, &|_, _, _| {})
            .unwrap()
            .tables;
        assert_eq!(tables.len(), again.len());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rebuild_keeps_all_tables_of_a_multi_table_report() {
        // El informe de biogás no trae `Código Muestra` y tiene muchas tablas
        // con el mismo archivo de origen: ninguna debe colapsarse.
        let dir = std::env::temp_dir().join(format!("consucaribe-biogas-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(sources_dir(&dir)).unwrap();
        fs::copy(
            muestras("Monitoreo Biogas Junio 2026.pdf"),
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
            "un informe de varias tablas debe conservarlas todas (se obtuvieron {})",
            tables.len()
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rebuild_drops_removed_sources() {
        let dir = std::env::temp_dir().join(format!("consucaribe-remove-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(sources_dir(&dir)).unwrap();
        fs::copy(
            muestras("2026-04-13 Pozo 1 441542.pdf"),
            sources_dir(&dir).join("pozo1.pdf"),
        )
        .unwrap();
        fs::copy(
            muestras("2026-04-13 Pozo 2 441543.pdf"),
            sources_dir(&dir).join("pozo2.pdf"),
        )
        .unwrap();

        let settings = ExtractionSettings::default();
        let cancel = AtomicBool::new(false);
        let before = rebuild_dir(&dir, &settings, &cancel, &|_, _, _| {})
            .unwrap()
            .tables;
        let names_before: std::collections::HashSet<String> =
            before.iter().map(|t| t.source.clone()).collect();
        assert!(names_before.contains("pozo1.pdf"));
        assert!(names_before.contains("pozo2.pdf"));

        // Quitar una fuente: sus tablas desaparecen del resultado.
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
        let pdf = muestras("2026-04-13 Pozo 1 441542.pdf");
        fs::copy(&pdf, sources_dir(&dir).join("a.pdf")).unwrap();
        fs::copy(&pdf, sources_dir(&dir).join("b.pdf")).unwrap();

        let settings = ExtractionSettings::default();
        let cancel = AtomicBool::new(false);
        let data = rebuild_dir(&dir, &settings, &cancel, &|_, _, _| {}).unwrap();
        assert!(data.tables.iter().all(|t| t.source == "b.pdf"));
        // El duplicado sigue listado, con su explicación.
        let loser = data.sources.iter().find(|s| s.name == "a.pdf").unwrap();
        assert!(loser.note.is_some());

        // Al quitar el que ganaba, la muestra no desaparece.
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
        // La misma muestra (441542): el informe principal y el de molibdeno.
        fs::copy(
            muestras("2026-04-13 Pozo 1 441542.pdf"),
            sources_dir(&dir).join("pozo1.pdf"),
        )
        .unwrap();
        fs::copy(
            muestras("R 425523 Relleno Sanitario Los The landfill Pozo 1 Código 441542.pdf"),
            sources_dir(&dir).join("molibdeno.pdf"),
        )
        .unwrap();

        let settings = ExtractionSettings::default();
        let cancel = AtomicBool::new(false);
        let data = rebuild_dir(&dir, &settings, &cancel, &|_, _, _| {}).unwrap();
        for name in ["pozo1.pdf", "molibdeno.pdf"] {
            assert!(data.tables.iter().any(|t| t.source == name), "falta {name}");
        }
        assert!(data.sources.iter().all(|s| s.note.is_none()));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unreadable_pdf_is_reported_without_failing_the_project() {
        let dir = std::env::temp_dir().join(format!("consucaribe-broken-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(sources_dir(&dir)).unwrap();
        fs::copy(
            muestras("2026-04-13 Pozo 1 441542.pdf"),
            sources_dir(&dir).join("pozo1.pdf"),
        )
        .unwrap();
        fs::write(sources_dir(&dir).join("roto.pdf"), b"esto no es un pdf").unwrap();

        let settings = ExtractionSettings::default();
        let cancel = AtomicBool::new(false);
        let data = rebuild_dir(&dir, &settings, &cancel, &|_, _, _| {}).unwrap();
        assert!(data.tables.iter().all(|t| t.source == "pozo1.pdf"));
        assert!(!data.tables.is_empty());
        let broken = data.sources.iter().find(|s| s.name == "roto.pdf").unwrap();
        assert!(broken.note.is_some());
        // Queda en el cache: abrir de nuevo no obliga a regenerar.
        assert!(sources_match(&dir, &read_cache(&dir)));

        let _ = fs::remove_dir_all(&dir);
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
        fs::copy(
            muestras("2026-04-13 Pozo 1 441542.pdf"),
            sources_dir(&dir).join("pozo1.pdf"),
        )
        .unwrap();

        let settings = ExtractionSettings::default();
        let cancel = AtomicBool::new(false);
        rebuild_dir(&dir, &settings, &cancel, &|_, _, _| {}).unwrap();
        let cache = read_cache(&dir);
        assert!(sources_match(&dir, &cache));

        // Agregar un PDF fuera de la app invalida la coincidencia.
        fs::copy(
            muestras("2026-04-13 Pozo 2 441543.pdf"),
            sources_dir(&dir).join("pozo2.pdf"),
        )
        .unwrap();
        assert!(!sources_match(&dir, &cache));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fingerprint_reuse_matches_only_same_settings() {
        let settings = ExtractionSettings::default();
        let fingerprint = settings_fingerprint(&settings);
        assert_eq!(fingerprint, settings_fingerprint(&settings));
        let other = ExtractionSettings {
            merge_same_headers: false,
            ..settings.clone()
        };
        assert_ne!(fingerprint, settings_fingerprint(&other));
    }
}
