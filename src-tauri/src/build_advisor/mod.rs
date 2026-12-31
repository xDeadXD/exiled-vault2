pub mod codec;
pub mod evaluator;
pub mod facts;
mod weapon;
pub mod xml;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Result<T> = std::result::Result<T, &'static str>;
pub type Values = BTreeMap<String, f64>;

#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Gear {
    pub name: String,
    pub kind: String,
    pub raw: Values,
    pub q20: Values,
    pub requirements: Values,
    pub uncertain: bool,
    pub active: bool,
    pub reconstructed: bool,
}

#[derive(Default, Clone, Serialize, Deserialize, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Build {
    pub class_name: String,
    pub ascendancy: String,
    pub level: Option<u32>,
    pub skill: String,
    pub skill_level: Option<u32>,
    pub inferred_offence: String,
    pub single_skill: bool,
    pub conflict: bool,
    pub item_set: String,
    pub weapon_set: u8,
    pub skill_set: String,
    pub tree: String,
    pub config: String,
    pub stats: Values,
    pub gear: BTreeMap<String, Gear>,
}

#[derive(Default, Clone, Serialize, Deserialize, Debug)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Preferences {
    pub listings: bool,
    pub primary: String,
    pub offence: String,
    pub actual: bool,
}
pub mod files;
pub mod storage;
