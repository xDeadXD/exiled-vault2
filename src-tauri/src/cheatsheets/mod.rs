use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::error::{AppError, AppResult};

const BUILTIN_CHEATSHEETS_JSON: &str = include_str!("../../../data/cheatsheets_poe2.json");

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheatSheetSocketableEntry {
    pub id: String,
    pub name: String,
    /// `"Rune" | "Soul Core" | "Idol"`
    pub kind: String,
    pub icon_url: String,
    pub martial_weapon: String,
    pub armour: String,
    pub caster_or_other: String,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheatSheetBossEntry {
    pub id: String,
    pub name: String,
    pub realm: String,
    pub entry_key: String,
    pub icon_url: String,
    pub how_to_obtain: String,
    #[serde(default)]
    pub key_mechanics: Vec<String>,
    #[serde(default)]
    pub notable_drops: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheatSheetItemStateEntry {
    pub id: String,
    pub title: String,
    pub badge: String,
    pub icon_url: String,
    pub summary: String,
    #[serde(default)]
    pub bullets: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheatSheetTabletEntry {
    pub id: String,
    pub name: String,
    pub mechanic: String,
    pub icon_url: String,
    pub effect: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheatSheetOmenEntry {
    pub id: String,
    pub name: String,
    pub icon_url: String,
    pub trigger: String,
    pub effect: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheatSheetEssenceEntry {
    pub id: String,
    pub name: String,
    pub domain: String,
    pub icon_url: String,
    pub effect: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheatSheetsData {
    pub version: String,
    pub game: String,
    #[serde(default)]
    pub socketables: Vec<CheatSheetSocketableEntry>,
    #[serde(default)]
    pub pinnacle_bosses: Vec<CheatSheetBossEntry>,
    #[serde(default)]
    pub item_states: Vec<CheatSheetItemStateEntry>,
    #[serde(default)]
    pub tablets: Vec<CheatSheetTabletEntry>,
    #[serde(default)]
    pub omens: Vec<CheatSheetOmenEntry>,
    #[serde(default)]
    pub essences: Vec<CheatSheetEssenceEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheatSheetsPayload {
    pub data: CheatSheetsData,
    pub using_user_override: bool,
    pub override_dir: String,
}

pub struct CheatSheetsService {
    data_dir: PathBuf,
    builtin: CheatSheetsData,
}

impl CheatSheetsService {
    pub fn new(data_dir: PathBuf) -> AppResult<Self> {
        let builtin: CheatSheetsData = serde_json::from_str(BUILTIN_CHEATSHEETS_JSON)
            .map_err(|e| AppError::InvalidInput(format!("Invalid built-in cheatsheets_poe2.json: {e}")))?;
        Ok(Self { data_dir, builtin })
    }

    pub fn load_payload(&self) -> CheatSheetsPayload {
        let override_path = self.data_dir.join("cheatsheets_poe2.json");
        if override_path.is_file() {
            match std::fs::read_to_string(&override_path)
                .ok()
                .and_then(|raw| serde_json::from_str::<CheatSheetsData>(&raw).ok())
            {
                Some(parsed) if !parsed.socketables.is_empty() => {
                    return CheatSheetsPayload {
                        data: parsed,
                        using_user_override: true,
                        override_dir: self.data_dir.to_string_lossy().to_string(),
                    };
                }
                _ => {
                    warn!(
                        "Ignoring invalid user override at {:?}; using built-in PoE 2 Cheat Sheets.",
                        override_path
                    );
                }
            }
        }

        CheatSheetsPayload {
            data: self.builtin.clone(),
            using_user_override: false,
            override_dir: self.data_dir.to_string_lossy().to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_cheatsheets_validate_strictly_poe2_and_allowed_icon_hosts() {
        let data: CheatSheetsData =
            serde_json::from_str(BUILTIN_CHEATSHEETS_JSON).expect("parse cheatsheets_poe2.json");
        assert!(data.socketables.len() >= 25);
        assert_eq!(data.pinnacle_bosses.len(), 7);
        assert!(data.omens.len() >= 10);
        assert!(data.essences.len() >= 10);

        let lower = BUILTIN_CHEATSHEETS_JSON.to_ascii_lowercase();
        assert!(!lower.contains("crafting bench"));
        assert!(!lower.contains("elemental reflect"));
        assert!(!lower.contains("physical reflect"));
        assert!(!lower.contains("labyrinth"));

        for s in &data.socketables {
            assert!(s.icon_url.starts_with("https://web.poecdn.com/gen/image/"));
        }
        for b in &data.pinnacle_bosses {
            assert!(b.icon_url.starts_with("https://web.poecdn.com/gen/image/"));
        }
        for o in &data.omens {
            assert!(o.icon_url.starts_with("https://web.poecdn.com/gen/image/"));
        }
    }
}
