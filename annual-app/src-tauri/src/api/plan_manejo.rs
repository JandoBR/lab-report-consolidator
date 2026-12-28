use std::fs;
use std::path::{Path, PathBuf};

use consucaribe_engine::{extract_pma_docx, write_pma_workbook, Table};
use serde::Serialize;
use tauri::State;

use super::{projects, AppState};

const FOLDER: &str = "plan-de-manejo";
const TEMP_FILE: &str = ".nuevo.docx";
const EXPORT_FILE: &str = "Plan_de_manejo.xlsx";

#[derive(Debug, Serialize, PartialEq)]
pub struct Measure {
    name: String,
    actions: Vec<String>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Card {
    code: String,
    name: String,
    measures: Vec<Measure>,
}

/// The plan of the project: its Word file and the cards read from it.
#[derive(Debug, Serialize)]
pub struct Plan {
    file: String,
    path: String,
    cards: Vec<Card>,
    actions: usize,
    export_file: String,
}

fn is_docx(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("docx"))
}

/// Files that are not a plan: the unfinished copy and the ones Word leaves next
/// to an open document.
fn is_temporary(path: &Path) -> bool {
    path.file_name()
        .map(|name| name.to_string_lossy())
        .is_some_and(|name| name == TEMP_FILE || name.starts_with("~$"))
}

/// The Word file kept in the project, if any.
fn stored(dir: &Path) -> Option<PathBuf> {
    fs::read_dir(dir.join(FOLDER))
        .ok()?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .find(|path| path.is_file() && is_docx(path) && !is_temporary(path))
}

fn read_table(path: &Path) -> Result<Table, String> {
    if !is_docx(path) {
        return Err(
            "El plan de manejo debe ser un archivo de Word (.docx). Si es .doc, ábrelo en Word y guárdalo como .docx."
                .to_string(),
        );
    }
    let read = std::panic::catch_unwind(|| extract_pma_docx(path))
        .map_err(|_| "El archivo está dañado o no es un Word válido.".to_string())?;
    read.map_err(|e| format!("No se pudo leer el Word: {e}"))?
        .into_iter()
        .next()
        .ok_or_else(|| {
            "No se encontraron fichas del plan de manejo en este Word. Revisa que sea el documento con las fichas PMA."
                .to_string()
        })
}

fn cards(table: &Table) -> Vec<Card> {
    let mut cards: Vec<Card> = Vec::new();
    for row in &table.rows {
        let [code, name, measure, action] = row.as_slice() else {
            continue;
        };
        if !cards
            .last()
            .is_some_and(|c| c.code == *code && c.name == *name)
        {
            cards.push(Card {
                code: code.clone(),
                name: name.clone(),
                measures: Vec::new(),
            });
        }
        let measures = &mut cards.last_mut().unwrap().measures;
        if !measures.last().is_some_and(|m| m.name == *measure) {
            measures.push(Measure {
                name: measure.clone(),
                actions: Vec::new(),
            });
        }
        measures.last_mut().unwrap().actions.push(action.clone());
    }
    cards
}

fn plan(path: &Path, table: &Table) -> Plan {
    Plan {
        file: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        path: path.to_string_lossy().into_owned(),
        cards: cards(table),
        actions: table.rows.len(),
        export_file: EXPORT_FILE.to_string(),
    }
}

/// Copies the Word file into the project in place of the previous one, which
/// stays when the new one cannot be read, copied or put in its place.
pub(super) fn replace(dir: &Path, source: &Path) -> Result<Plan, String> {
    if !is_docx(source) {
        read_table(source)?;
    }
    let copy_error = |e: std::io::Error| format!("No se pudo copiar el Word al proyecto: {e}");
    let folder = dir.join(FOLDER);
    fs::create_dir_all(&folder).map_err(copy_error)?;
    let name = source
        .file_name()
        .ok_or_else(|| "Ruta de archivo no válida.".to_string())?;
    let target = folder.join(name);
    let temp = folder.join(TEMP_FILE);
    let placed = fs::copy(source, &temp)
        .map_err(copy_error)
        .and_then(|_| read_table(&temp))
        .and_then(|table| {
            put_in_place(&temp, &target, stored(dir))?;
            Ok(plan(&target, &table))
        });
    if placed.is_err() {
        let _ = fs::remove_file(&temp);
    }
    placed
}

/// Leaves `temp` as `target` and removes the previous document. When that one
/// cannot be removed (open in Word), the new one is taken back.
fn put_in_place(temp: &Path, target: &Path, previous: Option<PathBuf>) -> Result<(), String> {
    let in_use = |e: std::io::Error| {
        format!("No se pudo reemplazar el Word anterior. Si está abierto, ciérralo e intenta de nuevo. ({e})")
    };
    fs::rename(temp, target).map_err(in_use)?;
    let Some(previous) = previous else {
        return Ok(());
    };
    // The same file under another spelling where names ignore case.
    let same = matches!(
        (fs::canonicalize(&previous), fs::canonicalize(target)),
        (Ok(a), Ok(b)) if a == b
    );
    if same || !previous.exists() {
        return Ok(());
    }
    fs::remove_file(&previous).map_err(|e| {
        let _ = fs::remove_file(target);
        in_use(e)
    })
}

/// Removes the plan from the project; the user's own file is not touched.
fn remove(dir: &Path) -> Result<(), String> {
    match stored(dir) {
        Some(path) => fs::remove_file(path).map_err(|e| {
            format!("No se pudo quitar el plan de manejo. Si está abierto, ciérralo e intenta de nuevo. ({e})")
        }),
        None => Ok(()),
    }
}

/// The workbook of the plan, ready to be written.
pub(super) struct Export {
    source: PathBuf,
}

impl Export {
    /// `None` when the project has no plan.
    pub(super) fn prepare(project: &Path) -> Option<Self> {
        stored(project).map(|source| Self { source })
    }

    pub(super) fn files(&self) -> Vec<String> {
        vec![EXPORT_FILE.to_string()]
    }

    pub(super) fn write(&self, dir: &Path) -> Result<Vec<PathBuf>, String> {
        let table = read_table(&self.source)?;
        fs::create_dir_all(dir).map_err(|e| format!("No se pudo crear la carpeta: {e}"))?;
        let target = dir.join(EXPORT_FILE);
        let temp = dir.join(format!(".{EXPORT_FILE}.tmp"));
        let written = write_pma_workbook(&table, &temp)
            .map_err(|e| e.to_string())
            .and_then(|_| {
                fs::rename(&temp, &target).map_err(|e| {
                    format!("No se pudo guardar {EXPORT_FILE}. Si está abierto en Excel, ciérralo e intenta de nuevo. ({e})")
                })
            });
        if let Err(message) = written {
            let _ = fs::remove_file(&temp);
            return Err(message);
        }
        Ok(vec![target])
    }
}

pub(super) fn current_dir(app: &tauri::AppHandle, state: &AppState) -> Result<PathBuf, String> {
    projects::dir(app, &projects::current(state)?.id)
}

#[tauri::command]
pub async fn plan_manejo_get(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<Plan>, String> {
    let dir = current_dir(&app, &state)?;
    tauri::async_runtime::spawn_blocking(move || {
        stored(&dir)
            .map(|path| read_table(&path).map(|table| plan(&path, &table)))
            .transpose()
    })
    .await
    .map_err(|e| format!("No se pudo leer el plan de manejo: {e}"))?
}

#[tauri::command]
pub async fn plan_manejo_set(
    path: String,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<Plan, String> {
    let dir = current_dir(&app, &state)?;
    tauri::async_runtime::spawn_blocking(move || replace(&dir, Path::new(&path)))
        .await
        .map_err(|e| format!("No se pudo leer el plan de manejo: {e}"))?
}

#[tauri::command]
pub fn plan_manejo_remove(app: tauri::AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    remove(&current_dir(&app, &state)?)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::io::Write;

    pub(crate) struct Temp(pub(crate) PathBuf);

    impl Temp {
        pub(crate) fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("plan-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn row(cells: &[&str]) -> String {
        let cells: String = cells
            .iter()
            .map(|t| format!("<w:tc><w:p><w:r><w:t>{t}</w:t></w:r></w:p></w:tc>"))
            .collect();
        format!("<w:tr>{cells}</w:tr>")
    }

    pub(crate) fn docx(path: &Path, body: &str) {
        let file = fs::File::create(path).unwrap();
        let mut archive = zip::ZipWriter::new(file);
        archive
            .start_file(
                "word/document.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
        write!(
            archive,
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}</w:body></w:document>"#
        )
        .unwrap();
        archive.finish().unwrap();
    }

    pub(crate) fn card(number: u32, actions: &[&str]) -> String {
        let mut rows = row(&[&format!("MANEJO DEL COMPONENTE AGUA PMA-{number}")]);
        rows += &row(&["Nombre de la ficha", "Ficha de prueba"]);
        rows += &row(&["Medida de manejo", "Medida uno"]);
        rows += &row(&["Acciones de la medida"]);
        for action in actions {
            rows += &row(&["", action]);
        }
        format!("<w:tbl>{rows}</w:tbl>")
    }

    #[test]
    fn a_new_plan_replaces_the_previous_one_and_groups_its_actions() {
        let temp = Temp::new("replace");
        let first = temp.0.join("primero.docx");
        let second = temp.0.join("segundo.docx");
        docx(&first, &card(1, &["Acción a"]));
        docx(
            &second,
            &(card(1, &["Acción a", "Acción b"]) + &card(2, &["Acción c"])),
        );
        let project = temp.0.join("proyecto");
        replace(&project, &first).unwrap();
        let plan = replace(&project, &second).unwrap();
        assert_eq!((plan.cards.len(), plan.actions), (2, 3));
        assert_eq!(plan.cards[0].code, "PMA-1");
        assert_eq!(plan.cards[0].measures[0].actions, ["Acción a", "Acción b"]);
        assert_eq!(fs::read_dir(project.join(FOLDER)).unwrap().count(), 1);
        assert!(stored(&project).unwrap().ends_with("segundo.docx"));
    }

    #[test]
    fn a_file_without_cards_keeps_the_previous_plan() {
        let temp = Temp::new("invalid");
        let good = temp.0.join("bueno.docx");
        let empty = temp.0.join("vacio.docx");
        let broken = temp.0.join("roto.docx");
        let old = temp.0.join("viejo.doc");
        docx(&good, &card(1, &["Acción a"]));
        docx(&empty, "");
        fs::write(&broken, "no es un zip").unwrap();
        fs::write(&old, "x").unwrap();
        replace(&temp.0, &good).unwrap();
        assert!(replace(&temp.0, &empty).unwrap_err().contains("fichas"));
        assert!(replace(&temp.0, &broken).is_err());
        assert!(replace(&temp.0, &old).unwrap_err().contains(".docx"));
        assert!(stored(&temp.0).unwrap().ends_with("bueno.docx"));
        assert_eq!(fs::read_dir(temp.0.join(FOLDER)).unwrap().count(), 1);
    }

    #[test]
    fn a_previous_plan_that_cannot_be_removed_stays_as_the_only_one() {
        let temp = Temp::new("locked");
        let folder = temp.0.join(FOLDER);
        // A folder with content cannot be removed as a file, like a locked one.
        let previous = folder.join("anterior.docx");
        fs::create_dir_all(previous.join("x")).unwrap();
        let new = folder.join(TEMP_FILE);
        fs::write(&new, "x").unwrap();
        let target = folder.join("nuevo.docx");
        assert!(put_in_place(&new, &target, Some(previous.clone())).is_err());
        assert!(previous.exists() && !target.exists());
    }

    #[test]
    fn the_lock_file_of_word_is_not_the_plan() {
        let temp = Temp::new("owner");
        let folder = temp.0.join(FOLDER);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("~$plan.docx"), "x").unwrap();
        fs::write(folder.join(TEMP_FILE), "x").unwrap();
        assert_eq!(stored(&temp.0), None);
    }

    #[test]
    fn choosing_the_stored_copy_again_keeps_it() {
        let temp = Temp::new("same");
        let source = temp.0.join("plan.docx");
        docx(&source, &card(1, &["Acción a"]));
        replace(&temp.0, &source).unwrap();
        let copy = stored(&temp.0).unwrap();
        assert_eq!(replace(&temp.0, &copy).unwrap().actions, 1);
    }

    #[test]
    fn removing_the_plan_leaves_the_project_without_one() {
        let temp = Temp::new("remove");
        let source = temp.0.join("plan.docx");
        docx(&source, &card(1, &["Acción a"]));
        replace(&temp.0, &source).unwrap();
        remove(&temp.0).unwrap();
        assert!(stored(&temp.0).is_none() && source.exists());
        remove(&temp.0).unwrap();
    }
}
