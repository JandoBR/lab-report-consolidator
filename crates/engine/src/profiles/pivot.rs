//! `pivote` profile: variable × sample matrix, and its utilities.

use std::collections::HashMap;

use regex::Regex;

use super::limits::{
    active_norm, apply_limit_columns, effective_limits_for, limit_key, norm_limits, units_of,
    WqiKind,
};
use super::*;

use crate::models::{normalize_text, GroupEntry, TableGroup};
use crate::settings::ExtractionSettings;

/// Samples that are shown in another colour within the same matrix: the ones
/// that carry any of these texts in `Referencia Cliente` or in the file name.
pub(crate) const TINTED_SAMPLES: &[&str] = &["reference"];

pub(crate) fn is_tinted_sample(entry: &GroupEntry) -> bool {
    let text = normalize_text(
        &format!(
            "{} {}",
            meta_get(&entry.metadata, "Referencia Cliente"),
            filename_of(entry)
        ),
        true,
    );
    TINTED_SAMPLES.iter().any(|mark| text.contains(mark))
}

/// Position of a sample along the stream: the distance in metres and, at the
/// same distance, upstream before downstream (`Malembo 100m Aguas Abajo`).
/// `None` when the label does not name a direction.
pub(crate) fn sample_point_key(text: &str) -> Option<(u64, u8)> {
    let text = normalize_text(text, true);
    let direction = if text.contains("aguas arriba") {
        0
    } else if text.contains("aguas abajo") {
        1
    } else {
        return None;
    };
    let meters = distance_re()
        .captures(&text)
        .and_then(|captures| captures.get(1))
        .and_then(|value| value.as_str().parse().ok())
        .unwrap_or(0);
    Some((meters, direction))
}

fn distance_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(\d+)\s*(?:metros|mts|m)\b").unwrap())
}

/// Alphabetical order of the parameters, as in the model workbook: ignoring
/// note marks (`**pH`), accents and capitals.
pub(crate) fn row_sort_key(label: &str) -> String {
    normalize_text(label, true)
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .to_string()
}

/// Map of row renames with the keys normalized (without accents or capitals),
/// to compare against the labels as they come.
pub(crate) fn normalized_renames(renames: &HashMap<String, String>) -> HashMap<String, String> {
    renames
        .iter()
        .map(|(from, to)| (normalize_text(from, true), to.clone()))
        .collect()
}

/// The label to use: the renamed one if `renames` changes it, or the original.
pub(crate) fn renamed_label<'a>(label: &'a str, renames: &'a HashMap<String, String>) -> &'a str {
    if renames.is_empty() {
        return label;
    }
    renames
        .get(&normalize_text(label, true))
        .map(String::as_str)
        .unwrap_or(label)
}

/// Applies the row renames to the labels (first cell) of the blocks.
pub(crate) fn apply_row_renames(blocks: &mut [ProfileBlock], renames: &HashMap<String, String>) {
    if renames.is_empty() {
        return;
    }
    for block in blocks {
        for row in &mut block.rows {
            if let Some(label) = row.first_mut() {
                if let Some(new) = renames.get(&normalize_text(label, true)) {
                    *label = new.clone();
                }
            }
        }
    }
}

/// Sorts the rows of a matrix alphabetically (and their per-cell marks), using
/// the renamed label if there is one, as in the model workbook.
pub(crate) fn sort_matrix_rows(block: &mut ProfileBlock, renames: &HashMap<String, String>) {
    let mut order: Vec<usize> = (0..block.rows.len()).collect();
    order.sort_by_key(|&index| {
        let label = block.rows[index].first().map_or("", String::as_str);
        row_sort_key(renamed_label(label, renames))
    });
    let reorder = |grid: &mut Vec<Vec<bool>>| {
        if grid.is_empty() {
            return;
        }
        grid.resize(order.len(), Vec::new());
        *grid = order.iter().map(|&index| grid[index].clone()).collect();
    };
    reorder(&mut block.manual);
    reorder(&mut block.highlights);
    reorder(&mut block.below_detection);
    if !block.accent_rows.is_empty() {
        let accent: HashSet<usize> = block.accent_rows.iter().copied().collect();
        block.accent_rows = (0..order.len())
            .filter(|&new| accent.contains(&order[new]))
            .collect();
    }
    block.rows = order
        .iter()
        .map(|&index| block.rows[index].clone())
        .collect();
}

pub(crate) const ROW_KEY_HINTS: &[&str] = &["variable", "parametro", "descripcion"];
pub(crate) const VALUE_HINTS: &[&str] = &["resultado", "valor"];

/// The first column whose name contains any of the hints, ignoring accents and
/// capitals (`DESCRIPCIÓN`, `Parámetro`).
pub(crate) fn hinted_column(header: &[String], hints: &[&str]) -> Option<String> {
    header
        .iter()
        .find(|cell| {
            let name = normalize_text(cell, true);
            hints.iter().any(|hint| name.contains(hint))
        })
        .cloned()
}

pub(crate) fn guess_row_key(header: &[String]) -> Option<String> {
    hinted_column(header, ROW_KEY_HINTS)
        .or_else(|| header.iter().find(|cell| !cell.trim().is_empty()).cloned())
}

pub(crate) fn guess_value(header: &[String]) -> Option<String> {
    hinted_column(header, VALUE_HINTS).or_else(|| {
        header
            .iter()
            .rev()
            .find(|cell| !cell.trim().is_empty())
            .cloned()
    })
}

/// Default header: the date from the file name (if there is one) and every
/// sample metadata except `Archivo`, `Pagina` and notes.
pub(crate) fn auto_header_levels(group: &TableGroup) -> Vec<HeaderLevel> {
    let mut levels = Vec::new();
    let has_date = group
        .entries
        .iter()
        .any(|entry| date_re().is_match(&filename_of(entry)));
    if has_date {
        levels.push(HeaderLevel {
            label: "FECHA".to_string(),
            source: FieldSource::FilenameDate,
        });
    }
    for key in &group.metadata_keys {
        if key == "Archivo" || key == "Pagina" || key == "_notas" {
            continue;
        }
        levels.push(HeaderLevel {
            label: key.clone(),
            source: FieldSource::Meta { key: key.clone() },
        });
    }
    levels
}

pub(crate) fn date_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\d{4}-\d{2}-\d{2}").unwrap())
}

pub(crate) fn filename_tokens(name: &str) -> Vec<String> {
    name.split(|c: char| !c.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(|token| token.to_string())
        .collect()
}

pub(crate) fn filename_of(entry: &GroupEntry) -> String {
    meta_get(&entry.metadata, "Archivo")
}

pub(crate) fn data_value(entry: &GroupEntry, header: &[String], name: &str) -> String {
    let target = normalized(name);
    header
        .iter()
        .position(|cell| normalized(cell) == target)
        .and_then(|index| entry.row.get(index).cloned())
        .unwrap_or_default()
}

pub(crate) fn resolve_field(entry: &GroupEntry, header: &[String], source: &FieldSource) -> String {
    match source {
        FieldSource::Meta { key } => meta_get(&entry.metadata, key),
        FieldSource::Column { name } => data_value(entry, header, name),
        FieldSource::Const { value } => value.clone(),
        FieldSource::FilenameDate => {
            let name = filename_of(entry);
            date_re()
                .find(&name)
                .map(|found| found.as_str().to_string())
                .unwrap_or_default()
        }
        FieldSource::FilenamePart { index } => filename_tokens(&filename_of(entry))
            .get(*index)
            .cloned()
            .unwrap_or_default(),
    }
}
pub(crate) fn aggregate(values: &[String], mode: DuplicateMode) -> String {
    match mode {
        DuplicateMode::First => values.first().cloned().unwrap_or_default(),
        DuplicateMode::Last => values.last().cloned().unwrap_or_default(),
        DuplicateMode::Join => values.join(", "),
        DuplicateMode::Sum | DuplicateMode::Average => {
            let numbers: Vec<f64> = values
                .iter()
                .filter_map(|value| crate::excel::maybe_number(value))
                .collect();
            if numbers.is_empty() {
                return values.first().cloned().unwrap_or_default();
            }
            let total: f64 = numbers.iter().sum();
            let result = if mode == DuplicateMode::Average {
                total / numbers.len() as f64
            } else {
                total
            };
            format_number(result)
        }
    }
}

/// Fields that identify a column (one sample): those of `params` or, by
/// default, the `Código Muestra` (or the file name if there is none).
pub(crate) fn pivot_column_key(params: &PivotParams, group: &TableGroup) -> Vec<FieldSource> {
    if !params.column_key.is_empty() {
        return params.column_key.clone();
    }
    let key = if group.metadata_keys.iter().any(|k| k == "Código Muestra") {
        "Código Muestra"
    } else {
        "Archivo"
    };
    vec![FieldSource::Meta {
        key: key.to_string(),
    }]
}

pub(crate) fn pivot_column_id(
    entry: &GroupEntry,
    header: &[String],
    column_key: &[FieldSource],
) -> String {
    column_key
        .iter()
        .map(|source| resolve_field(entry, header, source))
        .collect::<Vec<_>>()
        .join("\u{1f}")
}

/// A hand-written value, with a decimal comma even if it was typed with a dot.
pub(crate) fn manual_value(value: &str) -> String {
    let text = value.trim();
    if !text.contains(',') && text.matches('.').count() == 1 {
        text.replace('.', ",")
    } else {
        text.to_string()
    }
}

/// Applies the hand-written values to a matrix (parameter × sample) and marks
/// those cells in `block.manual`. If the parameter has no row, it creates one.
/// `same_row` lets the profile recognize a row under another name. Returns the
/// parameters that were applied.
pub(crate) fn apply_manual(
    block: &mut ProfileBlock,
    manual: &ManualParams,
    same_row: &dyn Fn(&str, &str) -> bool,
) -> Vec<String> {
    let mut written: Vec<String> = Vec::new();
    let samples: Vec<String> = block.columns.iter().skip(1).cloned().collect();
    for (parameter, entry) in &manual.manual {
        let key = limit_key(parameter);
        let all = entry
            .all
            .as_deref()
            .map(manual_value)
            .filter(|value| !value.is_empty());
        let cells: Vec<(usize, Option<String>)> = samples
            .iter()
            .enumerate()
            .filter_map(|(column, id)| {
                let specific = entry
                    .samples
                    .get(id)
                    .map(|value| manual_value(value))
                    .filter(|value| !value.is_empty());
                match specific {
                    Some(value) => Some((column, Some(value))),
                    // `None`: fill with `all` if the cell is empty.
                    None => (all.is_some() && entry.filled.contains(id)).then_some((column, None)),
                }
            })
            .collect();
        if key.is_empty() || cells.is_empty() {
            continue;
        }
        let position = block.rows.iter().position(|row| {
            let label = row.first().map(String::as_str).unwrap_or("");
            limit_key(label) == key || same_row(label, parameter)
        });
        let position = position.unwrap_or_else(|| {
            let mut row = vec![String::new(); samples.len() + 1];
            row[0] = parameter.clone();
            block.rows.push(row);
            block.rows.len() - 1
        });
        if block.manual.len() < block.rows.len() {
            block.manual.resize(block.rows.len(), Vec::new());
        }
        block.manual[position].resize(samples.len() + 1, false);
        for (column, specific) in cells {
            let cell = &mut block.rows[position][column + 1];
            let value = match (specific, &all) {
                (Some(value), _) => value,
                (None, Some(value)) if cell.trim().is_empty() => value.clone(),
                _ => continue,
            };
            *cell = value;
            block.manual[position][column + 1] = true;
        }
        written.push(parameter.clone());
    }
    written
}
/// Completes a matrix (parameter × sample) with the measurements from other
/// reports. It only fills empty cells: it never replaces a value from the main
/// report. If the parameter has no row, it creates one.
pub(crate) fn apply_supplement(
    block: &mut ProfileBlock,
    supplement: &SupplementParams,
    same_row: &dyn Fn(&str, &str) -> bool,
) {
    let samples: Vec<String> = block.columns.iter().skip(1).cloned().collect();
    for (parameter, values) in &supplement.supplement {
        let key = limit_key(parameter);
        let cells: Vec<(usize, &String)> = samples
            .iter()
            .enumerate()
            .filter_map(|(column, id)| values.get(id).map(|value| (column, value)))
            .filter(|(_, value)| !value.trim().is_empty())
            .collect();
        if key.is_empty() || cells.is_empty() {
            continue;
        }
        let position = block.rows.iter().position(|row| {
            let label = row.first().map(String::as_str).unwrap_or("");
            limit_key(label) == key || same_row(label, parameter)
        });
        let position = position.unwrap_or_else(|| {
            let mut row = vec![String::new(); samples.len() + 1];
            row[0] = parameter.clone();
            block.rows.push(row);
            block.rows.len() - 1
        });
        for (column, value) in cells {
            let cell = &mut block.rows[position][column + 1];
            if cell.trim().is_empty() {
                *cell = value.clone();
            }
        }
    }
}

/// Matrix parameters of a profile (the index keeps them in `pivot`).
pub(crate) fn matrix_params(output: &OutputConfig) -> PivotParams {
    if WqiKind::of(&output.profile).is_some() {
        serde_json::from_value::<WqiParams>(output.params.clone())
            .map(|params| params.pivot)
            .unwrap_or_default()
    } else {
        serde_json::from_value(output.params.clone()).unwrap_or_default()
    }
}

/// Looks in `others` (the other table types) for measurements of the samples
/// in `group`: rows with the same sample identifier (`Código Muestra`) in a
/// table that has a parameter and a result column. Used to bring into the
/// matrix what another laboratory measures in a separate report.
pub fn supplement_values(
    group: &TableGroup,
    output: &OutputConfig,
    others: &[TableGroup],
) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut found: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let column_key = pivot_column_key(&matrix_params(output), group);
    // Only identifiers that do not depend on the table columns: in another
    // report type those columns are different.
    let portable = column_key
        .iter()
        .all(|source| matches!(source, FieldSource::Meta { key } if key != "Archivo"));
    if !portable {
        return found;
    }
    let samples: HashSet<String> = group
        .entries
        .iter()
        .map(|entry| pivot_column_id(entry, &group.header, &column_key))
        .collect();
    for other in others {
        if other.signature == group.signature {
            continue;
        }
        let (Some(row_key), Some(value)) = (
            hinted_column(&other.header, ROW_KEY_HINTS),
            hinted_column(&other.header, VALUE_HINTS),
        ) else {
            continue;
        };
        for entry in &other.entries {
            let sample = pivot_column_id(entry, &other.header, &column_key);
            if sample.replace('\u{1f}', "").trim().is_empty() || !samples.contains(&sample) {
                continue;
            }
            let parameter = data_value(entry, &other.header, &row_key);
            let measured = data_value(entry, &other.header, &value);
            if parameter.trim().is_empty() || measured.trim().is_empty() {
                continue;
            }
            found
                .entry(parameter)
                .or_default()
                .entry(sample)
                .or_insert(measured);
        }
    }
    found
}

/// Carries the corrections made in the matrix (one specific value of one
/// sample) back to a table of a report, so that the report sheet and the
/// measurement list show the same as the matrix. The "for all samples" values
/// are not applied here: they are not in the report.
pub fn correct_table(
    table: &mut crate::models::Table,
    output: &OutputConfig,
    entries: &BTreeMap<String, ManualEntry>,
) {
    let params = matrix_params(output);
    let position = |name: Option<String>| {
        let target = normalized(&name?);
        table
            .header
            .iter()
            .position(|cell| normalized(cell) == target)
    };
    let (Some(row_column), Some(value_column)) = (
        position(
            params
                .row_key
                .clone()
                .or_else(|| guess_row_key(&table.header)),
        ),
        position(params.value.clone().or_else(|| guess_value(&table.header))),
    ) else {
        return;
    };
    if row_column == value_column {
        return;
    }
    let mut metadata = vec![("Archivo".to_string(), table.source.clone())];
    metadata.extend(table.metadata.iter().cloned());
    let column_key = if !params.column_key.is_empty() {
        params.column_key.clone()
    } else {
        let key = if metadata.iter().any(|(key, _)| key == "Código Muestra") {
            "Código Muestra"
        } else {
            "Archivo"
        };
        vec![FieldSource::Meta {
            key: key.to_string(),
        }]
    };
    let header = table.header.clone();
    for row in &mut table.rows {
        let label = limit_key(row.get(row_column).map(String::as_str).unwrap_or(""));
        if label.is_empty() {
            continue;
        }
        let sample = pivot_column_id(
            &GroupEntry {
                metadata: metadata.clone(),
                row: row.clone(),
            },
            &header,
            &column_key,
        );
        for (parameter, entry) in entries {
            if limit_key(parameter) != label {
                continue;
            }
            let value = entry.samples.get(&sample).map(|value| manual_value(value));
            if let (Some(value), Some(cell)) = (value, row.get_mut(value_column)) {
                if !value.is_empty() {
                    *cell = value;
                }
            }
        }
    }
}

/// Builds the matrix: rows = values of `row_key`, columns = samples identified
/// by `column_key`, cells = `value`.
pub(crate) fn pivot_profile(
    group: &TableGroup,
    config: &TableConfig,
    output: &OutputConfig,
    settings: &ExtractionSettings,
) -> Vec<ProfileBlock> {
    let params: PivotParams = serde_json::from_value(output.params.clone()).unwrap_or_default();

    let (Some(row_key), Some(value)) = (
        params
            .row_key
            .clone()
            .or_else(|| guess_row_key(&group.header)),
        params.value.clone().or_else(|| guess_value(&group.header)),
    ) else {
        return crate::excel::default_group_profile(group, config, output, settings);
    };

    let column_key = pivot_column_key(&params, group);

    let header_levels = if params.header_levels.is_empty() {
        auto_header_levels(group)
    } else {
        params.header_levels.clone()
    };

    struct Column {
        id: String,
        levels: Vec<String>,
        tinted: bool,
        source: String,
        /// Distance and, at the same distance, upstream before downstream,
        /// when the label names a direction.
        point: Option<(u64, u8)>,
    }

    let mut columns: Vec<Column> = Vec::new();
    let mut column_index: HashMap<String, usize> = HashMap::new();
    let mut row_labels: Vec<String> = Vec::new();
    let mut row_index: HashMap<String, usize> = HashMap::new();
    let mut triples: Vec<(usize, usize, String)> = Vec::new();

    for entry in &group.entries {
        let column_id = pivot_column_id(entry, &group.header, &column_key);
        let column = match column_index.get(&column_id) {
            Some(&index) => index,
            None => {
                let levels = header_levels
                    .iter()
                    .map(|level| resolve_field(entry, &group.header, &level.source))
                    .collect();
                let source = filename_of(entry);
                let point = sample_point_key(&format!(
                    "{} {}",
                    meta_get(&entry.metadata, "Referencia Cliente"),
                    source
                ));
                columns.push(Column {
                    id: column_id.clone(),
                    levels,
                    tinted: is_tinted_sample(entry),
                    source,
                    point,
                });
                let index = columns.len() - 1;
                column_index.insert(column_id, index);
                index
            }
        };

        let row_id = data_value(entry, &group.header, &row_key);
        let row = match row_index.get(&row_id) {
            Some(&index) => index,
            None => {
                row_labels.push(row_id.clone());
                let index = row_labels.len() - 1;
                row_index.insert(row_id, index);
                index
            }
        };

        triples.push((row, column, data_value(entry, &group.header, &value)));
    }

    let mut order: Vec<usize> = (0..columns.len()).collect();
    // By default: by distance and, at the same distance, upstream before
    // downstream (`100m Aguas Arriba`, `100m Aguas Abajo`, `500m Aguas Arriba`,
    // `500m Aguas Abajo`). The rest keep the natural order of the files:
    // `Pozo 2` before `Pozo 11`, as in the model workbook.
    order.sort_by(|&a, &b| match (columns[a].point, columns[b].point) {
        (Some(left), Some(right)) => left
            .cmp(&right)
            .then_with(|| natural_cmp(&columns[a].source, &columns[b].source)),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => natural_cmp(&columns[a].source, &columns[b].source),
    });
    // The samples shown in another colour stay together at the end (the
    // Reference wells after the landfill ones).
    order.sort_by_key(|&index| columns[index].tinted);
    if !params.column_sort.is_empty() {
        let sort_indices: Vec<usize> = params
            .column_sort
            .iter()
            .filter_map(|key| {
                let target = normalized(key);
                header_levels
                    .iter()
                    .position(|level| normalized(&level.label) == target)
            })
            .collect();
        if !sort_indices.is_empty() {
            order.sort_by(|&a, &b| {
                for &level in &sort_indices {
                    let value_a = columns[a].levels.get(level).cloned().unwrap_or_default();
                    let value_b = columns[b].levels.get(level).cloned().unwrap_or_default();
                    let cmp = natural_cmp(&value_a, &value_b);
                    if cmp != Ordering::Equal {
                        return cmp;
                    }
                }
                natural_cmp(&columns[a].id, &columns[b].id)
            });
        }
    }
    if !params.column_order.is_empty() {
        let rank: HashMap<&str, usize> = params
            .column_order
            .iter()
            .enumerate()
            .map(|(index, id)| (id.as_str(), index))
            .collect();
        order.sort_by_key(|&index| {
            rank.get(columns[index].id.as_str())
                .copied()
                .unwrap_or(usize::MAX)
        });
    }

    let mut cells: Vec<Vec<Vec<String>>> = vec![vec![Vec::new(); columns.len()]; row_labels.len()];
    for (row, column, value) in triples {
        cells[row][column].push(value);
    }

    let mut header_columns = vec![params.row_header_label.clone().unwrap_or_default()];
    for &index in &order {
        header_columns.push(columns[index].id.clone());
    }

    let extra_header_rows: Vec<Vec<String>> = header_levels
        .iter()
        .enumerate()
        .map(|(level, definition)| {
            let mut line = vec![definition.label.clone()];
            for &index in &order {
                line.push(
                    columns[index]
                        .levels
                        .get(level)
                        .cloned()
                        .unwrap_or_default(),
                );
            }
            line
        })
        .collect();

    let rows: Vec<Vec<String>> = row_labels
        .iter()
        .enumerate()
        .map(|(row, label)| {
            let mut line = vec![label.clone()];
            for &index in &order {
                line.push(aggregate(&cells[row][index], params.on_duplicate));
            }
            line
        })
        .collect();

    let mut block = ProfileBlock {
        title: None,
        columns: header_columns,
        data_start: 1,
        text_columns: Vec::new(),
        rows,
        extra_header_rows,
        highlights: Vec::new(),
        limit_columns: Vec::new(),
        manual: Vec::new(),
        below_detection: Vec::new(),
        tinted_columns: order
            .iter()
            .enumerate()
            .filter(|(_, &index)| columns[index].tinted)
            .map(|(position, _)| position + 1)
            .collect(),
        accent_rows: Vec::new(),
        centered: false,
        dedup_key: Some(MATRIX_DEDUP_KEY.to_string()),
    };
    let supplement: SupplementParams =
        serde_json::from_value(output.params.clone()).unwrap_or_default();
    apply_supplement(&mut block, &supplement, &|_, _| false);
    let manual: ManualParams = serde_json::from_value(output.params.clone()).unwrap_or_default();
    apply_manual(&mut block, &manual, &|_, _| false);
    // "Límite" columns (one per standard): the `limit_norms` list or, if it is
    // empty, the active standard when `show_limits` is on.
    let norm_ids: Vec<String> = if !params.limit_norms.is_empty() {
        params.limit_norms.clone()
    } else if params.show_limits {
        vec![active_norm(&params.limits).to_string()]
    } else {
        Vec::new()
    };
    if !norm_ids.is_empty() {
        let norms: Vec<(String, Vec<LimitEntry>, Vec<LimitEntry>)> = norm_ids
            .iter()
            .map(|norm| {
                let base = norm_limits(norm);
                let limits = effective_limits_for(&params.limits, norm, base.clone());
                (norm.clone(), limits, base)
            })
            .collect();
        let units = units_of(group);
        apply_limit_columns(&mut block, &norms, &params.limits, &units);
    }
    // The variables go in alphabetical order, like the model workbook (by the
    // renamed label if there is one).
    let renames = normalized_renames(&params.row_renames);
    sort_matrix_rows(&mut block, &renames);
    vec![block]
}
