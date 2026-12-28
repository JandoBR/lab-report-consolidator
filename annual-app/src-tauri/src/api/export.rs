use std::path::{Path, PathBuf};

use consucaribe_anla::{ProjectInfo, HISTORY_FILE};
use serde::Serialize;
use tauri::State;

use super::{anla_subterranea, plan_manejo, AppState};

#[derive(Debug, Serialize)]
#[serde(tag = "code", rename_all = "camelCase")]
pub enum ExportError {
    Exists { files: Vec<String> },
    Message { message: String },
}

#[derive(Debug, Serialize)]
pub struct Failure {
    topic: String,
    message: String,
}

/// What was written and which topics could not be.
#[derive(Debug, Serialize)]
pub struct Exported {
    files: Vec<String>,
    failures: Vec<Failure>,
}

type Written = Result<Vec<PathBuf>, String>;

/// One topic of the report: the files it leaves and how to write them.
struct Topic<'a> {
    name: &'static str,
    files: Vec<String>,
    write: Box<dyn Fn(&Path) -> Written + 'a>,
}

/// Writes every topic into `dir`. One that fails does not stop the others.
/// Reports the files that already exist unless `overwrite` is set.
fn export(topics: &[Topic], dir: &Path, overwrite: bool) -> Result<Exported, ExportError> {
    if topics.is_empty() {
        return Err(ExportError::Message {
            message: "Agrega al menos un archivo.".to_string(),
        });
    }
    if !overwrite {
        let existing: Vec<String> = topics
            .iter()
            .flat_map(|topic| &topic.files)
            .filter(|name| dir.join(name).exists())
            .cloned()
            .collect();
        if !existing.is_empty() {
            return Err(ExportError::Exists { files: existing });
        }
    }
    let mut done = Exported {
        files: Vec::new(),
        failures: Vec::new(),
    };
    for topic in topics {
        match (topic.write)(dir) {
            Ok(paths) => done
                .files
                .extend(paths.iter().map(|p| p.to_string_lossy().into_owned())),
            Err(message) => done.failures.push(Failure {
                topic: topic.name.to_string(),
                message,
            }),
        }
    }
    Ok(done)
}

/// The screen shows a plan whose file is no longer in the project.
fn missing_plan() -> Topic<'static> {
    Topic {
        name: "Plan de manejo",
        files: Vec::new(),
        write: Box::new(|_| {
            Err("El Word ya no está en el proyecto. Agrégalo de nuevo.".to_string())
        }),
    }
}

/// `with_plan` tells whether the screen shows a plan, so that a missing file is
/// reported instead of being left out in silence.
#[tauri::command]
pub async fn export_report(
    info: ProjectInfo,
    dir: String,
    overwrite: bool,
    with_plan: bool,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<Exported, ExportError> {
    let project = plan_manejo::current_dir(&app, &state)
        .map_err(|message| ExportError::Message { message })?;
    let anla = anla_subterranea::Export::prepare(&state.anla_subterranea, &info);
    tauri::async_runtime::spawn_blocking(move || {
        let plan = plan_manejo::Export::prepare(&project);
        let mut topics = Vec::new();
        if let Some(anla) = &anla {
            topics.push(Topic {
                name: "Aguas subterráneas",
                files: anla.files(),
                write: Box::new(|dir| anla.write(dir)),
            });
        }
        if with_plan && plan.is_none() {
            topics.push(missing_plan());
        }
        if let Some(plan) = &plan {
            topics.push(Topic {
                name: "Plan de manejo",
                files: plan.files(),
                write: Box::new(|dir| plan.write(dir)),
            });
        }
        let dir = Path::new(&dir);
        let mut done = export(&topics, dir, overwrite)?;
        if anla.as_ref().is_some_and(|anla| anla.leaves_old_history(dir)) {
            done.failures.push(Failure {
                topic: "Histórico por pozo".to_string(),
                message: format!(
                    "Los informes cargados no traen datos para el histórico. El {HISTORY_FILE} que está en la carpeta es de una exportación anterior."
                ),
            });
        }
        Ok(done)
    })
    .await
    .map_err(|e| ExportError::Message {
        message: format!("No se pudo exportar: {e}"),
    })?
}

#[cfg(test)]
mod tests {
    use super::plan_manejo::tests::{card, docx, Temp};
    use super::*;

    fn failing() -> Topic<'static> {
        Topic {
            name: "Otro",
            files: vec!["otro.xlsx".to_string()],
            write: Box::new(|_| Err("no se pudo".to_string())),
        }
    }

    #[test]
    fn a_topic_that_fails_does_not_stop_the_others() {
        let temp = Temp::new("export");
        let source = temp.0.join("plan.docx");
        docx(&source, &card(1, &["Acción a"]));
        plan_manejo::replace(&temp.0, &source).unwrap();
        let plan = plan_manejo::Export::prepare(&temp.0).unwrap();
        let topics = [
            failing(),
            Topic {
                name: "Plan de manejo",
                files: plan.files(),
                write: Box::new(|dir| plan.write(dir)),
            },
        ];
        let output = temp.0.join("salida");
        let done = export(&topics, &output, false).unwrap();
        assert_eq!(done.files.len(), 1);
        assert_eq!(done.failures[0].topic, "Otro");
        assert_eq!(std::fs::read_dir(&output).unwrap().count(), 1);

        match export(&topics, &output, false) {
            Err(ExportError::Exists { files }) => assert_eq!(files, ["Plan_de_manejo.xlsx"]),
            other => panic!("{other:?}"),
        }
        assert_eq!(export(&topics, &output, true).unwrap().files.len(), 1);
    }

    #[test]
    fn nothing_to_export_is_an_error() {
        assert!(matches!(
            export(&[], Path::new("x"), false),
            Err(ExportError::Message { .. })
        ));
    }
}
