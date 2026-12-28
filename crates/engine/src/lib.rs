mod air;
pub mod consolidate;
pub mod error;
pub mod excel;
pub mod extract;
pub mod flatten;
pub mod models;
mod pma;
mod pma_sheet;
pub mod profiles;
pub mod settings;
mod stability;

pub use consolidate::{
    canonical_header, config_key, consolidate, contracted_parameter, group_signature,
    is_contracted_source, merge_by_signature, program_for, program_for_table, program_of_signature,
    table_group_signature,
};
pub use error::EngineError;
pub use excel::{
    contracted_title, dot_to_comma, group_caption, maybe_number, write_workbook, ExportMode,
};
pub use extract::{
    extract_document, extract_raw, extract_raw_cancellable, is_result_table, process_raw,
    RawDocument, RawTable,
};
pub use flatten::tables_by_document;
pub use models::{header_signature, meta_get, signature_key, GroupEntry, Table, TableGroup};
pub use pma::extract_pma_docx;
pub use pma_sheet::write_pma_workbook;
pub use profiles::{
    build_profile, correct_table, default_limits, indices, limit_key, limit_summary, list_norms,
    list_profiles, norm_name, parse_measurement, profile_name, supplement_values, unit_factor,
    wqi_summary, DuplicateMode, FieldSource, HeaderLevel, LimitEntry, LimitParams, LimitStatus,
    ManualEntry, ManualParams, NormInfo, OutputConfig, PivotParams, ProfileBlock, ProfileInfo,
    ProfileStatus, TableConfig, TableConfigs, WqiParams, WqiSummary, DEFAULT_NORM,
};
pub use settings::{
    default_expected_programs, default_group_rules, default_program_labels, ExtractionSettings,
    GroupRule, SettingsField,
};
pub use stability::extract_stability;

pub(crate) trait ParameterKeys {
    fn key(name: &str) -> String;
    fn alike(a: &str, b: &str) -> bool;
}

pub fn parameter_key(name: &str) -> String {
    <str as ParameterKeys>::key(name)
}

pub fn looks_like(a: &str, b: &str) -> bool {
    <str as ParameterKeys>::alike(a, b)
}
