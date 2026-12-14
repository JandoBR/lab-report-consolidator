use std::collections::HashSet;
use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;
use rust_xlsxwriter::{Color, Format, FormatAlign, Workbook, Worksheet};

use crate::consolidate::{
    config_key, contracted_parameter, is_contracted_source, table_group_signature,
};
use crate::error::EngineError;
use crate::flatten::tables_by_document;
use crate::models::{meta_get, Table, TableGroup};
use crate::pma_sheet::write_pma_sheet;
use crate::profiles::{
    build_profile, OutputConfig, ProfileBlock, TableConfig, TableConfigs, PMA_PROFILE,
};
use crate::settings::ExtractionSettings;

pub const MODE_BOTH: &str = "ambos";
pub const MODE_PER_FILE: &str = "por_archivo";
pub const MODE_BY_TYPE: &str = "por_tipo";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportMode {
    Both,
    PerFile,
    ByType,
}

impl ExportMode {
    pub fn from_str(value: &str) -> Self {
        match value {
            MODE_PER_FILE => ExportMode::PerFile,
            MODE_BY_TYPE => ExportMode::ByType,
            _ => ExportMode::Both,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            ExportMode::Both => MODE_BOTH,
            ExportMode::PerFile => MODE_PER_FILE,
            ExportMode::ByType => MODE_BY_TYPE,
        }
    }
}

fn invalid_sheet() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[\[\]:*?/\\]").unwrap())
}

fn slug_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[^0-9A-Za-zñÑáéíóúÁÉÍÓÚ]+").unwrap())
}

fn number_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^-?\d{1,3}(?:\.\d{3})*(?:,\d+)?$|^-?\d+(?:,\d+)?$").unwrap())
}

/// A zero followed by a dot (`0.005`) can only be a decimal: no number groups
/// thousands starting with zero.
fn zero_dot_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^-?0\.\d+$").unwrap())
}

pub fn maybe_number(value: &str) -> Option<f64> {
    let text = value.trim();
    if zero_dot_re().is_match(text) {
        return text.parse::<f64>().ok();
    }
    if text.is_empty() || !number_re().is_match(text) {
        return None;
    }
    text.replace('.', "").replace(',', ".").parse::<f64>().ok()
}

fn dot_number_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^-?(?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?$").unwrap())
}

/// Converts a number written with a decimal dot (`0.005`, `<1,234.5`) to the
/// comma convention used by the rest of the app (`0,005`, `<1234,5`). Returns
/// `None` if the text is not a number of that style or does not change.
pub fn dot_to_comma(value: &str) -> Option<String> {
    let text = value.trim();
    let number = text.trim_start_matches(['<', '>', '≤', '≥', '~', ' ']);
    if !dot_number_re().is_match(number) || !number.contains(['.', ',']) {
        return None;
    }
    let prefix = &text[..text.len() - number.len()];
    Some(format!(
        "{prefix}{}",
        number.replace(',', "").replace('.', ",")
    ))
}

/// Excel rejects sheet names that start or end with a space or an apostrophe.
fn trim_edges(name: &str) -> String {
    name.trim_matches(|c: char| c.is_whitespace() || c == '\'')
        .to_string()
}

fn sanitize_name(base: &str) -> String {
    let cleaned = invalid_sheet().replace_all(base, "");
    let trimmed: String = cleaned.chars().take(31).collect();
    let trimmed = trim_edges(&trimmed);
    if trimmed.is_empty() {
        "Hoja".to_string()
    } else {
        trimmed
    }
}

/// Sheet names are case-insensitive for Excel, so `used` holds lowercase keys.
fn unique_name(base: &str, used: &mut HashSet<String>) -> String {
    let name = sanitize_name(base);
    let mut candidate = name.clone();
    let mut n = 2;
    while used.contains(&candidate.to_lowercase()) {
        let suffix = format!("-{n}");
        let keep = 31usize.saturating_sub(suffix.len());
        let head: String = name.chars().take(keep).collect();
        candidate = trim_edges(&format!("{head}{suffix}"));
        n += 1;
    }
    used.insert(candidate.to_lowercase());
    candidate
}

fn file_sheet_name(source: &str) -> String {
    Path::new(source)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| source.to_string())
}

/// Short names of the profiles, as in the app's consolidated list.
fn profile_title(profile: &str) -> &'static str {
    match profile {
        "default" => "Lista de mediciones",
        "pivote" => "Matriz de resultados",
        "bc_wqi" => "Índice BC WQI",
        "ccme_wqi" => "Índice CCME WQI",
        "icomo" => "Índice ICOMO",
        "icosus" => "Índice ICOSUS",
        "ica" => "Índice ICA",
        "biogas" => "Biogás",
        "lixiviado" => "Eficiencia de lixiviado",
        "material_particulado" => "Material particulado (ICA IDEAM)",
        "estabilidad" => "Estabilidad",
        "pma" => "Plan de manejo",
        _ => "",
    }
}

/// Reports of the subcontracted series (`R 425522 …`).
fn is_contracted(group: &TableGroup) -> bool {
    let sources = group.sources();
    !sources.is_empty() && sources.iter().all(|source| is_contracted_source(source))
}

/// Caption of the tables of a group (without the «Tabla N.» numbering), when
/// they all share one.
pub fn group_caption(group: &TableGroup) -> Option<String> {
    let mut found: Option<String> = None;
    for entry in &group.entries {
        let Some((_, caption)) = entry.metadata.iter().find(|(key, _)| key == "_tabla") else {
            continue;
        };
        let caption = clean_caption(caption);
        if caption.is_empty() {
            continue;
        }
        match &found {
            None => found = Some(caption),
            Some(current) if *current == caption => {}
            Some(_) => return None,
        }
    }
    found
}

fn clean_caption(caption: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^(?i)tabla\s+\d+[a-z]?\s*[.:\-–]?\s*").unwrap());
    let text = re.replace(caption.trim(), "");
    let text = text.trim().trim_end_matches('.').trim();
    let text = text
        .replace("directas tomadas en campo", "en campo")
        .replace("Resultados de las ", "")
        .replace("Resultados de los ", "");
    let text = crate::models::collapse(&text);
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => text,
    }
}

/// Header labels that describe the column itself, not the sample it holds.
const NON_SAMPLE_HEADERS: &[&str] = &[
    "acreditacion",
    "codigo interno",
    "identificacion cliente",
    "incertidumbre",
    "item",
    "limite",
    "metodo",
    "muestra",
    "norma",
    "observacion",
    "parametro",
    "rango",
    "resultado",
    "tecnica",
    "unidad",
    "unidades",
    "valor",
];

fn is_sample_header(cell: &str) -> bool {
    let normalized = crate::models::normalize_text(cell, true);
    let first = normalized
        .split([' ', '/', '(', '['])
        .next()
        .unwrap_or_default()
        .trim();
    !cell.trim().is_empty()
        && !NON_SAMPLE_HEADERS.contains(&normalized.as_str())
        && !NON_SAMPLE_HEADERS.contains(&first)
}

/// Name of a subcontracted table: the sample-id list, or the parameter its
/// results are about (e.g. «Molibdeno», «Mercurio»).
pub fn contracted_title(group: &TableGroup) -> String {
    use crate::models::normalize_text;
    let norm = |cell: &String| normalize_text(cell, true);
    if group
        .header
        .iter()
        .any(|cell| norm(cell) == "codigo interno")
    {
        return "ID Muestras".to_string();
    }
    let rows: Vec<Vec<String>> = group
        .entries
        .iter()
        .map(|entry| entry.row.clone())
        .collect();
    let Some(parameter) = contracted_parameter(&group.header, &rows) else {
        return "Contratado".to_string();
    };
    let sample = group
        .header
        .last()
        .filter(|cell| is_sample_header(cell))
        .map(|cell| cell.split('/').next().unwrap_or(cell).trim().to_string());
    match sample {
        Some(sample) if !sample.is_empty() => format!("{parameter} · {sample}"),
        _ => parameter,
    }
}

fn is_index(profile: &str) -> bool {
    matches!(profile, "icomo" | "icosus" | "ica" | "bc_wqi" | "ccme_wqi")
}

/// Name the client sees in the consolidated list, reused for the sheet tab.
fn group_title(group: &TableGroup, config: &TableConfig, settings: &ExtractionSettings) -> String {
    if is_contracted(group) {
        return contracted_title(group);
    }
    let outputs: Vec<&str> = config
        .outputs
        .iter()
        .filter(|output| output.enabled)
        .map(|output| output.profile.as_str())
        .collect();
    if outputs.len() > 1
        && outputs
            .iter()
            .all(|profile| *profile == "pivote" || is_index(profile))
        && outputs.iter().any(|profile| is_index(profile))
    {
        return if outputs.iter().any(|profile| *profile == "pivote") {
            "Matriz e índices".to_string()
        } else {
            "Índices".to_string()
        };
    }
    let only_list = outputs.iter().all(|profile| *profile == "default");
    let list_or_biogas = outputs
        .iter()
        .all(|profile| matches!(*profile, "default" | "biogas"));
    if list_or_biogas {
        if let Some(caption) = group_caption(group) {
            return caption;
        }
        if only_list {
            let label = crate::consolidate::program_of_signature(&group.signature)
                .and_then(|program| settings.program_labels.get(&program).cloned());
            if let Some(label) = label {
                return label;
            }
        }
    }
    if outputs.is_empty() {
        return String::new();
    }
    outputs
        .iter()
        .map(|profile| {
            let known = profile_title(profile);
            if known.is_empty() {
                crate::profiles::profile_name(profile)
            } else {
                known.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

/// Short category of a program, put before the sheet name.
fn category_abbreviation(program: &str) -> Option<&'static str> {
    Some(match program {
        "agua_subterranea" => "Subt",
        "agua_superficial" => "Sup",
        "agua_escorrentia" => "Esc",
        "agua_lixiviado" => "Lix",
        "agua_colector" => "Col",
        "biogas" => "Bio",
        "material_particulado" => "Aire",
        "estabilidad" => "Estab",
        "pma" => "PMA",
        _ => return None,
    })
}

/// `Subt - Resultados`: the category goes first, unless the name already
/// starts with it.
fn with_category(group: &TableGroup, name: &str) -> String {
    let Some(abbreviation) = crate::consolidate::program_of_signature(&group.signature)
        .as_deref()
        .and_then(category_abbreviation)
    else {
        return name.to_string();
    };
    let starts = crate::models::normalize_text(name, true)
        .starts_with(&crate::models::normalize_text(abbreviation, true));
    if starts {
        name.to_string()
    } else {
        format!("{abbreviation} - {name}")
    }
}

fn group_sheet_name(
    group: &TableGroup,
    config: &TableConfig,
    settings: &ExtractionSettings,
    index: usize,
) -> String {
    let title = group_title(group, config, settings);
    let program = crate::consolidate::program_of_signature(&group.signature);
    let title = match (
        &program,
        settings
            .program_labels
            .get(program.as_deref().unwrap_or("")),
    ) {
        (Some(_), Some(label)) if *label == title => "Resultados".to_string(),
        _ => title,
    };
    if !title.is_empty() {
        return with_category(group, &title);
    }
    // Fallback: the first header columns.
    let joined = group
        .header
        .iter()
        .filter(|cell| !cell.is_empty())
        .take(3)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(" ");
    let slug = slug_re()
        .replace_all(&joined, "-")
        .trim_matches('-')
        .to_string();
    if slug.is_empty() {
        format!("tabla-{index}")
    } else {
        format!("tabla-{index}-{slug}")
    }
}

fn write_cell(
    worksheet: &mut Worksheet,
    row: u32,
    col: u16,
    value: &str,
    parse_numbers: bool,
    bold: Option<&Format>,
) -> Result<(), EngineError> {
    let as_number = if parse_numbers {
        maybe_number(value)
    } else {
        None
    };
    let result = match as_number {
        Some(number) => match bold {
            Some(fmt) => worksheet.write_number_with_format(row, col, number, fmt),
            None => worksheet.write_number(row, col, number),
        },
        None => match bold {
            Some(fmt) => worksheet.write_string_with_format(row, col, value, fmt),
            None => worksheet.write_string(row, col, value),
        },
    };
    result.map_err(|e| EngineError::Excel(e.to_string()))?;
    Ok(())
}

fn write_row(
    worksheet: &mut Worksheet,
    row: u32,
    values: &[String],
    parse_numbers: bool,
) -> Result<(), EngineError> {
    for (col, value) in values.iter().enumerate() {
        write_cell(worksheet, row, col as u16, value, parse_numbers, None)?;
    }
    Ok(())
}

/// A row of the index: the sheet name is a link to that sheet, the text wraps
/// and everything is aligned to the top so long lists stay readable.
fn write_index_row(
    worksheet: &mut Worksheet,
    row: u32,
    values: &[String],
) -> Result<(), EngineError> {
    let excel = |e: rust_xlsxwriter::XlsxError| EngineError::Excel(e.to_string());
    let text = Format::new()
        .set_text_wrap()
        .set_align(FormatAlign::Top)
        .set_border_bottom(rust_xlsxwriter::FormatBorder::Hair)
        .set_border_color(Color::RGB(0xBFBFBF));
    let center = text.clone().set_align(FormatAlign::Center);
    let link = text
        .clone()
        .set_font_color(Color::RGB(0x1F4E9E))
        .set_underline(rust_xlsxwriter::FormatUnderline::Single);
    for (col, value) in values.iter().enumerate() {
        let col = col as u16;
        if col == 0 {
            let target = format!("internal:'{}'!A1", value.replace('\'', "''"));
            worksheet
                .write_url_with_format(
                    row,
                    col,
                    rust_xlsxwriter::Url::new(target).set_text(value.as_str()),
                    &link,
                )
                .map_err(excel)?;
        } else if col == 3 {
            match value.parse::<f64>() {
                Ok(number) => worksheet.write_number_with_format(row, col, number, &center),
                Err(_) => worksheet.write_string_with_format(row, col, value, &center),
            }
            .map_err(excel)?;
        } else if col == 1 {
            worksheet
                .write_string_with_format(row, col, value, &center)
                .map_err(excel)?;
        } else {
            worksheet
                .write_string_with_format(row, col, value, &text)
                .map_err(excel)?;
        }
    }
    Ok(())
}

fn configured(worksheet: &mut Worksheet, columns: usize) -> Result<(), EngineError> {
    worksheet
        .set_freeze_panes(1, 0)
        .map_err(|e| EngineError::Excel(e.to_string()))?;
    for col in 0..columns {
        let width = if col < 2 { 26.0 } else { 20.0 };
        worksheet
            .set_column_width(col as u16, width)
            .map_err(|e| EngineError::Excel(e.to_string()))?;
    }
    Ok(())
}

/// Column width for a blocks sheet (including the left margin).
fn configured_blocks(
    worksheet: &mut Worksheet,
    columns: usize,
    offset: u16,
) -> Result<(), EngineError> {
    for col in 0..columns {
        let width = if col == 0 { 30.0 } else { 20.0 };
        worksheet
            .set_column_width(offset + col as u16, width)
            .map_err(|e| EngineError::Excel(e.to_string()))?;
    }
    Ok(())
}

/// Left margin of blocks sheets: the table does not sit against the edge.
const GROUP_COL_OFFSET: u16 = 1;

/// Blank rows between one table and the next within the same sheet.
const TABLE_GAP: u32 = 3;

fn group_provenance(group: &TableGroup, settings: &ExtractionSettings) -> Vec<String> {
    let mut prov = vec!["Archivo".to_string(), "Pagina".to_string()];
    if settings.include_metadata {
        for key in &group.metadata_keys {
            if key != "Archivo" && key != "Pagina" {
                prov.push(key.clone());
            }
        }
    }
    prov
}

fn table_provenance(table: &Table, settings: &ExtractionSettings) -> Vec<String> {
    let mut prov = vec!["Pagina".to_string()];
    if settings.include_metadata {
        for (key, _) in &table.metadata {
            if key != "Archivo" && key != "Pagina" {
                prov.push(key.clone());
            }
        }
    }
    prov
}

fn column_key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// Key of a data column: its name, or `#indice` if it has none.
fn data_key(name: &str, index: usize) -> String {
    let text = name.trim();
    if text.is_empty() {
        format!("#{index}")
    } else {
        text.to_lowercase()
    }
}

/// Makes the keys unique: the second "RESULTADO" becomes `resultado#2`, the
/// third `resultado#3`…, so that hiding or renaming one does not affect the
/// other. Numbering is by occurrence (not by position) so the key is the same
/// in every view, no matter which columns come before it.
fn unique_keys(bases: &[String]) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut keys = Vec::with_capacity(bases.len());
    for base in bases {
        let mut key = base.clone();
        let mut n = 2;
        while seen.contains(&key) {
            key = format!("{base}#{n}");
            n += 1;
        }
        seen.insert(key.clone());
        keys.push(key);
    }
    keys
}

/// Keys of the `prov + header` columns. Provenance columns carry the `@` prefix
/// and are numbered separately from the data ones: that way the key of a data
/// column does not depend on how many provenance columns are shown.
fn column_keys(prov: &[String], header: &[String]) -> Vec<String> {
    let prov_bases: Vec<String> = prov.iter().map(|c| format!("@{}", column_key(c))).collect();
    let data_bases: Vec<String> = header
        .iter()
        .enumerate()
        .map(|(index, cell)| data_key(cell, index))
        .collect();
    let mut keys = unique_keys(&prov_bases);
    keys.extend(unique_keys(&data_bases));
    keys
}

/// Indices (relative to the header) of the columns that have neither a header
/// **nor** any data: they add nothing and are left out of the sheet.
fn dead_column_indices<'a, I>(header: &[String], rows: I) -> HashSet<usize>
where
    I: IntoIterator<Item = &'a [String]>,
{
    let mut dead: Vec<usize> = header
        .iter()
        .enumerate()
        .filter(|(_, cell)| cell.trim().is_empty())
        .map(|(index, _)| index)
        .collect();
    for row in rows {
        dead.retain(|&index| {
            row.get(index)
                .map(|cell| cell.trim().is_empty())
                .unwrap_or(true)
        });
        if dead.is_empty() {
            break;
        }
    }
    dead.into_iter().collect()
}

/// Returns, for each column to write, the name to display (renamed if
/// applicable) and the source index in `prov + header`, already filtering out
/// hidden and empty ones and in the requested order.
fn arrange(
    prov: &[String],
    header: &[String],
    config: &TableConfig,
    dead: &HashSet<usize>,
) -> Vec<(String, usize)> {
    let keys = column_keys(prov, header);
    let hidden: HashSet<&String> = config.hidden.iter().collect();

    let mut items: Vec<(String, usize)> = keys
        .iter()
        .enumerate()
        .filter(|(index, key)| {
            !hidden.contains(key) && !(index >= &prov.len() && dead.contains(&(index - prov.len())))
        })
        .map(|(index, key)| {
            let original = if index < prov.len() {
                prov[index].clone()
            } else {
                header[index - prov.len()].clone()
            };
            let display = config.renames.get(key).cloned().unwrap_or(original);
            (display, index)
        })
        .collect();

    if !config.order.is_empty() {
        items.sort_by_key(|(_, index)| {
            config
                .order
                .iter()
                .position(|k| k == &keys[*index])
                .unwrap_or(usize::MAX)
        });
    }
    items
}

fn columns_count(
    prov: &[String],
    header: &[String],
    config: &TableConfig,
    dead: &HashSet<usize>,
) -> usize {
    arrange(prov, header, config, dead).len().max(1)
}

/// Default profile: a single block with the provenance, the configured columns
/// (hidden/order/renames) and all the rows of the group.
pub(crate) fn default_group_profile(
    group: &TableGroup,
    config: &TableConfig,
    _output: &crate::profiles::OutputConfig,
    settings: &ExtractionSettings,
) -> Vec<ProfileBlock> {
    let prov = group_provenance(group, settings);
    let dead = dead_column_indices(
        &group.header,
        group.entries.iter().map(|e| e.row.as_slice()),
    );
    let layout = arrange(&prov, &group.header, config, &dead);

    let columns: Vec<String> = layout.iter().map(|(name, _)| name.clone()).collect();
    // Leading columns that are still provenance/identifiers (not data): they
    // are not converted to numbers even when the option is on.
    let data_start = layout.iter().take_while(|item| item.1 < prov.len()).count();
    // A custom order may move provenance columns after the data ones, so each
    // column is checked on its own as well.
    let text_columns: Vec<usize> = layout
        .iter()
        .enumerate()
        .filter(|(_, item)| item.1 < prov.len())
        .map(|(col, _)| col)
        .collect();
    let rows: Vec<Vec<String>> = group
        .entries
        .iter()
        .map(|entry| {
            let mut full: Vec<String> = prov
                .iter()
                .map(|key| meta_get(&entry.metadata, key))
                .collect();
            full.extend(entry.row.iter().cloned());
            layout
                .iter()
                .map(|(_, index)| full.get(*index).cloned().unwrap_or_default())
                .collect()
        })
        .collect();

    vec![ProfileBlock {
        title: None,
        columns,
        data_start,
        text_columns,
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

fn write_profile_sheet(
    worksheet: &mut Worksheet,
    blocks: &[ProfileBlock],
    settings: &ExtractionSettings,
    columns: usize,
    outputs: &[&OutputConfig],
) -> Result<(), EngineError> {
    if let ([output], [block]) = (outputs, blocks) {
        if output.profile == PMA_PROFILE && block.columns.len() == 3 {
            return write_pma_sheet(worksheet, block)
                .map_err(|e| EngineError::Excel(e.to_string()));
        }
    }
    // Top margin (blank row 0) and left margin (column 0).
    write_group_blocks(worksheet, blocks, settings, 1)?;
    configured_blocks(worksheet, columns, GROUP_COL_OFFSET)
}

/// Writes the blocks of a profile stacked on the same sheet.
fn write_group_blocks(
    worksheet: &mut Worksheet,
    blocks: &[ProfileBlock],
    settings: &ExtractionSettings,
    start_row: u32,
) -> Result<u32, EngineError> {
    let title_format = Format::new().set_bold().set_font_size(12);
    // Distinguishable headers: bold + light background. The first column (the
    // row labels) is bold too.
    let header_format = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0xD9_E1_F2));
    let label_format = Format::new().set_bold();
    // Cells that exceed a limit: light red background and dark red text.
    let highlight_format = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0xFF_C7_CE))
        .set_font_color(Color::RGB(0x9C_00_06));
    // Exceedances that are a "less than" (`<0,50` with limit 0.2): orange.
    let below_detection_format = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0xF8_CB_AD))
        .set_font_color(Color::RGB(0x84_3C_0C));
    let note_format = Format::new().set_italic();
    // Samples that are singled out inside the matrix (reference samples): light
    // green, as in the model workbook.
    let tint = Color::RGB(0xDC_ED_D5);
    let tinted_header_format = Format::new().set_bold().set_background_color(tint);
    let tinted_format = Format::new().set_background_color(tint);
    // Legal limit column: yellow; its header is merged and centered.
    let limit_format = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0xFF_F2_CC));
    let limit_header_format = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0xFF_F2_CC))
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter);
    // Accent rows (e.g. the value of the ICOMO/ICOSUS/ICA index): gold, as in
    // the model workbook.
    let accent_format = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0xFF_FF_66));
    let offset = GROUP_COL_OFFSET;
    let mut row = start_row;
    for block in blocks {
        if let Some(title) = &block.title {
            write_cell(worksheet, row, offset, title, false, Some(&title_format))?;
            row += 1;
        }
        let centered_limit = block
            .centered
            .then(|| limit_format.clone().set_align(FormatAlign::Center));
        let centered_tinted = block
            .centered
            .then(|| tinted_header_format.clone().set_align(FormatAlign::Center));
        let centered_header = block
            .centered
            .then(|| header_format.clone().set_align(FormatAlign::Center));
        let header_cell_format = |col: usize| {
            if block.limit_columns.contains(&col) {
                centered_limit.as_ref().unwrap_or(&limit_format)
            } else if block.tinted_columns.contains(&col) {
                centered_tinted.as_ref().unwrap_or(&tinted_header_format)
            } else {
                centered_header.as_ref().unwrap_or(&header_format)
            }
        };
        let header_start = row;
        for header in &block.extra_header_rows {
            let mut col = 0;
            while col < header.len() {
                // The limit column has no sub-level: it is written once, in a
                // merged cell, after the extra header rows.
                if block.limit_columns.contains(&col) {
                    col += 1;
                    continue;
                }
                // A label spans the empty cells that follow it, so a group
                // (e.g. the three values of one survey) gets one header cell.
                let mut end = col;
                while end + 1 < header.len()
                    && header[end + 1].is_empty()
                    && !block.limit_columns.contains(&(end + 1))
                {
                    end += 1;
                }
                if end > col && !header[col].is_empty() {
                    worksheet
                        .merge_range(
                            row,
                            offset + col as u16,
                            row,
                            offset + end as u16,
                            &header[col],
                            header_cell_format(col),
                        )
                        .map_err(|e| EngineError::Excel(e.to_string()))?;
                } else {
                    write_cell(
                        worksheet,
                        row,
                        offset + col as u16,
                        &header[col],
                        false,
                        Some(header_cell_format(col)),
                    )?;
                }
                col = end + 1;
            }
            row += 1;
        }
        for (col, name) in block.columns.iter().enumerate() {
            if block.limit_columns.contains(&col) && row > header_start {
                worksheet
                    .merge_range(
                        header_start,
                        offset + col as u16,
                        row,
                        offset + col as u16,
                        name,
                        &limit_header_format,
                    )
                    .map_err(|e| EngineError::Excel(e.to_string()))?;
                continue;
            }
            write_cell(
                worksheet,
                row,
                offset + col as u16,
                name,
                false,
                Some(header_cell_format(col)),
            )?;
        }
        // A label repeated in every header row is one cell spanning them.
        for (col, name) in block.columns.iter().enumerate() {
            if row == header_start
                || name.is_empty()
                || block.limit_columns.contains(&col)
                || !block
                    .extra_header_rows
                    .iter()
                    .all(|header| header.get(col).is_some_and(|cell| cell == name))
            {
                continue;
            }
            worksheet
                .merge_range(
                    header_start,
                    offset + col as u16,
                    row,
                    offset + col as u16,
                    name,
                    header_cell_format(col),
                )
                .map_err(|e| EngineError::Excel(e.to_string()))?;
        }
        row += 1;
        for (r, values) in block.rows.iter().enumerate() {
            let highlight_row = block.highlights.get(r);
            let below_detection_row = block.below_detection.get(r);
            let accent = block.accent_rows.contains(&r);
            for (col, value) in values.iter().enumerate() {
                let highlighted = highlight_row
                    .and_then(|row| row.get(col))
                    .copied()
                    .unwrap_or(false);
                let below_detection = below_detection_row
                    .and_then(|row| row.get(col))
                    .copied()
                    .unwrap_or(false);
                let chosen = if below_detection {
                    Some(below_detection_format.clone())
                } else if highlighted {
                    Some(highlight_format.clone())
                } else if block.limit_columns.contains(&col) {
                    Some(limit_format.clone())
                } else if block.tinted_columns.contains(&col) {
                    Some(tinted_format.clone())
                } else if accent {
                    Some(accent_format.clone())
                } else if block.data_start >= 1 && col == 0 {
                    Some(label_format.clone())
                } else {
                    None
                };
                let format = match (chosen, block.centered) {
                    (Some(format), true) => Some(format.set_align(FormatAlign::Center)),
                    (None, true) => Some(Format::new().set_align(FormatAlign::Center)),
                    (chosen, false) => chosen,
                };
                write_cell(
                    worksheet,
                    row,
                    offset + col as u16,
                    value,
                    // Only data columns become numbers; provenance and
                    // identifiers (code, page…) stay as text.
                    settings.parse_numbers
                        && col >= block.data_start
                        && !block.text_columns.contains(&col),
                    format.as_ref(),
                )?;
            }
            row += 1;
        }
        if block.below_detection.iter().flatten().any(|&flag| flag) {
            write_cell(
                worksheet,
                row,
                offset,
                crate::profiles::BELOW_DETECTION_NOTE,
                false,
                Some(&note_format),
            )?;
            row += 1;
        }
        row += TABLE_GAP;
    }
    Ok(row)
}

fn append_table(
    worksheet: &mut Worksheet,
    table: &Table,
    settings: &ExtractionSettings,
    config: &TableConfig,
    start_row: u32,
) -> Result<u32, EngineError> {
    let title_format = Format::new().set_bold().set_font_size(12);
    write_cell(
        worksheet,
        start_row,
        0,
        &table.title,
        false,
        Some(&title_format),
    )?;

    let prov = table_provenance(table, settings);
    let dead = dead_column_indices(&table.header, table.rows.iter().map(|r| r.as_slice()));
    let layout = arrange(&prov, &table.header, config, &dead);

    let bold = Format::new().set_bold();
    for (col, (name, _)) in layout.iter().enumerate() {
        write_cell(
            worksheet,
            start_row + 1,
            col as u16,
            name,
            false,
            Some(&bold),
        )?;
    }
    let mut row = start_row + 2;
    for data in &table.rows {
        let mut full: Vec<String> = prov
            .iter()
            .map(|key| {
                if key == "Pagina" {
                    table.page.to_string()
                } else {
                    meta_get(&table.metadata, key)
                }
            })
            .collect();
        full.extend(data.iter().cloned());
        let values: Vec<String> = layout
            .iter()
            .map(|(_, index)| full.get(*index).cloned().unwrap_or_default())
            .collect();
        // The provenance (page, code…) stays as text; only the columns that
        // come from the table become numbers.
        for (col, (_, source)) in layout.iter().enumerate() {
            let parse = settings.parse_numbers && *source >= prov.len();
            write_cell(worksheet, row, col as u16, &values[col], parse, None)?;
        }
        row += 1;
    }
    Ok(row + TABLE_GAP)
}

fn build_workbook_file(
    tables: &[Table],
    groups: &[TableGroup],
    output: &Path,
    settings: &ExtractionSettings,
    mode: ExportMode,
    configs: &TableConfigs,
) -> Result<(), EngineError> {
    let filtered_tables: Vec<Table> = if settings.only_result_tables {
        tables.iter().filter(|t| t.is_result).cloned().collect()
    } else {
        tables.to_vec()
    };
    let filtered_groups: Vec<&TableGroup> = if settings.only_result_tables {
        groups.iter().filter(|g| g.is_result).collect()
    } else {
        groups.iter().collect()
    };

    let mut workbook = Workbook::new();
    let mut used: HashSet<String> = HashSet::new();
    // The index sheet is always written first: reserve its name (lowercase,
    // like every key in `used`) so a group called "Indice" gets a suffix.
    used.insert("indice".to_string());

    {
        let index = workbook.add_worksheet();
        index
            .set_name("Indice")
            .map_err(|e| EngineError::Excel(e.to_string()))?;
        let head = Format::new()
            .set_bold()
            .set_font_color(Color::White)
            .set_background_color(Color::RGB(0x1F4E9E))
            .set_align(FormatAlign::VerticalCenter);
        for (col, value) in ["Hoja", "Tipo", "Contenido", "Filas"].iter().enumerate() {
            write_cell(index, 0, col as u16, value, false, Some(&head))?;
        }
        let _ = index.set_row_height(0, 24.0);
        let _ = index.set_freeze_panes(1, 0);
        let _ = index.set_column_width(0, 38.0);
        let _ = index.set_column_width(1, 22.0);
        let _ = index.set_column_width(2, 60.0);
        let _ = index.set_column_width(3, 9.0);
    }

    let mut index_row = 1u32;
    let default_config = TableConfig::default();
    if matches!(mode, ExportMode::Both | ExportMode::PerFile) {
        for (source, doc_tables) in tables_by_document(&filtered_tables) {
            let name = unique_name(&file_sheet_name(&source), &mut used);
            let worksheet = workbook.add_worksheet();
            worksheet
                .set_name(&name)
                .map_err(|e| EngineError::Excel(e.to_string()))?;
            let mut row = 0u32;
            let mut total = 0usize;
            let mut columns = 1usize;
            for table in &doc_tables {
                let sig = config_key(&table_group_signature(table, settings));
                let config = configs.get(&sig).unwrap_or(&default_config);
                columns = columns.max(columns_count(
                    &table_provenance(table, settings),
                    &table.header,
                    config,
                    &dead_column_indices(&table.header, table.rows.iter().map(|r| r.as_slice())),
                ));
                row = append_table(worksheet, table, settings, config, row)?;
                total += table.rows.len();
            }
            configured(worksheet, columns)?;

            let index = workbook
                .worksheet_from_index(0)
                .map_err(|e| EngineError::Excel(e.to_string()))?;
            let values = [
                name.clone(),
                "Por archivo".to_string(),
                source.clone(),
                total.to_string(),
            ];
            write_index_row(index, index_row, &values)?;
            index_row += 1;
        }
    }

    if matches!(mode, ExportMode::Both | ExportMode::ByType) {
        for (i, group) in filtered_groups.iter().enumerate() {
            let config = configs
                .get(&config_key(&group.signature))
                .unwrap_or(&default_config);
            let outputs: Vec<_> = config
                .outputs
                .iter()
                .filter(|output| output.enabled)
                .collect();

            // With `compose`, all the enabled outputs of the group are stacked
            // on a single sheet (matrix + indices, like the model workbook)
            // instead of one sheet per output.
            if config.compose && outputs.len() > 1 {
                let name =
                    unique_name(&group_sheet_name(group, config, settings, i + 1), &mut used);
                let worksheet = workbook.add_worksheet();
                worksheet
                    .set_name(&name)
                    .map_err(|e| EngineError::Excel(e.to_string()))?;
                let mut blocks = Vec::new();
                let mut seen: HashSet<String> = HashSet::new();
                for output in &outputs {
                    for block in build_profile(group, config, output, settings) {
                        // The matrix is shared by several outputs: it is
                        // written only once.
                        if let Some(key) = &block.dedup_key {
                            if !seen.insert(key.clone()) {
                                continue;
                            }
                        }
                        blocks.push(block);
                    }
                }
                let columns = blocks
                    .iter()
                    .map(|block| block.column_count())
                    .max()
                    .unwrap_or(1)
                    .max(1);
                write_profile_sheet(worksheet, &blocks, settings, columns, &outputs)?;

                let index = workbook
                    .worksheet_from_index(0)
                    .map_err(|e| EngineError::Excel(e.to_string()))?;
                let labels: Vec<String> = outputs
                    .iter()
                    .map(|output| crate::profiles::profile_name(&output.profile))
                    .collect();
                let values = [
                    name.clone(),
                    format!("Consolidado ({})", labels.join(", ")),
                    group
                        .header
                        .iter()
                        .filter(|h| !h.is_empty())
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(" | "),
                    group.row_count().to_string(),
                ];
                write_index_row(index, index_row, &values)?;
                index_row += 1;
                continue;
            }

            // One sheet per output of the group (e.g. BC WQI and CCME WQI over
            // the same table type).
            for output in &outputs {
                let base = if outputs.len() == 1 {
                    group_sheet_name(group, config, settings, i + 1)
                } else {
                    let title = profile_title(&output.profile);
                    with_category(
                        group,
                        &if title.is_empty() {
                            crate::profiles::profile_name(&output.profile)
                        } else {
                            title.to_string()
                        },
                    )
                };
                let name = unique_name(&base, &mut used);
                let worksheet = workbook.add_worksheet();
                worksheet
                    .set_name(&name)
                    .map_err(|e| EngineError::Excel(e.to_string()))?;
                let blocks = build_profile(group, config, output, settings);
                let columns = blocks
                    .iter()
                    .map(|block| block.column_count())
                    .max()
                    .unwrap_or(1)
                    .max(1);
                // Top margin (blank row 0) and left margin (column 0).
                write_profile_sheet(
                    worksheet,
                    &blocks,
                    settings,
                    columns,
                    std::slice::from_ref(output),
                )?;

                let index = workbook
                    .worksheet_from_index(0)
                    .map_err(|e| EngineError::Excel(e.to_string()))?;
                let profile_label = if outputs.len() == 1 {
                    "Consolidado".to_string()
                } else {
                    format!(
                        "Consolidado ({})",
                        crate::profiles::profile_name(&output.profile)
                    )
                };
                let values = [
                    name.clone(),
                    profile_label,
                    group
                        .header
                        .iter()
                        .filter(|h| !h.is_empty())
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(" | "),
                    group.row_count().to_string(),
                ];
                write_index_row(index, index_row, &values)?;
                index_row += 1;
            }
        }
    }

    workbook
        .save(output)
        .map_err(|e| EngineError::Excel(e.to_string()))?;
    Ok(())
}

/// Writes the whole workbook to `output`, replacing whatever was there.
pub fn write_workbook(
    tables: &[Table],
    groups: &[TableGroup],
    output: &Path,
    settings: &ExtractionSettings,
    mode: ExportMode,
    configs: &TableConfigs,
) -> Result<(), EngineError> {
    build_workbook_file(tables, groups, output, settings, mode, configs)
}

#[cfg(test)]
mod dead_column_tests {
    use super::*;

    #[test]
    fn dead_column_needs_blank_header_and_no_data() {
        let header = vec![
            "A".to_string(),
            "".to_string(),
            "".to_string(),
            "".to_string(),
        ];
        let rows = vec![
            vec![
                "1".to_string(),
                "x".to_string(),
                "".to_string(),
                "".to_string(),
            ],
            vec![
                "2".to_string(),
                "".to_string(),
                "".to_string(),
                "z".to_string(),
            ],
        ];
        let dead = dead_column_indices(&header, rows.iter().map(|r| r.as_slice()));
        // index 1: no header but data -> kept
        // index 2: no header and no data -> left out
        // index 3: no header but data -> kept
        assert_eq!(dead, std::collections::HashSet::from([2usize]));
    }

    #[test]
    fn dot_decimals_become_comma_decimals() {
        assert_eq!(dot_to_comma("0.005").as_deref(), Some("0,005"));
        assert_eq!(dot_to_comma("<0.50").as_deref(), Some("<0,50"));
        assert_eq!(dot_to_comma("1,234.5").as_deref(), Some("1234,5"));
        assert_eq!(dot_to_comma("19,258").as_deref(), Some("19258"));
        // No separators or not a number: left alone.
        assert_eq!(dot_to_comma("163"), None);
        assert_eq!(dot_to_comma("SM 4500.2"), None);
        assert_eq!(dot_to_comma("2026.04.13"), None);
        // Already converted, it reads as usual.
        assert_eq!(maybe_number("0,005"), Some(0.005));
    }

    #[test]
    fn a_leading_zero_before_a_dot_is_a_decimal() {
        // Without marking "numbers with decimal dot": it cannot be 5 or get lost.
        assert_eq!(maybe_number("0.005"), Some(0.005));
        assert_eq!(maybe_number("0.05"), Some(0.05));
        assert_eq!(maybe_number("-0.5"), Some(-0.5));
        // The ambiguous case is still read as thousands.
        assert_eq!(maybe_number("1.234"), Some(1234.0));
        assert_eq!(maybe_number("1.234,5"), Some(1234.5));
    }

    #[test]
    fn duplicate_names_get_unique_keys() {
        let bases = vec![
            "resultado".to_string(),
            "resultado".to_string(),
            "resultado".to_string(),
            "#0".to_string(),
        ];
        assert_eq!(
            unique_keys(&bases),
            vec!["resultado", "resultado#2", "resultado#3", "#0"]
        );
    }

    #[test]
    fn data_keys_do_not_depend_on_provenance() {
        let header = vec!["RESULTADO".to_string(), "RESULTADO".to_string()];
        let table_view = vec!["Pagina".to_string()];
        let group_view = vec![
            "Archivo".to_string(),
            "Pagina".to_string(),
            "Resultado".to_string(),
        ];
        assert_eq!(
            column_keys(&table_view, &header),
            vec!["@pagina", "resultado", "resultado#2"]
        );
        assert_eq!(
            column_keys(&group_view, &header)[3..],
            ["resultado", "resultado#2"]
        );
    }

    #[test]
    fn parse_numbers_leaves_provenance_as_text() {
        use crate::consolidate::consolidate;
        use crate::models::Table;
        use crate::settings::ExtractionSettings;
        use calamine::{open_workbook_auto, Data, Reader};

        let table = Table {
            source: "informe.pdf".to_string(),
            page: 1,
            pages_end: 1,
            header: vec!["VARIABLE".to_string(), "RESULTADO".to_string()],
            rows: vec![vec!["pH".to_string(), "0,5".to_string()]],
            metadata: vec![("Código Muestra".to_string(), "00123".to_string())],
            is_result: true,
            title: String::new(),
        };
        let settings = ExtractionSettings {
            parse_numbers: true,
            ..Default::default()
        };
        let groups = consolidate(std::slice::from_ref(&table), &settings);
        let out = std::env::temp_dir().join("consucaribe_test_parse_numbers.xlsx");
        write_workbook(
            std::slice::from_ref(&table),
            &groups,
            &out,
            &settings,
            ExportMode::ByType,
            &TableConfigs::new(),
        )
        .unwrap();

        let mut workbook = open_workbook_auto(&out).unwrap();
        let name = workbook
            .sheet_names()
            .iter()
            .find(|n| *n != "Indice")
            .unwrap()
            .clone();
        let range = workbook.worksheet_range(&name).unwrap();

        let mut code_as_text = false;
        let mut result_as_number = false;
        for cell in range.rows().flat_map(|row| row.iter()) {
            match cell {
                // The sample code keeps its zeros: it is still text.
                Data::String(text) if text == "00123" => code_as_text = true,
                // The result, on the other hand, is a real number.
                Data::Float(value) if (*value - 0.5).abs() < 1e-9 => result_as_number = true,
                _ => {}
            }
        }
        assert!(code_as_text, "the sample code must remain as text");
        assert!(result_as_number, "the result must remain as a number");
    }

    #[test]
    fn reordered_columns_keep_provenance_as_text() {
        use crate::consolidate::consolidate;
        use crate::models::Table;
        use crate::profiles::TableConfig;
        use crate::settings::ExtractionSettings;
        use calamine::{open_workbook_auto, Data, Reader};

        let table = Table {
            source: "informe.pdf".to_string(),
            page: 1,
            pages_end: 1,
            header: vec!["VARIABLE".to_string(), "RESULTADO".to_string()],
            rows: vec![vec!["pH".to_string(), "0,5".to_string()]],
            metadata: vec![("Código Muestra".to_string(), "00123".to_string())],
            is_result: true,
            title: String::new(),
        };
        let settings = ExtractionSettings {
            parse_numbers: true,
            ..Default::default()
        };
        let groups = consolidate(std::slice::from_ref(&table), &settings);

        // The data columns are moved in front of the provenance ones.
        let mut config = TableConfig::default();
        config.order = vec!["variable".to_string(), "resultado".to_string()];
        let mut configs = TableConfigs::new();
        configs.insert(config_key(&groups[0].signature), config);

        let out = std::env::temp_dir().join("consucaribe_test_reordered_columns.xlsx");
        write_workbook(
            std::slice::from_ref(&table),
            &groups,
            &out,
            &settings,
            ExportMode::ByType,
            &configs,
        )
        .unwrap();

        let mut workbook = open_workbook_auto(&out).unwrap();
        let name = workbook
            .sheet_names()
            .iter()
            .find(|name| *name != "Indice")
            .unwrap()
            .clone();
        let range = workbook.worksheet_range(&name).unwrap();
        assert!(
            range.rows().flat_map(|row| row.iter()).any(|cell| matches!(
                cell,
                Data::String(text) if text == "00123"
            )),
            "the sample code must stay as text when the columns are reordered"
        );
        assert!(
            !range.rows().flat_map(|row| row.iter()).any(|cell| matches!(
                cell,
                Data::Float(value) if (*value - 123.0).abs() < 1e-9
            )),
            "the sample code must not be parsed as a number"
        );
    }
}

#[cfg(test)]
mod limit_header_tests {
    use super::*;
    use crate::profiles::OutputConfig;
    use calamine::{open_workbook_auto, Data, Reader};

    #[test]
    fn the_limit_title_starts_in_the_first_header_row() {
        let table = Table {
            source: "2026-04-22 Malembo 100m Aguas Abajo 443723.pdf".to_string(),
            page: 1,
            pages_end: 1,
            header: vec!["Variable".to_string(), "Resultado".to_string()],
            rows: vec![vec!["pH".to_string(), "7".to_string()]],
            metadata: vec![
                (
                    "Referencia Cliente".to_string(),
                    "Malembo 100m Aguas Abajo".to_string(),
                ),
                ("Código Muestra".to_string(), "443723".to_string()),
            ],
            is_result: true,
            title: String::new(),
        };
        let settings = ExtractionSettings::default();
        let groups = crate::consolidate::consolidate(std::slice::from_ref(&table), &settings);

        let mut config = TableConfig::default();
        config.outputs = vec![OutputConfig {
            id: "pivote".to_string(),
            profile: "pivote".to_string(),
            enabled: true,
            params: serde_json::json!({
                "row_key": "Variable",
                "value": "Resultado",
                "header_levels": [
                    {"label": "SITIO", "source": {"from": "meta", "key": "Referencia Cliente"}}
                ],
                "show_limits": true
            }),
        }];
        let mut configs: TableConfigs = TableConfigs::new();
        configs.insert(config_key(&groups[0].signature), config);

        let out = std::env::temp_dir().join("consucaribe_test_limit_header.xlsx");
        write_workbook(
            std::slice::from_ref(&table),
            &groups,
            &out,
            &settings,
            ExportMode::ByType,
            &configs,
        )
        .unwrap();

        let mut workbook = open_workbook_auto(&out).unwrap();
        let name = workbook
            .sheet_names()
            .iter()
            .find(|name| *name != "Indice")
            .unwrap()
            .clone();
        let range = workbook.worksheet_range(&name).unwrap();

        let mut header_top = None;
        let mut limit = None;
        for (row, cells) in range.rows().enumerate() {
            for (column, cell) in cells.iter().enumerate() {
                match cell {
                    Data::String(text) if text == "SITIO" => header_top = Some(row),
                    Data::String(text) if text == "Límite" => limit = Some((row, column)),
                    _ => {}
                }
            }
        }
        let header_top = header_top.expect("the SITIO header");
        let (row, column) = limit.expect("the Límite header");
        // Merged: the value sits in the first header row and the cells below
        // (the columns row) stay empty.
        assert_eq!(row, header_top);
        let below = &range.rows().nth(row + 1).unwrap()[column];
        assert!(matches!(below, Data::Empty));
    }
}

#[cfg(test)]
mod sheet_name_tests {
    use super::*;
    use calamine::{open_workbook_auto, Reader};

    #[test]
    fn the_subcontracted_series_is_named_by_its_table() {
        let table = Table {
            source: "R 425522 Relleno Sanitario Los Pocitos Pozo 13 Código 441566.pdf".to_string(),
            page: 1,
            pages_end: 1,
            header: vec![
                "Item".to_string(),
                "Parámetro".to_string(),
                "Resultado".to_string(),
            ],
            rows: vec![vec![
                "1".to_string(),
                "MOLIBDENO".to_string(),
                "0,02".to_string(),
            ]],
            metadata: Vec::new(),
            is_result: true,
            title: String::new(),
        };
        let settings = ExtractionSettings::default();
        let groups = crate::consolidate::consolidate(std::slice::from_ref(&table), &settings);
        let out = std::env::temp_dir().join("consucaribe_test_contratado.xlsx");
        write_workbook(
            std::slice::from_ref(&table),
            &groups,
            &out,
            &settings,
            ExportMode::ByType,
            &TableConfigs::new(),
        )
        .unwrap();

        let workbook = open_workbook_auto(&out).unwrap();
        assert!(
            workbook
                .sheet_names()
                .iter()
                .any(|name| name == "Subt - Molibdeno"),
            "{:?}",
            workbook.sheet_names()
        );
    }

    fn contracted_group(header: &[&str], row: &[&str]) -> TableGroup {
        let table = Table {
            source: "R 433249 Colector norte - 443718.pdf".to_string(),
            page: 1,
            pages_end: 1,
            header: header.iter().map(|s| s.to_string()).collect(),
            rows: vec![row.iter().map(|s| s.to_string()).collect()],
            metadata: Vec::new(),
            is_result: true,
            title: String::new(),
        };
        crate::consolidate::consolidate(&[table], &ExtractionSettings::default()).remove(0)
    }

    #[test]
    fn the_subcontracted_tables_are_named_by_content() {
        let ids = contracted_group(
            &["N° Muestra", "Código Interno", "Identificación Cliente"],
            &["1", "MN1", "Colector norte"],
        );
        assert_eq!(contracted_title(&ids), "ID Muestras");
        let mercury = contracted_group(
            &["Item", "Parámetro", "Resultado"],
            &["1", "Mercurio Total*", "<0,001"],
        );
        assert_eq!(contracted_title(&mercury), "Mercurio");
    }

    #[test]
    fn known_column_labels_are_not_taken_as_sample_names() {
        for label in ["Unidades", "Límite", "Método", "Resultado (mg/kg)"] {
            let group = contracted_group(
                &["Item", "Parámetro", "Resultado", label],
                &["1", "Mercurio Total", "<0,001", "x"],
            );
            assert_eq!(contracted_title(&group), "Mercurio", "{label}");
        }
    }

    #[test]
    fn a_sample_name_still_names_the_parameter_group() {
        let group = contracted_group(
            &["Item", "Parámetro", "Resultado", "Colector norte / 443718"],
            &["1", "Mercurio Total", "<0,001", ""],
        );
        assert_eq!(contracted_title(&group), "Mercurio · Colector norte");
    }

    #[test]
    fn each_contracted_parameter_gets_its_own_sheet() {
        fn row(parameter: &str) -> Vec<String> {
            vec![
                "1".to_string(),
                parameter.to_string(),
                "0,02".to_string(),
                String::new(),
            ]
        }
        let header: Vec<String> = ["Item", "Parámetro", "Resultado", "Norte"]
            .iter()
            .map(|cell| cell.to_string())
            .collect();
        let table = |source: &str, parameter: &str| Table {
            source: source.to_string(),
            page: 1,
            pages_end: 1,
            header: header.clone(),
            rows: vec![row(parameter)],
            metadata: Vec::new(),
            is_result: true,
            title: String::new(),
        };
        let tables = vec![
            table("R 433249 Colector norte - 443718.pdf", "MOLIBDENO"),
            table("R 433250 Colector norte - 443719.pdf", "Mercurio Total*"),
            table("R 433251 Colector norte - 443720.pdf", "Mercurio Total"),
        ];
        let settings = ExtractionSettings::default();
        let groups = crate::consolidate::consolidate(&tables, &settings);
        assert_eq!(groups.len(), 2);

        let out = std::env::temp_dir().join("consucaribe_test_contracted_params.xlsx");
        write_workbook(
            &tables,
            &groups,
            &out,
            &settings,
            ExportMode::ByType,
            &TableConfigs::new(),
        )
        .unwrap();
        let workbook = open_workbook_auto(&out).unwrap();
        let names = workbook.sheet_names().to_vec();
        assert!(
            names.iter().any(|name| name == "Col - Molibdeno · Norte"),
            "{names:?}"
        );
        assert!(
            names.iter().any(|name| name == "Col - Mercurio · Norte"),
            "{names:?}"
        );
        assert_eq!(names.len(), 3, "{names:?}");
    }

    #[test]
    fn the_caption_names_a_group_without_its_numbering() {
        assert_eq!(
            clean_caption("Tabla 4. Resultados de las mediciones directas  (%)."),
            "Mediciones directas (%)"
        );
        assert_eq!(clean_caption("Tabla 7A – Análisis LEL"), "Análisis LEL");
    }

    fn plain_table(source: &str) -> Table {
        Table {
            source: source.to_string(),
            page: 1,
            pages_end: 1,
            header: vec!["Variable".to_string(), "Resultado".to_string()],
            rows: vec![vec!["pH".to_string(), "7".to_string()]],
            metadata: Vec::new(),
            is_result: true,
            title: String::new(),
        }
    }

    fn captioned_group(caption: &str) -> (Table, Vec<TableGroup>) {
        let mut table = plain_table("informe.pdf");
        table.metadata = vec![("_tabla".to_string(), caption.to_string())];
        let settings = ExtractionSettings::default();
        let groups = crate::consolidate::consolidate(std::slice::from_ref(&table), &settings);
        (table, groups)
    }

    #[test]
    fn sources_differing_only_in_case_export() {
        let tables = vec![plain_table("informe.pdf"), plain_table("INFORME.pdf")];
        let out = std::env::temp_dir().join("consucaribe_test_case_sources.xlsx");
        write_workbook(
            &tables,
            &[],
            &out,
            &ExtractionSettings::default(),
            ExportMode::PerFile,
            &TableConfigs::new(),
        )
        .unwrap();

        let workbook = open_workbook_auto(&out).unwrap();
        let names = workbook.sheet_names();
        assert!(names.iter().any(|name| name == "informe"), "{names:?}");
        assert!(names.iter().any(|name| name == "INFORME-2"), "{names:?}");
    }

    #[test]
    fn a_group_named_like_the_index_gets_a_suffix() {
        let (table, groups) = captioned_group("Tabla 1. Indice");
        let out = std::env::temp_dir().join("consucaribe_test_index_group.xlsx");
        write_workbook(
            std::slice::from_ref(&table),
            &groups,
            &out,
            &ExtractionSettings::default(),
            ExportMode::ByType,
            &TableConfigs::new(),
        )
        .unwrap();

        let workbook = open_workbook_auto(&out).unwrap();
        let names = workbook.sheet_names();
        assert!(names.iter().any(|name| name == "Indice-2"), "{names:?}");
    }

    #[test]
    fn a_caption_ending_in_a_quote_keeps_its_inner_quotes() {
        let (table, groups) = captioned_group("Tabla 2. Determinación de 'pH'");
        let out = std::env::temp_dir().join("consucaribe_test_quoted_caption.xlsx");
        write_workbook(
            std::slice::from_ref(&table),
            &groups,
            &out,
            &ExtractionSettings::default(),
            ExportMode::ByType,
            &TableConfigs::new(),
        )
        .unwrap();

        let workbook = open_workbook_auto(&out).unwrap();
        let names = workbook.sheet_names();
        assert!(
            names.iter().any(|name| name == "Determinación de 'pH"),
            "{names:?}"
        );
    }
}
