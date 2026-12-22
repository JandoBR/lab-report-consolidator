//! Usage: historico_pozos OUT.xlsx [--info project.json] REPORT.pdf...
use std::path::PathBuf;

use consucaribe_anla::{build_history, read_report, write_history, ProjectInfo, Severity};

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let out = PathBuf::from(args.remove(0));
    let mut info = ProjectInfo::default();
    if args.first().map(String::as_str) == Some("--info") {
        args.remove(0);
        let path = args.remove(0);
        info = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    }
    let mut reports = Vec::new();
    for path in &args {
        match read_report(path.as_ref()) {
            Ok(r) => reports.push(r),
            Err(e) => println!("ERROR {path}: {e}"),
        }
    }
    let (wells, issues) = build_history(&reports, &info);
    for issue in issues.iter().filter(|i| i.severity == Severity::Error) {
        println!("ERROR {}", issue.message);
    }
    for well in &wells {
        println!(
            "{}: {} fechas, {} parámetros",
            well.name,
            well.samples.len(),
            well.rows.len()
        );
    }
    write_history(&wells, &out).unwrap();
}
