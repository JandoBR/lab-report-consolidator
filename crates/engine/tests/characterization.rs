//! Characterization snapshot: file -> program -> group signature.
//!
//! The corpus directory comes from `CONSUCARIBE_CORPUS` (default
//! `tests/fixtures`). With `UPDATE_SNAPSHOTS=1` the snapshot is written to
//! `SNAPSHOT_PATH` (default `tests/snapshots/groups.json`); otherwise the
//! generated snapshot must match the one on disk.
//!
//! The committed snapshot is built from synthetic fixtures. The real corpus is
//! private: run this test locally with `CONSUCARIBE_CORPUS` pointing at it and
//! `SNAPSHOT_PATH` pointing outside the repository.

use std::path::{Path, PathBuf};

use consucaribe_engine::{
    consolidate, extract_document, program_of_signature, signature_key, ExtractionSettings,
};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn corpus_dir() -> PathBuf {
    std::env::var("CONSUCARIBE_CORPUS")
        .map(PathBuf::from)
        .unwrap_or_else(|_| repo_root().join("tests/fixtures"))
}

fn snapshot_path() -> PathBuf {
    std::env::var("SNAPSHOT_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|_| repo_root().join("tests/snapshots/groups.json"))
}

fn pdfs(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path
                .extension()
                .map(|ext| ext.eq_ignore_ascii_case("pdf"))
                .unwrap_or(false)
            {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

#[test]
fn groups_snapshot_matches() {
    let corpus = corpus_dir();
    if !corpus.is_dir() {
        eprintln!("no corpus at {}; skipping", corpus.display());
        return;
    }

    let settings = ExtractionSettings::default();
    let mut files = serde_json::Map::new();
    for path in pdfs(&corpus) {
        let relative = path
            .strip_prefix(&corpus)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let Ok(tables) = extract_document(&path, &settings) else {
            files.insert(relative, serde_json::Value::Array(Vec::new()));
            continue;
        };
        let groups = consolidate(&tables, &settings);
        let mut list: Vec<serde_json::Value> = groups
            .iter()
            .map(|group| {
                serde_json::json!({
                    "program": program_of_signature(&group.signature).unwrap_or_default(),
                    "signature": signature_key(&group.signature),
                    "rows": group.row_count(),
                })
            })
            .collect();
        list.sort_by_key(|value| value["signature"].as_str().unwrap_or("").to_string());
        files.insert(relative, serde_json::Value::Array(list));
    }

    let snapshot = serde_json::json!({ "files": files });
    let text = format!("{}\n", serde_json::to_string_pretty(&snapshot).unwrap());
    let target = snapshot_path();

    if std::env::var("UPDATE_SNAPSHOTS").is_ok() {
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&target, &text).unwrap();
        eprintln!("snapshot written to {}", target.display());
        return;
    }

    let Ok(expected) = std::fs::read_to_string(&target) else {
        eprintln!(
            "no snapshot at {}; run with UPDATE_SNAPSHOTS=1",
            target.display()
        );
        return;
    };
    assert_eq!(
        text,
        expected,
        "group snapshot changed ({})",
        target.display()
    );
}
