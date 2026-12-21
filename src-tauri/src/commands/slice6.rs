use tauri::{AppHandle, State};

use crate::cheatsheets::{CheatSheetsPayload, CheatSheetsService};
use crate::db::{Database, UpsertWaystoneRegexPreset, WaystoneRegexPresetRecord};
use crate::error::{AppError, AppResult};
use crate::obs::{ObsRuntimeStatus, ObsService, ObsTestResult};
use crate::waystone::{
    compile_waystone_regex_for_locale, evaluate_waystone_tooltip, CompiledWaystoneRegex,
    WaystoneCatalog, WaystoneRegexSelection, WaystoneService, WaystoneTestResult,
};

fn recompile_preset_record_for_view(
    catalog: &WaystoneCatalog,
    game_language: Option<&str>,
    mut record: WaystoneRegexPresetRecord,
) -> WaystoneRegexPresetRecord {
    if record.needs_review {
        record.generated_regex.clear();
        record.char_count = 0;
        return record;
    }
    let compiled = compile_waystone_regex_for_locale(catalog, &record.to_selection(), game_language);
    if compiled.errors.is_empty() {
        record.generated_regex = compiled.regex;
        record.char_count = compiled.char_count as i32;
    } else {
        record.needs_review = true;
        record.sidecar_warning = Some(compiled.errors[0].message.clone());
        record.generated_regex.clear();
        record.char_count = 0;
    }
    record
}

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
pub fn waystone_test_regex(
    db: State<'_, Database>,
    waystone: State<'_, WaystoneService>,
    selection: WaystoneRegexSelection,
    tooltip: String,
) -> WaystoneTestResult {
    let catalog = waystone.load_catalog();
    let lang = db.get_settings().ok().map(|s| s.game_language);
    evaluate_waystone_tooltip(&catalog, &selection, &tooltip, lang.as_deref())
}

#[tauri::command]
pub fn waystone_list_presets(
    db: State<'_, Database>,
    waystone: State<'_, WaystoneService>,
) -> AppResult<Vec<WaystoneRegexPresetRecord>> {
    let catalog = waystone.load_catalog();
    let lang = db.get_settings().ok().map(|s| s.game_language);
    let rows = db.list_waystone_regex_presets()?;
    Ok(rows
        .into_iter()
        .map(|row| recompile_preset_record_for_view(&catalog, lang.as_deref(), row))
        .collect())
}

#[tauri::command]
pub fn waystone_save_preset(
    db: State<'_, Database>,
    waystone: State<'_, WaystoneService>,
    preset: UpsertWaystoneRegexPreset,
) -> AppResult<WaystoneRegexPresetRecord> {
    let catalog = waystone.load_catalog();
    let lang = db.get_settings().ok().map(|s| s.game_language);
    let selection = preset.to_selection();
    let compiled = compile_waystone_regex_for_locale(&catalog, &selection, lang.as_deref());
    if let Some(first_err) = compiled.errors.first() {
        return Err(AppError::InvalidInput(first_err.message.clone()));
    }
    if compiled.exceeds_limit || compiled.exceeds_utf16_limit {
        return Err(AppError::InvalidInput(
            compiled.warning.unwrap_or_else(|| {
                format!(
                    "Search exceeds PoE 2's {} character limit and cannot be saved.",
                    compiled.max_chars
                )
            }),
        ));
    }

    let mut normalized = preset;
    normalized.generated_regex = compiled.regex;
    normalized.char_count = compiled.char_count as i32;
    let saved = db.save_waystone_regex_preset(&normalized)?;
    Ok(recompile_preset_record_for_view(
        &catalog,
        lang.as_deref(),
        saved,
    ))
}

#[tauri::command]
pub fn waystone_rename_preset(
    db: State<'_, Database>,
    waystone: State<'_, WaystoneService>,
    id: i64,
    new_name: String,
) -> AppResult<WaystoneRegexPresetRecord> {
    let catalog = waystone.load_catalog();
    let lang = db.get_settings().ok().map(|s| s.game_language);
    let renamed = db.rename_waystone_regex_preset(id, &new_name)?;
    Ok(recompile_preset_record_for_view(
        &catalog,
        lang.as_deref(),
        renamed,
    ))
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
