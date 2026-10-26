use std::collections::HashSet;
use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;
use rust_xlsxwriter::{Color, Format, Workbook, Worksheet};

use crate::consolidate::{group_signature, program_for};
use crate::error::EngineError;
use crate::flatten::tables_by_document;
use crate::models::{meta_get, signature_key, Table, TableGroup};
use crate::profiles::{build_profile, ProfileBlock, TableConfig, TableConfigs};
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

/// Un cero seguido de punto (`0.005`) solo puede ser un decimal: ningún número
/// agrupa los miles empezando por cero.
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

/// Pasa un número escrito con punto decimal (`0.005`, `<1,234.5`) a la
/// convención de coma que usa el resto de la app (`0,005`, `<1234,5`). Devuelve
/// `None` si el texto no es un número de ese estilo o no cambia.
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

fn sanitize_name(base: &str) -> String {
    let cleaned = invalid_sheet().replace_all(base, "");
    let trimmed: String = cleaned.chars().take(31).collect();
    if trimmed.is_empty() {
        "Hoja".to_string()
    } else {
        trimmed
    }
}

fn unique_name(base: &str, used: &mut HashSet<String>) -> String {
    let name = sanitize_name(base);
    let mut candidate = name.clone();
    let mut n = 2;
    while used.contains(&candidate) {
        let suffix = format!("-{n}");
        let keep = 31usize.saturating_sub(suffix.len());
        candidate = format!("{}{}", name.chars().take(keep).collect::<String>(), suffix);
        n += 1;
    }
    used.insert(candidate.clone());
    candidate
}

fn file_sheet_name(source: &str) -> String {
    Path::new(source)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| source.to_string())
}

fn group_sheet_name(group: &TableGroup, index: usize) -> String {
    let parts: Vec<&String> = group
        .header
        .iter()
        .filter(|c| !c.is_empty())
        .take(3)
        .collect();
    let joined = parts
        .iter()
        .map(|s| s.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let slug = slug_re()
        .replace_all(&joined, "-")
        .trim_matches('-')
        .to_string();
    if slug.is_empty() {
        format!("tabla-{index}")
    } else {
        format!("{index:02}-{slug}")
    }
}

/// Nombre que conserva el identificador de la salida dentro del límite de
/// 31 caracteres de Excel. Se añade el perfil al final para que, al haber más
/// de una salida del mismo grupo, ambas hojas sigan siendo reconocibles.
fn group_output_sheet_name(group: &TableGroup, index: usize, profile: &str) -> String {
    let base = group_sheet_name(group, index);
    let suffix = slug_re()
        .replace_all(profile, "-")
        .trim_matches('-')
        .to_string();
    let suffix = format!("-{suffix}");
    let keep = 31usize.saturating_sub(suffix.chars().count());
    format!("{}{}", base.chars().take(keep).collect::<String>(), suffix)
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

/// Ancho de columnas de una hoja de bloques (con el margen izquierdo).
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

/// Margen izquierdo de las hojas de bloques: la tabla no queda pegada al borde.
const GROUP_COL_OFFSET: u16 = 1;

/// Filas en blanco entre una tabla y la siguiente dentro de la misma hoja.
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

/// Clave de una columna de datos: su nombre, o `#indice` si no tiene.
fn data_key(name: &str, index: usize) -> String {
    let text = name.trim();
    if text.is_empty() {
        format!("#{index}")
    } else {
        text.to_lowercase()
    }
}

/// Hace únicas las claves: la segunda "RESULTADO" pasa a `resultado#2`, la
/// tercera a `resultado#3`…, para que ocultar o renombrar una no afecte a la
/// otra. Se numera por aparición (no por posición) para que la clave sea la
/// misma en todas las vistas, sin importar qué columnas haya delante.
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

/// Claves de las columnas de `prov + header`. Las de procedencia llevan el
/// prefijo `@` y se numeran aparte de las de datos: así la clave de una columna
/// de datos no depende de cuántas columnas de procedencia se muestren.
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

/// Índices (relativos a la cabecera) de las columnas que no tienen cabecera
/// **ni** ningún dato: no aportan nada y se omiten de la hoja.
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

/// Devuelve, para cada columna a escribir, el nombre a mostrar (renombrado si
/// aplica) y el índice de origen en `prov + header`, ya filtrando ocultas,
/// vacías y en el orden pedido.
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

/// Perfil por defecto: un solo bloque con la procedencia, las columnas
/// configuradas (ocultas/orden/renombres) y todas las filas del grupo.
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
    // Columnas iniciales que siguen siendo procedencia/identificadores (no
    // datos): no se convierten a número aunque la opción esté activa.
    let data_start = layout.iter().take_while(|item| item.1 < prov.len()).count();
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
        rows,
        extra_header_rows: Vec::new(),
        highlights: Vec::new(),
        limit_columns: Vec::new(),
        manual: Vec::new(),
        below_detection: Vec::new(),
        tinted_columns: Vec::new(),
        accent_rows: Vec::new(),
        dedup_key: None,
    }]
}

/// Escribe los bloques de un perfil apilados en la misma hoja.
fn write_group_blocks(
    worksheet: &mut Worksheet,
    blocks: &[ProfileBlock],
    settings: &ExtractionSettings,
    start_row: u32,
) -> Result<u32, EngineError> {
    let title_format = Format::new().set_bold().set_font_size(12);
    // Cabeceras distinguibles: negrita + fondo claro. La primera columna (las
    // etiquetas de fila) también en negrita.
    let header_format = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0xD9_E1_F2));
    let label_format = Format::new().set_bold();
    // Celdas que superan un límite: fondo rojo claro y texto rojo oscuro.
    let highlight_format = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0xFF_C7_CE))
        .set_font_color(Color::RGB(0x9C_00_06));
    // Incumplimientos que son un "menor que" (`<0,50` con límite 0,2): naranja.
    let below_detection_format = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0xF8_CB_AD))
        .set_font_color(Color::RGB(0x84_3C_0C));
    let note_format = Format::new().set_italic();
    // Muestras que se distinguen dentro de la matriz (pozos The reference sample): verde
    // claro, como en el libro modelo.
    let tint = Color::RGB(0xDC_ED_D5);
    let tinted_header_format = Format::new().set_bold().set_background_color(tint);
    let tinted_format = Format::new().set_background_color(tint);
    // Columna de límite legal: amarillo.
    let limit_format = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0xFF_F2_CC));
    // Filas de acento (p. ej. el valor del índice ICOMO/ICOSUS/ICA): dorado,
    // como el libro modelo.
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
        let header_cell_format = |col: usize| {
            if block.limit_columns.contains(&col) {
                &limit_format
            } else if block.tinted_columns.contains(&col) {
                &tinted_header_format
            } else {
                &header_format
            }
        };
        for header in &block.extra_header_rows {
            for (col, name) in header.iter().enumerate() {
                write_cell(
                    worksheet,
                    row,
                    offset + col as u16,
                    name,
                    false,
                    Some(header_cell_format(col)),
                )?;
            }
            row += 1;
        }
        for (col, name) in block.columns.iter().enumerate() {
            write_cell(
                worksheet,
                row,
                offset + col as u16,
                name,
                false,
                Some(header_cell_format(col)),
            )?;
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
                let format = if below_detection {
                    Some(&below_detection_format)
                } else if highlighted {
                    Some(&highlight_format)
                } else if block.limit_columns.contains(&col) {
                    Some(&limit_format)
                } else if block.tinted_columns.contains(&col) {
                    Some(&tinted_format)
                } else if accent {
                    Some(&accent_format)
                } else if block.data_start >= 1 && col == 0 {
                    Some(&label_format)
                } else {
                    None
                };
                write_cell(
                    worksheet,
                    row,
                    offset + col as u16,
                    value,
                    // Solo las columnas de datos se vuelven números; la
                    // procedencia y los identificadores (código, página…)
                    // se conservan como texto.
                    settings.parse_numbers && col >= block.data_start,
                    format,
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
        // La procedencia (página, código…) queda como texto; solo las
        // columnas que vienen de la tabla se vuelven números.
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

    {
        let index = workbook.add_worksheet();
        index
            .set_name("Indice")
            .map_err(|e| EngineError::Excel(e.to_string()))?;
        let bold = Format::new().set_bold();
        for (col, value) in ["Hoja", "Tipo", "Contenido", "Filas", "Archivos"]
            .iter()
            .enumerate()
        {
            write_cell(index, 0, col as u16, value, false, Some(&bold))?;
        }
        let _ = index.set_column_width(0, 30.0);
        let _ = index.set_column_width(1, 14.0);
        let _ = index.set_column_width(2, 45.0);
        let _ = index.set_column_width(3, 8.0);
        let _ = index.set_column_width(4, 50.0);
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
                let program = program_for(&table.source, &table.metadata, &settings.group_rules);
                let sig = signature_key(&group_signature(&table.header, &program, settings));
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
                source.clone(),
            ];
            write_row(index, index_row, &values, false)?;
            index_row += 1;
        }
    }

    if matches!(mode, ExportMode::Both | ExportMode::ByType) {
        for (i, group) in filtered_groups.iter().enumerate() {
            let config = configs
                .get(&signature_key(&group.signature))
                .unwrap_or(&default_config);
            let outputs: Vec<_> = config
                .outputs
                .iter()
                .filter(|output| output.enabled)
                .collect();

            // Con `compose`, todas las salidas habilitadas del grupo van
            // apiladas en una sola hoja (matriz + índices, como el libro
            // modelo) en vez de una hoja por salida.
            if config.compose && outputs.len() > 1 {
                let name = unique_name(&group_sheet_name(group, i + 1), &mut used);
                let worksheet = workbook.add_worksheet();
                worksheet
                    .set_name(&name)
                    .map_err(|e| EngineError::Excel(e.to_string()))?;
                let mut blocks = Vec::new();
                let mut seen: HashSet<String> = HashSet::new();
                for output in &outputs {
                    for block in build_profile(group, config, output, settings) {
                        // La matriz la comparten varias salidas: se escribe una
                        // sola vez.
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
                write_group_blocks(worksheet, &blocks, settings, 1)?;
                configured_blocks(worksheet, columns, GROUP_COL_OFFSET)?;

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
                    group.sources().join(", "),
                ];
                write_row(index, index_row, &values, false)?;
                index_row += 1;
                continue;
            }

            // Una hoja por salida del grupo (p. ej. BC WQI y CCME WQI sobre
            // el mismo tipo de tabla).
            for output in &outputs {
                let base = if outputs.len() == 1 {
                    group_sheet_name(group, i + 1)
                } else {
                    let name = crate::profiles::profile_name(&output.profile);
                    group_output_sheet_name(group, i + 1, &name)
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
                // Margen superior (fila 0 en blanco) e izquierdo (columna 0).
                write_group_blocks(worksheet, &blocks, settings, 1)?;
                configured_blocks(worksheet, columns, GROUP_COL_OFFSET)?;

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
                    group.sources().join(", "),
                ];
                write_row(index, index_row, &values, false)?;
                index_row += 1;
            }
        }
    }

    workbook
        .save(output)
        .map_err(|e| EngineError::Excel(e.to_string()))?;
    Ok(())
}

/// Escribe el libro completo en `output`, reemplazando lo que hubiera.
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
        // índice 1: sin cabecera pero con datos -> se conserva
        // índice 2: sin cabecera y sin datos -> se omite
        // índice 3: sin cabecera pero con datos -> se conserva
        assert_eq!(dead, std::collections::HashSet::from([2usize]));
    }

    #[test]
    fn dot_decimals_become_comma_decimals() {
        assert_eq!(dot_to_comma("0.005").as_deref(), Some("0,005"));
        assert_eq!(dot_to_comma("<0.50").as_deref(), Some("<0,50"));
        assert_eq!(dot_to_comma("1,234.5").as_deref(), Some("1234,5"));
        assert_eq!(dot_to_comma("19,258").as_deref(), Some("19258"));
        // Sin separadores o sin ser un número: no se toca.
        assert_eq!(dot_to_comma("163"), None);
        assert_eq!(dot_to_comma("SM 4500.2"), None);
        assert_eq!(dot_to_comma("2026.04.13"), None);
        // Ya convertido, se lee como siempre.
        assert_eq!(maybe_number("0,005"), Some(0.005));
    }

    #[test]
    fn a_leading_zero_before_a_dot_is_a_decimal() {
        // Sin marcar "números con punto decimal": no puede ser 5 ni perderse.
        assert_eq!(maybe_number("0.005"), Some(0.005));
        assert_eq!(maybe_number("0.05"), Some(0.05));
        assert_eq!(maybe_number("-0.5"), Some(-0.5));
        // Lo ambiguo se sigue leyendo como miles.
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
                // El código de muestra conserva los ceros: sigue siendo texto.
                Data::String(text) if text == "00123" => code_as_text = true,
                // El resultado sí es un número real.
                Data::Float(value) if (*value - 0.5).abs() < 1e-9 => result_as_number = true,
                _ => {}
            }
        }
        assert!(code_as_text, "el código de muestra debe quedar como texto");
        assert!(result_as_number, "el resultado debe quedar como número");
    }
}
