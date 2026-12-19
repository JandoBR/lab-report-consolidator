use std::collections::BTreeMap;

use consucaribe_engine::{looks_like, parameter_key};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
struct Rule {
    #[serde(rename = "match")]
    name: String,
    unit: String,
    #[serde(default)]
    units: Vec<String>,
    code: u32,
    factor: Option<f64>,
    ot: Option<String>,
    note: Option<String>,
    #[serde(default)]
    aliases: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RuleFile {
    rules: Vec<Rule>,
}

/// How a report parameter is written in `ParamFisicoquimSubterTB`.
#[derive(Debug, Clone, PartialEq)]
pub struct Mapped {
    pub code: u32,
    pub ot_param: String,
    pub factor: Option<f64>,
    /// Why the parameter is `Otro` or was converted, for the log.
    pub note: String,
    /// True when no rule matched the name and unit (reported as pending).
    pub unmapped: bool,
    pub unit_mismatch: bool,
    pub suggestion: Option<String>,
    pub expected_unit: Option<String>,
}

pub struct Mapping {
    rules: Vec<Rule>,
}

pub(crate) fn unit_key(unit: &str) -> String {
    unit.to_lowercase()
        .replace('μ', "µ")
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| if c == '_' { '-' } else { c })
        .collect()
}

/// `OT_PARAM` for a parameter without a code: `name, unit`. The field holds 50
/// characters, so a long name is shortened and the unit is kept whole.
pub(crate) fn ot_label(name: &str, unit: &str) -> String {
    let name = name.trim_start_matches('*').trim();
    let unit = unit.trim();
    let full = format!("{name}, {unit}");
    if full.chars().count() <= 50 {
        return full;
    }
    let room = 50usize.saturating_sub(unit.chars().count() + 2);
    if room == 0 {
        return full.chars().take(50).collect();
    }
    let shortened: String = name.chars().take(room).collect();
    format!("{}, {unit}", shortened.trim_end())
}

impl Mapping {
    pub fn groundwater() -> Self {
        let file: RuleFile =
            serde_json::from_str(include_str!("../rules/parametros_subterranea.json"))
                .expect("embedded parameter rules");
        Self { rules: file.rules }
    }

    fn matches_unit(rule: &Rule, unit: &str) -> bool {
        unit_key(&rule.unit) == unit || rule.units.iter().any(|value| unit_key(value) == unit)
    }

    pub fn map(&self, name: &str, unit: &str) -> Mapped {
        self.map_with_aliases(name, unit, &BTreeMap::new())
    }

    /// A rule applies only when the name and the unit of the report both match.
    /// Anything else is `Otro` (1081) with the name and unit in `OT_PARAM`:
    /// a nearby code would report the value under another unit or index.
    pub fn map_with_aliases(
        &self,
        name: &str,
        unit: &str,
        aliases: &BTreeMap<String, String>,
    ) -> Mapped {
        let key = parameter_key(name);
        let shown = unit.trim().to_string();
        let wanted = unit_key(unit);
        let by_project: Vec<&Rule> = aliases
            .iter()
            .find(|(row, _)| parameter_key(row) == key)
            .map(|(_, target)| {
                let target = parameter_key(target);
                self.rules
                    .iter()
                    .filter(|rule| parameter_key(&rule.name) == target)
                    .collect()
            })
            .unwrap_or_default();
        let by_name: Vec<&Rule> = self
            .rules
            .iter()
            .filter(|rule| parameter_key(&rule.name) == key)
            .collect();
        let by_alias: Vec<&Rule> = self
            .rules
            .iter()
            .filter(|rule| rule.aliases.iter().any(|alias| parameter_key(alias) == key))
            .collect();
        for candidates in [&by_project, &by_name, &by_alias] {
            if candidates.is_empty() {
                continue;
            }
            if let Some(rule) = candidates
                .iter()
                .copied()
                .find(|rule| Self::matches_unit(rule, &wanted))
            {
                return Mapped {
                    code: rule.code,
                    ot_param: rule.ot.clone().unwrap_or_default(),
                    factor: rule.factor,
                    note: rule.note.clone().unwrap_or_default(),
                    unmapped: false,
                    unit_mismatch: false,
                    suggestion: None,
                    expected_unit: None,
                };
            }
        }
        let named = [&by_project, &by_name, &by_alias]
            .into_iter()
            .find(|rules| !rules.is_empty());
        let (unit_mismatch, expected_unit) = match named {
            Some(rules) => (
                true,
                Some(
                    rules
                        .iter()
                        .map(|rule| rule.unit.as_str())
                        .collect::<Vec<_>>()
                        .join(" / "),
                ),
            ),
            None => (false, None),
        };
        let suggestion = if unit_mismatch {
            None
        } else {
            let mut similar: Vec<&Rule> = self
                .rules
                .iter()
                .filter(|rule| {
                    Self::matches_unit(rule, &wanted)
                        && (looks_like(&parameter_key(&rule.name), &key)
                            || rule
                                .aliases
                                .iter()
                                .any(|alias| looks_like(&parameter_key(alias), &key)))
                })
                .collect();
            if similar.len() == 1 {
                Some(similar.remove(0).name.clone())
            } else {
                None
            }
        };
        Mapped {
            code: 1081,
            ot_param: ot_label(name, &shown),
            factor: None,
            note: if unit_mismatch {
                "la unidad del informe no coincide con la regla".to_string()
            } else {
                "sin regla de mapeo".to_string()
            },
            unmapped: true,
            unit_mismatch,
            suggestion,
            expected_unit,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn exact_name_and_unit_get_their_code() {
        let m = Mapping::groundwater();
        assert_eq!(m.map("ZINC TOTAL", "mg Zn/L").code, 1080);
        assert_eq!(m.map("**pH", "Unidades pH").code, 1077);
        assert_eq!(
            m.map("COLIFORMES TERMOTOLERANTES(fecales)", "NMP/100 mL")
                .code,
            1021
        );
        assert_eq!(m.map("NITRÓGENO KJELDAHL", "mg N/L").code, 1057);
    }

    #[test]
    fn nitrate_and_nitrite_are_converted_from_nitrogen() {
        let m = Mapping::groundwater();
        let nitrate = m.map("NITRATO", "mg N-NO3/L");
        assert_eq!((nitrate.code, nitrate.factor), (1050, Some(4.4268)));
        let nitrite = m.map("NITRITO", "mg N_NO2/L");
        assert_eq!((nitrite.code, nitrite.factor), (1051, Some(3.28454)));
    }

    #[test]
    fn reactive_phosphorus_is_orthophosphate_without_conversion() {
        let m = Mapping::groundwater();
        let mapped = m.map(
            "FOSFORO REACTIVO TOTAL(Leido como ortofosfato)",
            "mg P_PO4/L",
        );
        assert_eq!(mapped.code, 1058);
        assert_eq!(mapped.factor, None);
        assert_eq!(mapped.ot_param, "");
        assert!(!mapped.unmapped);
        assert!(mapped.note.contains("ortofosfato"), "{}", mapped.note);
        assert_eq!(m.map("FOSFORO REACTIVO TOTAL", "mg P-PO4/L").code, 1058);
    }

    #[test]
    fn ammonia_is_other_and_does_not_take_the_ammoniacal_nitrogen_code() {
        let m = Mapping::groundwater();
        let ammonia = m.map("AMONIACO", "mg NH3/L");
        assert_eq!(ammonia.code, 1081);
        assert_eq!(ammonia.ot_param, "Amoníaco, mg NH3/L");
        assert_eq!(ammonia.factor, None);
        let nitrogen = m.map("NITROGENO AMONIACAL", "mg N-NH3/L");
        assert_eq!(nitrogen.code, 1052);
        assert_eq!(nitrogen.factor, None);
        assert_eq!(nitrogen.ot_param, "");
    }

    #[test]
    fn ambiguous_parameters_are_other_with_their_own_unit() {
        let m = Mapping::groundwater();
        for (name, unit) in [
            ("PORCENTAJE DE SODIO POSIBLE PSP", "%"),
            ("SALINIDAD POTENCIAL", "meq/L"),
            ("FLUORURO", "mg F-/L"),
            ("NITRATO + NITRITO", "mg N/L"),
        ] {
            let mapped = m.map(name, unit);
            assert_eq!(mapped.code, 1081, "{name}");
            assert!(!mapped.ot_param.is_empty() && mapped.ot_param.chars().count() <= 50);
        }
    }

    #[test]
    fn a_long_name_is_shortened_but_the_unit_is_kept() {
        let m = Mapping::groundwater();
        let name = "PARAMETRO DE PRUEBA CON UN NOMBRE LARGUISIMO QUE NO ENTRA EN OT_PARAM";
        let mg = m.map(name, "mg/L");
        let meq = m.map(name, "meq/L");
        assert!(mg.ot_param.chars().count() <= 50, "{}", mg.ot_param);
        assert!(mg.ot_param.ends_with(", mg/L"), "{}", mg.ot_param);
        assert!(meq.ot_param.ends_with(", meq/L"), "{}", meq.ot_param);
        assert_ne!(mg.ot_param, meq.ot_param);
    }

    #[test]
    fn a_changed_unit_never_uses_the_code() {
        let mapped = Mapping::groundwater().map("SULFATOS", "meq/L");
        assert_eq!(mapped.code, 1081);
        assert!(mapped.unmapped);
    }

    #[test]
    fn names_tolerate_accents_case_punctuation_and_word_order() {
        let m = Mapping::groundwater();
        assert_eq!(m.map("SÓLIDOS DISUELTOS TOTALES", "mg/L").code, 1068);
        assert_eq!(m.map("solidos disueltos totales", "mg/L").code, 1068);
        assert_eq!(m.map("TOTALES DISUELTOS SOLIDOS", "mg/L").code, 1068);
        assert_eq!(m.map("ZINC-TOTAL", "mg Zn/L").code, 1080);
        assert_eq!(m.map("NITRÓGENO KJELDAHL", "mg N/L").code, 1057);
    }

    #[test]
    fn rule_aliases_and_unit_spellings_match() {
        let m = Mapping::groundwater();
        for (name, unit, code) in [
            ("SST", "mg/L", 1070),
            ("COLIFORMES FECALES", "NMP/100 mL", 1021),
            ("COLI FECALES", "NMP/100 mL", 1021),
            ("ALCALINIDAD TOTAL", "mg CaCO3/L", 1002),
            ("ALCALINIDAD TOTAL", "mg/L CaCO3", 1002),
            ("DUREZA TOTAL", "mg/L CaCO3", 1031),
            ("FOSFORO R. TOTAL", "mg P-PO4/L", 1058),
            ("FOSFORO REACTIVO", "mg P-PO4/L", 1058),
        ] {
            let mapped = m.map(name, unit);
            assert_eq!(mapped.code, code, "{name} ({unit})");
            assert!(!mapped.unmapped, "{name} ({unit})");
        }
        let permanganate = m.map("CONSUMO DE PERMANGANATO", "mg KMnO4/L");
        assert_eq!(permanganate.code, 1081);
        assert!(!permanganate.unmapped);
        assert_eq!(permanganate.ot_param, "Consumo de permanganato, mg KMnO4/L");
    }

    #[test]
    fn rules_printing_typos_and_joined_names_match() {
        let m = Mapping::groundwater();
        let carbonate = m.map("CARBONATO DE SODIO RESIDUAL", "meq/L");
        assert_eq!(carbonate.code, 1081);
        assert!(!carbonate.unmapped);
        assert_eq!(carbonate.ot_param, "Carbonato de sodio residual, meq/L");
        let joined = m.map("NITRATO+NITRITO", "mg N/L");
        assert_eq!(joined.code, 1081);
        assert!(!joined.unmapped);
        assert_eq!(joined.ot_param, "Nitrato + nitrito, mg N/L");
    }

    #[test]
    fn a_project_alias_matches_by_key_and_requires_the_rule_unit() {
        let m = Mapping::groundwater();
        let aliases: BTreeMap<String, String> = [(
            "nombre propio, del informe".to_string(),
            "SULFATOS".to_string(),
        )]
        .into_iter()
        .collect();
        let mapped = m.map_with_aliases("NOMBRE PROPIO DEL INFORME", "mg/L", &aliases);
        assert_eq!(mapped.code, 1072);
        assert!(!mapped.unmapped);
        let wrong = m.map_with_aliases("NOMBRE PROPIO DEL INFORME", "meq/L", &aliases);
        assert_eq!(wrong.code, 1081);
        assert!(wrong.unmapped);
        assert!(wrong.unit_mismatch);
        assert_eq!(wrong.suggestion, None);
    }

    #[test]
    fn a_one_letter_typo_is_not_matched_but_suggests_the_rule() {
        let m = Mapping::groundwater();
        let mapped = m.map("SULFATOSS", "mg/L");
        assert_eq!(mapped.code, 1081);
        assert!(mapped.unmapped);
        assert!(!mapped.unit_mismatch);
        assert_eq!(mapped.suggestion.as_deref(), Some("SULFATOS"));
        assert_eq!(mapped.ot_param, "SULFATOSS, mg/L");
        let wrong_unit = m.map("SULFATOSS", "meq/L");
        assert_eq!(wrong_unit.code, 1081);
        assert_eq!(wrong_unit.suggestion, None);
    }

    #[test]
    fn nitrite_maps_to_nitrite_and_unit_mismatch_never_suggests_nitrate() {
        let m = Mapping::groundwater();
        let nitrite = m.map("NITRITO", "mg N-NO2/L");
        assert_eq!((nitrite.code, nitrite.factor), (1051, Some(3.28454)));
        assert!(!nitrite.unmapped);
        assert_eq!(nitrite.suggestion, None);
        let wrong_unit = m.map("NITRITO", "mg N-NO3/L");
        assert_eq!(wrong_unit.code, 1081);
        assert!(wrong_unit.unmapped);
        assert!(wrong_unit.unit_mismatch);
        assert_eq!(wrong_unit.suggestion, None);
    }

    #[test]
    fn rules_only_use_real_codes() {
        let schemas = crate::Schemas::embedded();
        let codes: Vec<&str> = schemas.domains["Dom_Parametro"]
            .iter()
            .map(|v| v.code.as_str())
            .collect();
        for rule in &Mapping::groundwater().rules {
            assert!(
                codes.contains(&rule.code.to_string().as_str()),
                "{}",
                rule.name
            );
            assert_eq!(rule.code == 1081, rule.ot.is_some(), "{}", rule.name);
            assert!(rule.ot.as_deref().map_or(0, |o| o.chars().count()) <= 50);
        }
    }
}
