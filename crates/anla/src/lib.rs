//! ANLA deliverable tables for groundwater monitoring, built from lab reports.
//!
//! The table layouts and domains come from the ANLA data dictionary,
//! transposed into `schema/*.json` by `scripts/gen_anla_schema.py`.

mod build;
mod date;
mod header;
mod history;
mod history_write;
mod leame;
mod mapping;
mod schema;
mod text;
mod validate;
mod write;

pub use build::{
    build_tables, read_report, Act, PointInfo, ProjectInfo, Report, ResultRow, Tables,
};
pub use header::{parse_header, ReportHeader};
pub use history::{build_history, HistoryRow, HistorySample, WellHistory};
pub use history_write::write_history;
pub use mapping::{Mapped, Mapping};
pub use schema::{DomainValue, Domains, Field, Schemas, TableSchema};
pub use validate::{validate, Issue, Severity};
pub use write::{write_tables, HISTORY_FILE};

#[derive(Debug, thiserror::Error)]
pub enum AnlaError {
    #[error("{0}")]
    Engine(#[from] consucaribe_engine::EngineError),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Xlsx(#[from] rust_xlsxwriter::XlsxError),
}

/// One ANLA table: the schema plus its rows, in the order of the schema fields.
#[derive(Debug, Clone)]
pub struct AnlaTable {
    pub schema: TableSchema,
    pub rows: Vec<Vec<String>>,
}

impl AnlaTable {
    pub fn new(schema: &TableSchema) -> Self {
        Self {
            schema: schema.clone(),
            rows: Vec::new(),
        }
    }

    pub fn blank_row(&self) -> Vec<String> {
        vec![String::new(); self.schema.fields.len()]
    }

    pub fn col(&self, name: &str) -> usize {
        self.schema
            .fields
            .iter()
            .position(|f| f.name == name)
            .unwrap_or_else(|| panic!("field {name} not in {}", self.schema.table))
    }

    pub fn set(&self, row: &mut [String], name: &str, value: impl Into<String>) {
        row[self.col(name)] = value.into();
    }

    pub fn get<'a>(&self, row: &'a [String], name: &str) -> &'a str {
        &row[self.col(name)]
    }
}
