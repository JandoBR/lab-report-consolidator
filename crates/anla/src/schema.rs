use std::collections::BTreeMap;

use serde::Deserialize;

const MAY_STAY_EMPTY: &[&str] = &[
    "LIM_DETECC",
    "VEREDA",
    "NIV_ESTAT",
    "NIV_DINAM",
    "MET_ME_NIV",
    "ERRO_ANALI",
];

#[derive(Debug, Clone, Deserialize)]
pub struct Field {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub size: Option<u32>,
    pub description: String,
    pub domain: Option<String>,
    pub obligation: String,
}

impl Field {
    pub fn is_numeric(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "Double" | "Single" | "Integer" | "SmallInteger"
        )
    }

    pub fn is_integer(&self) -> bool {
        matches!(self.kind.as_str(), "Integer" | "SmallInteger")
    }

    pub fn is_required(&self) -> bool {
        self.obligation == "Obligatorio" && !MAY_STAY_EMPTY.contains(&self.name.as_str())
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct TableSchema {
    pub table: String,
    pub source_sheet: String,
    pub fields: Vec<Field>,
}

#[derive(Debug, Clone, Deserialize, serde::Serialize)]
pub struct DomainValue {
    pub code: String,
    pub description: String,
}

pub type Domains = BTreeMap<String, Vec<DomainValue>>;

#[derive(Debug, Clone)]
pub struct Schemas {
    pub punto: TableSchema,
    pub muestreo: TableSchema,
    pub param: TableSchema,
    pub domains: Domains,
}

impl Schemas {
    /// The groundwater schemas embedded at build time.
    pub fn embedded() -> Self {
        let load = |text: &str| serde_json::from_str(text).expect("embedded ANLA schema");
        Self {
            punto: load(include_str!("../schema/PuntoMuestreoAguaSubter.json")),
            muestreo: load(include_str!("../schema/MuestreoFisicoquimSubterTB.json")),
            param: load(include_str!("../schema/ParamFisicoquimSubterTB.json")),
            domains: serde_json::from_str(include_str!("../schema/domains.json"))
                .expect("embedded ANLA domains"),
        }
    }

    pub fn tables(&self) -> [&TableSchema; 3] {
        [&self.punto, &self.muestreo, &self.param]
    }
}

/// Upper-case text without accents, for comparing names.
pub(crate) fn fold(text: &str) -> String {
    consucaribe_engine::models::strip_accents(text)
        .to_uppercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
