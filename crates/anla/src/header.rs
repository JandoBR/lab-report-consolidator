use regex::Regex;
use serde::{Deserialize, Serialize};

/// What the report carries outside its result table.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReportHeader {
    /// Number of the report; one per line when several cover the sample.
    pub report_number: String,
    /// `YYYY-MM-DD` of the sampling.
    pub sample_date: String,
    /// `HH:MM`.
    pub sample_time: String,
    /// First day of the test period (`FECHA REALIZACION ENSAYO`).
    pub analysis_start: String,
    pub site: String,
    pub city: String,
    /// Printed geoposition, as is (degrees, not the project origin).
    pub geoposition: String,
    pub observations: String,
}

fn capture(text: &str, pattern: &str) -> String {
    Regex::new(pattern)
        .unwrap()
        .captures(text)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string())
        .unwrap_or_default()
}

/// Reads the header fields from the text of the report. Fields that are not
/// printed stay empty.
pub fn parse_header(text: &str) -> ReportHeader {
    let date = r"(\d{4}-\d{2}-\d{2})";
    let observations = Regex::new(r"(?s)Observaciones\s*\n(.*?)\n\s*Aprob")
        .unwrap()
        .captures(text)
        .and_then(|c| c.get(1))
        .map(|m| crate::text::clean(m.as_str()))
        .unwrap_or_default();
    let own = capture(text, r"INFORME DE ENSAYOS\s+(\d+)");
    ReportHeader {
        report_number: if own.is_empty() {
            capture(text, r"(?m)^\s*(R \d{4,})\s*$")
        } else {
            own
        },
        sample_date: capture(text, &format!(r"FECHA DE MUESTREO\s+{date}")),
        sample_time: capture(text, r"Hora Muestreo\s+(\d{1,2}:\d{2})"),
        analysis_start: capture(text, &format!(r"FECHA REALIZACION ENSAYO\s+{date}")),
        site: capture(text, r"SITIO DE MUESTREO[ \t]+([^\n]+)"),
        city: capture(text, r"CIUDAD DE MUESTREO[ \t]+([^\n]+)"),
        geoposition: capture(text, r"Geoposici.n:?[ \t]*([^\n]+)"),
        observations,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "SITIO DE MUESTREO Lugar de prueba\nCIUDAD DE MUESTREO Ciudad Uno\n\
FECHA RECEPCION MUESTRA 2026-03-09\n\
TELÉFONO 3755123 FECHA REALIZACION ENSAYO 2026-03-09 / 2026-03-31\n\
FECHA DE MUESTREO 2026-03-08\nHora Muestreo 08:45\n\
Geoposición: N 10° 55' 41.4¨ WO 74° 55' 16.6¨\nObservaciones\nAgua clara,\nsin olor.\nAprobó\n";

    #[test]
    fn reads_dates_site_and_observations() {
        let header = parse_header(TEXT);
        assert_eq!(header.sample_date, "2026-03-08");
        assert_eq!(header.sample_time, "08:45");
        assert_eq!(header.analysis_start, "2026-03-09");
        assert_eq!(header.site, "Lugar de prueba");
        assert_eq!(header.city, "Ciudad Uno");
        assert_eq!(header.geoposition, "N 10° 55' 41.4¨ WO 74° 55' 16.6¨");
        assert_eq!(header.observations, "Agua clara, sin olor.");
    }

    #[test]
    fn reads_the_number_of_both_report_layouts() {
        let number = |text| parse_header(text).report_number;
        assert_eq!(number("x\nINFORME DE ENSAYOS 12345 - 2026\n"), "12345");
        assert_eq!(number("RESULTADOS\n  R 000000\nEmpresa"), "R 000000");
    }

    #[test]
    fn missing_fields_stay_empty() {
        assert_eq!(parse_header("nada"), ReportHeader::default());
    }
}
