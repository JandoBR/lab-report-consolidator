use crate::models::Table;

/// Agrupa las tablas por archivo de origen, conservando el orden de aparición.
pub fn tables_by_document(tables: &[Table]) -> Vec<(String, Vec<&Table>)> {
    let mut documents: Vec<(String, Vec<&Table>)> = Vec::new();
    for table in tables {
        match documents.iter_mut().find(|(name, _)| name == &table.source) {
            Some((_, list)) => list.push(table),
            None => documents.push((table.source.clone(), vec![table])),
        }
    }
    documents
}
