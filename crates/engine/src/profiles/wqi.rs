//! BC WQI and CCME WQI indices (Decreto 1076).

use std::collections::{HashMap, HashSet};

use super::limits::{
    active_norm, base_limits, ccme_rating, effective_limits, fmt, fmt4, insert_matrix_column,
    limit_key, limit_label, limit_statuses, looks_like, match_limit, parse_measurement,
    push_matrix_column, rating, read_measurement_in, unit_factor, units_of, Reading, WqiKind,
    BELOW_DETECTION_LABEL, BELOW_DETECTION_TITLE,
};
use super::pivot::{apply_manual, apply_supplement, sort_matrix_rows};
use super::*;

/// The index calculation, step by step, to show it and adjust it.
#[derive(Debug, Clone, Serialize)]
pub struct WqiSummary {
    /// Ids of the samples (matrix columns).
    pub samples: Vec<String>,
    pub limits: Vec<LimitStatus>,
    pub failed: usize,
    pub measured: usize,
    pub exceedances: usize,
    /// Of the violations, how many are a "less than" above the legal limit
    /// (see [`LimitStatus::below_detection`]).
    pub below_detection: usize,
    pub tests: usize,
    pub f1: f64,
    pub f2: f64,
    pub f3: f64,
    pub index: f64,
    pub rating: String,
}

/// The index calculation (BC WQI or CCME WQI, depending on the profile) for a
/// group, without the tables. `None` if the profile does not calculate an index.
pub fn wqi_summary(
    group: &TableGroup,
    output: &OutputConfig,
    settings: &ExtractionSettings,
) -> Option<WqiSummary> {
    let kind = WqiKind::of(&output.profile)?;
    wqi_compute(group, &TableConfig::default(), output, settings, kind).map(|(_, summary)| summary)
}

pub(crate) fn bc_wqi_profile(
    group: &TableGroup,
    config: &TableConfig,
    output: &OutputConfig,
    settings: &ExtractionSettings,
) -> Vec<ProfileBlock> {
    wqi_compute(group, config, output, settings, WqiKind::Bc)
        .map(|(blocks, _)| blocks)
        .unwrap_or_default()
}

pub(crate) fn ccme_wqi_profile(
    group: &TableGroup,
    config: &TableConfig,
    output: &OutputConfig,
    settings: &ExtractionSettings,
) -> Vec<ProfileBlock> {
    wqi_compute(group, config, output, settings, WqiKind::Ccme)
        .map(|(blocks, _)| blocks)
        .unwrap_or_default()
}

pub(crate) fn wqi_compute(
    group: &TableGroup,
    _config: &TableConfig,
    output: &OutputConfig,
    settings: &ExtractionSettings,
    kind: WqiKind,
) -> Option<(Vec<ProfileBlock>, WqiSummary)> {
    let params: WqiParams = serde_json::from_value(output.params.clone()).unwrap_or_default();
    let units = units_of(group);

    // Base matrix (variable × sample), reusing the pivot.
    let mut pivot_params = params.pivot.clone();
    // The base matrix of the index does not carry its own "Límite" column: the
    // index inserts its own further down.
    pivot_params.show_limits = false;
    if !params.column_sort.is_empty() {
        pivot_params.column_sort = params.column_sort.clone();
    }
    if !params.column_order.is_empty() {
        pivot_params.column_order = params.column_order.clone();
    }
    let pivot_output = OutputConfig {
        id: "pivote".to_string(),
        profile: "pivote".to_string(),
        enabled: true,
        params: serde_json::to_value(&pivot_params).unwrap_or(serde_json::Value::Null),
    };
    let pivot_config = TableConfig::default();
    let mut block = pivot_profile(group, &pivot_config, &pivot_output, settings)
        .into_iter()
        .next()?;

    let norm = active_norm(&params.limits);
    let base = base_limits(kind, norm);
    let limits = effective_limits(&params.limits, base.clone());
    let samples: Vec<String> = block.columns.iter().skip(1).cloned().collect();

    // A row is a parameter's if both are taken as the same limit.
    let same_limit = |label: &str, parameter: &str| {
        let target = match_limit(parameter, &limits, &params.limits);
        target.is_some() && match_limit(label, &limits, &params.limits) == target
    };

    // Measurements of the same samples in other reports (another laboratory):
    // they fill the cells the main report does not carry.
    let supplement: SupplementParams =
        serde_json::from_value(output.params.clone()).unwrap_or_default();
    apply_supplement(&mut block, &supplement, &same_limit);

    // Hand-written values: they complete (or correct) the matrix before
    // calculating. A value placed under the limit name applies to the row that
    // was taken as that parameter.
    let manual: ManualParams = serde_json::from_value(output.params.clone()).unwrap_or_default();
    let written = apply_manual(&mut block, &manual, &same_limit);
    sort_matrix_rows(&mut block, &HashMap::new());
    let manual_limits: HashSet<usize> = written
        .iter()
        .filter_map(|parameter| match_limit(parameter, &limits, &params.limits))
        .collect();

    let mut measured = 0usize;
    let mut failed_parameters = 0usize;
    let mut exceedances = 0usize;
    let mut below_detection = 0usize;
    // Inconclusive «<» results, per parameter: (label, legal limit,
    // (sample, value as the laboratory reported it)).
    let mut below_parameters: Vec<(String, String, Vec<(String, String)>)> = Vec::new();
    let mut tests = 0usize;
    let mut worst_pct: f64 = 0.0;
    let mut exceeded: Vec<(String, String, usize, f64, f64)> = Vec::new();
    let mut statuses = limit_statuses(&limits, &base, &params.limits);
    for (index, status) in statuses.iter_mut().enumerate() {
        status.manual = manual_limits.contains(&index);
    }

    // Walks the whole matrix. Per parameter it gets the legal limit, the
    // exceedances, the maximum and the highlighting of the cells that exceed
    // the limit.
    let mut full_highlights: Vec<Vec<bool>> = Vec::new();
    let mut full_flags: Vec<Vec<bool>> = Vec::new();
    let mut restricted_flags: Vec<Vec<bool>> = Vec::new();
    let mut exceeded_flags: Vec<Vec<bool>> = Vec::new();
    let mut full_limits: Vec<String> = Vec::new();
    let mut restricted_rows: Vec<Vec<String>> = Vec::new();
    let mut restricted_limits: Vec<String> = Vec::new();
    let mut restricted_excesos: Vec<String> = Vec::new();
    let mut restricted_maximos: Vec<String> = Vec::new();
    let mut restricted_highlights: Vec<Vec<bool>> = Vec::new();
    let mut exceeded_rows: Vec<Vec<String>> = Vec::new();
    let mut exceeded_limits: Vec<String> = Vec::new();
    let mut exceeded_excesos: Vec<String> = Vec::new();
    let mut exceeded_maximos: Vec<String> = Vec::new();
    let mut exceeded_highlights: Vec<Vec<bool>> = Vec::new();
    let mut unmatched_rows: Vec<String> = Vec::new();
    // CCME WQI: tests and average per parameter, and the excursions (how far
    // each test goes past its limit).
    let mut restricted_tests: Vec<String> = Vec::new();
    let mut restricted_averages: Vec<String> = Vec::new();
    let mut excursion_rows: Vec<Vec<String>> = Vec::new();
    let mut excursion_sums: Vec<String> = Vec::new();
    let mut excursion_counts: Vec<String> = Vec::new();
    let mut excursion_averages: Vec<String> = Vec::new();
    let mut excursion_total = 0.0f64;

    for row in &block.rows {
        let label = row.first().cloned().unwrap_or_default();
        let matched = match_limit(&label, &limits, &params.limits);
        if matched.is_none() {
            unmatched_rows.push(label.clone());
        }
        // A limit without bounds means "no restriction".
        let limit = matched
            .map(|index| (index, &limits[index]))
            .filter(|(_, limit)| limit.min.is_some() || limit.max.is_some());

        let mut highlight = vec![false; row.len()];
        let mut flags = vec![false; row.len()];
        let mut param_tests = 0usize;
        let mut param_violations = 0usize;
        let mut param_below_detection = 0usize;
        let mut max_value = f64::NEG_INFINITY;
        let mut worst_upper = f64::NEG_INFINITY;
        let mut worst_lower = f64::INFINITY;
        let mut value_sum = 0.0f64;
        let mut excursions = vec![String::new(); row.len()];
        let mut excursion_sum = 0.0f64;
        let mut row_below: Vec<(String, String)> = Vec::new();
        excursions[0] = label.clone();
        let factor = unit_factor(units.get(&limit_key(&label)).map_or("", String::as_str));

        for (index, cell) in row.iter().enumerate().skip(1) {
            let (value, forced) = match limit {
                Some((_, limit)) => match read_measurement_in(cell, limit, factor) {
                    Some(Reading::Value(value)) => (value, false),
                    Some(Reading::Violation(value)) => (value, true),
                    // `<0,50` with a limit of 0.2 (or `>9` with a maximum of 9):
                    // it cannot be known whether it complies. It does not enter
                    // the calculation (neither as a test nor as a violation); it
                    // is counted separately.
                    Some(Reading::Unknown) => {
                        flags[index] = true;
                        param_below_detection += 1;
                        let sample = samples.get(index - 1).cloned().unwrap_or_default();
                        row_below.push((sample, cell.clone()));
                        continue;
                    }
                    None => continue,
                },
                None => match parse_measurement(cell) {
                    Some(value) => (value, false),
                    None => continue,
                },
            };
            param_tests += 1;
            value_sum += value;
            if value > max_value {
                max_value = value;
            }
            if let Some((_, limit)) = limit {
                // Excursion: above the maximum, `value/maximum − 1`; below the
                // minimum, `minimum/value − 1`.
                let mut excursion = 0.0f64;
                let mut bad = forced;
                if let Some(max) = limit.max {
                    if value > max || forced {
                        bad = true;
                        worst_upper = worst_upper.max(value);
                        if max.abs() > f64::EPSILON && value > 0.0 {
                            excursion = (value / max - 1.0).max(0.0);
                        }
                    }
                }
                if let Some(min) = limit.min {
                    if value < min || forced {
                        bad = true;
                        worst_lower = worst_lower.min(value);
                        if value.abs() > f64::EPSILON {
                            excursion = excursion.max(min / value - 1.0);
                        }
                    }
                }
                if bad {
                    param_violations += 1;
                    highlight[index] = true;
                }
                excursion_sum += excursion;
                excursions[index] = fmt4(excursion);
            }
        }
        if param_below_detection > 0 {
            let limit_text = limit
                .map(|(_, limit)| limit_label(limit))
                .unwrap_or_default();
            below_parameters.push((label.clone(), limit_text, row_below));
        }
        full_highlights.push(highlight.clone());
        full_flags.push(flags.clone());
        full_limits.push(
            limit
                .map(|(_, limit)| limit_label(limit))
                .unwrap_or_default(),
        );
        if let Some(index) = matched {
            let status = &mut statuses[index];
            status.rows.push(label.clone());
            status.measured += param_tests;
            status.violations += param_violations;
            status.below_detection += param_below_detection;
        }

        if let Some((_, limit)) = limit {
            tests += param_tests;
            if param_tests > 0 {
                measured += 1;
            }
            exceedances += param_violations;
            below_detection += param_below_detection;
            // Not rounded: there are limits of the order of 0.0005.
            let max_out = format_number(if max_value.is_finite() {
                max_value
            } else {
                0.0
            });
            restricted_rows.push(row.clone());
            restricted_limits.push(limit_label(limit));
            restricted_excesos.push(fmt(param_violations as f64));
            restricted_maximos.push(max_out.clone());
            restricted_highlights.push(highlight.clone());
            restricted_flags.push(flags.clone());
            restricted_tests.push(fmt(param_tests as f64));
            restricted_averages.push(if param_tests > 0 {
                fmt4(value_sum / param_tests as f64)
            } else {
                String::new()
            });
            excursion_total += excursion_sum;
            if param_violations > 0 {
                excursion_rows.push(excursions);
                excursion_sums.push(fmt4(excursion_sum));
                excursion_counts.push(fmt(param_violations as f64));
                excursion_averages.push(fmt4(excursion_sum / param_violations as f64));
                failed_parameters += 1;
                // Fraction of violation: above the maximum it is
                // `1 - limit/value`; below the minimum, `1 - value/limit`. If
                // both apply, the worst one counts.
                let upper = limit
                    .max
                    .filter(|_| worst_upper.is_finite() && worst_upper.abs() > f64::EPSILON)
                    .map(|max| (worst_upper, 1.0 - max / worst_upper));
                let lower = limit
                    .min
                    .filter(|min| worst_lower.is_finite() && min.abs() > f64::EPSILON)
                    .map(|min| (worst_lower, 1.0 - worst_lower / min));
                let (worst, pct) = match (upper, lower) {
                    (Some(upper), Some(lower)) if lower.1 > upper.1 => lower,
                    (Some(upper), _) => upper,
                    (None, Some(lower)) => lower,
                    (None, None) => {
                        let worst = if worst_upper.is_finite() {
                            worst_upper
                        } else {
                            worst_lower
                        };
                        (worst, 0.0)
                    }
                };
                let pct = pct.max(0.0);
                worst_pct = worst_pct.max(pct);
                exceeded.push((
                    label.clone(),
                    limit_label(limit),
                    param_violations,
                    worst,
                    pct,
                ));
                exceeded_rows.push(row.clone());
                exceeded_limits.push(limit_label(limit));
                exceeded_excesos.push(fmt(param_violations as f64));
                exceeded_maximos.push(max_out);
                exceeded_highlights.push(highlight);
                exceeded_flags.push(flags);
            }
        }
    }

    // Limits that found no data: if there is a similar name in the report, it
    // is suggested (without matching it on its own). The app shows them as
    // warnings; they do not go into the Excel file.
    for (index, limit) in limits.iter().enumerate() {
        let status = &mut statuses[index];
        if status.measured > 0 || (limit.min.is_none() && limit.max.is_none()) {
            continue;
        }
        if status.rows.is_empty() {
            let rejected: Vec<String> = params
                .limits
                .rejected
                .iter()
                .filter(|(parameter, _)| limit_key(parameter) == limit_key(&limit.parameter))
                .flat_map(|(_, rows)| rows.iter().map(|row| limit_key(row)))
                .collect();
            let names: Vec<String> = std::iter::once(&limit.parameter)
                .chain(limit.aliases.iter())
                .map(|name| limit_key(name))
                .collect();
            status.suggestion = unmatched_rows
                .iter()
                .filter(|row| !rejected.contains(&limit_key(row)))
                .find(|row| {
                    let key = limit_key(row);
                    names.iter().any(|name| looks_like(name, &key))
                })
                .cloned();
        }
    }

    // The limits are always shown in alphabetical order (editor and warnings).
    statuses.sort_by(|a, b| alpha_cmp(&a.parameter, &b.parameter));

    // With no parameter whose limit was measured there is no index to
    // classify: it must not read as "excellent".
    let no_data = (measured == 0).then_some("SIN DATOS");

    let f1 = if measured > 0 {
        failed_parameters as f64 / measured as f64 * 100.0
    } else {
        0.0
    };
    let f2 = if tests > 0 {
        exceedances as f64 / tests as f64 * 100.0
    } else {
        0.0
    };
    let f3 = worst_pct * 100.0;
    let third = f3 / 3.0;
    let ibcwqi2 = f1 * f1 + f2 * f2 + third * third;
    let ibcwqi = ibcwqi2.sqrt();
    let index = ibcwqi / 1.45;

    // Block 1: all the parameters, with the "Límite" column (legal, yellow)
    // and the values that exceed the limit highlighted.
    let mut full = block.clone();
    full.title = Some("Todos los parámetros".to_string());
    full.highlights = full_highlights;
    full.below_detection = full_flags;
    insert_matrix_column(&mut full, 1, "Límite", &full_limits);
    full.limit_columns = vec![1];

    let simple_block = |title: &str, columns: &[&str], rows: Vec<Vec<String>>| ProfileBlock {
        title: Some(title.to_string()),
        columns: columns.iter().map(|column| column.to_string()).collect(),
        data_start: 1,
        text_columns: Vec::new(),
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
    };

    // Block of inconclusive results: they are listed and explained, but they
    // were not used in the calculation. It goes before the index calculation.
    let below_block = if below_parameters.is_empty() {
        None
    } else {
        let rows: Vec<Vec<String>> = below_parameters
            .iter()
            .map(|(label, limit_text, cells)| {
                let mut detection: Vec<String> = cells.iter().map(|(_, raw)| raw.clone()).collect();
                detection.sort();
                detection.dedup();
                let samples: Vec<String> = cells.iter().map(|(sample, _)| sample.clone()).collect();
                vec![
                    label.clone(),
                    detection.join(", "),
                    limit_text.clone(),
                    cells.len().to_string(),
                    samples.join(", "),
                ]
            })
            .collect();
        Some(simple_block(
            BELOW_DETECTION_TITLE,
            &[
                "Parámetro",
                "Resultado reportado",
                "Límite legal",
                "Mediciones",
                "Muestras",
            ],
            rows,
        ))
    };

    if kind == WqiKind::Ccme {
        // Block 2: parameters with a restriction, with their counts.
        let mut restricted = block.clone();
        restricted.title = Some("Parámetros con restricción (Decreto 1076)".to_string());
        // Only the base matrix carries the deduplication mark; this is a
        // derived table and must always be written.
        restricted.dedup_key = None;
        restricted.rows = restricted_rows;
        restricted.highlights = restricted_highlights;
        restricted.below_detection = restricted_flags;
        restricted.manual = Vec::new();
        insert_matrix_column(&mut restricted, 1, "Límite", &restricted_limits);
        restricted.limit_columns = vec![1];
        push_matrix_column(
            &mut restricted,
            "Ensayos que exceden (m)",
            &restricted_excesos,
        );
        push_matrix_column(&mut restricted, "Ensayos realizados (M)", &restricted_tests);
        push_matrix_column(&mut restricted, "Máximo", &restricted_maximos);
        push_matrix_column(&mut restricted, "Promedio", &restricted_averages);

        // Block 3: excursions of the parameters that violate their limit.
        let mut excursion_block = block.clone();
        excursion_block.title =
            Some("Excursiones (cuánto se pasa cada ensayo de su límite)".to_string());
        excursion_block.dedup_key = None;
        excursion_block.rows = excursion_rows;
        excursion_block.highlights = Vec::new();
        excursion_block.below_detection = Vec::new();
        excursion_block.manual = Vec::new();
        push_matrix_column(&mut excursion_block, "Suma de excursiones", &excursion_sums);
        push_matrix_column(&mut excursion_block, "Veces que excede", &excursion_counts);
        push_matrix_column(
            &mut excursion_block,
            "Promedio de excursión",
            &excursion_averages,
        );

        // Block 4: index calculation (standard CCME formula).
        let nse = if tests > 0 {
            excursion_total / tests as f64
        } else {
            0.0
        };
        let f3 = nse / (0.01 * nse + 0.01);
        let root = (f1 * f1 + f2 * f2 + f3 * f3).sqrt();
        let index = 100.0 - root / 1.732;
        let calc_block = simple_block(
            "Cálculo del índice CCME WQI",
            &["Concepto", "Valor"],
            vec![
                vec![
                    "ONA: parámetros con algún incumplimiento".to_string(),
                    fmt(failed_parameters as f64),
                ],
                vec!["OM: parámetros medidos".to_string(), fmt(measured as f64)],
                vec!["F1 (alcance) = (ONA / OM) × 100".to_string(), fmt(f1)],
                vec![
                    "m: ensayos que no cumplen".to_string(),
                    fmt(exceedances as f64),
                ],
                vec![
                    BELOW_DETECTION_LABEL.to_string(),
                    fmt(below_detection as f64),
                ],
                vec!["M: ensayos realizados".to_string(), fmt(tests as f64)],
                vec!["F2 (frecuencia) = (m / M) × 100".to_string(), fmt(f2)],
                vec!["Suma de excursiones".to_string(), fmt4(excursion_total)],
                vec!["NSE = suma de excursiones / M".to_string(), fmt4(nse)],
                vec![
                    "F3 (amplitud) = NSE / (0,01 × NSE + 0,01)".to_string(),
                    fmt(f3),
                ],
                vec!["√(F1² + F2² + F3²)".to_string(), fmt(root)],
                vec![
                    "Índice CCME WQI = 100 − √(F1² + F2² + F3²) / 1,732".to_string(),
                    fmt(index),
                ],
                vec![
                    "Clasificación".to_string(),
                    no_data.unwrap_or(ccme_rating(index)).to_string(),
                ],
            ],
        );
        let summary = WqiSummary {
            samples,
            limits: statuses,
            failed: failed_parameters,
            measured,
            exceedances,
            below_detection,
            tests,
            f1,
            f2,
            f3,
            index,
            rating: no_data.unwrap_or(ccme_rating(index)).to_string(),
        };
        let mut blocks = vec![full, restricted, excursion_block];
        if let Some(block) = below_block.clone() {
            blocks.push(block);
        }
        blocks.push(calc_block);
        return Some((blocks, summary));
    }

    // Block 2: only parameters with a restriction.
    let mut restricted = block.clone();
    restricted.title = Some("Parámetros con restricción (Decreto 1076)".to_string());
    restricted.dedup_key = None;
    restricted.rows = restricted_rows;
    restricted.highlights = restricted_highlights;
    restricted.below_detection = restricted_flags;
    // Hand-written cells are marked only in the full table.
    restricted.manual = Vec::new();
    insert_matrix_column(&mut restricted, 1, "Límite", &restricted_limits);
    restricted.limit_columns = vec![1];
    push_matrix_column(&mut restricted, "Excesos", &restricted_excesos);
    push_matrix_column(&mut restricted, "Máximo", &restricted_maximos);

    // Block 3: only parameters with a violation.
    let mut exceeded_matrix = block.clone();
    exceeded_matrix.title = Some("Parámetros con incumplimiento".to_string());
    exceeded_matrix.dedup_key = None;
    exceeded_matrix.rows = exceeded_rows;
    exceeded_matrix.highlights = exceeded_highlights;
    exceeded_matrix.below_detection = exceeded_flags;
    exceeded_matrix.manual = Vec::new();
    insert_matrix_column(&mut exceeded_matrix, 1, "Límite", &exceeded_limits);
    exceeded_matrix.limit_columns = vec![1];
    push_matrix_column(&mut exceeded_matrix, "Excesos", &exceeded_excesos);
    push_matrix_column(&mut exceeded_matrix, "Máximo", &exceeded_maximos);

    // Block 4: exceedance summary.
    let summary_block = simple_block(
        "Resumen de excedencias",
        &[
            "Variable",
            "Límite",
            "Excesos",
            "Valor máximo",
            "% No cumple",
        ],
        exceeded
            .iter()
            .map(|(name, bound, count, worst, pct)| {
                vec![
                    name.clone(),
                    bound.clone(),
                    fmt(*count as f64),
                    format_number(*worst),
                    format!("{:.1}%", pct * 100.0).replace('.', ","),
                ]
            })
            .collect(),
    );

    // Block 5: index calculation.
    let calc_rows = vec![
        vec![
            "ONA: objetivos no alcanzados".to_string(),
            fmt(failed_parameters as f64),
        ],
        vec!["OM: objetivos medidos".to_string(), fmt(measured as f64)],
        vec!["F1 = (ONA / OM) × 100".to_string(), fmt(f1)],
        vec!["F1²".to_string(), fmt(f1 * f1)],
        vec![
            "m: veces que se superó el límite".to_string(),
            fmt(exceedances as f64),
        ],
        vec![
            BELOW_DETECTION_LABEL.to_string(),
            fmt(below_detection as f64),
        ],
        vec!["M: veces que se midió".to_string(), fmt(tests as f64)],
        vec!["F2 = (m / M) × 100".to_string(), fmt(f2)],
        vec!["F2²".to_string(), fmt(f2 * f2)],
        vec![
            "F3 = máximo incumplimiento".to_string(),
            format!("{f3:.4}").replace('.', ","),
        ],
        vec!["F3 / 3".to_string(), fmt(third)],
        vec!["(F3 / 3)²".to_string(), fmt(third * third)],
        vec!["IBCWQI² = F1² + F2² + (F3/3)²".to_string(), fmt(ibcwqi2)],
        vec!["IBCWQI = √(IBCWQI²)".to_string(), fmt(ibcwqi)],
        vec!["Índice = IBCWQI / 1.45".to_string(), fmt(index)],
        vec![
            "Clasificación".to_string(),
            no_data.unwrap_or(rating(index)).to_string(),
        ],
    ];
    let calc_block = simple_block(
        "Cálculo del índice BC WQI",
        &["Concepto", "Valor"],
        calc_rows,
    );

    let mut blocks = vec![full, restricted, exceeded_matrix, summary_block];
    if let Some(block) = below_block {
        blocks.push(block);
    }
    blocks.push(calc_block);

    let summary = WqiSummary {
        samples,
        limits: statuses,
        failed: failed_parameters,
        measured,
        exceedances,
        below_detection,
        tests,
        f1,
        f2,
        f3,
        index,
        rating: no_data.unwrap_or(rating(index)).to_string(),
    };
    Some((blocks, summary))
}

// ---------------------------------------------------------------------------
// `icomo` and `icosus` profiles: aquatic pollution indices from
// Ramírez & Viña (1998), one per sample. They reuse the pivot matrix.
