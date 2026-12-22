//! Usage: anla_subterranea OUT_DIR [--info project.json] REPORT.pdf...
use std::path::PathBuf;

use consucaribe_anla::*;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let out = PathBuf::from(args.remove(0));
    let mut info = ProjectInfo::default();
    if args.first().map(String::as_str) == Some("--info") {
        args.remove(0);
        let path = args.remove(0);
        info = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    }
    let schemas = Schemas::embedded();
    let mut reports = Vec::new();
    for path in &args {
        match read_report(path.as_ref()) {
            Ok(r) => reports.push(r),
            Err(e) => eprintln!("{path}: {e}"),
        }
    }
    let (tables, mut issues) = build_tables(&reports, &info, &schemas);
    issues.extend(validate(&tables, &schemas));
    for i in &issues {
        let tag = match i.severity {
            Severity::Error => "ERROR",
            Severity::Pending => "PEND ",
            Severity::Info => "info ",
        };
        println!("{tag} {} {:?} {} {}", i.table, i.row, i.field, i.message);
    }
    for p in write_tables(&tables, &issues, &[], &out).unwrap() {
        println!("-> {}", p.display());
    }
}
