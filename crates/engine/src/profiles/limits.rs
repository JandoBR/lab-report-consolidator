//! Water quality standards by water use and their limit machinery.

use std::collections::HashMap;

use super::*;

pub fn default_limits() -> Vec<LimitEntry> {
    let limit = |parameter: &str, min: Option<f64>, max: Option<f64>| LimitEntry {
        parameter: parameter.to_string(),
        min,
        max,
        unit: None,
        label: None,
        // "ALUMINIO TOTAL" may also arrive as "ALUMINIO".
        aliases: parameter
            .strip_suffix(" TOTAL")
            .map(|short| vec![short.to_string()])
            .unwrap_or_default(),
    };
    let named = |entry: LimitEntry, aliases: &[&str]| LimitEntry {
        aliases: aliases.iter().map(|alias| alias.to_string()).collect(),
        ..entry
    };
    vec![
        limit("ALUMINIO TOTAL", None, Some(5.0)),
        limit("ARSENICO TOTAL", None, Some(0.1)),
        limit("BERILIO TOTAL", None, Some(0.1)),
        // The decree gives a range of maxima (0.3 to 4.0 depending on the
        // crop); as in the model report, only what exceeds 4.0 is a violation.
        LimitEntry {
            label: Some("0,3 - 4,0".to_string()),
            ..limit("BORO TOTAL", None, Some(4.0))
        },
        limit("CADMIO TOTAL", None, Some(0.01)),
        limit("COBALTO TOTAL", None, Some(0.05)),
        limit("COBRE TOTAL", None, Some(0.2)),
        named(
            limit("CROMO HEXAVALENTE", None, Some(0.1)),
            &["CROMO VI", "CROMO +6"],
        ),
        named(limit("FLUORURO", None, Some(1.0)), &["FLUORUROS"]),
        limit("HIERRO TOTAL", None, Some(5.0)),
        limit("LITIO TOTAL", None, Some(2.5)),
        limit("MANGANESO TOTAL", None, Some(0.2)),
        named(limit("MOLIBDENO", None, Some(0.01)), &["MOLIBDENO TOTAL"]),
        limit("NIQUEL TOTAL", None, Some(0.2)),
        named(
            limit("pH", Some(4.5), Some(9.0)),
            &["POTENCIAL DE HIDROGENO"],
        ),
        limit("PLOMO TOTAL", None, Some(5.0)),
        limit("SELENIO TOTAL", None, Some(0.02)),
        limit("VANADIO TOTAL", None, Some(0.1)),
        limit("ZINC TOTAL", None, Some(2.0)),
    ]
}

/// Standard of quality criteria by water use. The **agricultural** one is the
/// one the model workbook uses; the **livestock** one comes from the following
/// article of the same decree.
pub const DEFAULT_NORM: &str = "agricola";

#[derive(Debug, Clone, Serialize)]
pub struct NormInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Where it sits in Decreto 1076 (to show it in the interface).
    pub source: String,
    /// No longer offered in the list, but kept for configurations that still
    /// select it.
    pub archived: bool,
}

/// Available standards. The first two are quality criteria **by water use**
/// (Decreto 1076 de 2015, section 2.2.3.3.9); the leachate ones are
/// **discharge** criteria (Res. 631 de 2015) and **reuse** criteria (Res. 1256
/// de 2021).
pub fn list_norms() -> Vec<NormInfo> {
    vec![
        NormInfo {
            id: "agricola".to_string(),
            name: "Uso agrícola (riego)".to_string(),
            description:
                "Criterios de calidad para riego de cultivos del Decreto 1076 (plomo 5,0; sin mercurio, nitratos ni sólidos disueltos)."
                    .to_string(),
            source: "Decreto 1076 de 2015, art. 2.2.3.3.9.5 (pág. 241)".to_string(),
            archived: false,
        },
        NormInfo {
            id: "pecuario".to_string(),
            name: "Uso pecuario".to_string(),
            description: "Criterios de calidad para el consumo del ganado.".to_string(),
            source: "Decreto 1076 de 2015, art. 2.2.3.3.9.6 (pág. 242)".to_string(),
            archived: false,
        },
        NormInfo {
            id: "vertimiento_art14".to_string(),
            name: "Vertimiento directo — relleno sanitario".to_string(),
            description:
                "Valores máximos permisibles para el vertimiento de lixiviado tratado (actividad «tratamiento y disposición de residuos»)."
                    .to_string(),
            source: "Resolución 631 de 2015, art. 14 (col. «Tratamiento y disposición de residuos»)"
                .to_string(),
            archived: false,
        },
        NormInfo {
            id: "reuso_1256".to_string(),
            name: "Criterios adicionales de reúso".to_string(),
            description:
                "Criterios de la Resolución 1256 de 2021 para el uso agrícola de agua residual tratada (conductividad, iones, metales y cloro residual)."
                    .to_string(),
            source: "Resolución 1256 de 2021, art. 5".to_string(),
            archived: false,
        },
        NormInfo {
            id: "reuso_riego".to_string(),
            name: "Reúso para riego agrícola".to_string(),
            description:
                "Criterios para reutilizar agua residual tratada en riego: la norma agrícola más los criterios adicionales de la Res. 1256 de 2021."
                    .to_string(),
            source:
                "Decreto 1076 de 2015, art. 2.2.3.3.9.5 + Resolución 1256 de 2021, art. 5".to_string(),
            archived: true,
        },
    ]
}

/// Readable name of a standard by its id.
pub fn norm_name(id: &str) -> String {
    list_norms()
        .iter()
        .find(|norm| norm.id == id)
        .map(|norm| norm.name.clone())
        .unwrap_or_else(|| id.to_string())
}

pub(crate) fn norm_exists(id: &str) -> bool {
    list_norms().iter().any(|norm| norm.id == id)
}

/// Built-in limits of a standard.
pub(crate) fn norm_limits(norm: &str) -> Vec<LimitEntry> {
    match norm {
        "pecuario" => pecuario_limits(),
        "vertimiento_art14" => vertimiento_art14_limits(),
        "reuso_1256" => res1256_limits(),
        "reuso_riego" => reuso_riego_limits(),
        // Unknown or agricultural: the base of the model workbook.
        _ => default_limits(),
    }
}

/// Quality criteria for livestock use (Decreto 1076, art. 2.2.3.3.9.6, p. 242).
/// Expressed as in the decree.
pub(crate) fn pecuario_limits() -> Vec<LimitEntry> {
    let limit = |parameter: &str, max: f64| LimitEntry {
        parameter: parameter.to_string(),
        max: Some(max),
        aliases: parameter
            .strip_suffix(" TOTAL")
            .map(|short| vec![short.to_string()])
            .unwrap_or_default(),
        ..LimitEntry::default()
    };
    let named = |entry: LimitEntry, aliases: &[&str]| LimitEntry {
        aliases: aliases.iter().map(|alias| alias.to_string()).collect(),
        ..entry
    };
    vec![
        limit("ALUMINIO TOTAL", 5.0),
        limit("ARSENICO TOTAL", 0.2),
        limit("BORO TOTAL", 5.0),
        limit("CADMIO TOTAL", 0.05),
        limit("ZINC TOTAL", 25.0),
        limit("COBRE TOTAL", 0.5),
        named(limit("CROMO HEXAVALENTE", 1.0), &["CROMO VI", "CROMO +6"]),
        limit("MERCURIO TOTAL", 0.01),
        named(limit("NITRATO + NITRITO", 100.0), &["NITRATOS + NITRITOS"]),
        named(limit("NITRITO", 10.0), &["NITRITOS"]),
        limit("PLOMO TOTAL", 0.1),
        named(
            limit("SOLIDOS DISUELTOS TOTALES", 3000.0),
            &["SOLIDOS DISUELTOS"],
        ),
    ]
}

/// Maximum permissible values for the discharge of non-domestic wastewater
/// (ARnD) into surface water bodies from the "waste treatment and disposal"
/// activity — the one that applies to the leachate of a landfill (Resolución 631
/// de 2015, art. 14).
pub(crate) fn vertimiento_art14_limits() -> Vec<LimitEntry> {
    let limit = |parameter: &str, max: f64| LimitEntry {
        parameter: parameter.to_string(),
        max: Some(max),
        aliases: parameter
            .strip_suffix(" TOTAL")
            .map(|short| vec![short.to_string()])
            .unwrap_or_default(),
        ..LimitEntry::default()
    };
    let named = |entry: LimitEntry, aliases: &[&str]| LimitEntry {
        aliases: aliases.iter().map(|alias| alias.to_string()).collect(),
        ..entry
    };
    vec![
        LimitEntry {
            parameter: "pH".to_string(),
            min: Some(6.0),
            max: Some(9.0),
            aliases: vec!["POTENCIAL DE HIDROGENO".to_string()],
            ..LimitEntry::default()
        },
        limit("ALUMINIO TOTAL", 3.0),
        limit("ARSENICO TOTAL", 0.1),
        limit("BARIO TOTAL", 2.0),
        limit("CADMIO TOTAL", 0.05),
        named(limit("CIANURO TOTAL", 0.5), &["CIANURO"]),
        named(limit("CINC TOTAL", 3.0), &["ZINC", "ZINC TOTAL"]),
        limit("CLORUROS", 500.0),
        limit("COBRE TOTAL", 1.0),
        limit("CROMO TOTAL", 0.5),
        limit("DBO5", 800.0),
        limit("DQO", 2000.0),
        limit("ESTAÑO TOTAL", 2.0),
        named(limit("FENOLES", 0.2), &["FENOLES TOTALES"]),
        named(limit("GRASAS Y ACEITES", 50.0), &["GRASAS Y ACEITE"]),
        named(
            limit("HIDROCARBUROS TOTALES", 10.0),
            &["HIDROCARBUROS", "HTP"],
        ),
        limit("HIERRO TOTAL", 3.0),
        limit("MERCURIO TOTAL", 0.01),
        limit("NIQUEL TOTAL", 0.5),
        limit("PLATA TOTAL", 0.2),
        limit("PLOMO TOTAL", 0.2),
        limit("SELENIO TOTAL", 0.2),
        limit("SOLIDOS SEDIMENTABLES", 5.0),
        limit("SOLIDOS SUSPENDIDOS TOTALES", 400.0),
        limit("SULFATOS", 600.0),
        limit("VANADIO TOTAL", 1.0),
    ]
}

/// Criteria for reusing treated wastewater in agricultural irrigation: the
/// agricultural standard (Decreto 1076, art. 2.2.3.3.9.5) plus the additional
/// criteria of Resolución 1256 de 2021 (art. 5). Where both set a maximum, the
/// stricter one applies.
/// Additional quality criteria for reusing treated wastewater in agricultural
/// irrigation (Resolución 1256 de 2021, art. 5).
pub(crate) fn res1256_limits() -> Vec<LimitEntry> {
    let extra = |parameter: &str, max: f64, aliases: &[&str]| LimitEntry {
        parameter: parameter.to_string(),
        max: Some(max),
        aliases: aliases.iter().map(|alias| alias.to_string()).collect(),
        ..LimitEntry::default()
    };
    vec![
        extra("CONDUCTIVIDAD", 1500.0, &["CONDUCTIVIDAD ELECTRICA"]),
        extra("FENOLES TOTALES", 0.2, &["FENOLES"]),
        extra("HIDROCARBUROS TOTALES", 1.0, &["HIDROCARBUROS", "HTP"]),
        extra("CIANURO LIBRE", 0.20, &["CIANURO"]),
        extra("CLORUROS", 300.0, &[]),
        extra("SULFATOS", 500.0, &[]),
        // The agricultural standard asks for 0.01; Res. 1256 is stricter (0.001).
        extra("MERCURIO TOTAL", 0.001, &["MERCURIO"]),
        extra("SODIO TOTAL", 200.0, &["SODIO"]),
        extra("ANTIMONIO TOTAL", 0.1, &["ANTIMONIO"]),
        extra(
            "CLORO RESIDUAL TOTAL",
            1.0,
            &["CLORO TOTAL RESIDUAL", "CLORO LIBRE"],
        ),
        extra("NITRATO", 11.0, &["NITRATOS"]),
    ]
}

/// Criteria for reusing treated wastewater in agricultural irrigation: the
/// agricultural standard (Decreto 1076, art. 2.2.3.3.9.5) plus the additional
/// criteria of Resolución 1256 de 2021 (art. 5). Where both set a maximum, the
/// stricter one applies.
pub(crate) fn reuso_riego_limits() -> Vec<LimitEntry> {
    merge_limits(default_limits(), res1256_limits())
}

fn merge_limits(mut limits: Vec<LimitEntry>, extra: Vec<LimitEntry>) -> Vec<LimitEntry> {
    for entry in extra {
        let key = limit_key(&entry.parameter);
        match limits
            .iter_mut()
            .find(|limit| limit_key(&limit.parameter) == key)
        {
            Some(existing) => {
                existing.max = entry.max;
                existing.aliases.extend(entry.aliases.iter().cloned());
            }
            None => limits.push(entry),
        }
    }
    limits
}

/// How to read a cell result against its limit.
pub(crate) enum Reading {
    /// Evaluated on the number (no operator, or an operator that settles the
    /// limit: `<0,10` with a maximum of 0.2 complies).
    Value(f64),
    /// Certainly a violation (`<4,5` with a minimum of 4.5).
    Violation(f64),
    /// The operator points towards the limit and it cannot be known: `>0,50`
    /// with a maximum of 0.2, or `<4,5` with a minimum of 4.5. Counted
    /// separately.
    Unknown,
}

/// `None` if the cell is not a number (it is ignored).
/// Like [`read_measurement`], with the factor that brings the value to the unit
/// of the limit (see [`unit_factor`]).
pub(crate) fn read_measurement_in(value: &str, limit: &LimitEntry, factor: f64) -> Option<Reading> {
    let text = value.trim();
    let below = text.starts_with(['<', '≤']);
    let above = text.starts_with(['>', '≥']);
    // An inclusive bound reaches the limit value itself, so a measurement
    // equal to the limit may still comply.
    let inclusive = text.starts_with(['≤', '≥']);
    let number = parse_measurement(value)? * factor;
    if !below && !above {
        return Some(Reading::Value(number));
    }
    if above {
        // `>X`: against a maximum, if X already reaches it the violation is
        // certain; if not, it is unknown. Against a minimum, it complies if X
        // reaches it.
        if let Some(max) = limit.max {
            let certain = if inclusive {
                number > max
            } else {
                number >= max
            };
            return Some(if certain {
                Reading::Violation(number)
            } else {
                Reading::Unknown
            });
        }
        if let Some(min) = limit.min {
            return Some(if number < min {
                Reading::Unknown
            } else {
                Reading::Value(number)
            });
        }
    }
    // `<X`: against a minimum, if X is already below it the violation is
    // certain; if not, it is unknown. Against a maximum, it complies if X does
    // not exceed it.
    if let Some(min) = limit.min {
        let certain = if inclusive {
            number < min
        } else {
            number <= min
        };
        return Some(if certain {
            Reading::Violation(number)
        } else {
            Reading::Unknown
        });
    }
    if let Some(max) = limit.max {
        return Some(if number > max {
            Reading::Unknown
        } else {
            Reading::Value(number)
        });
    }
    Some(Reading::Value(number))
}

/// The number of a reported value, without its `<` or `>`.
pub fn parse_measurement(value: &str) -> Option<f64> {
    let text = value
        .trim()
        .trim_start_matches(['<', '>', '≤', '≥', '~'])
        .trim();
    // Scientific notation for the counts (`2,0E1` = 20).
    if let Some((mantissa, exponent)) = text.split_once(['E', 'e']) {
        let mantissa = crate::excel::maybe_number(mantissa)?;
        let exponent: i32 = exponent.parse().ok()?;
        return Some(mantissa * 10f64.powi(exponent));
    }
    crate::excel::maybe_number(text)
}

/// Which water quality index the profile calculates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WqiKind {
    /// BC WQI: F3 is the worst exceedance.
    Bc,
    /// CCME WQI: F3 is the amplitude (normalized sum of excursions).
    Ccme,
}

impl WqiKind {
    pub(crate) fn of(profile: &str) -> Option<Self> {
        match profile {
            "bc_wqi" => Some(WqiKind::Bc),
            "ccme_wqi" => Some(WqiKind::Ccme),
            _ => None,
        }
    }
}

/// Built-in limits of an index with a standard. The CCME WQI of the model
/// report uses those of the standard plus four parameters.
pub(crate) fn base_limits(kind: WqiKind, norm: &str) -> Vec<LimitEntry> {
    let mut limits = norm_limits(norm);
    if kind == WqiKind::Ccme {
        let extra = |parameter: &str, max: f64, aliases: &[&str]| LimitEntry {
            parameter: parameter.to_string(),
            max: Some(max),
            aliases: aliases.iter().map(|alias| alias.to_string()).collect(),
            ..LimitEntry::default()
        };
        limits.extend([
            extra(
                "COLIFORMES FECALES",
                1000.0,
                &["COLIFORMES TERMOTOLERANTES", "COLI FECALES"],
            ),
            extra("COLIFORMES TOTALES", 5000.0, &["COLI TOTALES"]),
            extra("CONS PERMANGANATO", 3000.0, &["CONSUMO DE PERMANGANATO"]),
            extra("NITRATO", 0.2, &["NITRATOS"]),
        ]);
    }
    limits
}

/// Note under the tables that have cells in orange.
pub const BELOW_DETECTION_NOTE: &str = "En naranja: resultado con «<» o «>» que no permite saber si cumple el límite legal. No cuenta en el índice.";

/// Row of the calculation with the inconclusive results (outside the calculation).
pub(crate) const BELOW_DETECTION_LABEL: &str =
    "Resultados no concluyentes (no cuentan en el cálculo)";

/// Title of the block that gathers the «<» results that could not be resolved.
pub(crate) const BELOW_DETECTION_TITLE: &str =
    "Resultados no concluyentes (no cuentan en el índice)";

pub(crate) fn fmt4(value: f64) -> String {
    format_number((value * 10000.0).round() / 10000.0)
}

/// CCME WQI classification (100 is the best).
pub(crate) fn ccme_rating(index: f64) -> &'static str {
    if index >= 95.0 {
        "EXCELENTE"
    } else if index >= 80.0 {
        "BUENO"
    } else if index >= 65.0 {
        "REGULAR"
    } else if index >= 45.0 {
        "EN EL LÍMITE"
    } else {
        "POBRE"
    }
}

pub(crate) fn fmt(value: f64) -> String {
    format_number((value * 100.0).round() / 100.0)
}

/// Key to match a parameter with its limit. It ignores what does not change the
/// meaning: accents, capitals, note marks (`**pH`), text in parentheses,
/// punctuation and word order (`SOLIDOS TOTALES DISUELTOS` = `SOLIDOS DISUELTOS
/// TOTALES`).
pub fn limit_key(name: &str) -> String {
    let mut text = String::new();
    let mut depth = 0usize;
    for c in normalize_text(name, true).chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth > 0 => {}
            c if c.is_alphanumeric() || c == '+' => text.push(c),
            _ => text.push(' '),
        }
    }
    let mut words: Vec<&str> = text.split_whitespace().collect();
    words.sort_unstable();
    words.join(" ")
}

pub(crate) fn limit_label(limit: &LimitEntry) -> String {
    if let Some(label) = &limit.label {
        return label.clone();
    }
    match (limit.min, limit.max) {
        (Some(min), Some(max)) => {
            format!("{} - {}", format_number(min), format_number(max))
        }
        (None, Some(max)) => format_number(max),
        (Some(min), None) => format!("≥ {}", format_number(min)),
        (None, None) => String::new(),
    }
}

pub(crate) fn rating(idx: f64) -> &'static str {
    if idx < 3.0 {
        "EXCELENTE"
    } else if idx < 18.0 {
        "BUENO"
    } else if idx < 44.0 {
        "ACEPTABLE"
    } else if idx < 60.0 {
        "EN EL LÍMITE"
    } else {
        "POBRE"
    }
}

/// Inserts a column (at `index`) into a matrix block, with the same height as
/// its rows and headers.
pub(crate) fn insert_matrix_column(
    block: &mut ProfileBlock,
    index: usize,
    header: &str,
    values: &[String],
) {
    block.columns.insert(index, header.to_string());
    for column in &mut block.tinted_columns {
        if *column >= index {
            *column += 1;
        }
    }
    for line in &mut block.extra_header_rows {
        line.insert(index, String::new());
    }
    for (row, value) in block.rows.iter_mut().zip(values) {
        row.insert(index, value.clone());
    }
    for row in block
        .highlights
        .iter_mut()
        .chain(block.manual.iter_mut())
        .chain(block.below_detection.iter_mut())
    {
        if row.len() >= index {
            row.insert(index, false);
        }
    }
}

/// Appends a column at the end of a matrix block.
pub(crate) fn push_matrix_column(block: &mut ProfileBlock, header: &str, values: &[String]) {
    block.columns.push(header.to_string());
    for line in &mut block.extra_header_rows {
        line.push(String::new());
    }
    for (row, value) in block.rows.iter_mut().zip(values) {
        row.push(value.clone());
    }
    for row in block
        .highlights
        .iter_mut()
        .chain(block.below_detection.iter_mut())
    {
        row.push(false);
    }
}

/// Edit distance between two texts: letters changed, added, removed or two
/// neighbours swapped (`MAGNANESO` / `MANGANESO` counts as 1).
pub(crate) fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut table = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in table.iter_mut().enumerate() {
        row[0] = i;
    }
    for j in 0..=b.len() {
        table[0][j] = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (table[i - 1][j] + 1)
                .min(table[i][j - 1] + 1)
                .min(table[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(table[i - 2][j - 2] + 1);
            }
            table[i][j] = best;
        }
    }
    table[a.len()][b.len()]
}

/// Are two names alike enough to suspect a typo? Only one slip (one letter):
/// with two, different parameters already get confused (BORO / BARIO). It only
/// serves to **suggest**; it never matches on its own, because NITRATO and
/// NITRITO are also one letter apart.
pub fn looks_like(a: &str, b: &str) -> bool {
    a.chars().count().max(b.chars().count()) >= 5 && edit_distance(a, b) == 1
}

impl crate::ParameterKeys for str {
    fn key(name: &str) -> String {
        limit_key(name)
    }

    fn alike(a: &str, b: &str) -> bool {
        looks_like(a, b)
    }
}

/// The active standard of some `params` (agricultural if missing or unknown).
pub(crate) fn active_norm(params: &LimitParams) -> &str {
    params
        .norm
        .as_deref()
        .filter(|id| norm_exists(id))
        .unwrap_or(DEFAULT_NORM)
}

/// The limits in force for a specific standard: the built-in ones (`base`) plus
/// the `params` changes for that standard.
pub(crate) fn effective_limits_for(
    params: &LimitParams,
    norm: &str,
    base: Vec<LimitEntry>,
) -> Vec<LimitEntry> {
    let mut limits = base;
    let empty = Vec::new();
    let overrides = params.limits.get(norm).unwrap_or(&empty);
    for custom in overrides {
        let key = limit_key(&custom.parameter);
        if key.is_empty() {
            continue;
        }
        match limits
            .iter_mut()
            .find(|limit| limit_key(&limit.parameter) == key)
        {
            // Changes the bounds; keeps the known alternative names.
            Some(existing) => {
                existing.min = custom.min;
                existing.max = custom.max;
                existing.label = custom.label.clone();
                existing.aliases.extend(custom.aliases.iter().cloned());
            }
            None => limits.push(custom.clone()),
        }
    }
    limits
}

/// The limits in force for the active standard.
pub(crate) fn effective_limits(params: &LimitParams, base: Vec<LimitEntry>) -> Vec<LimitEntry> {
    effective_limits_for(params, active_norm(params), base)
}

/// Index of the limit that corresponds to a name in the report: first what the
/// user confirmed, then the limit name or its alternative names.
pub(crate) fn match_limit(
    label: &str,
    limits: &[LimitEntry],
    params: &LimitParams,
) -> Option<usize> {
    let key = limit_key(label);
    if key.is_empty() {
        return None;
    }
    let by_parameter = |parameter: &str| {
        let target = limit_key(parameter);
        limits
            .iter()
            .position(|limit| limit_key(&limit.parameter) == target)
    };
    if let Some((_, parameter)) = params.aliases.iter().find(|(row, _)| limit_key(row) == key) {
        if let Some(index) = by_parameter(parameter) {
            return Some(index);
        }
    }
    limits.iter().position(|limit| {
        limit_key(&limit.parameter) == key
            || limit.aliases.iter().any(|alias| limit_key(alias) == key)
    })
}

/// State of a limit against the data: for the "how it is calculated" view.
#[derive(Debug, Clone, Serialize)]
pub struct LimitStatus {
    /// Standard this limit belongs to (e.g. `vertimiento_art14`). With several
    /// active standards, it lets the editor group them.
    pub norm: String,
    pub parameter: String,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// Limit text as it appears in the sheet.
    pub label: String,
    /// `true` if it is one of the built-in limits (it can be restored).
    pub builtin: bool,
    /// `true` if the user changed or added it.
    pub custom: bool,
    /// Names from the report that were taken as this parameter.
    pub rows: Vec<String>,
    /// How many measurements it has.
    pub measured: usize,
    /// How many of them do not comply.
    pub violations: usize,
    /// How many of those violations are a "less than" (`<0,50`) whose
    /// detection limit is above the legal limit: they count, but it is not
    /// known whether they really exceed it.
    pub below_detection: usize,
    /// Similar name that was not matched on its own (possible typo).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
    /// `true` if it has hand-written values.
    pub manual: bool,
}

/// State (without counts) of each limit, with its built-in/adjusted marks, for
/// a specific standard.
pub(crate) fn limit_statuses_for(
    limits: &[LimitEntry],
    base: &[LimitEntry],
    params: &LimitParams,
    norm: &str,
) -> Vec<LimitStatus> {
    let empty = Vec::new();
    let custom: Vec<String> = params
        .limits
        .get(norm)
        .unwrap_or(&empty)
        .iter()
        .map(|limit| limit_key(&limit.parameter))
        .collect();
    limits
        .iter()
        .map(|limit| {
            let key = limit_key(&limit.parameter);
            LimitStatus {
                norm: norm.to_string(),
                parameter: limit.parameter.clone(),
                min: limit.min,
                max: limit.max,
                label: limit_label(limit),
                builtin: base.iter().any(|item| limit_key(&item.parameter) == key),
                custom: custom.contains(&key),
                rows: Vec::new(),
                measured: 0,
                violations: 0,
                below_detection: 0,
                suggestion: None,
                manual: false,
            }
        })
        .collect()
}

/// State of the limits of the active standard.
pub(crate) fn limit_statuses(
    limits: &[LimitEntry],
    base: &[LimitEntry],
    params: &LimitParams,
) -> Vec<LimitStatus> {
    limit_statuses_for(limits, base, params, active_norm(params))
}
/// Adds a "Límite" column per standard (in order, after the row label) and
/// marks the values that do not comply (highlight) or that cannot be evaluated
/// (`<`/`>` towards the limit). If a value violates any of the standards shown,
/// the cell is highlighted. Returns the limit state of all the standards, for
/// the editor.
pub(crate) fn apply_limit_columns(
    block: &mut ProfileBlock,
    norms: &[(String, Vec<LimitEntry>, Vec<LimitEntry>)],
    params: &LimitParams,
    units: &HashMap<String, String>,
) -> Vec<LimitStatus> {
    let mut statuses: Vec<LimitStatus> = Vec::new();
    let mut texts: Vec<Vec<String>> = Vec::new();
    let mut highlights: Vec<Vec<Vec<bool>>> = Vec::new();
    let mut flags: Vec<Vec<Vec<bool>>> = Vec::new();
    for (norm, limits, base) in norms {
        let mut norm_statuses = limit_statuses_for(limits, base, params, norm);
        let mut norm_texts: Vec<String> = Vec::new();
        let mut norm_highlights: Vec<Vec<bool>> = Vec::new();
        let mut norm_flags: Vec<Vec<bool>> = Vec::new();
        for row in &block.rows {
            let label = row.first().cloned().unwrap_or_default();
            let factor = units
                .get(&limit_key(&label))
                .map(|unit| unit_factor(unit))
                .unwrap_or(1.0);
            // A limit without bounds means "no restriction".
            let matched = match_limit(&label, limits, params)
                .filter(|&index| limits[index].min.is_some() || limits[index].max.is_some());
            norm_texts.push(
                matched
                    .map(|index| limit_label(&limits[index]))
                    .unwrap_or_default(),
            );
            let mut highlight = vec![false; row.len()];
            let mut flag = vec![false; row.len()];
            if let Some(index) = matched {
                let limit = &limits[index];
                let mut tests = 0usize;
                let mut violations = 0usize;
                let mut below = 0usize;
                for (column, cell) in row.iter().enumerate().skip(1) {
                    match read_measurement_in(cell, limit, factor) {
                        Some(Reading::Violation(_)) => {
                            highlight[column] = true;
                            violations += 1;
                            tests += 1;
                        }
                        Some(Reading::Value(value)) => {
                            if limit.max.is_some_and(|max| value > max)
                                || limit.min.is_some_and(|min| value < min)
                            {
                                highlight[column] = true;
                                violations += 1;
                            }
                            tests += 1;
                        }
                        Some(Reading::Unknown) => {
                            flag[column] = true;
                            below += 1;
                        }
                        None => {}
                    }
                }
                norm_statuses[index].rows.push(label.clone());
                norm_statuses[index].measured += tests;
                norm_statuses[index].violations += violations;
                norm_statuses[index].below_detection += below;
            }
            norm_highlights.push(highlight);
            norm_flags.push(flag);
        }
        texts.push(norm_texts);
        highlights.push(norm_highlights);
        flags.push(norm_flags);
        statuses.extend(norm_statuses);
    }
    let count = norms.len();
    let rows = block.rows.len();
    let width = block.rows.first().map(Vec::len).unwrap_or(0);
    // New grid: the label, one column (without highlighting) per standard and,
    // after them, the samples (highlighted if they violate any of the
    // standards).
    let mut merged_highlights = vec![vec![false; width + count]; rows];
    let mut merged_flags = vec![vec![false; width + count]; rows];
    for row in 0..rows {
        for column in 1..width {
            merged_highlights[row][count + column] =
                (0..count).any(|norm| highlights[norm][row][column]);
            merged_flags[row][count + column] = (0..count).any(|norm| flags[norm][row][column]);
        }
    }
    // Inserts the columns and shifts the samples (and the column renames).
    for (index, norm_texts) in texts.iter().enumerate() {
        insert_matrix_column(block, 1 + index, "Límite", norm_texts);
    }
    block.limit_columns = (1..=count).collect();
    block.highlights = merged_highlights;
    block.below_detection = merged_flags;
    statuses.sort_by(|a, b| alpha_cmp(&a.parameter, &b.parameter));
    statuses
}

/// The decree limits that apply to a group with a profile (for the standard
/// editor in the interface). Empty if the profile does not use limits.
pub fn limit_summary(
    group: &TableGroup,
    output: &OutputConfig,
    settings: &ExtractionSettings,
) -> Vec<LimitStatus> {
    if let Some(summary) = wqi_summary(group, output, settings) {
        return summary.limits;
    }
    if output.profile != "pivote" && output.profile != "lixiviado" {
        return Vec::new();
    }
    let params: PivotParams = serde_json::from_value(output.params.clone()).unwrap_or_default();
    // The active standards of the pivot: the «Límite» columns or, if there are
    // none, the active standard when the old switch is on. The limits of all of
    // them are returned, so the editor shows only what is active.
    let norms: Vec<String> = if !params.limit_norms.is_empty() {
        params.limit_norms.clone()
    } else if params.show_limits {
        vec![active_norm(&params.limits).to_string()]
    } else {
        Vec::new()
    };
    let mut statuses: Vec<LimitStatus> = Vec::new();
    for norm in &norms {
        let base = norm_limits(norm);
        let limits = effective_limits_for(&params.limits, norm, base.clone());
        statuses.extend(limit_statuses_for(&limits, &base, &params.limits, norm));
    }
    statuses.sort_by(|a, b| {
        a.norm
            .cmp(&b.norm)
            .then_with(|| alpha_cmp(&a.parameter, &b.parameter))
    });
    statuses
}

/// Unit of each parameter as the reports write it (`mg Ca/L`), by its
/// normalized name.
pub(crate) fn units_of(group: &TableGroup) -> HashMap<String, String> {
    let mut units = HashMap::new();
    let Some(variable) = column_index(&group.header, &["variable", "parametro"]) else {
        return units;
    };
    let Some(unit) = column_index(&group.header, &["unidad"]) else {
        return units;
    };
    for entry in &group.entries {
        if let (Some(name), Some(value)) = (entry.row.get(variable), entry.row.get(unit)) {
            units
                .entry(limit_key(name))
                .or_insert_with(|| value.clone());
        }
    }
    units
}

fn column_index(header: &[String], hints: &[&str]) -> Option<usize> {
    header.iter().position(|cell| {
        let text = normalize_text(cell, true);
        hints.iter().any(|hint| text.contains(hint))
    })
}

/// Factor that brings a measured value to the unit the limits use (`mg/L`):
/// `µg/L` → 0.001, `ng/L` → 0.000001, `g/L` → 1000. pH, conductivity and the
/// rest are left as they are.
pub(crate) fn unit_factor(unit: &str) -> f64 {
    let text = normalize_text(unit, true);
    if text.contains("mg") {
        1.0
    } else if text.contains("µg") || text.contains("μg") || text.contains("ug") {
        0.001
    } else if text.contains("ng") {
        0.000001
    } else if text.contains("kg") {
        1_000_000.0
    } else if text.contains("g/") || text.starts_with("g ") {
        1000.0
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::{read_measurement_in, LimitEntry, Reading};

    fn limit(min: Option<f64>, max: Option<f64>) -> LimitEntry {
        LimitEntry {
            parameter: "X".to_string(),
            min,
            max,
            ..LimitEntry::default()
        }
    }

    fn reading(value: &str, limit: &LimitEntry) -> Reading {
        read_measurement_in(value, limit, 1.0).unwrap()
    }

    #[test]
    fn inclusive_upper_bound_at_the_maximum_is_not_a_certain_violation() {
        let max = limit(None, Some(0.2));
        assert!(matches!(reading(">0,2", &max), Reading::Violation(_)));
        assert!(matches!(reading("≥0,2", &max), Reading::Unknown));
        assert!(matches!(reading("≥0,3", &max), Reading::Violation(_)));
        assert!(matches!(reading("≥0,1", &max), Reading::Unknown));
        // Strict bounds keep their behaviour.
        assert!(matches!(reading(">0,1", &max), Reading::Unknown));
    }

    #[test]
    fn inclusive_lower_bound_at_the_minimum_is_not_a_certain_violation() {
        let min = limit(Some(4.5), None);
        assert!(matches!(reading("<4,5", &min), Reading::Violation(_)));
        assert!(matches!(reading("≤4,5", &min), Reading::Unknown));
        assert!(matches!(reading("≤4,4", &min), Reading::Violation(_)));
        assert!(matches!(reading("≤4,6", &min), Reading::Unknown));
        assert!(matches!(reading("<4,6", &min), Reading::Unknown));
    }

    #[test]
    fn inclusive_bounds_against_the_opposite_side_keep_complying() {
        let max = limit(None, Some(9.0));
        assert!(matches!(reading("≤9", &max), Reading::Value(_)));
        assert!(matches!(reading("≤8", &max), Reading::Value(_)));
        assert!(matches!(reading("≤10", &max), Reading::Unknown));
        let min = limit(Some(4.5), None);
        assert!(matches!(reading("≥4,5", &min), Reading::Value(_)));
        assert!(matches!(reading("≥5", &min), Reading::Value(_)));
    }
}
