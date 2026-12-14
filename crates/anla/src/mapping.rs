use regex::Regex;
use serde::Deserialize;

use crate::schema::fold;

#[derive(Debug, Clone, Deserialize)]
struct Rule {
    #[serde(rename = "match")]
    name: String,
    unit: String,
    code: u32,
    factor: Option<f64>,
    ot: Option<String>,
    note: Option<String>,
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
}

pub struct Mapping {
    rules: Vec<Rule>,
}

pub(crate) fn name_key(name: &str) -> String {
    static PAREN: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let paren = PAREN.get_or_init(|| Regex::new(r"\([^)]*\)").unwrap());
    let text = paren.replace_all(name, " ").replace('*', " ");
    fold(&text)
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

    /// A rule applies only when the name and the unit of the report both match.
    /// Anything else is `Otro` (1081) with the name and unit in `OT_PARAM`:
    /// a nearby code would report the value under another unit or index.
    pub fn map(&self, name: &str, unit: &str) -> Mapped {
        let key = name_key(name);
        let shown = unit.trim().to_string();
        let unit = unit_key(unit);
        let by_name: Vec<&Rule> = self.rules.iter().filter(|r| fold(&r.name) == key).collect();
        if let Some(rule) = by_name.iter().find(|r| unit_key(&r.unit) == unit) {
            return Mapped {
                code: rule.code,
                ot_param: rule.ot.clone().unwrap_or_default(),
                factor: rule.factor,
                note: rule.note.clone().unwrap_or_default(),
                unmapped: false,
            };
        }
        Mapped {
            code: 1081,
            ot_param: ot_label(name, &shown),
            factor: None,
            note: if by_name.is_empty() {
                "sin regla de mapeo".to_string()
            } else {
                "la unidad del informe no coincide con la regla".to_string()
            },
            unmapped: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
