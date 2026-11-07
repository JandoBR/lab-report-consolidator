use thiserror::Error;

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("cancelado")]
    Cancelled,
    #[error("no se pudo leer el PDF: {0}")]
    Pdf(String),
    #[error("no se pudo leer el archivo: {0}")]
    Source(String),
    #[error("error al generar el Excel: {0}")]
    Excel(String),
    #[error("error de E/S: {0}")]
    Io(#[from] std::io::Error),
}
