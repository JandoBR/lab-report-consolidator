//! PMA cards stacked vertically: card, management measure and one action per
//! row.

use crate::models::TableGroup;
use crate::pma::PMA_HEADER;
use crate::settings::ExtractionSettings;

use super::{OutputConfig, ProfileBlock, TableConfig};

pub(super) fn pma_profile(
    group: &TableGroup,
    config: &TableConfig,
    output: &OutputConfig,
    settings: &ExtractionSettings,
) -> Vec<ProfileBlock> {
    let positions: Option<Vec<usize>> = PMA_HEADER
        .iter()
        .map(|name| group.header.iter().position(|cell| cell == name))
        .collect();
    let Some([code, card, measure, action]) = positions.as_deref() else {
        return crate::excel::default_group_profile(group, config, output, settings);
    };

    let rows = group
        .entries
        .iter()
        .map(|entry| {
            let cell = |index: &usize| entry.row.get(*index).cloned().unwrap_or_default();
            vec![
                format!("{} · {}", cell(code), cell(card)),
                cell(measure),
                cell(action),
            ]
        })
        .collect();

    vec![ProfileBlock {
        title: None,
        columns: ["Nombre de la ficha", "Medida de manejo", "Acciones"]
            .map(String::from)
            .to_vec(),
        data_start: 2,
        text_columns: Vec::new(),
        rows,
        extra_header_rows: Vec::new(),
        highlights: Vec::new(),
        limit_columns: Vec::new(),
        manual: Vec::new(),
        below_detection: Vec::new(),
        tinted_columns: Vec::new(),
        accent_rows: Vec::new(),
        centered: false,
        dedup_key: None,
    }]
}
