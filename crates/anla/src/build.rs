use std::collections::BTreeMap;
use std::path::Path;

use regex::Regex;
use serde::{Deserialize, Serialize};

use consucaribe_engine::{
    extract_raw, meta_get, parameter_key, process_raw, ExtractionSettings, Table,
};

use crate::header::{parse_header, ReportHeader};
use crate::mapping::{unit_key, Mapping};
use crate::schema::{fold, Schemas};
use crate::text::clean;
use crate::validate::{Issue, Severity};
use crate::{AnlaError, AnlaTable};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Act {
    pub num_act_ad: String,
    pub fec_act_ad: String,
    pub art_act_ad: String,
}

/// Data the lab reports never carry. Everything is optional: what is not given
/// stays empty and the validation lists it as pending.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectInfo {
    pub expediente: String,
    pub operador: String,
    pub proyecto: String,
    pub num_act_ad: String,
    pub fec_act_ad: String,
    pub art_act_ad: String,
    pub otros_actos: Vec<Act>,
    pub municipio: String,
    pub vereda: String,
    pub depto: String,
    pub car: String,
    pub laborat: String,
    pub cod_lab: String,
    pub tipo_punto: String,
    pub fc_mon_sub: String,
    pub t_muest: String,
    /// By the name the report prints (`Referencia Cliente`).
    pub points: BTreeMap<String, PointInfo>,
    #[serde(default)]
    pub param_aliases: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PointInfo {
    pub id_punto_m: String,
    pub nombre: String,
    pub municipio: String,
    pub vereda: String,
    pub id_relacio: String,
    pub cota: String,
    pub coor_este: String,
    pub coor_norte: String,
    pub num_act_ad: String,
    pub fec_act_ad: String,
    pub art_act_ad: String,
    pub acto: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResultRow {
    pub name: String,
    pub unit: String,
    /// Analytical technique (`MÉTODO ANALÍTICO`, `TECNICA`).
    pub method: String,
    /// Reference method (`MÉTODO REFERENCIA`, `MÉTODO`).
    pub reference: String,
    pub value: String,
}

/// One sample: one lab report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub file: String,
    pub client_ref: String,
    pub sample_id: String,
    pub header: ReportHeader,
    pub results: Vec<ResultRow>,
    /// Result tables whose header has no name, unit or value column.
    pub skipped_tables: usize,
    /// Result tables whose rows carry no sample code of their own and that
    /// arrived before the report had an identity.
    pub identityless_tables: usize,
    /// Codes of other samples that later result tables of the file carry.
    pub other_samples: Vec<String>,
}

pub struct Tables {
    pub punto: AnlaTable,
    pub muestreo: AnlaTable,
    pub param: AnlaTable,
    /// Report names of the points, after complementary reports are merged.
    pub points: Vec<String>,
    pub point_rows: Vec<String>,
}

const CARBONATE_CODE: u32 = 1012;

struct Unmatched {
    name: String,
    unit: String,
    unit_mismatch: bool,
    expected_unit: Option<String>,
    suggestion: Option<String>,
    rows: usize,
}

/// The report layouts name the same column differently (`DESCRIPCIÓN`,
/// `VARIABLE`, `Parámetro`; `MÉTODO ANALÍTICO`, `TECNICA`).
fn column(header: &[String], prefixes: &[&str]) -> Option<usize> {
    prefixes
        .iter()
        .find_map(|prefix| header.iter().position(|h| fold(h).starts_with(prefix)))
}

/// A value made only of whitespace is empty, so the mandatory check counts it
/// as pending instead of passing it as filled.
fn set(table: &AnlaTable, row: &mut [String], field: &str, value: impl Into<String>) {
    let value = value.into();
    table.set(row, field, value.trim());
}

/// Reads a lab report PDF.
pub fn read_report(path: &Path) -> Result<Report, AnlaError> {
    let settings = ExtractionSettings::default();
    let raw = extract_raw(path, &settings.table_strategy)?;
    let header = parse_header(&raw.text);
    let tables = process_raw(&raw, &settings);
    let file = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(collect_results(file, header, &tables))
}

fn collect_results(file: String, header: ReportHeader, tables: &[Table]) -> Report {
    let mut report = Report {
        file,
        client_ref: String::new(),
        sample_id: String::new(),
        header,
        results: Vec::new(),
        skipped_tables: 0,
        identityless_tables: 0,
        other_samples: Vec::new(),
    };
    for table in tables.iter().filter(|t| t.is_result) {
        let (Some(name), Some(unit), Some(value)) = (
            column(&table.header, &["DESCRIP", "VARIABLE", "PARAMETRO"]),
            column(&table.header, &["UNIDAD"]),
            column(&table.header, &["RESULTADO"]),
        ) else {
            report.skipped_tables += 1;
            continue;
        };
        let reference = meta_get(&table.metadata, "Referencia Cliente");
        let sample = meta_get(&table.metadata, "Código Muestra");
        let time = meta_get(&table.metadata, "Hora Muestreo");
        if report.sample_id.is_empty() {
            if sample.is_empty() {
                report.identityless_tables += 1;
                continue;
            }
            report.client_ref = reference;
            report.sample_id = sample;
            if report.header.sample_time.is_empty() {
                report.header.sample_time = time;
            }
        } else {
            if !sample.is_empty() && sample != report.sample_id {
                if !report.other_samples.contains(&sample) {
                    report.other_samples.push(sample);
                }
                continue;
            }
            if report.client_ref.is_empty() && !reference.is_empty() {
                report.client_ref = reference;
            }
            if report.header.sample_time.is_empty() {
                report.header.sample_time = time;
            }
        }
        let method = column(&table.header, &["METODO ANALIT", "TECNICA"]);
        let reference = table.header.iter().position(|h| {
            let h = fold(h);
            h.starts_with("METODO") && !h.starts_with("METODO ANALIT")
        });
        for row in &table.rows {
            let cell = |i: usize| row.get(i).map(|c| clean(c)).unwrap_or_default();
            let name = cell(name);
            if name.is_empty() {
                continue;
            }
            report.results.push(ResultRow {
                name,
                unit: cell(unit),
                method: method.map(&cell).unwrap_or_default(),
                reference: reference.map(&cell).unwrap_or_default(),
                value: cell(value),
            });
        }
    }
    report
}

/// `ID_PUNTO_M` derived from the name when the project does not give one.
fn point_id(name: &str) -> String {
    let id: String = fold(name)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    id.trim_matches('_').chars().take(20).collect()
}

fn unique_point_id(base: &str, taken: &BTreeMap<String, String>) -> String {
    let stem: String = base.chars().take(17).collect();
    let mut n = 2;
    loop {
        let candidate = format!("{stem}_{n}");
        if !taken.contains_key(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

pub(crate) fn number(text: &str) -> Option<f64> {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^-?\d+(?:[.,]\d+)?(?:[eE][+-]?\d+)?$").unwrap());
    re.is_match(text)
        .then(|| text.replace(',', ".").parse().ok())
        .flatten()
}

fn significant(value: f64) -> String {
    let rounded: f64 = format!("{value:.5e}").parse().unwrap_or(value);
    rounded.to_string()
}

/// Splits `<0,30` into the condition and the number.
pub(crate) fn split_condition(value: &str) -> (&str, &str) {
    let value = value.trim();
    match value.chars().next() {
        Some('<') | Some('>') => (&value[..1], value[1..].trim()),
        _ => ("", value),
    }
}

/// Comparable form of a reported value: same condition and same number.
pub(crate) fn reading_key(value: &str) -> String {
    let (condition, raw) = split_condition(value);
    match number(raw) {
        Some(x) => format!("{condition}{x}"),
        None => format!("{condition}{}", fold(raw)),
    }
}

/// Two printed point names can describe the same point: the subcontracted
/// report prints the site and then the point (`Relleno Sanitario … Pozo 3`),
/// the main report only the point (`Pozo 3`).
fn same_point(first: &str, second: &str) -> bool {
    fn tokens(text: &str) -> Vec<String> {
        fold(text)
            .split(|c: char| !c.is_alphanumeric())
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .collect()
    }
    let a = tokens(first);
    let b = tokens(second);
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let (short, long) = if a.len() <= b.len() {
        (&a, &b)
    } else {
        (&b, &a)
    };
    long.ends_with(short.as_slice())
}

pub(crate) fn merge_samples(reports: &[Report], issues: &mut Vec<Issue>) -> Vec<Report> {
    // A sample can come in several reports (the lab's main report plus the one
    // of a subcontracted test). The one with the sampling date is the sample;
    // the others only add the results it does not have.
    let mut samples: Vec<Report> = Vec::new();
    for report in reports {
        let index = if report.sample_id.is_empty() {
            None
        } else {
            samples.iter().position(|s| s.sample_id == report.sample_id)
        };
        let Some(index) = index else {
            samples.push(report.clone());
            continue;
        };
        let existing = samples[index].clone();
        if !existing.client_ref.is_empty()
            && !report.client_ref.is_empty()
            && existing.client_ref != report.client_ref
            && !same_point(&existing.client_ref, &report.client_ref)
        {
            issues.push(Issue {
                table: String::new(),
                row: None,
                field: String::new(),
                severity: Severity::Error,
                message: format!(
                    "código de muestra repetido en puntos distintos: {} («{}») y {} («{}»)",
                    existing.file, existing.client_ref, report.file, report.client_ref
                ),
                name: None,
                unit: None,
                suggestion: None,
            });
            samples.push(report.clone());
            continue;
        }
        if !existing.header.sample_date.is_empty()
            && !report.header.sample_date.is_empty()
            && existing.header.sample_date != report.header.sample_date
        {
            issues.push(Issue {
                table: String::new(),
                row: None,
                field: String::new(),
                severity: Severity::Error,
                message: format!(
                    "código de muestra con dos fechas de muestreo: {} ({}) y {} ({})",
                    existing.file,
                    existing.header.sample_date,
                    report.file,
                    report.header.sample_date
                ),
                name: None,
                unit: None,
                suggestion: None,
            });
            samples.push(report.clone());
            continue;
        }
        let mut primary = existing;
        let other =
            if primary.header.sample_date.is_empty() && !report.header.sample_date.is_empty() {
                std::mem::replace(&mut primary, report.clone())
            } else {
                report.clone()
            };
        let other_file = other.file.clone();
        let number = &mut primary.header.report_number;
        let other_number = &other.header.report_number;
        if !other_number.is_empty() && !number.lines().any(|n| n == other_number) {
            if !number.is_empty() {
                number.push('\n');
            }
            number.push_str(other_number);
        }
        primary.skipped_tables += other.skipped_tables;
        primary.identityless_tables += other.identityless_tables;
        for sample in &other.other_samples {
            if !primary.other_samples.contains(sample) {
                primary.other_samples.push(sample.clone());
            }
        }
        let mut added = 0usize;
        for result in &other.results {
            let same = primary
                .results
                .iter()
                .position(|r| parameter_key(&r.name) == parameter_key(&result.name));
            match same {
                Some(i) if unit_key(&primary.results[i].unit) == unit_key(&result.unit) => {
                    let kept = primary.results[i].clone();
                    if reading_key(&kept.value) == reading_key(&result.value) {
                        issues.push(Issue {
                            table: String::new(),
                            row: None,
                            field: String::new(),
                            severity: Severity::Info,
                            message: format!(
                                "{other_file}: «{}» repite la lectura de «{}» en la muestra {}; se conserva una",
                                result.name, kept.name, primary.sample_id
                            ),
                            name: None,
                            unit: None,
                            suggestion: None,
                        });
                    } else {
                        issues.push(Issue {
                            table: String::new(),
                            row: None,
                            field: String::new(),
                            severity: Severity::Error,
                            message: format!(
                                "{other_file}: lecturas distintas de «{}» en la muestra {}: «{}» y «{}»",
                                result.name, primary.sample_id, kept.value, result.value
                            ),
                            name: None,
                            unit: None,
                            suggestion: None,
                        });
                    }
                }
                Some(i) => {
                    let kept = format!(
                        "«{}» ({})",
                        primary.results[i].name, primary.results[i].unit
                    );
                    issues.push(Issue {
                        table: String::new(),
                        row: None,
                        field: String::new(),
                        severity: Severity::Info,
                        message: format!(
                            "{other_file}: «{}» ({}) no coincide con la unidad de {kept}; se agrega la lectura",
                            result.name, result.unit
                        ),
                        name: None,
                        unit: None,
                        suggestion: None,
                    });
                    primary.results.push(result.clone());
                    added += 1;
                }
                None => {
                    primary.results.push(result.clone());
                    added += 1;
                }
            }
        }
        if added > 0 {
            issues.push(Issue {
                table: String::new(),
                row: None,
                field: String::new(),
                severity: Severity::Info,
                message: format!(
                    "informe complementario {other_file} de la muestra {}: se agregan {added} lectura(s) a {}",
                    primary.sample_id, primary.file
                ),
                name: None,
                unit: None,
                suggestion: None,
            });
        }
        samples[index] = primary;
    }
    samples
}

pub fn build_tables(
    reports: &[Report],
    info: &ProjectInfo,
    schemas: &Schemas,
) -> (Tables, Vec<Issue>) {
    let mapping = Mapping::groundwater();
    let mut issues = crate::validate::validate_other_acts(&info.otros_actos);
    let mut punto = AnlaTable::new(&schemas.punto);
    let mut muestreo = AnlaTable::new(&schemas.muestreo);
    let mut param = AnlaTable::new(&schemas.param);
    let mut unmatched: BTreeMap<(String, String), Unmatched> = BTreeMap::new();

    let samples = merge_samples(reports, &mut issues);

    // Two different report names can fold into the same 20-character
    // ID_PUNTO_M: the second one gets a suffix instead of the first one's row.
    let mut point_ids: BTreeMap<String, String> = BTreeMap::new();
    let mut id_owner: BTreeMap<String, String> = BTreeMap::new();
    let mut punto_refs: BTreeMap<String, usize> = BTreeMap::new();
    for (reference, point) in &info.points {
        if !point.id_punto_m.is_empty() {
            id_owner
                .entry(point.id_punto_m.clone())
                .or_insert_with(|| reference.clone());
        }
    }

    for report in &samples {
        let at = |message: String, severity| Issue {
            table: String::new(),
            row: None,
            field: String::new(),
            severity,
            message: format!("{}: {message}", report.file),
            name: None,
            unit: None,
            suggestion: None,
        };
        if report.skipped_tables > 0 {
            issues.push(Issue {
                table: String::new(),
                row: None,
                field: String::new(),
                severity: Severity::Error,
                message: format!(
                    "{} tabla(s) de resultados sin columnas reconocidas en {}",
                    report.skipped_tables, report.file
                ),
                name: None,
                unit: None,
                suggestion: None,
            });
        }
        if report.identityless_tables > 0 {
            issues.push(Issue {
                table: String::new(),
                row: None,
                field: String::new(),
                severity: Severity::Error,
                message: format!(
                    "{} tabla(s) sin código de muestra en {}; sus filas no se atribuyen a otra muestra",
                    report.identityless_tables, report.file
                ),
                name: None,
                unit: None,
                suggestion: None,
            });
        }
        if !report.other_samples.is_empty() {
            issues.push(at(
                format!(
                    "el informe trae tablas de otra(s) muestra(s) ({}); sus resultados no se atribuyen a «{}»",
                    report.other_samples.join(", "),
                    report.sample_id
                ),
                Severity::Error,
            ));
        }
        if report.sample_id.is_empty() {
            issues.push(at(
                "el informe no trae «Código Muestra»; se omite".into(),
                Severity::Error,
            ));
            continue;
        }
        let point_info = info
            .points
            .get(&report.client_ref)
            .cloned()
            .unwrap_or_default();
        let name = if point_info.nombre.is_empty() {
            report.client_ref.clone()
        } else {
            point_info.nombre.clone()
        };
        let id = if !point_info.id_punto_m.is_empty() {
            let manual = point_info.id_punto_m.clone();
            if let Some(owner) = id_owner.get(&manual) {
                if owner != &report.client_ref {
                    issues.push(at(
                        format!(
                            "ID_PUNTO_M «{manual}» está asignado a «{owner}» y a «{}»",
                            report.client_ref
                        ),
                        Severity::Error,
                    ));
                }
            } else {
                id_owner.insert(manual.clone(), report.client_ref.clone());
            }
            point_ids.insert(report.client_ref.clone(), manual.clone());
            manual
        } else if let Some(id) = point_ids.get(&report.client_ref) {
            id.clone()
        } else {
            let base = point_id(&report.client_ref);
            let id = if id_owner.contains_key(&base) {
                unique_point_id(&base, &id_owner)
            } else {
                base.clone()
            };
            if let Some(owner) = id_owner.get(&base) {
                issues.push(at(
                    format!(
                        "ID_PUNTO_M «{base}» ya lo usa «{owner}»; para «{}» se usa «{id}»",
                        report.client_ref
                    ),
                    Severity::Pending,
                ));
            }
            point_ids.insert(report.client_ref.clone(), id.clone());
            id_owner.insert(id.clone(), report.client_ref.clone());
            id
        };
        if point_info.id_punto_m.is_empty() {
            issues.push(at(
                format!(
                    "ID_PUNTO_M «{id}» derivado del nombre «{}»; confírmalo",
                    report.client_ref
                ),
                Severity::Info,
            ));
        }

        let known = punto_refs.contains_key(&report.client_ref);
        if !known {
            let mut row = punto.blank_row();
            set(&punto, &mut row, "EXPEDIENTE", &info.expediente);
            set(&punto, &mut row, "OPERADOR", &info.operador);
            set(&punto, &mut row, "PROYECTO", &info.proyecto);
            let point_row = punto.rows.len() + 1;
            let acto = point_info.acto.trim();
            let legacy_act = !point_info.num_act_ad.trim().is_empty()
                || !point_info.fec_act_ad.trim().is_empty()
                || !point_info.art_act_ad.trim().is_empty();
            let mut referenced: Option<&Act> = None;
            let (num_act_ad, fec_act_ad, art_act_ad) = if !acto.is_empty() {
                match info
                    .otros_actos
                    .iter()
                    .find(|act| act.num_act_ad.trim() == acto)
                {
                    Some(act) => {
                        referenced = Some(act);
                        (
                            act.num_act_ad.as_str(),
                            act.fec_act_ad.as_str(),
                            act.art_act_ad.as_str(),
                        )
                    }
                    None => {
                        issues.push(Issue {
                            table: punto.schema.table.clone(),
                            row: Some(point_row),
                            field: "NUM_ACT_AD".into(),
                            severity: Severity::Error,
                            message: format!(
                                "el punto usa el acto «{acto}», que no está en la lista de actos"
                            ),
                            name: None,
                            unit: None,
                            suggestion: None,
                        });
                        ("", "", "")
                    }
                }
            } else if legacy_act {
                (
                    point_info.num_act_ad.as_str(),
                    point_info.fec_act_ad.as_str(),
                    point_info.art_act_ad.as_str(),
                )
            } else {
                (
                    info.num_act_ad.as_str(),
                    info.fec_act_ad.as_str(),
                    info.art_act_ad.as_str(),
                )
            };
            set(&punto, &mut row, "NUM_ACT_AD", num_act_ad);
            set(&punto, &mut row, "FEC_ACT_AD", fec_act_ad);
            set(&punto, &mut row, "ART_ACT_AD", art_act_ad);
            let vereda = if point_info.vereda.trim().is_empty() {
                &info.vereda
            } else {
                &point_info.vereda
            };
            set(&punto, &mut row, "VEREDA", vereda);
            if let Some(act) = referenced {
                for (field, value, label) in [
                    ("NUM_ACT_AD", act.num_act_ad.as_str(), "número"),
                    ("FEC_ACT_AD", act.fec_act_ad.as_str(), "fecha"),
                    ("ART_ACT_AD", act.art_act_ad.as_str(), "artículo"),
                ] {
                    if value.trim().is_empty() {
                        issues.push(Issue {
                            table: punto.schema.table.clone(),
                            row: Some(point_row),
                            field: field.into(),
                            severity: Severity::Pending,
                            message: format!("el acto «{acto}» no tiene {label}"),
                            name: None,
                            unit: None,
                            suggestion: None,
                        });
                    }
                }
            } else if acto.is_empty() && legacy_act {
                for (field, value, label) in [
                    ("NUM_ACT_AD", num_act_ad, "falta el número"),
                    ("FEC_ACT_AD", fec_act_ad, "falta la fecha"),
                    ("ART_ACT_AD", art_act_ad, "falta el artículo"),
                ] {
                    if value.trim().is_empty() {
                        issues.push(Issue {
                            table: punto.schema.table.clone(),
                            row: Some(point_row),
                            field: field.into(),
                            severity: Severity::Pending,
                            message: format!(
                                "el acto administrativo de este punto está incompleto: {label}"
                            ),
                            name: None,
                            unit: None,
                            suggestion: None,
                        });
                    }
                }
            }
            set(&punto, &mut row, "MUNICIPIO", &info.municipio);
            set(&punto, &mut row, "DEPTO", &info.depto);
            set(&punto, &mut row, "CAR", &info.car);
            set(&punto, &mut row, "NOMBRE", &name);
            set(&punto, &mut row, "ID_PUNTO_M", &id);
            set(&punto, &mut row, "TIPO_PUNTO", &info.tipo_punto);
            set(&punto, &mut row, "FC_MON_SUB", &info.fc_mon_sub);
            let related = if point_info.id_relacio.trim().is_empty() {
                &id
            } else {
                &point_info.id_relacio
            };
            set(&punto, &mut row, "ID_RELACIO", related);
            set(&punto, &mut row, "COTA", &point_info.cota);
            set(&punto, &mut row, "COOR_ESTE", &point_info.coor_este);
            set(&punto, &mut row, "COOR_NORTE", &point_info.coor_norte);
            punto.rows.push(row);
            punto_refs.insert(report.client_ref.clone(), punto.rows.len() - 1);
        }

        let h = &report.header;
        let mut row = muestreo.blank_row();
        set(&muestreo, &mut row, "EXPEDIENTE", &info.expediente);
        set(&muestreo, &mut row, "ID_PUNTO_M", &id);
        set(&muestreo, &mut row, "LABORAT", &info.laborat);
        set(&muestreo, &mut row, "COD_LAB", &info.cod_lab);
        set(&muestreo, &mut row, "ID_MUESTRA", &report.sample_id);
        let taken = match (h.sample_date.is_empty(), h.sample_time.is_empty()) {
            (true, _) => String::new(),
            (false, true) => h.sample_date.clone(),
            (false, false) => format!("{} {}", h.sample_date, h.sample_time),
        };
        set(&muestreo, &mut row, "FEC_TOM", taken);
        set(&muestreo, &mut row, "FEC_ANALIS", &h.analysis_start);
        set(&muestreo, &mut row, "T_MUEST", &info.t_muest);
        muestreo.rows.push(row);

        let mut seen: BTreeMap<String, String> = BTreeMap::new();
        // Parameter rows of this sample: (code, OT_PARAM) -> (row index, converted, name).
        let mut written: BTreeMap<(String, String), (usize, bool, String)> = BTreeMap::new();
        for result in &report.results {
            let key = format!("{}|{}", parameter_key(&result.name), unit_key(&result.unit));
            if let Some(first) = seen.get(&key) {
                issues.push(at(
                    format!(
                        "«{}» y «{}» son la misma lectura en la muestra; se conserva la primera",
                        first, result.name
                    ),
                    Severity::Info,
                ));
                continue;
            }
            seen.insert(key.clone(), result.name.clone());
            let mapped = mapping.map_with_aliases(&result.name, &result.unit, &info.param_aliases);
            if mapped.unmapped {
                let name = result.name.trim().to_string();
                let unit = result.unit.trim().to_string();
                let entry = unmatched
                    .entry((name.clone(), unit.clone()))
                    .or_insert_with(|| Unmatched {
                        name,
                        unit,
                        unit_mismatch: mapped.unit_mismatch,
                        expected_unit: mapped.expected_unit.clone(),
                        suggestion: mapped.suggestion.clone(),
                        rows: 0,
                    });
                entry.rows += 1;
            }
            let (condition, raw) = split_condition(&result.value);
            let mut value = String::new();
            let mut detection_limit = String::new();
            match number(raw) {
                Some(x) => {
                    value = match mapped.factor {
                        Some(f) => {
                            issues.push(at(
                                format!(
                                    "«{}» ({}): {} ×{f} ({})",
                                    result.name, result.unit, result.value, mapped.note
                                ),
                                Severity::Info,
                            ));
                            significant(x * f)
                        }
                        None => x.to_string(),
                    };
                    if !condition.is_empty() {
                        detection_limit = value.clone();
                    }
                }
                None => {
                    let not_detected =
                        matches!(fold(raw).as_str(), "ND" | "N.D." | "N.D" | "NO DETECTADO");
                    if not_detected && mapped.code == CARBONATE_CODE {
                        issues.push(at(
                            format!(
                                "«{}»: no detectado (ND); la fila no se incluye",
                                result.name
                            ),
                            Severity::Info,
                        ));
                        seen.remove(&key);
                        continue;
                    }
                    issues.push(at(
                        if not_detected {
                            format!("«{}»: no detectado (ND) y el informe no trae el límite; queda vacío", result.name)
                        } else {
                            format!("«{}»: el resultado «{}» no es un número; queda vacío", result.name, result.value)
                        },
                        if not_detected { Severity::Pending } else { Severity::Error },
                    ));
                }
            }
            let mut out = param.blank_row();
            set(&param, &mut out, "EXPEDIENTE", &info.expediente);
            set(&param, &mut out, "ID_MUESTRA", &report.sample_id);
            set(&param, &mut out, "PARAMETRO", mapped.code.to_string());
            set(
                &param,
                &mut out,
                "OT_PARAM",
                if mapped.code == 1081 {
                    mapped.ot_param.as_str()
                } else {
                    ""
                },
            );
            set(&param, &mut out, "COND_DETEC", condition);
            set(&param, &mut out, "VALOR_MED", value);
            set(&param, &mut out, "LIM_DETECC", detection_limit);
            let method_limit = schemas
                .param
                .fields
                .iter()
                .find(|f| f.name == "MET_DETERM")
                .and_then(|f| f.size)
                .unwrap_or(50) as usize;
            let technique = result.method.trim();
            let reference = result.reference.trim();
            let method = if technique.is_empty() && !reference.is_empty() {
                issues.push(at(
                    format!(
                        "«{}»: el informe no trae técnica; se usa el método de referencia",
                        result.name
                    ),
                    Severity::Info,
                ));
                reference
            } else if technique.chars().count() > method_limit && !reference.is_empty() {
                issues.push(at(
                    format!("«{}»: la técnica supera los {method_limit} caracteres; se usa el método de referencia", result.name),
                    Severity::Info,
                ));
                reference
            } else {
                technique
            };
            if method.chars().count() > method_limit {
                issues.push(at(
                    format!(
                        "«{}»: el método «{method}» supera los {method_limit} caracteres",
                        result.name
                    ),
                    Severity::Error,
                ));
            }
            set(&param, &mut out, "MET_DETERM", method);
            let key = (
                param.get(&out, "PARAMETRO").to_string(),
                param.get(&out, "OT_PARAM").to_string(),
            );
            let converted = mapped.factor.is_some();
            match written.get(&key).map(|(i, c, n)| (*i, *c, n.clone())) {
                // The same analyte reported twice (e.g. ammonia calculated from
                // the ammoniacal nitrogen): keep the one that was not converted.
                Some((index, was_converted, _)) if was_converted != converted => {
                    issues.push(at(
                        format!("«{}»: ya hay una lectura de {} en la muestra; se conserva la que no se convirtió", result.name, key.0),
                        Severity::Info,
                    ));
                    if was_converted {
                        param.rows[index] = out;
                        written.insert(key, (index, false, result.name.clone()));
                    }
                }
                // Two different parameters under the same code and OT_PARAM:
                // keep both rows and stop the export until they are fixed.
                Some((_, _, first)) => {
                    issues.push(at(
                        format!(
                            "«{}» y «{}» dan el mismo parámetro {} y el mismo OT_PARAM «{}» en la muestra; revisa el mapeo",
                            first, result.name, key.0, key.1
                        ),
                        Severity::Error,
                    ));
                    written.insert(key, (param.rows.len(), converted, result.name.clone()));
                    param.rows.push(out);
                }
                None => {
                    written.insert(key, (param.rows.len(), converted, result.name.clone()));
                    param.rows.push(out);
                }
            }
        }
    }
    for info in unmatched.into_values() {
        let message = if info.unit_mismatch {
            let expected = info.expected_unit.as_deref().unwrap_or("");
            format!(
                "«{}» ({}): la unidad «{}» no coincide con la de la regla ({}); se exporta como «Otro» ({} fila(s))",
                info.name, info.unit, info.unit, expected, info.rows
            )
        } else {
            format!(
                "«{}» ({}) no tiene código; se exporta como «Otro» ({} fila(s))",
                info.name, info.unit, info.rows
            )
        };
        issues.push(Issue {
            table: param.schema.table.clone(),
            row: None,
            field: "PARAMETRO".into(),
            severity: Severity::Pending,
            message,
            name: Some(info.name),
            unit: Some(info.unit),
            suggestion: info.suggestion,
        });
    }
    let mut point_rows = vec![String::new(); punto.rows.len()];
    for (reference, &row) in &punto_refs {
        point_rows[row] = reference.clone();
    }
    let points = punto_refs.into_keys().collect();
    (
        Tables {
            punto,
            muestreo,
            param,
            points,
            point_rows,
        },
        issues,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::validate::validate;

    fn row(name: &str, unit: &str, value: &str) -> ResultRow {
        ResultRow {
            name: name.into(),
            unit: unit.into(),
            method: "Fotométria".into(),
            reference: String::new(),
            value: value.into(),
        }
    }

    fn report(value: &str) -> Report {
        Report {
            file: "a.pdf".into(),
            client_ref: "Pozo 1 Sitio".into(),
            sample_id: "100".into(),
            header: ReportHeader {
                sample_date: "2026-03-09".into(),
                sample_time: "08:45".into(),
                analysis_start: "2026-03-10".into(),
                ..Default::default()
            },
            results: vec![
                row("NITRATO", "mg N-NO3/L", value),
                row("FLUORURO", "mg F-/L", "0,5"),
            ],
            skipped_tables: 0,
            identityless_tables: 0,
            other_samples: Vec::new(),
        }
    }

    fn anonymous_table(sample: Option<&str>, header: &[&str], rows: &[&[&str]]) -> Table {
        let mut table = result_table(sample.unwrap_or(""), header, rows);
        if sample.is_none() {
            table.metadata.retain(|(k, _)| k != "Código Muestra");
        }
        table
    }

    fn result_table(sample: &str, header: &[&str], rows: &[&[&str]]) -> Table {
        Table {
            source: "a.pdf".into(),
            page: 1,
            pages_end: 1,
            header: header.iter().map(|h| h.to_string()).collect(),
            rows: rows
                .iter()
                .map(|r| r.iter().map(|c| c.to_string()).collect())
                .collect(),
            metadata: vec![
                ("Referencia Cliente".into(), "Pozo 1".into()),
                ("Código Muestra".into(), sample.into()),
            ],
            is_result: true,
            title: String::new(),
        }
    }

    #[test]
    fn builds_the_three_tables_and_converts() {
        let schemas = Schemas::embedded();
        let (tables, _) = build_tables(&[report("<0,61")], &ProjectInfo::default(), &schemas);
        assert_eq!(tables.punto.rows.len(), 1);
        assert_eq!(
            tables.punto.get(&tables.punto.rows[0], "ID_PUNTO_M"),
            "POZO_1_SITIO"
        );
        let sample = &tables.muestreo.rows[0];
        assert_eq!(tables.muestreo.get(sample, "FEC_TOM"), "2026-03-09 08:45");
        let nitrate = &tables.param.rows[0];
        assert_eq!(tables.param.get(nitrate, "PARAMETRO"), "1050");
        assert_eq!(tables.param.get(nitrate, "COND_DETEC"), "<");
        assert_eq!(tables.param.get(nitrate, "VALOR_MED"), "2.70035");
        assert_eq!(tables.param.get(nitrate, "LIM_DETECC"), "2.70035");
        let other = &tables.param.rows[1];
        assert_eq!(tables.param.get(other, "PARAMETRO"), "1081");
        assert_eq!(tables.param.get(other, "OT_PARAM"), "Fluoruro, mg F-/L");
        assert_eq!(tables.param.get(other, "LIM_DETECC"), "");
    }

    #[test]
    fn a_plain_result_leaves_the_detection_limit_empty() {
        let schemas = Schemas::embedded();
        let (tables, _) = build_tables(&[report("0,61")], &ProjectInfo::default(), &schemas);
        let nitrate = &tables.param.rows[0];
        assert_eq!(tables.param.get(nitrate, "COND_DETEC"), "");
        assert_eq!(tables.param.get(nitrate, "VALOR_MED"), "2.70035");
        assert_eq!(tables.param.get(nitrate, "LIM_DETECC"), "");
    }

    #[test]
    fn nd_leaves_value_and_limit_empty_and_the_pending_count_follows() {
        let schemas = Schemas::embedded();
        let mut r = report("ND");
        r.results.push(row("SULFATOS", "mg/L", "<0,3"));
        let (tables, issues) = build_tables(&[r], &ProjectInfo::default(), &schemas);
        assert_eq!(tables.param.rows.len(), 3);
        assert_eq!(tables.param.get(&tables.param.rows[0], "VALOR_MED"), "");
        assert_eq!(tables.param.get(&tables.param.rows[0], "LIM_DETECC"), "");
        assert_eq!(tables.param.get(&tables.param.rows[2], "LIM_DETECC"), "0.3");
        assert!(issues
            .iter()
            .any(|i| i.severity == Severity::Pending && i.message.contains("no detectado (ND)")));
        let pending = validate(&tables, &schemas);
        assert!(
            !pending.iter().any(|i| i.field == "LIM_DETECC"),
            "{pending:?}"
        );
        assert!(
            pending.iter().any(|i| i.severity == Severity::Pending
                && i.field == "VALOR_MED"
                && i.message.contains("1 fila(s)")),
            "{pending:?}"
        );
    }

    #[test]
    fn carbonates_not_detected_leave_no_row_but_a_number_is_kept() {
        let schemas = Schemas::embedded();
        let mut r = report("0,61");
        r.results.push(row("CARBONATOS", "mg CaCO3/L", "ND"));
        let (tables, issues) = build_tables(&[r], &ProjectInfo::default(), &schemas);
        assert!(!tables
            .param
            .rows
            .iter()
            .any(|r| tables.param.get(r, "PARAMETRO") == "1012"));
        assert!(issues
            .iter()
            .any(|i| i.severity == Severity::Info && i.message.contains("la fila no se incluye")));
        let mut r = report("0,61");
        r.results.push(row("CARBONATOS", "mg CaCO3/L", "10"));
        let (tables, _) = build_tables(&[r], &ProjectInfo::default(), &schemas);
        assert!(tables
            .param
            .rows
            .iter()
            .any(|r| tables.param.get(r, "PARAMETRO") == "1012"));
    }

    #[test]
    fn the_related_id_defaults_to_the_point_id() {
        let schemas = Schemas::embedded();
        let mut info = ProjectInfo::default();
        let point = PointInfo {
            id_punto_m: "P1".into(),
            ..Default::default()
        };
        info.points.insert(report("0,61").client_ref, point.clone());
        let related = |info: &ProjectInfo| {
            let (tables, _) = build_tables(&[report("0,61")], info, &schemas);
            tables
                .punto
                .get(&tables.punto.rows[0], "ID_RELACIO")
                .to_string()
        };
        assert_eq!(related(&info), "P1");
        info.points.insert(
            report("0,61").client_ref,
            PointInfo {
                id_relacio: "H7".into(),
                ..point
            },
        );
        assert_eq!(related(&info), "H7");
    }

    #[test]
    fn a_carbonate_number_is_kept_next_to_a_not_detected_one() {
        for values in [["ND", "10"], ["10", "ND"]] {
            let mut r = report("0,61");
            for value in values {
                r.results.push(row("CARBONATOS", "mg CaCO3/L", value));
            }
            let (tables, _) = build_tables(&[r], &ProjectInfo::default(), &Schemas::embedded());
            let rows = tables
                .param
                .rows
                .iter()
                .filter(|r| tables.param.get(r, "PARAMETRO") == "1012")
                .count();
            assert_eq!(rows, 1, "{values:?}");
        }
    }

    #[test]
    fn a_value_without_conversion_keeps_every_digit() {
        let mut r = report("0,61");
        r.results.push(row("SODIO TOTAL", "mg Na/L", "3731,758"));
        let (tables, _) = build_tables(&[r], &ProjectInfo::default(), &Schemas::embedded());
        assert!(tables
            .param
            .rows
            .iter()
            .any(|r| tables.param.get(r, "VALOR_MED") == "3731.758"));
    }

    #[test]
    fn vereda_and_levels_may_stay_empty() {
        let schemas = Schemas::embedded();
        let (tables, _) = build_tables(&[report("0,61")], &ProjectInfo::default(), &schemas);
        let pending = validate(&tables, &schemas);
        for field in [
            "VEREDA",
            "NIV_ESTAT",
            "NIV_DINAM",
            "MET_ME_NIV",
            "ERRO_ANALI",
        ] {
            assert!(!pending.iter().any(|i| i.field == field), "{field}");
        }
        assert!(pending.iter().any(|i| i.field == "MUNICIPIO"));
    }

    #[test]
    fn unreadable_result_is_an_error_and_stays_empty() {
        let schemas = Schemas::embedded();
        let (tables, issues) =
            build_tables(&[report("Ausencia")], &ProjectInfo::default(), &schemas);
        assert_eq!(tables.param.get(&tables.param.rows[0], "VALOR_MED"), "");
        assert!(issues.iter().any(|i| i.severity == Severity::Error));
    }

    #[test]
    fn two_spellings_of_the_same_reading_give_one_parameter() {
        let schemas = Schemas::embedded();
        let mut r = report("7,2");
        r.results = vec![
            row("**pH", "Unidades pH", "7,2"),
            row("pH", "Unidades pH ", "7,3"),
        ];
        let (tables, issues) = build_tables(&[r], &ProjectInfo::default(), &schemas);
        assert_eq!(tables.param.rows.len(), 1);
        assert_eq!(tables.param.get(&tables.param.rows[0], "PARAMETRO"), "1077");
        assert_eq!(tables.param.get(&tables.param.rows[0], "VALOR_MED"), "7.2");
        assert!(issues.iter().any(|i| i.severity == Severity::Info
            && i.message.contains("**pH")
            && i.message.contains("se conserva la primera")));
        assert!(!validate(&tables, &schemas)
            .iter()
            .any(|i| i.message.contains("parámetro repetido")));
    }

    #[test]
    fn long_names_that_collide_on_ot_param_keep_both_rows() {
        let schemas = Schemas::embedded();
        let base = "PARAMETRO SIN REGLA DE MAPEO CON UN NOMBRE LARGO";
        let mut r = report("10");
        r.results = vec![
            row(&format!("{base} UNO"), "x/L", "10"),
            row(&format!("{base} DOS"), "x/L", "20"),
        ];
        let (tables, issues) = build_tables(&[r], &ProjectInfo::default(), &schemas);
        assert_eq!(tables.param.rows.len(), 2);
        let values: Vec<&str> = tables
            .param
            .rows
            .iter()
            .map(|r| tables.param.get(r, "VALOR_MED"))
            .collect();
        assert_eq!(values, ["10", "20"]);
        let labels: Vec<&str> = tables
            .param
            .rows
            .iter()
            .map(|r| tables.param.get(r, "OT_PARAM"))
            .collect();
        assert_eq!(labels[0], labels[1]);
        assert!(labels[0].ends_with(", x/L"), "{}", labels[0]);
        assert!(issues
            .iter()
            .any(|i| i.severity == Severity::Error && i.message.contains("el mismo OT_PARAM")));
        assert!(validate(&tables, &schemas)
            .iter()
            .any(|i| i.severity == Severity::Error && i.message.contains("parámetro repetido")));
    }

    #[test]
    fn ammonia_is_other_and_does_not_collide_with_ammoniacal_nitrogen() {
        let schemas = Schemas::embedded();
        let mut r = report("10");
        r.results = vec![
            row("AMONIACO", "mg NH3/L", "11,0"),
            row("NITROGENO AMONIACAL", "mg N-NH3/L", "9,0"),
        ];
        let (tables, issues) = build_tables(&[r], &ProjectInfo::default(), &schemas);
        assert_eq!(tables.param.rows.len(), 2);
        let codes: Vec<&str> = tables
            .param
            .rows
            .iter()
            .map(|r| tables.param.get(r, "PARAMETRO"))
            .collect();
        assert_eq!(codes, ["1081", "1052"]);
        let ammonia = &tables.param.rows[0];
        assert_eq!(tables.param.get(ammonia, "OT_PARAM"), "Amoníaco, mg NH3/L");
        assert_eq!(tables.param.get(ammonia, "VALOR_MED"), "11");
        assert_eq!(tables.param.get(&tables.param.rows[1], "VALOR_MED"), "9");
        assert!(!issues
            .iter()
            .any(|i| i.message.contains("ya hay una lectura")));
    }

    #[test]
    fn reactive_phosphorus_keeps_the_code_of_orthophosphates() {
        let schemas = Schemas::embedded();
        let mut r = report("0,5");
        r.results = vec![row(
            "FOSFORO REACTIVO TOTAL(Leido como ortofosfato)",
            "mg P_PO4/L",
            "0,5",
        )];
        let (tables, issues) = build_tables(&[r], &ProjectInfo::default(), &schemas);
        let row = &tables.param.rows[0];
        assert_eq!(tables.param.get(row, "PARAMETRO"), "1058");
        assert_eq!(tables.param.get(row, "OT_PARAM"), "");
        assert_eq!(tables.param.get(row, "VALOR_MED"), "0.5");
        assert!(!issues.iter().any(|i| i.message.contains("va como Otro")));
    }

    #[test]
    fn long_names_with_the_same_prefix_keep_their_own_point() {
        let schemas = Schemas::embedded();
        let refs = [
            "Pozo La Esperanza Sector Norte A",
            "Pozo La Esperanza Sector Norte B",
        ];
        let mut info = ProjectInfo::default();
        for (i, reference) in refs.iter().enumerate() {
            info.points.insert(
                reference.to_string(),
                PointInfo {
                    cota: (100 + i).to_string(),
                    ..Default::default()
                },
            );
        }
        let reports: Vec<Report> = refs
            .iter()
            .enumerate()
            .map(|(i, reference)| {
                let mut r = report("10");
                r.client_ref = reference.to_string();
                r.sample_id = (200 + i).to_string();
                r
            })
            .collect();
        let (tables, issues) = build_tables(&reports, &info, &schemas);
        assert_eq!(tables.punto.rows.len(), 2);
        let ids: Vec<&str> = tables
            .punto
            .rows
            .iter()
            .map(|r| tables.punto.get(r, "ID_PUNTO_M"))
            .collect();
        assert_ne!(ids[0], ids[1]);
        assert!(ids[1].ends_with("_2"), "{ids:?}");
        let cotas: Vec<&str> = tables
            .punto
            .rows
            .iter()
            .map(|r| tables.punto.get(r, "COTA"))
            .collect();
        assert_eq!(cotas, ["100", "101"]);
        assert!(issues
            .iter()
            .any(|i| i.severity == Severity::Pending && i.message.contains("ya lo usa")));
    }

    #[test]
    fn a_result_table_without_columns_is_reported() {
        let tables = vec![
            result_table(
                "100",
                &["DESCRIPCION", "UNIDAD", "RESULTADO"],
                &[&["SULFATOS", "mg/L", "10"]],
            ),
            result_table("100", &["OTRA", "COSA"], &[&["x", "y"]]),
        ];
        let report = collect_results("a.pdf".into(), ReportHeader::default(), &tables);
        assert_eq!(report.skipped_tables, 1);
        assert_eq!(report.results.len(), 1);
        let (_, issues) = build_tables(&[report], &ProjectInfo::default(), &Schemas::embedded());
        assert!(issues.iter().any(|i| i.severity == Severity::Error
            && i.message
                .contains("1 tabla(s) de resultados sin columnas reconocidas en a.pdf")));
    }

    #[test]
    fn results_of_another_sample_are_not_attributed_to_the_first() {
        let tables = vec![
            result_table(
                "100",
                &["DESCRIPCION", "UNIDAD", "RESULTADO"],
                &[&["SULFATOS", "mg/L", "10"]],
            ),
            result_table(
                "200",
                &["DESCRIPCION", "UNIDAD", "RESULTADO"],
                &[&["SULFATOS", "mg/L", "20"]],
            ),
        ];
        let report = collect_results("a.pdf".into(), ReportHeader::default(), &tables);
        assert_eq!(report.other_samples, ["200"]);
        assert_eq!(report.results.len(), 1);
        let (_, issues) = build_tables(&[report], &ProjectInfo::default(), &Schemas::embedded());
        assert!(issues
            .iter()
            .any(|i| i.severity == Severity::Error && i.message.contains("(200)")));
    }

    #[test]
    fn a_supplementary_report_adds_another_unit_of_the_same_parameter() {
        let schemas = Schemas::embedded();
        let mut main = report("7,2");
        main.results = vec![row("**pH", "Unidades pH", "7,2")];
        let mut extra = report("7,2");
        extra.file = "b.pdf".into();
        extra.header.sample_date = String::new();
        extra.results = vec![row("pH", "Unidades pH", "7,2"), row("**pH", "meq/L", "1")];
        let (tables, issues) = build_tables(&[main, extra], &ProjectInfo::default(), &schemas);
        assert_eq!(tables.muestreo.rows.len(), 1);
        let names: Vec<&str> = tables
            .param
            .rows
            .iter()
            .map(|r| tables.param.get(r, "PARAMETRO"))
            .collect();
        assert_eq!(names, ["1077", "1081"], "{names:?}");
        assert!(issues.iter().any(
            |i| i.severity == Severity::Info && i.message.contains("no coincide con la unidad")
        ));
        assert!(!issues.iter().any(|i| i.severity == Severity::Error));
    }

    #[test]
    fn a_supplementary_reading_with_the_same_value_is_only_reported() {
        let schemas = Schemas::embedded();
        let mut main = report("7,2");
        main.results = vec![row("**pH", "Unidades pH", "7,2")];
        let mut extra = report("7.20");
        extra.file = "b.pdf".into();
        extra.header.sample_date = String::new();
        extra.results = vec![row("pH", "Unidades pH", "7.20")];
        let (tables, issues) = build_tables(&[main, extra], &ProjectInfo::default(), &schemas);
        assert_eq!(tables.param.rows.len(), 1);
        assert!(issues
            .iter()
            .any(|i| i.severity == Severity::Info && i.message.contains("repite la lectura")));
        assert!(!issues.iter().any(|i| i.severity == Severity::Error));
    }

    #[test]
    fn a_supplementary_reading_with_another_value_is_an_error() {
        let schemas = Schemas::embedded();
        let mut main = report("7,2");
        main.results = vec![row("**pH", "Unidades pH", "7,2")];
        let mut extra = report("7,4");
        extra.file = "b.pdf".into();
        extra.header.sample_date = String::new();
        extra.results = vec![row("pH", "Unidades pH", "7,4")];
        let (tables, issues) = build_tables(&[main, extra], &ProjectInfo::default(), &schemas);
        assert_eq!(tables.param.rows.len(), 1);
        assert!(issues.iter().any(|i| i.severity == Severity::Error
            && i.message
                .contains("lecturas distintas de «pH» en la muestra 100")));
    }

    #[test]
    fn a_supplementary_report_keeps_its_skipped_tables_and_other_samples() {
        let schemas = Schemas::embedded();
        let mut main = report("7,2");
        main.results = vec![row("**pH", "Unidades pH", "7,2")];
        let mut extra = report("7,2");
        extra.file = "b.pdf".into();
        extra.header.sample_date = String::new();
        extra.skipped_tables = 1;
        extra.other_samples = vec!["999".into()];
        extra.results = vec![row("pH", "Unidades pH", "7,2")];
        let (tables, issues) = build_tables(&[main, extra], &ProjectInfo::default(), &schemas);
        assert_eq!(tables.muestreo.rows.len(), 1);
        assert!(issues.iter().any(|i| i.severity == Severity::Error
            && i.message
                .contains("1 tabla(s) de resultados sin columnas reconocidas en a.pdf")));
        assert!(issues
            .iter()
            .any(|i| i.severity == Severity::Error && i.message.contains("(999)")));
    }

    #[test]
    fn one_sample_code_in_two_points_is_not_merged() {
        let schemas = Schemas::embedded();
        let mut first = report("10");
        first.client_ref = "Pozo 1".into();
        let mut second = report("20");
        second.file = "b.pdf".into();
        second.client_ref = "Pozo 2".into();
        second.header.sample_date = "2026-03-10".into();
        let (tables, issues) = build_tables(&[first, second], &ProjectInfo::default(), &schemas);
        assert_eq!(tables.muestreo.rows.len(), 2);
        assert_eq!(tables.punto.rows.len(), 2);
        assert!(issues.iter().any(|i| i.severity == Severity::Error
            && i.message
                .contains("código de muestra repetido en puntos distintos")));
    }

    #[test]
    fn one_sample_code_in_two_points_is_not_merged_without_a_date() {
        let schemas = Schemas::embedded();
        let mut first = report("10");
        first.client_ref = "Pozo 1".into();
        let mut second = report("20");
        second.file = "b.pdf".into();
        second.client_ref = "Pozo 2".into();
        second.header.sample_date = String::new();
        let (tables, issues) = build_tables(&[first, second], &ProjectInfo::default(), &schemas);
        assert_eq!(tables.muestreo.rows.len(), 2);
        assert_eq!(tables.punto.rows.len(), 2);
        assert!(issues.iter().any(|i| i.severity == Severity::Error
            && i.message
                .contains("código de muestra repetido en puntos distintos")));
    }

    #[test]
    fn one_sample_code_with_two_sampling_dates_is_an_error() {
        let schemas = Schemas::embedded();
        let first = report("10");
        let mut second = report("20");
        second.file = "b.pdf".into();
        second.header.sample_date = "2026-03-10".into();
        let (tables, issues) = build_tables(&[first, second], &ProjectInfo::default(), &schemas);
        assert_eq!(tables.muestreo.rows.len(), 2);
        assert!(
            issues
                .iter()
                .any(|i| i.severity == Severity::Error
                    && i.message.contains("dos fechas de muestreo"))
        );
    }

    #[test]
    fn the_subcontracted_name_is_the_site_then_the_point() {
        assert!(same_point("Pozo 3", "Sitio de Prueba Pozo 3"));
        assert!(same_point("Pozo 13", "Sitio de Prueba Pozo 13"));
        assert!(!same_point("Pozo 1", "Pozo 11"));
        assert!(!same_point("Pozo 1", "Pozo 1 Norte"));
        assert!(!same_point("Pozo 2", "Pozo 3"));
    }

    #[test]
    fn the_subcontracted_report_of_the_same_point_is_merged() {
        let schemas = Schemas::embedded();
        let mut main = report("10");
        main.client_ref = "Pozo 3".into();
        let mut extra = report("20");
        extra.file = "R 1.pdf".into();
        extra.client_ref = "Sitio de Prueba Pozo 3".into();
        extra.header.sample_date = String::new();
        extra.results = vec![row("MOLIBDENO TOTAL", "mg Mo/L", "0,02")];
        let (tables, issues) = build_tables(&[main, extra], &ProjectInfo::default(), &schemas);
        assert_eq!(tables.muestreo.rows.len(), 1);
        assert_eq!(tables.punto.rows.len(), 1);
        assert_eq!(tables.points, vec!["Pozo 3".to_string()]);
        assert!(issues
            .iter()
            .any(|i| i.severity == Severity::Info && i.message.contains("informe complementario")));
        assert!(!issues.iter().any(|i| i.severity == Severity::Error));
    }

    #[test]
    fn point_rows_follow_the_point_rows_and_include_merged_reports_once() {
        let schemas = Schemas::embedded();
        let mut first = report("10");
        first.client_ref = "Pozo 1".into();
        first.sample_id = "100".into();
        let mut second = report("20");
        second.file = "b.pdf".into();
        second.client_ref = "Pozo 2".into();
        second.sample_id = "200".into();
        second.header.sample_date = "2026-03-10".into();
        let mut extra = report("30");
        extra.file = "c.pdf".into();
        extra.client_ref = "Sitio de Prueba Pozo 1".into();
        extra.sample_id = "100".into();
        extra.header.sample_date = String::new();
        extra.results = vec![row("MOLIBDENO TOTAL", "mg Mo/L", "0,02")];
        let (tables, issues) =
            build_tables(&[first, second, extra], &ProjectInfo::default(), &schemas);
        assert_eq!(tables.punto.rows.len(), 2);
        assert_eq!(tables.point_rows.len(), tables.punto.rows.len());
        assert_eq!(tables.point_rows, ["Pozo 1", "Pozo 2"]);
        for (row, point) in tables.punto.rows.iter().zip(&tables.point_rows) {
            assert_eq!(tables.punto.get(row, "NOMBRE"), point);
        }
        assert!(issues
            .iter()
            .any(|i| i.severity == Severity::Info && i.message.contains("informe complementario")));
        assert!(!issues.iter().any(|i| i.severity == Severity::Error));
    }

    #[test]
    fn the_same_point_with_two_sampling_dates_is_an_error() {
        let schemas = Schemas::embedded();
        let mut main = report("10");
        main.client_ref = "Pozo 3".into();
        let mut extra = report("20");
        extra.file = "R 1.pdf".into();
        extra.client_ref = "Sitio de Prueba Pozo 3".into();
        extra.header.sample_date = "2026-03-10".into();
        let (tables, issues) = build_tables(&[main, extra], &ProjectInfo::default(), &schemas);
        assert_eq!(tables.muestreo.rows.len(), 2);
        assert!(
            issues
                .iter()
                .any(|i| i.severity == Severity::Error
                    && i.message.contains("dos fechas de muestreo"))
        );
    }

    #[test]
    fn two_points_with_the_same_manual_id_are_an_error() {
        let schemas = Schemas::embedded();
        let mut info = ProjectInfo::default();
        for reference in ["Pozo 1", "Pozo 2"] {
            info.points.insert(
                reference.to_string(),
                PointInfo {
                    id_punto_m: "P1".into(),
                    ..Default::default()
                },
            );
        }
        let mut first = report("10");
        first.client_ref = "Pozo 1".into();
        let mut second = report("20");
        second.client_ref = "Pozo 2".into();
        let (tables, issues) = build_tables(&[first, second], &info, &schemas);
        assert_eq!(tables.punto.rows.len(), 2);
        let ids: Vec<&str> = tables
            .punto
            .rows
            .iter()
            .map(|r| tables.punto.get(r, "ID_PUNTO_M"))
            .collect();
        assert_eq!(ids, ["P1", "P1"]);
        assert!(issues.iter().any(|i| i.severity == Severity::Error
            && i.message.contains("ID_PUNTO_M «P1» está asignado")));
        assert!(validate(&tables, &schemas)
            .iter()
            .any(|i| i.severity == Severity::Error && i.message.contains("ID_PUNTO_M repetido")));
    }

    #[test]
    fn rows_of_a_table_without_sample_code_are_not_given_to_a_later_one() {
        let tables = vec![
            anonymous_table(
                None,
                &["DESCRIPCION", "UNIDAD", "RESULTADO"],
                &[&["SULFATOS", "mg/L", "10"]],
            ),
            result_table(
                "200",
                &["DESCRIPCION", "UNIDAD", "RESULTADO"],
                &[&["CLORUROS", "mg Cl/L", "20"]],
            ),
        ];
        let report = collect_results("a.pdf".into(), ReportHeader::default(), &tables);
        assert_eq!(report.sample_id, "200");
        assert_eq!(report.identityless_tables, 1);
        assert_eq!(report.results.len(), 1);
        assert_eq!(report.results[0].name, "CLORUROS");
        let (_tables, issues) =
            build_tables(&[report], &ProjectInfo::default(), &Schemas::embedded());
        assert!(issues.iter().any(|i| i.severity == Severity::Error
            && i.message.contains("tabla(s) sin código de muestra")));
    }

    #[test]
    fn a_table_without_sample_code_after_the_identity_keeps_its_rows() {
        let tables = vec![
            result_table(
                "100",
                &["DESCRIPCION", "UNIDAD", "RESULTADO"],
                &[&["SULFATOS", "mg/L", "10"]],
            ),
            anonymous_table(
                None,
                &["DESCRIPCION", "UNIDAD", "RESULTADO"],
                &[&["CLORUROS", "mg Cl/L", "20"]],
            ),
        ];
        let report = collect_results("a.pdf".into(), ReportHeader::default(), &tables);
        assert_eq!(report.identityless_tables, 0);
        let names: Vec<&str> = report.results.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["SULFATOS", "CLORUROS"]);
    }

    #[test]
    fn a_word_cut_by_the_end_of_the_line_is_rejoined_in_the_tables() {
        let tables = vec![result_table(
            "100",
            &["DESCRIPCION", "UNIDAD", "RESULTADO", "METODO ANALITICO"],
            &[&[
                "PARÁMETRO CORTADO ó ptica",
                "x/L",
                "10",
                "Espectroscopía de Emisión ó ptica",
            ]],
        )];
        let report = collect_results("a.pdf".into(), ReportHeader::default(), &tables);
        let (tables, _) = build_tables(&[report], &ProjectInfo::default(), &Schemas::embedded());
        let row = &tables.param.rows[0];
        assert_eq!(
            tables.param.get(row, "MET_DETERM"),
            "Espectroscopía de Emisión óptica"
        );
        assert_eq!(
            tables.param.get(row, "OT_PARAM"),
            "PARÁMETRO CORTADO óptica, x/L"
        );
    }

    #[test]
    fn a_value_of_only_whitespace_counts_as_empty() {
        let schemas = Schemas::embedded();
        let mut info = ProjectInfo {
            laborat: "   ".into(),
            t_muest: "\t ".into(),
            ..Default::default()
        };
        info.points.insert(
            "Pozo 1 Sitio".into(),
            PointInfo {
                cota: "  ".into(),
                ..Default::default()
            },
        );
        let (tables, _) = build_tables(&[report("7,2")], &info, &schemas);
        assert_eq!(tables.muestreo.get(&tables.muestreo.rows[0], "LABORAT"), "");
        assert_eq!(tables.muestreo.get(&tables.muestreo.rows[0], "T_MUEST"), "");
        assert_eq!(tables.punto.get(&tables.punto.rows[0], "COTA"), "");
        let pending = validate(&tables, &schemas);
        assert!(
            pending.iter().any(|i| i.severity == Severity::Pending
                && i.field == "LABORAT"
                && i.message.contains("1 fila(s)")),
            "{pending:?}"
        );
    }

    #[test]
    fn a_blank_technique_uses_the_reference_method() {
        let schemas = Schemas::embedded();
        let mut r = report("7,2");
        r.results = vec![ResultRow {
            name: "SULFATOS".into(),
            unit: "mg/L".into(),
            method: String::new(),
            reference: "SM 4500-SO4 C".into(),
            value: "10".into(),
        }];
        let (tables, issues) = build_tables(&[r], &ProjectInfo::default(), &schemas);
        assert_eq!(
            tables.param.get(&tables.param.rows[0], "MET_DETERM"),
            "SM 4500-SO4 C"
        );
        assert!(issues
            .iter()
            .any(|i| i.severity == Severity::Info && i.message.contains("no trae técnica")));
    }

    #[test]
    fn point_act_overrides_the_project_act_and_missing_point_act_inherits() {
        let schemas = Schemas::embedded();
        let mut info = ProjectInfo {
            num_act_ad: "49".into(),
            fec_act_ad: "2007-02-22".into(),
            art_act_ad: "1".into(),
            ..Default::default()
        };
        info.points.insert(
            "Pozo 1 Sitio".into(),
            PointInfo {
                num_act_ad: "50".into(),
                fec_act_ad: "2008-03-01".into(),
                art_act_ad: "2".into(),
                ..Default::default()
            },
        );
        info.points
            .insert("Pozo 2 Sitio".into(), PointInfo::default());
        let mut first = report("7,2");
        first.client_ref = "Pozo 1 Sitio".into();
        let mut second = report("7,2");
        second.file = "b.pdf".into();
        second.client_ref = "Pozo 2 Sitio".into();
        second.sample_id = "200".into();
        let (tables, _) = build_tables(&[first, second], &info, &schemas);
        assert_eq!(tables.punto.rows.len(), 2);
        let own = &tables.punto.rows[0];
        assert_eq!(tables.punto.get(own, "NUM_ACT_AD"), "50");
        assert_eq!(tables.punto.get(own, "FEC_ACT_AD"), "2008-03-01");
        assert_eq!(tables.punto.get(own, "ART_ACT_AD"), "2");
        let inherited = &tables.punto.rows[1];
        assert_eq!(tables.punto.get(inherited, "NUM_ACT_AD"), "49");
        assert_eq!(tables.punto.get(inherited, "FEC_ACT_AD"), "2007-02-22");
        assert_eq!(tables.punto.get(inherited, "ART_ACT_AD"), "1");
    }

    #[test]
    fn a_point_act_with_a_missing_field_does_not_inherit_the_project() {
        let schemas = Schemas::embedded();
        let mut info = ProjectInfo {
            num_act_ad: "49".into(),
            fec_act_ad: "2007-02-22".into(),
            art_act_ad: "1".into(),
            ..Default::default()
        };
        info.points.insert(
            "Pozo 1 Sitio".into(),
            PointInfo {
                num_act_ad: "816".into(),
                ..Default::default()
            },
        );
        let mut r = report("7,2");
        r.client_ref = "Pozo 1 Sitio".into();
        let (tables, issues) = build_tables(&[r], &info, &schemas);
        let row = &tables.punto.rows[0];
        assert_eq!(tables.punto.get(row, "NUM_ACT_AD"), "816");
        assert_eq!(tables.punto.get(row, "FEC_ACT_AD"), "");
        assert_eq!(tables.punto.get(row, "ART_ACT_AD"), "");
        let validation = validate(&tables, &schemas);
        assert!(
            !validation
                .iter()
                .any(|i| i.field == "FEC_ACT_AD" || i.field == "ART_ACT_AD"),
            "{validation:?}"
        );
        for (field, label) in [
            ("FEC_ACT_AD", "falta la fecha"),
            ("ART_ACT_AD", "falta el artículo"),
        ] {
            let issue = issues
                .iter()
                .find(|i| i.field == field)
                .unwrap_or_else(|| panic!("falta el aviso de {field}: {issues:?}"));
            assert_eq!(issue.table, "PuntoMuestreoAguaSubter");
            assert_eq!(issue.row, Some(1));
            assert_eq!(issue.severity, Severity::Pending);
            assert!(
                issue
                    .message
                    .contains("el acto administrativo de este punto está incompleto"),
                "{}",
                issue.message
            );
            assert!(issue.message.contains(label), "{}", issue.message);
        }
        assert!(!issues.iter().any(|i| i.field == "NUM_ACT_AD"));
    }

    #[test]
    fn a_point_act_with_only_the_date_reports_the_missing_number_and_article() {
        let schemas = Schemas::embedded();
        let mut info = ProjectInfo {
            num_act_ad: "49".into(),
            fec_act_ad: "2007-02-22".into(),
            art_act_ad: "1".into(),
            ..Default::default()
        };
        info.points.insert(
            "Pozo 1 Sitio".into(),
            PointInfo {
                fec_act_ad: "2011-05-04".into(),
                ..Default::default()
            },
        );
        let mut r = report("7,2");
        r.client_ref = "Pozo 1 Sitio".into();
        let (_, issues) = build_tables(&[r], &info, &schemas);
        let missing: Vec<(&str, &str)> = issues
            .iter()
            .filter(|i| {
                i.message
                    .contains("el acto administrativo de este punto está incompleto")
            })
            .map(|i| (i.field.as_str(), i.message.as_str()))
            .collect();
        assert_eq!(missing.len(), 2, "{missing:?}");
        assert!(missing
            .iter()
            .any(|(field, message)| *field == "NUM_ACT_AD" && message.contains("falta el número")));
        assert!(missing.iter().any(
            |(field, message)| *field == "ART_ACT_AD" && message.contains("falta el artículo")
        ));
    }

    #[test]
    fn acto_resolves_to_an_entry_of_otros_actos() {
        let schemas = Schemas::embedded();
        let mut info = ProjectInfo {
            num_act_ad: "49".into(),
            fec_act_ad: "2007-02-22".into(),
            art_act_ad: "1".into(),
            otros_actos: vec![Act {
                num_act_ad: "816".into(),
                fec_act_ad: "2011-05-04".into(),
                art_act_ad: "3".into(),
            }],
            ..Default::default()
        };
        info.points.insert(
            "Pozo 1 Sitio".into(),
            PointInfo {
                acto: "816".into(),
                num_act_ad: "50".into(),
                fec_act_ad: "2008-03-01".into(),
                art_act_ad: "2".into(),
                ..Default::default()
            },
        );
        let mut r = report("7,2");
        r.client_ref = "Pozo 1 Sitio".into();
        let (tables, issues) = build_tables(&[r], &info, &schemas);
        let row = &tables.punto.rows[0];
        assert_eq!(tables.punto.get(row, "NUM_ACT_AD"), "816");
        assert_eq!(tables.punto.get(row, "FEC_ACT_AD"), "2011-05-04");
        assert_eq!(tables.punto.get(row, "ART_ACT_AD"), "3");
        assert!(!issues.iter().any(|i| i.field.ends_with("ACT_AD")));
    }

    #[test]
    fn acto_matches_the_trimmed_entry_number() {
        let schemas = Schemas::embedded();
        let mut info = ProjectInfo {
            otros_actos: vec![Act {
                num_act_ad: "816".into(),
                fec_act_ad: "2011-05-04".into(),
                art_act_ad: "3".into(),
            }],
            ..Default::default()
        };
        info.points.insert(
            "Pozo 1 Sitio".into(),
            PointInfo {
                acto: " 816 ".into(),
                ..Default::default()
            },
        );
        let mut r = report("7,2");
        r.client_ref = "Pozo 1 Sitio".into();
        let (tables, issues) = build_tables(&[r], &info, &schemas);
        let row = &tables.punto.rows[0];
        assert_eq!(tables.punto.get(row, "NUM_ACT_AD"), "816");
        assert_eq!(tables.punto.get(row, "FEC_ACT_AD"), "2011-05-04");
        assert_eq!(tables.punto.get(row, "ART_ACT_AD"), "3");
        assert!(!issues.iter().any(|i| i.field.ends_with("ACT_AD")));
    }

    #[test]
    fn unknown_acto_writes_empty_acts_and_reports_an_error() {
        let schemas = Schemas::embedded();
        let mut info = ProjectInfo {
            num_act_ad: "49".into(),
            fec_act_ad: "2007-02-22".into(),
            art_act_ad: "1".into(),
            otros_actos: vec![Act {
                num_act_ad: "816".into(),
                fec_act_ad: "2011-05-04".into(),
                art_act_ad: "3".into(),
            }],
            ..Default::default()
        };
        info.points.insert(
            "Pozo 1 Sitio".into(),
            PointInfo {
                acto: "999".into(),
                num_act_ad: "50".into(),
                fec_act_ad: "2008-03-01".into(),
                art_act_ad: "2".into(),
                ..Default::default()
            },
        );
        let mut r = report("7,2");
        r.client_ref = "Pozo 1 Sitio".into();
        let (tables, issues) = build_tables(&[r], &info, &schemas);
        let row = &tables.punto.rows[0];
        assert_eq!(tables.punto.get(row, "NUM_ACT_AD"), "");
        assert_eq!(tables.punto.get(row, "FEC_ACT_AD"), "");
        assert_eq!(tables.punto.get(row, "ART_ACT_AD"), "");
        let issue = issues
            .iter()
            .find(|i| i.field == "NUM_ACT_AD")
            .unwrap_or_else(|| panic!("falta el error de acto desconocido: {issues:?}"));
        assert_eq!(issue.table, "PuntoMuestreoAguaSubter");
        assert_eq!(issue.row, Some(1));
        assert_eq!(issue.severity, Severity::Error);
        assert_eq!(
            issue.message,
            "el punto usa el acto «999», que no está en la lista de actos"
        );
    }

    #[test]
    fn a_referenced_act_reports_its_missing_fields_on_each_point_row() {
        let schemas = Schemas::embedded();
        let mut info = ProjectInfo {
            otros_actos: vec![
                Act {
                    num_act_ad: "816".into(),
                    fec_act_ad: String::new(),
                    art_act_ad: String::new(),
                },
                Act {
                    num_act_ad: "900".into(),
                    fec_act_ad: String::new(),
                    art_act_ad: String::new(),
                },
            ],
            ..Default::default()
        };
        for name in ["Pozo 1", "Pozo 2"] {
            info.points.insert(
                name.into(),
                PointInfo {
                    acto: "816".into(),
                    ..Default::default()
                },
            );
        }
        let mut first = report("7,2");
        first.client_ref = "Pozo 1".into();
        let mut second = report("7,2");
        second.file = "b.pdf".into();
        second.client_ref = "Pozo 2".into();
        second.sample_id = "200".into();
        let (tables, issues) = build_tables(&[first, second], &info, &schemas);
        assert_eq!(tables.punto.rows.len(), 2);
        for row in [1, 2] {
            for (field, label) in [("FEC_ACT_AD", "fecha"), ("ART_ACT_AD", "artículo")] {
                assert!(
                    issues.iter().any(|i| {
                        i.table == "PuntoMuestreoAguaSubter"
                            && i.row == Some(row)
                            && i.field == field
                            && i.severity == Severity::Pending
                            && i.message == format!("el acto «816» no tiene {label}")
                    }),
                    "falta {field} fila {row}: {issues:?}"
                );
            }
        }
        assert!(!issues
            .iter()
            .any(|i| i.message.contains("«900»") || i.message.contains("incompleto")));
    }
    #[test]
    fn municipio_comes_only_from_the_project() {
        let schemas = Schemas::embedded();
        let mut info = ProjectInfo {
            municipio: "08296".into(),
            ..Default::default()
        };
        info.points.insert(
            "Pozo 1 Sitio".into(),
            PointInfo {
                municipio: "08001".into(),
                ..Default::default()
            },
        );
        let mut r = report("7,2");
        r.client_ref = "Pozo 1 Sitio".into();
        r.header.city = "CIUDAD UNO".into();
        let (tables, issues) = build_tables(&[r], &info, &schemas);
        assert_eq!(
            tables.punto.get(&tables.punto.rows[0], "MUNICIPIO"),
            "08296"
        );
        assert!(!issues.iter().any(|i| i.message.contains("ciudad")));
    }

    #[test]
    fn municipio_stays_empty_without_the_project_value() {
        let schemas = Schemas::embedded();
        let mut info = ProjectInfo::default();
        info.points.insert(
            "Pozo 1 Sitio".into(),
            PointInfo {
                municipio: "08001".into(),
                ..Default::default()
            },
        );
        let mut r = report("7,2");
        r.client_ref = "Pozo 1 Sitio".into();
        r.header.city = "CIUDAD DOS".into();
        let (tables, issues) = build_tables(&[r], &info, &schemas);
        assert_eq!(tables.punto.get(&tables.punto.rows[0], "MUNICIPIO"), "");
        assert!(!issues.iter().any(|i| i.message.contains("ciudad")));
        assert!(validate(&tables, &schemas)
            .iter()
            .any(|i| i.severity == Severity::Pending && i.field == "MUNICIPIO"));
    }

    #[test]
    fn whitespace_only_point_vereda_falls_back_to_the_project() {
        let schemas = Schemas::embedded();
        let mut info = ProjectInfo {
            vereda: "VEREDA DEL PROYECTO".into(),
            ..Default::default()
        };
        info.points.insert(
            "Pozo 1 Sitio".into(),
            PointInfo {
                vereda: "   ".into(),
                ..Default::default()
            },
        );
        let mut r = report("7,2");
        r.client_ref = "Pozo 1 Sitio".into();
        let (tables, _) = build_tables(&[r], &info, &schemas);
        assert_eq!(
            tables.punto.get(&tables.punto.rows[0], "VEREDA"),
            "VEREDA DEL PROYECTO"
        );
    }

    #[test]
    fn a_reference_method_that_does_not_fit_is_an_error() {
        let schemas = Schemas::embedded();
        let mut r = report("7,2");
        r.results = vec![ResultRow {
            name: "SULFATOS".into(),
            unit: "mg/L".into(),
            method: String::new(),
            reference: "x".repeat(51),
            value: "10".into(),
        }];
        let (tables, issues) = build_tables(&[r], &ProjectInfo::default(), &schemas);
        assert!(issues.iter().any(
            |i| i.severity == Severity::Error && i.message.contains("supera los 50 caracteres")
        ));
        assert!(validate(&tables, &schemas)
            .iter()
            .any(|i| i.severity == Severity::Error && i.field == "MET_DETERM"));
    }

    #[test]
    fn a_project_alias_maps_a_printed_name() {
        let schemas = Schemas::embedded();
        let mut r = report("10");
        r.results = vec![row("NOMBRE PROPIO DEL CLIENTE", "mg/L", "10")];
        let mut info = ProjectInfo::default();
        info.param_aliases
            .insert("Nombre propio del cliente".into(), "SULFATOS".into());
        let (tables, issues) = build_tables(&[r], &info, &schemas);
        let out = &tables.param.rows[0];
        assert_eq!(tables.param.get(out, "PARAMETRO"), "1072");
        assert_eq!(tables.param.get(out, "OT_PARAM"), "");
        assert!(!issues.iter().any(|i| i.field == "PARAMETRO"));
    }

    #[test]
    fn unmatched_parameters_emit_one_issue_per_name_and_unit() {
        let schemas = Schemas::embedded();
        let mut first = report("10");
        first.results = vec![row("SULFATOSS", "mg/L", "10")];
        let mut second = report("20");
        second.file = "b.pdf".into();
        second.client_ref = "Pozo 2".into();
        second.sample_id = "200".into();
        second.results = vec![row("SULFATOSS", "mg/L", "20")];
        let (tables, issues) = build_tables(&[first, second], &ProjectInfo::default(), &schemas);
        assert_eq!(tables.param.rows.len(), 2);
        for out in &tables.param.rows {
            assert_eq!(tables.param.get(out, "PARAMETRO"), "1081");
        }
        let alias: Vec<&Issue> = issues.iter().filter(|i| i.field == "PARAMETRO").collect();
        assert_eq!(alias.len(), 1, "{issues:?}");
        let issue = alias[0];
        assert_eq!(issue.table, "ParamFisicoquimSubterTB");
        assert_eq!(issue.severity, Severity::Pending);
        assert_eq!(issue.name.as_deref(), Some("SULFATOSS"));
        assert_eq!(issue.unit.as_deref(), Some("mg/L"));
        assert_eq!(issue.suggestion.as_deref(), Some("SULFATOS"));
        assert!(
            issue.message.contains("no tiene código"),
            "{}",
            issue.message
        );
        assert!(issue.message.contains("«Otro»"), "{}", issue.message);
        assert!(issue.message.contains("2 fila(s)"), "{}", issue.message);
    }

    #[test]
    fn observations_stay_out_of_the_tables_and_values_are_not_changed() {
        let schemas = Schemas::embedded();
        let mut r = report("7,2");
        r.header.observations = "SODIO = 9500 mg/L; agua clara".into();
        r.results = vec![row("SODIO TOTAL", "mg Na/L", ">10000")];
        let (tables, issues) = build_tables(&[r], &ProjectInfo::default(), &schemas);
        assert_eq!(tables.muestreo.get(&tables.muestreo.rows[0], "OBSERV"), "");
        assert_eq!(tables.punto.get(&tables.punto.rows[0], "OBSERV"), "");
        let out = &tables.param.rows[0];
        assert_eq!(tables.param.get(out, "PARAMETRO"), "1067");
        assert_eq!(tables.param.get(out, "COND_DETEC"), ">");
        assert_eq!(tables.param.get(out, "VALOR_MED"), "10000");
        assert_eq!(tables.param.get(out, "LIM_DETECC"), "10000");
        let pending = validate(&tables, &schemas);
        assert!(!pending.iter().any(|i| i.field == "OBSERV"), "{pending:?}");
        assert!(!issues.iter().any(|i| i.field == "OBSERV"), "{issues:?}");
    }

    #[test]
    fn a_unit_mismatch_has_no_suggestion() {
        let schemas = Schemas::embedded();
        let mut r = report("10");
        r.results = vec![row("ALCALINIDAD", "mg/L", "10")];
        let (tables, issues) = build_tables(&[r], &ProjectInfo::default(), &schemas);
        assert_eq!(tables.param.get(&tables.param.rows[0], "PARAMETRO"), "1081");
        let issue = issues
            .iter()
            .find(|i| i.field == "PARAMETRO")
            .expect("issue de parámetro sin código");
        assert_eq!(issue.severity, Severity::Pending);
        assert_eq!(issue.name.as_deref(), Some("ALCALINIDAD"));
        assert_eq!(issue.unit.as_deref(), Some("mg/L"));
        assert_eq!(issue.suggestion, None);
        assert!(
            issue
                .message
                .contains("la unidad «mg/L» no coincide con la de la regla (mg CaCO3/L)"),
            "{}",
            issue.message
        );
    }
}
