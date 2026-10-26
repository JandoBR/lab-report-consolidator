//! Normas de calidad por uso del agua y su maquinaria de límites.

use super::*;

pub fn default_limits() -> Vec<LimitEntry> {
    let limit = |parameter: &str, min: Option<f64>, max: Option<f64>| LimitEntry {
        parameter: parameter.to_string(),
        min,
        max,
        unit: None,
        label: None,
        // "ALUMINIO TOTAL" también puede venir como "ALUMINIO".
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
        // El decreto da un rango de máximos (0,3 a 4,0 según el cultivo); como
        // en el informe modelo, solo incumple lo que supera 4,0.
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
        limit("MERCURIO TOTAL", None, Some(0.01)),
        named(limit("MOLIBDENO", None, Some(0.01)), &["MOLIBDENO TOTAL"]),
        limit("NIQUEL TOTAL", None, Some(0.2)),
        named(
            limit("NITRATO + NITRITO", None, Some(100.0)),
            &["NITRATOS + NITRITOS"],
        ),
        named(limit("NITRITO", None, Some(10.0)), &["NITRITOS"]),
        named(
            limit("pH", Some(4.5), Some(9.0)),
            &["POTENCIAL DE HIDROGENO"],
        ),
        limit("PLOMO TOTAL", None, Some(0.1)),
        limit("SELENIO TOTAL", None, Some(0.02)),
        named(
            limit("SOLIDOS DISUELTOS TOTALES", None, Some(3000.0)),
            &["SOLIDOS DISUELTOS"],
        ),
        limit("VANADIO TOTAL", None, Some(0.1)),
        limit("ZINC TOTAL", None, Some(2.0)),
    ]
}

/// Norma de criterios de calidad por uso del agua. La **agrícola** es la que
/// usa el libro modelo; la **pecuaria** viene del mismo artículo siguiente.
pub const DEFAULT_NORM: &str = "agricola";

#[derive(Debug, Clone, Serialize)]
pub struct NormInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Dónde está en el Decreto 1076 (para mostrarlo en la interfaz).
    pub source: String,
}

/// Normas disponibles. Las dos primeras son criterios de calidad **por uso del
/// agua** (Decreto 1076 de 2015, sección 2.2.3.3.9); las de lixiviado son
/// criterios de **vertimiento** (Res. 631 de 2015) y de **reúso** (Res. 1256 de
/// 2021).
pub fn list_norms() -> Vec<NormInfo> {
    vec![
        NormInfo {
            id: "agricola".to_string(),
            name: "Uso agrícola (riego)".to_string(),
            description:
                "Criterios de calidad para riego de cultivos; es la que usa el libro modelo."
                    .to_string(),
            source: "Decreto 1076 de 2015, art. 2.2.3.3.9.5 (pág. 241)".to_string(),
        },
        NormInfo {
            id: "pecuario".to_string(),
            name: "Uso pecuario".to_string(),
            description: "Criterios de calidad para el consumo del ganado.".to_string(),
            source: "Decreto 1076 de 2015, art. 2.2.3.3.9.6 (pág. 242)".to_string(),
        },
        NormInfo {
            id: "vertimiento_art14".to_string(),
            name: "Vertimiento a cuerpo de agua — relleno sanitario".to_string(),
            description:
                "Valores máximos permisibles para el vertimiento de lixiviado tratado (actividad «tratamiento y disposición de residuos»)."
                    .to_string(),
            source: "Resolución 631 de 2015, art. 14 (col. «Tratamiento y disposición de residuos»)"
                .to_string(),
        },
        NormInfo {
            id: "vertimiento_art15".to_string(),
            name: "Vertimiento a cuerpo de agua — otras actividades".to_string(),
            description:
                "Valores máximos permisibles para el vertimiento de las actividades no contempladas en los artículos 9 a 14."
                    .to_string(),
            source: "Resolución 631 de 2015, art. 15 (categoría «Otros»)".to_string(),
        },
        NormInfo {
            id: "reuso_riego".to_string(),
            name: "Reúso en riego agrícola".to_string(),
            description:
                "Criterios para reutilizar agua residual tratada en riego: la norma agrícola más los criterios adicionales de la Res. 1256 de 2021."
                    .to_string(),
            source:
                "Decreto 1076 de 2015, art. 2.2.3.3.9.5 + Resolución 1256 de 2021, art. 5".to_string(),
        },
    ]
}

/// Nombre legible de una norma por su id.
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

/// Límites incorporados de una norma.
pub(crate) fn norm_limits(norm: &str) -> Vec<LimitEntry> {
    match norm {
        "pecuario" => pecuario_limits(),
        "vertimiento_art14" => vertimiento_art14_limits(),
        "vertimiento_art15" => vertimiento_art15_limits(),
        "reuso_riego" => reuso_riego_limits(),
        // Desconocida o agrícola: la base del libro modelo.
        _ => default_limits(),
    }
}

/// Criterios de calidad para uso pecuario (Decreto 1076, art. 2.2.3.3.9.6,
/// pág. 242). Expresados como en el decreto.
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

/// Valores máximos permisibles para el vertimiento de aguas residuales no
/// domésticas (ARnD) a cuerpos de agua superficiales de la actividad
/// «tratamiento y disposición de residuos» — la que aplica al lixiviado de un
/// relleno sanitario (Resolución 631 de 2015, art. 14).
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
        named(limit("CIANURO TOTAL", 1.0), &["CIANURO"]),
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

/// Valores máximos permisibles para el vertimiento de ARnD a cuerpos de agua
/// superficiales de las actividades **no** contempladas en los artículos 9 a 14
/// (Resolución 631 de 2015, art. 15, categoría «Otros»). Es la tabla que el
/// archivo del cliente traía mal rotulada como «reúso en riego».
pub(crate) fn vertimiento_art15_limits() -> Vec<LimitEntry> {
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
        limit("ANTIMONIO TOTAL", 0.3),
        limit("ARSENICO TOTAL", 0.1),
        limit("BARIO TOTAL", 1.0),
        limit("CADMIO TOTAL", 0.01),
        named(limit("CIANURO TOTAL", 0.1), &["CIANURO"]),
        named(limit("CINC TOTAL", 3.0), &["ZINC", "ZINC TOTAL"]),
        limit("CLORUROS", 250.0),
        limit("COBALTO TOTAL", 0.1),
        limit("COBRE TOTAL", 1.0),
        limit("CROMO TOTAL", 0.1),
        limit("DBO5", 50.0),
        limit("DQO", 150.0),
        limit("ESTAÑO TOTAL", 2.0),
        named(limit("FENOLES", 0.2), &["FENOLES TOTALES"]),
        named(limit("FLUORURO", 5.0), &["FLUORUROS"]),
        named(limit("GRASAS Y ACEITES", 10.0), &["GRASAS Y ACEITE"]),
        named(
            limit("HIDROCARBUROS TOTALES", 10.0),
            &["HIDROCARBUROS", "HTP"],
        ),
        limit("HIERRO TOTAL", 1.0),
        limit("MERCURIO TOTAL", 0.002),
        limit("NIQUEL TOTAL", 0.1),
        limit("PLATA TOTAL", 0.2),
        limit("PLOMO TOTAL", 0.1),
        limit("SELENIO TOTAL", 0.2),
        limit("SOLIDOS SEDIMENTABLES", 1.0),
        limit("SOLIDOS SUSPENDIDOS TOTALES", 50.0),
        limit("SULFATOS", 250.0),
        limit("SULFUROS", 1.0),
        limit("VANADIO TOTAL", 1.0),
    ]
}

/// Criterios para reutilizar agua residual tratada en riego agrícola: la norma
/// agrícola (Decreto 1076, art. 2.2.3.3.9.5) más los criterios adicionales de
/// la Resolución 1256 de 2021 (art. 5). Donde las dos fijan un máximo, vale el
/// más estricto.
pub(crate) fn reuso_riego_limits() -> Vec<LimitEntry> {
    let mut limits = default_limits();
    let extra = |parameter: &str, max: f64, aliases: &[&str]| LimitEntry {
        parameter: parameter.to_string(),
        max: Some(max),
        aliases: aliases.iter().map(|alias| alias.to_string()).collect(),
        ..LimitEntry::default()
    };
    let extras = [
        extra("CONDUCTIVIDAD", 1500.0, &["CONDUCTIVIDAD ELECTRICA"]),
        extra("FENOLES TOTALES", 0.2, &["FENOLES"]),
        extra("HIDROCARBUROS TOTALES", 1.0, &["HIDROCARBUROS", "HTP"]),
        extra("CIANURO LIBRE", 0.20, &["CIANURO"]),
        extra("CLORUROS", 300.0, &[]),
        extra("SULFATOS", 500.0, &[]),
        // La norma agrícola pide 0,01; la Res. 1256 es más estricta (0,001).
        extra("MERCURIO TOTAL", 0.001, &["MERCURIO"]),
        extra("SODIO TOTAL", 200.0, &["SODIO"]),
        extra("ANTIMONIO TOTAL", 0.1, &["ANTIMONIO"]),
        extra(
            "CLORO RESIDUAL TOTAL",
            1.0,
            &["CLORO TOTAL RESIDUAL", "CLORO LIBRE"],
        ),
        extra("NITRATO", 11.0, &["NITRATOS"]),
    ];
    for entry in extras {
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

/// Cómo interpretar el resultado de una celda frente a su límite.
pub(crate) enum Reading {
    /// Se evalúa con el número (sin operador, o con un operador que resuelve
    /// el límite: `<0,10` con un máximo de 0,2 cumple).
    Value(f64),
    /// Incumple con seguridad (`<4,5` con un mínimo de 4,5).
    Violation(f64),
    /// El operador apunta hacia el límite y no se puede saber: `>0,50` con un
    /// máximo de 0,2, o `<4,5` con un mínimo de 4,5. Se cuenta aparte.
    Unknown,
}

/// `None` si la celda no es un número (se ignora).
pub(crate) fn read_measurement(value: &str, limit: &LimitEntry) -> Option<Reading> {
    let text = value.trim();
    let below = text.starts_with(['<', '≤']);
    let above = text.starts_with(['>', '≥']);
    let number = parse_measurement(value)?;
    if !below && !above {
        return Some(Reading::Value(number));
    }
    if above {
        // `>X`: contra un máximo, si X ya lo alcanza el incumplimiento es
        // seguro; si no, no se sabe. Contra un mínimo, cumple si X lo alcanza.
        if let Some(max) = limit.max {
            return Some(if number >= max {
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
    // `<X`: contra un mínimo, si X ya está por debajo el incumplimiento es
    // seguro; si no, no se sabe. Contra un máximo, cumple si X no lo supera.
    if let Some(min) = limit.min {
        return Some(if number <= min {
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

pub(crate) fn parse_measurement(value: &str) -> Option<f64> {
    let text = value
        .trim()
        .trim_start_matches(['<', '>', '≤', '≥', '~'])
        .trim();
    // Notación científica de los recuentos (`2,0E1` = 20).
    if let Some((mantissa, exponent)) = text.split_once(['E', 'e']) {
        let mantissa = crate::excel::maybe_number(mantissa)?;
        let exponent: i32 = exponent.parse().ok()?;
        return Some(mantissa * 10f64.powi(exponent));
    }
    crate::excel::maybe_number(text)
}

/// Qué índice de calidad del agua calcula el perfil.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WqiKind {
    /// BC WQI: F3 es el peor incumplimiento.
    Bc,
    /// CCME WQI: F3 es la amplitud (suma de excursiones normalizada).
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

/// Límites incorporados de un índice con una norma. El CCME WQI del informe
/// modelo usa los de la norma más cuatro parámetros.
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

/// Nota bajo las tablas que tienen celdas en naranja.
pub const BELOW_DETECTION_NOTE: &str = "En naranja: resultado con «<» o «>» que no permite saber si cumple el límite legal. No cuenta en el índice.";

/// Fila del cálculo con los resultados no concluyentes (fuera del cálculo).
pub(crate) const BELOW_DETECTION_LABEL: &str =
    "Resultados no concluyentes (no cuentan en el cálculo)";

/// Título del bloque que reúne los resultados «<» que no se pudieron resolver.
pub(crate) const BELOW_DETECTION_TITLE: &str =
    "Resultados no concluyentes (no cuentan en el índice)";

pub(crate) fn fmt4(value: f64) -> String {
    format_number((value * 10000.0).round() / 10000.0)
}

/// Clasificación del CCME WQI (100 es lo mejor).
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

/// Clave para emparejar un parámetro con su límite. Ignora lo que no cambia el
/// significado: tildes, mayúsculas, marcas de nota (`**pH`), texto entre
/// paréntesis, puntuación y el orden de las palabras (`SOLIDOS TOTALES
/// DISUELTOS` = `SOLIDOS DISUELTOS TOTALES`).
pub(crate) fn limit_key(name: &str) -> String {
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

/// Inserta una columna (en `index`) en un bloque-matriz, con la misma altura
/// que sus filas y cabeceras.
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

/// Agrega una columna al final de un bloque-matriz.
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

/// Distancia de edición entre dos textos: letras cambiadas, de más, de menos
/// o dos vecinas intercambiadas (`MAGNANESO` / `MANGANESO` cuenta 1).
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

/// ¿Dos nombres se parecen lo bastante como para sospechar un error de
/// escritura? Solo un tropiezo (una letra): con dos ya se confunden parámetros
/// distintos (BORO / BARIO). Solo sirve para **sugerir**; nunca se empareja
/// solo, porque NITRATO y NITRITO también están a una letra.
pub(crate) fn looks_like(a: &str, b: &str) -> bool {
    a.chars().count().max(b.chars().count()) >= 5 && edit_distance(a, b) == 1
}

/// La norma activa de unos `params` (agrícola si falta o no existe).
pub(crate) fn active_norm(params: &LimitParams) -> &str {
    params
        .norm
        .as_deref()
        .filter(|id| norm_exists(id))
        .unwrap_or(DEFAULT_NORM)
}

/// Los límites vigentes de una norma concreta: los incorporados (`base`) más
/// los cambios de `params` para esa norma.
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
            // Cambia las cotas; conserva los nombres alternativos conocidos.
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

/// Los límites vigentes de la norma activa.
pub(crate) fn effective_limits(params: &LimitParams, base: Vec<LimitEntry>) -> Vec<LimitEntry> {
    effective_limits_for(params, active_norm(params), base)
}

/// Índice del límite que corresponde a un nombre del informe: primero lo que
/// confirmó el usuario, luego el nombre del límite o sus nombres alternativos.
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

/// Estado de un límite frente a los datos: para la vista "cómo se calcula".
#[derive(Debug, Clone, Serialize)]
pub struct LimitStatus {
    /// Norma a la que pertenece este límite (p. ej. `vertimiento_art14`). Con
    /// varias normas activas, permite agrupar el editor.
    pub norm: String,
    pub parameter: String,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// Texto del límite tal como sale en la hoja.
    pub label: String,
    /// `true` si es uno de los límites incorporados (se puede restablecer).
    pub builtin: bool,
    /// `true` si el usuario lo cambió o lo agregó.
    pub custom: bool,
    /// Nombres del informe que se tomaron como este parámetro.
    pub rows: Vec<String>,
    /// Cuántas mediciones tiene.
    pub measured: usize,
    /// Cuántas de ellas no cumplen.
    pub violations: usize,
    /// Cuántos de esos incumplimientos son un "menor que" (`<0,50`) cuyo
    /// límite de detección está por encima del límite legal: cuentan, pero no
    /// se sabe si de verdad lo superan.
    pub below_detection: usize,
    /// Nombre parecido que no se emparejó solo (posible error de escritura).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
    /// `true` si tiene valores escritos a mano.
    pub manual: bool,
}

/// Estado (sin conteos) de cada límite, con sus marcas de incorporado/ajustado,
/// para una norma concreta.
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

/// Estado de los límites de la norma activa.
pub(crate) fn limit_statuses(
    limits: &[LimitEntry],
    base: &[LimitEntry],
    params: &LimitParams,
) -> Vec<LimitStatus> {
    limit_statuses_for(limits, base, params, active_norm(params))
}
/// Añade una columna "Límite" por cada norma (en orden, tras la etiqueta de
/// fila) y marca los valores que no cumplen (resaltado) o que no se pueden
/// evaluar (`<`/`>` hacia el límite). Si un valor incumple cualquiera de las
/// normas mostradas, la celda se resalta. Devuelve el estado de los límites de
/// todas las normas, para el editor.
pub(crate) fn apply_limit_columns(
    block: &mut ProfileBlock,
    norms: &[(String, Vec<LimitEntry>, Vec<LimitEntry>)],
    params: &LimitParams,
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
            // Un límite sin cotas es "sin restricción".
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
                    match read_measurement(cell, limit) {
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
    // Rejilla nueva: la etiqueta, una columna (sin resaltado) por norma y,
    // después, las muestras (resaltadas si incumplen alguna de las normas).
    let mut merged_highlights = vec![vec![false; width + count]; rows];
    let mut merged_flags = vec![vec![false; width + count]; rows];
    for row in 0..rows {
        for column in 1..width {
            merged_highlights[row][count + column] =
                (0..count).any(|norm| highlights[norm][row][column]);
            merged_flags[row][count + column] = (0..count).any(|norm| flags[norm][row][column]);
        }
    }
    // Inserta las columnas y desplaza las muestras (y los renombres de columna).
    for (index, norm_texts) in texts.iter().enumerate() {
        insert_matrix_column(block, 1 + index, "Límite", norm_texts);
    }
    block.limit_columns = (1..=count).collect();
    block.highlights = merged_highlights;
    block.below_detection = merged_flags;
    statuses.sort_by(|a, b| alpha_cmp(&a.parameter, &b.parameter));
    statuses
}

/// Los límites del decreto que aplican a un grupo con un perfil (para el editor
/// de normas de la interfaz). Vacío si el perfil no usa límites.
pub fn limit_summary(
    group: &TableGroup,
    output: &OutputConfig,
    settings: &ExtractionSettings,
) -> Vec<LimitStatus> {
    if let Some(summary) = wqi_summary(group, output, settings) {
        return summary.limits;
    }
    if output.profile != "pivote" {
        return Vec::new();
    }
    let params: PivotParams = serde_json::from_value(output.params.clone()).unwrap_or_default();
    // Las normas activas del pivote: las columnas «Límite» o, si no hay, la
    // norma activa cuando el interruptor viejo está puesto. Se devuelven los
    // límites de todas, para que el editor muestre solo lo que está activo.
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
