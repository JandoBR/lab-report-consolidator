//! Environmental management plan (PMA) cards from a Word document.
//!
//! Each card is a table whose first row reads `MANEJO DEL COMPONENTE …
//! PMA-n`; it nests one table per management measure with its actions. The
//! cards are flattened to one long table, one row per action.

use std::io::Read;
use std::path::Path;

use roxmltree::{Document, Node};

use crate::error::EngineError;
use crate::models::{collapse, normalize_text, Table};

pub(crate) const PMA_TITLE: &str = "Fichas PMA";
pub(crate) const PMA_HEADER: [&str; 4] = ["Código", "Ficha", "Medida de manejo", "Acción"];

const WORD_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
/// Upper bound for the decompressed `word/document.xml`.
const MAX_XML_BYTES: u64 = 64 * 1024 * 1024;

struct Measure {
    name: String,
    actions: Vec<String>,
}

struct Card {
    code: String,
    name: String,
    measures: Vec<Measure>,
}

/// Reads the PMA cards of a `.docx`. A document without cards returns no
/// tables.
pub fn extract_pma_docx(path: &Path) -> Result<Vec<Table>, EngineError> {
    let source_error = |error: String| EngineError::Source(error);
    let file = std::fs::File::open(path).map_err(|e| source_error(e.to_string()))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| source_error(e.to_string()))?;
    let entry = archive
        .by_name("word/document.xml")
        .map_err(|e| source_error(e.to_string()))?;
    let mut xml = String::new();
    entry
        .take(MAX_XML_BYTES)
        .read_to_string(&mut xml)
        .map_err(|e| source_error(e.to_string()))?;
    let source = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    parse_document(&xml, source)
}

fn parse_document(xml: &str, source: String) -> Result<Vec<Table>, EngineError> {
    let document = Document::parse(xml).map_err(|e| EngineError::Source(e.to_string()))?;
    let Some(body) = document.descendants().find(|node| is(*node, "body")) else {
        return Ok(Vec::new());
    };
    let rows: Vec<Vec<String>> = body
        .children()
        .filter(|node| is(*node, "tbl"))
        .filter_map(parse_card)
        .flat_map(|card| {
            let Card {
                code,
                name,
                measures,
            } = card;
            measures.into_iter().flat_map(move |measure| {
                let code = code.clone();
                let name = name.clone();
                let title = measure.name;
                measure
                    .actions
                    .into_iter()
                    .map(move |action| vec![code.clone(), name.clone(), title.clone(), action])
            })
        })
        .collect();
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    Ok(vec![Table {
        source,
        page: 1,
        pages_end: 1,
        header: PMA_HEADER.iter().map(|cell| cell.to_string()).collect(),
        rows,
        metadata: vec![
            ("Referencia Cliente".to_string(), PMA_TITLE.to_string()),
            ("_tabla".to_string(), PMA_TITLE.to_string()),
        ],
        is_result: true,
        title: PMA_TITLE.to_string(),
    }])
}

fn is(node: Node, name: &str) -> bool {
    node.is_element()
        && node.tag_name().name() == name
        && node.tag_name().namespace() == Some(WORD_NS)
}

fn paragraph_text(paragraph: Node) -> String {
    let mut text = String::new();
    for node in paragraph.descendants() {
        if is(node, "t") {
            text.push_str(node.text().unwrap_or(""));
        } else if is(node, "tab") || is(node, "br") {
            text.push(' ');
        }
    }
    collapse(&text)
}

fn cell_text(cell: Node) -> String {
    cell.descendants()
        .filter(|node| is(*node, "p"))
        .map(paragraph_text)
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn card_code(heading: &str) -> Option<String> {
    let upper = heading.to_uppercase();
    if !upper.contains("MANEJO DEL COMPONENTE") {
        return None;
    }
    let start = upper.rfind("PMA")?;
    let number: String = upper[start + 3..]
        .chars()
        .skip_while(|c| matches!(c, '-' | '_' | ' '))
        .take_while(char::is_ascii_digit)
        .collect();
    (!number.is_empty()).then(|| format!("PMA-{number}"))
}

fn parse_card(table: Node) -> Option<Card> {
    let heading = table
        .children()
        .find(|node| is(*node, "tr"))?
        .descendants()
        .filter(|node| is(*node, "p"))
        .map(paragraph_text)
        .collect::<Vec<_>>()
        .join(" ");
    let mut card = Card {
        code: card_code(&heading)?,
        name: String::new(),
        measures: Vec::new(),
    };
    let mut in_actions = false;
    for row in table.descendants().filter(|node| is(*node, "tr")) {
        if row.descendants().any(|node| is(node, "tbl")) {
            card.measures.extend(references(row));
            continue;
        }
        let cells: Vec<String> = row
            .descendants()
            .filter(|node| is(*node, "tc"))
            .map(cell_text)
            .collect();
        let Some(first) = cells.first() else {
            continue;
        };
        let label = normalize_text(first, true);
        if label.starts_with("nombre de la ficha") {
            card.name = cells.get(1).map(|text| collapse(text)).unwrap_or_default();
        } else if label.starts_with("medida de manejo") {
            card.measures.push(Measure {
                name: collapse(&cells[1..].join(" ")),
                actions: Vec::new(),
            });
            in_actions = false;
        } else if cells
            .iter()
            .any(|cell| normalize_text(cell, true).starts_with("acciones de la"))
        {
            in_actions = true;
        } else if [
            "impacto",
            "recurso afectado",
            "lugar implement",
            "etapa implement",
            "indicador",
            "cronograma",
            "observacion",
            "responsable",
            "costo",
        ]
        .iter()
        .any(|end| label.replace(" de ", " ").starts_with(end))
        {
            in_actions = false;
        } else if in_actions {
            // The action sits in the first or second column, after an empty
            // label cell or an item number.
            let action = (cells.len() > 1)
                .then(|| {
                    cells
                        .iter()
                        .take(2)
                        .find(|cell| cell.chars().any(char::is_alphabetic))
                })
                .flatten();
            if let (Some(action), Some(measure)) = (action, card.measures.last_mut()) {
                measure.actions.push(action.clone());
            }
        }
    }
    Some(card)
}

/// Measures written as plain paragraphs next to the nested tables: a title
/// followed by «Ejecutar el ítem …», pointing to another card.
fn references(row: Node) -> Vec<Measure> {
    let mut out = Vec::new();
    for cell in row.children().filter(|node| is(*node, "tc")) {
        let paragraphs: Vec<String> = cell
            .children()
            .filter(|node| is(*node, "p"))
            .map(paragraph_text)
            .filter(|text| !text.is_empty())
            .collect();
        for pair in paragraphs.windows(2) {
            if normalize_text(&pair[1], true).starts_with("ejecutar el item") {
                out.push(Measure {
                    name: pair[0].clone(),
                    actions: vec![pair[1].clone()],
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(text: &str) -> String {
        format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>")
    }

    fn row(cells: &[&str]) -> String {
        let cells: String = cells
            .iter()
            .map(|text| format!("<w:tc>{}</w:tc>", p(text)))
            .collect();
        format!("<w:tr>{cells}</w:tr>")
    }

    fn document(body: &str) -> String {
        format!("<w:document xmlns:w=\"{WORD_NS}\"><w:body>{body}</w:body></w:document>")
    }

    #[test]
    fn reads_measures_actions_and_references() {
        let measure = [
            row(&["Medida de Manejo", "1. Medida de prueba"]),
            row(&[
                "Acciones a realizar",
                "Acciones de la medida",
                "Tipo",
                "Etapa",
            ]),
            row(&["", "Primera acción", "Prevención", "Operación"]),
            row(&["", "Segunda acción", "Prevención", "Operación"]),
            row(&["Recurso Afectado", "Agua"]),
        ]
        .concat();
        let outer = format!(
            "<w:tr><w:tc>{}{}<w:tbl>{measure}</w:tbl></w:tc></w:tr>",
            p("Remisión"),
            p("Ejecutar el ítem de otra ficha")
        );
        let body = format!(
            "<w:tbl>{}{}{outer}</w:tbl>",
            row(&["MANEJO DEL COMPONENTE ABIÓTICO PMA-1 V2.0"]),
            row(&["Nombre de la Ficha", "Ficha de prueba"]),
        );
        let tables = parse_document(&document(&body), "plan.docx".to_string()).unwrap();
        let rows = &tables[0].rows;
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0][2], "Remisión");
        assert_eq!(
            rows[1],
            vec![
                "PMA-1",
                "Ficha de prueba",
                "1. Medida de prueba",
                "Primera acción"
            ]
        );
    }

    #[test]
    fn tolerates_label_and_column_variants() {
        let measure = [
            row(&["Medida de manejo:", "Medida variante"]),
            row(&["Acciones de la medida", "Tipo"]),
            row(&["Acción en dos columnas", "Prevención"]),
            row(&["1.", "Acción numerada aparte", "Prevención", "Operación"]),
            row(&["Lugar de implementación", "Sitio", "Otro"]),
        ]
        .concat();
        let body = format!(
            "<w:tbl>{}<w:tr><w:tc><w:tbl>{measure}</w:tbl></w:tc></w:tr></w:tbl>",
            row(&["MANEJO DEL COMPONENTE BIÓTICO PMA-2"]),
        );
        let tables = parse_document(&document(&body), "plan.docx".to_string()).unwrap();
        let actions: Vec<&str> = tables[0].rows.iter().map(|row| row[3].as_str()).collect();
        assert_eq!(
            actions,
            ["Acción en dos columnas", "Acción numerada aparte"]
        );
    }

    #[test]
    fn a_document_without_cards_has_no_tables() {
        let body = format!("<w:tbl>{}</w:tbl>", row(&["Otra tabla"]));
        let tables = parse_document(&document(&body), "otro.docx".to_string()).unwrap();
        assert!(tables.is_empty());
    }
}
