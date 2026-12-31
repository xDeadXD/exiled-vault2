use crate::{
    build_advisor::{
        codec,
        evaluator::{BuildUpgradeEvaluator, EstimateEvaluator, PreparedBuild},
        facts, files,
        storage::{Index, Profile, Snapshot, Writer, STALE},
        xml, Preferences, Result,
    },
    db::Database,
    mapping::MappingService,
    state::emit_to_main_and_hud,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{Manager, Window};
use tauri_plugin_dialog::DialogExt;
use uuid::Uuid;

const DENIED: &str = "Open Builds from Settings.";
const ERROR: &str = "Couldn't open the build library.";
struct Preview {
    token: String,
    league: String,
    xml: String,
    created: Instant,
}
struct Discovery {
    paths: HashMap<String, (PathBuf, u64)>,
    created: Instant,
}
static PREVIEW: Mutex<Option<Preview>> = Mutex::new(None);
static DISCOVERY: Mutex<Option<Discovery>> = Mutex::new(None);
static FETCH: Mutex<Option<(String, tokio::sync::oneshot::Sender<()>)>> = Mutex::new(None);
static CACHE: Mutex<Option<(String, Arc<PreparedBuild>)>> = Mutex::new(None);

fn main_only(w: &Window) -> Result<()> {
    if w.label() == "main" {
        Ok(())
    } else {
        Err(DENIED)
    }
}
fn root(w: &Window) -> Result<PathBuf> {
    Ok(w.app_handle()
        .path()
        .app_data_dir()
        .map_err(|_| ERROR)?
        .join("builds"))
}
fn scope(w: &Window) -> Result<(String, Option<String>, bool)> {
    let settings = w.state::<Database>().get_settings().map_err(|_| ERROR)?;
    let who = w
        .state::<MappingService>()
        .advisor_identity(&settings.league);
    Ok((
        settings.league,
        who,
        settings.upgrade_comparison_enabled == Some(true),
    ))
}
async fn background<T: Send + 'static>(
    f: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|_| ERROR)?
}

#[tauri::command]
pub async fn pob2_detect_local(
    window: Window,
    browse: bool,
) -> Result<Option<files::Installation>> {
    main_only(&window)?;
    background(move || {
        if !browse {
            return Ok(files::detect());
        }
        let path = window
            .dialog()
            .file()
            .blocking_pick_folder()
            .and_then(|f| f.into_path().ok())
            .ok_or("No folder chosen.")?;
        Ok(files::inspect(&path))
    })
    .await
}
#[tauri::command]
pub async fn build_discover(window: Window) -> Result<Vec<Value>> {
    main_only(&window)?;
    background(move || {
        let path = window
            .app_handle()
            .path()
            .document_dir()
            .map_err(|_| ERROR)?
            .join("Path of Building (PoE2)")
            .join("Builds");
        let mut paths = HashMap::new();
        let mut results = vec![];
        if files::checked(&path).is_ok() {
            for e in std::fs::read_dir(&path)
                .map_err(|_| ERROR)?
                .take(4096)
                .flatten()
            {
                if paths.len() >= 100 {
                    break;
                }
                let file = e.path();
                if !file
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("xml"))
                {
                    continue;
                }
                if let Ok(id) = files::file_identity(&file) {
                    let token = Uuid::new_v4().to_string();
                    results.push(json!({"token":token,"name":e.file_name().to_string_lossy()}));
                    paths.insert(token, (file, id));
                }
            }
        }
        *DISCOVERY.lock().map_err(|_| ERROR)? = Some(Discovery {
            paths,
            created: Instant::now(),
        });
        Ok(results)
    })
    .await
}

#[tauri::command]
pub fn build_import_cancel(window: Window, token: String) -> Result<()> {
    main_only(&window)?;
    if let Some((_, cancel)) = FETCH
        .lock()
        .map_err(|_| ERROR)?
        .take_if(|(id, _)| id == &token)
    {
        let _ = cancel.send(());
    }
    PREVIEW
        .lock()
        .map_err(|_| ERROR)?
        .take_if(|p| p.token == token);
    Ok(())
}
#[tauri::command]
pub async fn build_import_preview(
    window: Window,
    source: String,
    input: String,
    token: String,
) -> Result<Value> {
    main_only(&window)?;
    if Uuid::parse_str(&token).is_err() || input.len() > 2796204 {
        return Err(ERROR);
    }
    let (league, _, _) = scope(&window)?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    {
        let mut fetch = FETCH.lock().map_err(|_| ERROR)?;
        if fetch.is_some() {
            return Err("Finish or cancel the current import first.");
        }
        *fetch = Some((token.clone(), tx));
    }
    PREVIEW.lock().map_err(|_| ERROR)?.take();
    let job = async {
        let text = if source == "url" {
            codec::fetch(&input).await?
        } else {
            input
        };
        let w = window.clone();
        background(move || {
            let data = match source.as_str() {
                "url" | "code" => codec::decode(&text)?,
                "pickXml" => {
                    let path = w
                        .dialog()
                        .file()
                        .add_filter("PoB2 XML", &["xml"])
                        .blocking_pick_file()
                        .and_then(|p| p.into_path().ok())
                        .ok_or("No file chosen.")?;
                    files::read_xml(&path, None)?
                }
                "discovered" => {
                    let (path, id) = DISCOVERY
                        .lock()
                        .map_err(|_| ERROR)?
                        .as_ref()
                        .filter(|d| d.created.elapsed() < Duration::from_secs(120))
                        .and_then(|d| d.paths.get(&text))
                        .cloned()
                        .ok_or(STALE)?;
                    files::read_xml(&path, Some(id))?
                }
                _ => return Err(ERROR),
            };
            let parsed = xml::parse(&data)?;
            Ok((data, parsed))
        })
        .await
    };
    let result = tokio::select! {r=job=>r,_=rx=>Err(STALE)};
    let mut fetch = FETCH.lock().map_err(|_| ERROR)?;
    if fetch.take_if(|(key, _)| *key == token).is_none() || scope(&window)?.0 != league {
        return Err(STALE);
    }
    let (data, parsed) = result?;
    *PREVIEW.lock().map_err(|_| ERROR)? = Some(Preview {
        league,
        token,
        xml: data,
        created: Instant::now(),
    });
    Ok(json!(parsed))
}

#[tauri::command]
pub async fn build_list(window: Window) -> Result<Value> {
    main_only(&window)?;
    background(move || {
        let (league, who, enabled) = scope(&window)?;
        let db = window.state::<Database>();
        let (idx, _) = Index::read(&db)?;
        let active = idx.active(&league, who.as_deref()).map(|p| &p.id);
        let profiles: Vec<_> = idx
            .profiles
            .iter()
            .filter(|p| p.league == league)
            .map(|p| {
                json!({
                    "id": p.id, "rev": p.rev, "label": p.label,
                    "binding": p.binding, "active": p.active, "updatedAt": p.updated_at,
                })
            })
            .collect();
        Ok(json!({
            "generation": idx.generation, "league": league, "who": who,
            "enabled": enabled, "active": active, "profiles": profiles,
        }))
    })
    .await
}
#[tauri::command]
pub async fn build_get(window: Window, id: String) -> Result<Value> {
    main_only(&window)?;
    background(move || {
        let (league, _, _) = scope(&window)?;
        let (idx, _) = Index::read(&window.state::<Database>())?;
        let p = idx
            .profiles
            .iter()
            .find(|p| p.id == id && p.league == league)
            .ok_or(STALE)?;
        let s = p.load(&root(&window)?)?;
        let b = s.prepare()?;
        Ok(json!({
            "base": b.base, "current": b.current, "preferences": b.preferences,
            "overrides": s.overrides.keys().collect::<Vec<_>>(),
        }))
    })
    .await
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Mutation {
    Import {
        token: String,
        label: String,
        binding: Option<String>,
        enable: bool,
        preferences: Preferences,
    },
    Enable {
        enable: bool,
    },
    Select,
    Clear,
    Delete,
    Options {
        preferences: Preferences,
    },
    Override {
        slot: String,
        text: Option<String>,
    },
}
#[tauri::command]
pub async fn build_change(
    window: Window,
    league: String,
    generation: u64,
    id: Option<String>,
    rev: Option<u64>,
    change: Mutation,
) -> Result<()> {
    main_only(&window)?;
    background(move || {
        let db = window.state::<Database>();
        let path = root(&window)?;
        let mut w = Writer::begin(&db, path.clone(), generation)?;
        let (current, who, enabled) = scope(&window)?;
        if current != league {
            return Err(STALE);
        }
        match change {
            Mutation::Import {
                token,
                label,
                binding,
                enable,
                preferences,
            } => {
                if binding.is_some() && binding != who {
                    return Err(STALE);
                }
                let preview = PREVIEW
                    .lock()
                    .map_err(|_| ERROR)?
                    .take_if(|p| {
                        p.token == token
                            && p.league == league
                            && p.created.elapsed() < Duration::from_secs(120)
                    })
                    .ok_or("Preview expired. Import again.")?;
                w.save(
                    Profile::new(league, binding, label.trim().into()),
                    Snapshot::imported(preview.xml, preferences),
                    enable.then_some(true),
                )?
            }
            Mutation::Enable { enable } => {
                if enable && w.index.active(&league, who.as_deref()).is_none() {
                    return Err("Select a build first.");
                }
                w.commit(Some(enable))?
            }
            action => {
                let p = w
                    .index
                    .profiles
                    .iter()
                    .find(|p| {
                        Some(&p.id) == id.as_ref() && Some(p.rev) == rev && p.league == league
                    })
                    .cloned()
                    .ok_or(STALE)?;
                match action {
                    Mutation::Select => {
                        if p.binding.is_some() && p.binding != who {
                            return Err("Switch to this character first.");
                        }
                        p.load(&path)?.prepare()?;
                        w.index.select(&p);
                        w.commit(None)?
                    }
                    Mutation::Clear | Mutation::Delete => {
                        if matches!(action, Mutation::Delete) {
                            w.index.profiles.retain(|x| x.id != p.id)
                        } else {
                            for other in &mut w.index.profiles {
                                if other.id == p.id {
                                    other.active = false
                                }
                            }
                        }
                        w.commit(None)?
                    }
                    _ => {
                        let mut s = p.load(&path)?;
                        match action {
                            Mutation::Options { preferences } => s.preferences = preferences,
                            Mutation::Override { slot, text } => {
                                if !facts::slot_supported(&slot) {
                                    return Err(STALE);
                                }
                                if let Some(raw) = text {
                                    s.overrides.insert(slot, raw);
                                } else {
                                    s.overrides.remove(&slot);
                                }
                            }
                            _ => return Err(ERROR),
                        }
                        w.save(p, s, None)?
                    }
                }
            }
        }
        CACHE.lock().map_err(|_| ERROR)?.take();
        let settings = db.get_settings().map_err(|_| ERROR)?;
        if enabled != settings.upgrade_comparison_enabled.is_some() {
            emit_to_main_and_hud(window.app_handle(), "settings-updated", &settings)
        }
        emit_to_main_and_hud(
            window.app_handle(),
            "build-advisor-changed",
            &json!({"generation":generation+1,"reason":"profile"}),
        );
        Ok(())
    })
    .await
}

fn context(w: &Window) -> Result<Option<(String, Profile)>> {
    if !matches!(w.label(), "main" | "hud") {
        return Err(DENIED);
    }
    let (league, who, enabled) = scope(w)?;
    if !enabled {
        return Ok(None);
    }
    let db = w.state::<Database>();
    let (idx, _) = Index::read(&db)?;
    let lang = db.get_settings().map_err(|_| ERROR)?.game_language;
    Ok(idx.active(&league, who.as_deref()).map(|p| {
        let token = json!([idx.generation, p.id, p.rev, league, who, lang]).to_string();
        (format!("{:x}", Sha256::digest(token)), p.clone())
    }))
}
fn prepared(w: &Window, token: &str, p: &Profile) -> Result<Arc<PreparedBuild>> {
    if let Some((_, b)) = CACHE
        .lock()
        .map_err(|_| ERROR)?
        .as_ref()
        .filter(|(k, _)| k == token)
    {
        return Ok(b.clone());
    }
    let b = Arc::new(p.load(&root(w)?)?.prepare()?);
    let mut cache = CACHE.lock().map_err(|_| ERROR)?;
    if !context(w)?.is_some_and(|(t, _)| t == token) {
        return Err(STALE);
    }
    *cache = Some((token.into(), b.clone()));
    Ok(b)
}
#[tauri::command]
pub async fn build_context(window: Window) -> Result<Value> {
    background(move || {
        let Some((token, p)) = context(&window)? else {
            CACHE.lock().map_err(|_| ERROR)?.take();
            return Ok(Value::Null);
        };
        let b = prepared(&window, &token, &p)?;
        Ok(json!({"token":token,"preferences":b.preferences}))
    })
    .await
}
#[derive(Deserialize)]
#[serde(tag = "source", rename_all = "camelCase", deny_unknown_fields)]
pub enum Candidate {
    Clipboard { text: String },
    Listing { json: String, twice: bool },
}
#[tauri::command]
pub async fn build_compare_batch(
    window: Window,
    token: String,
    candidates: Vec<Candidate>,
    actual: bool,
) -> Result<Value> {
    if token.len() != 64
        || candidates.is_empty()
        || candidates.len() > 16
        || candidates
            .iter()
            .map(|c| match c {
                Candidate::Clipboard { text } => text.len(),
                Candidate::Listing { json, .. } => json.len(),
            })
            .sum::<usize>()
            > 524288
    {
        return Err(ERROR);
    }
    background(move || {
        let (_, p) = context(&window)?
            .filter(|(t, _)| t == &token)
            .ok_or(STALE)?;
        let b = prepared(&window, &token, &p)?;
        let responses: Vec<_> = candidates
            .into_iter()
            .map(|entry| {
                let facts = match entry {
                    Candidate::Clipboard { text } => facts::clipboard(&text),
                    Candidate::Listing { json, twice } => facts::listing(&json, twice),
                };
                facts
                    .map(|g| EstimateEvaluator.evaluate(&b, &g, actual))
                    .unwrap_or_default()
            })
            .collect();
        if !context(&window)?.is_some_and(|(t, _)| t == token) {
            return Err(STALE);
        }
        Ok(json!(responses))
    })
    .await
}
