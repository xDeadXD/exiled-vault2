use tauri::{AppHandle, State};

use crate::cheatsheets::{CheatSheetsPayload, CheatSheetsService};
use crate::db::{Database, UpsertWaystoneRegexPreset, WaystoneRegexPresetRecord};
use crate::error::AppResult;
use crate::obs::{ObsRuntimeStatus, ObsService, ObsTestResult};
use crate::waystone::{
    compile_waystone_regex, compile_waystone_regex_for_locale, CompiledWaystoneRegex,
    WaystoneCatalog, WaystoneRegexSelection, WaystoneService,
};

#[tauri::command]
pub fn waystone_get_catalog(waystone: State<'_, WaystoneService>) -> WaystoneCatalog {
    waystone.load_catalog()
}

#[tauri::command]
pub fn waystone_compile_regex(
    db: State<'_, Database>,
    waystone: State<'_, WaystoneService>,
    selection: WaystoneRegexSelection,
) -> CompiledWaystoneRegex {
    let catalog = waystone.load_catalog();
    let lang = db.get_settings().ok().map(|s| s.game_language);
    compile_waystone_regex_for_locale(&catalog, &selection, lang.as_deref())
}

#[tauri::command]
pub fn waystone_list_presets(db: State<'_, Database>) -> AppResult<Vec<WaystoneRegexPresetRecord>> {
    db.list_waystone_regex_presets()
}

#[tauri::command]
pub fn waystone_save_preset(
    db: State<'_, Database>,
    waystone: State<'_, WaystoneService>,
    preset: UpsertWaystoneRegexPreset,
) -> AppResult<WaystoneRegexPresetRecord> {
    let catalog = waystone.load_catalog();
    let compiled = compile_waystone_regex(
        &catalog,
        &WaystoneRegexSelection {
            avoid_mod_ids: preset.avoid_mod_ids.clone(),
            want_mod_ids: preset.want_mod_ids.clone(),
            custom_include: preset.custom_include.clone(),
            custom_exclude: preset.custom_exclude.clone(),
            min_iir: preset.min_iir,
            min_pack_size: preset.min_pack_size,
            min_waystone_chance: preset.min_waystone_chance,
        },
    );
    let mut normalized = preset;
    normalized.generated_regex = compiled.regex;
    normalized.char_count = compiled.char_count as i32;
    db.save_waystone_regex_preset(&normalized)
}

#[tauri::command]
pub fn waystone_rename_preset(
    db: State<'_, Database>,
    id: i64,
    new_name: String,
) -> AppResult<WaystoneRegexPresetRecord> {
    db.rename_waystone_regex_preset(id, &new_name)
}

#[tauri::command]
pub fn waystone_delete_preset(db: State<'_, Database>, id: i64) -> AppResult<()> {
    db.delete_waystone_regex_preset(id)
}

#[tauri::command]
pub fn cheatsheets_get_data(cheatsheets: State<'_, CheatSheetsService>) -> CheatSheetsPayload {
    cheatsheets.load_payload()
}

#[tauri::command]
pub fn obs_get_status(
    db: State<'_, Database>,
    obs: State<'_, ObsService>,
) -> AppResult<ObsRuntimeStatus> {
    obs.get_status(&db)
}

#[tauri::command]
pub fn obs_save_password(
    db: State<'_, Database>,
    obs: State<'_, ObsService>,
    password: String,
) -> AppResult<ObsRuntimeStatus> {
    obs.save_password(&db, &password)
}

#[tauri::command]
pub fn obs_clear_password(
    db: State<'_, Database>,
    obs: State<'_, ObsService>,
) -> AppResult<ObsRuntimeStatus> {
    obs.clear_password(&db)
}

#[tauri::command]
pub async fn obs_test_connection(
    app: AppHandle,
    db: State<'_, Database>,
    obs: State<'_, ObsService>,
    host: Option<String>,
    port: Option<u16>,
    password: Option<String>,
) -> AppResult<ObsTestResult> {
    obs.test_connection_and_save_replay(&app, &db, host, port, password)
        .await
}
