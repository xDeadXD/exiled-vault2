use super::{
    evaluator::{legal, PreparedBuild, Slots},
    facts, files, xml, Preferences, Result,
};
use crate::{
    auth::dpapi,
    db::{unix_timestamp, Database},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};
use uuid::Uuid;
pub const KEY: &str = "build_advisor:index:v1";
const BAD: &str = "Re-import build. This snapshot is unavailable.";
const IO: &str = "Couldn't save the build. Check available space and try again.";
const MIB: usize = 1 << 20;
pub const STALE: &str = "Build changed. Refresh and try again.";

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub rev: u64,
    pub league: String,
    pub binding: Option<String>,
    pub label: String,
    pub updated_at: i64,
    pub active: bool,
    sha256: String,
}
#[derive(Serialize, Deserialize, Default)]
pub struct Index {
    pub schema: u8,
    pub generation: u64,
    pub profiles: Vec<Profile>,
}
#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Snapshot {
    #[serde(skip)]
    pub xml: String,
    pub overrides: BTreeMap<String, String>,
    pub preferences: Preferences,
    id: String,
    rev: u64,
    schema: u8,
}
impl Snapshot {
    pub fn imported(xml: String, preferences: Preferences) -> Self {
        Self {
            xml,
            preferences,
            ..Default::default()
        }
    }
    pub fn prepare(&self) -> Result<PreparedBuild> {
        if !matches!(
            self.preferences.offence.as_str(),
            "" | "off" | "attack" | "alternating" | "spell"
        ) || !self.preferences.primary.is_empty()
            && !facts::RULES.guards.contains_key(&self.preferences.primary)
        {
            return Err(BAD);
        }
        let base = xml::parse(&self.xml)?;
        let mut overrides = Slots::new();
        for (slot, raw) in &self.overrides {
            let g = facts::clipboard(raw)?;
            if !facts::slot_supported(slot) {
                return Err(BAD);
            }
            overrides.insert(slot.clone(), g);
        }
        let prepared = PreparedBuild::new(base, overrides, self.preferences.clone());
        for slot in self.overrides.keys() {
            if !legal(&prepared.current, slot, &prepared.current[slot].kind) {
                return Err("Check the slot and weapon pairing.");
            }
        }
        Ok(prepared)
    }
}
fn hash(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}
fn valid_id(id: &str) -> bool {
    Uuid::parse_str(id).is_ok_and(|u| u.to_string() == id && u.get_version_num() == 4)
}
impl Profile {
    pub fn new(league: String, binding: Option<String>, label: String) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            rev: 0,
            league,
            binding,
            label,
            updated_at: 0,
            active: true,
            sha256: String::new(),
        }
    }
    fn path(&self, root: &Path) -> PathBuf {
        root.join(&self.id).join(format!("{}.evb", self.rev))
    }
    pub fn load(&self, root: &Path) -> Result<Snapshot> {
        if !valid_id(&self.id) {
            return Err(BAD);
        }
        let bytes = files::read(&self.path(root), 11 * MIB, None).map_err(|_| BAD)?;
        if hash(&bytes) != self.sha256 {
            return Err(BAD);
        }
        let plain = dpapi::unprotect_bytes(&bytes).map_err(|_| BAD)?;
        if plain.len() < 5 || plain.len() > 10 * MIB {
            return Err(BAD);
        }
        let len = u32::from_le_bytes(plain[..4].try_into().map_err(|_| BAD)?) as usize;
        if len > 8 * MIB || len + 4 >= plain.len() {
            return Err(BAD);
        }
        let mut s: Snapshot = serde_json::from_slice(&plain[len + 4..]).map_err(|_| BAD)?;
        if s.schema != 1 || s.id != self.id || s.rev != self.rev {
            return Err(BAD);
        }
        s.xml = String::from_utf8(plain[4..len + 4].to_vec()).map_err(|_| BAD)?;
        Ok(s)
    }
}
impl Index {
    pub fn read(db: &Database) -> Result<(Self, Option<String>)> {
        let value = db.get_raw_app_setting(KEY).map_err(|_| BAD)?;
        let Some(raw) = &value else {
            return Ok((
                Self {
                    schema: 1,
                    ..Default::default()
                },
                None,
            ));
        };
        if raw.len() > 131072 {
            return Err(BAD);
        }
        let idx: Self = serde_json::from_str(raw).map_err(|_| BAD)?;
        idx.validate()?;
        Ok((idx, value))
    }
    fn validate(&self) -> Result<()> {
        let mut ids = HashSet::new();
        let mut active = HashSet::new();
        if self.schema != 1 || self.profiles.len() > 64 {
            return Err("Check the build library or remove an unused build.");
        }
        for p in &self.profiles {
            if !valid_id(&p.id)
                || p.rev == 0
                || p.sha256.len() != 64
                || !p.sha256.bytes().all(|b| b.is_ascii_hexdigit())
                || !ids.insert(&p.id)
                || p.label.trim().is_empty()
                || p.label.chars().count() > 64
                || p.label.chars().any(char::is_control)
                || p.active && !active.insert((&p.league, &p.binding))
            {
                return Err(BAD);
            }
        }
        Ok(())
    }
    pub fn active(&self, league: &str, who: Option<&str>) -> Option<&Profile> {
        self.profiles
            .iter()
            .filter(|p| {
                p.active
                    && p.league == league
                    && (p.binding.is_none() || p.binding.as_deref() == who)
            })
            .max_by_key(|p| p.binding.is_some())
    }
    pub fn select(&mut self, p: &Profile) {
        for other in &mut self.profiles {
            if p.league == other.league && p.binding == other.binding {
                other.active = p.id == other.id
            }
        }
    }
}

// All writers hold the same exclusive lock through collection and DB publication.
pub struct Writer<'a> {
    db: &'a Database,
    root: PathBuf,
    _lock: File,
    previous: Option<String>,
    pub index: Index,
}
impl<'a> Writer<'a> {
    pub fn begin(db: &'a Database, root: PathBuf, generation: u64) -> Result<Self> {
        if !root.exists() {
            fs::create_dir(&root).map_err(|_| IO)?
        }
        files::checked(&root)?;
        let lock = root.join(".writer");
        if lock.exists() {
            files::checked(&lock)?
        }
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .read(true)
            .open(lock)
            .map_err(|_| IO)?;
        file.try_lock().map_err(|_| STALE)?;
        let (index, previous) = Index::read(db)?;
        if index.generation != generation {
            return Err(STALE);
        }
        let w = Self {
            db,
            root,
            _lock: file,
            previous,
            index,
        };
        w.collect()?;
        Ok(w)
    }
    fn collect(&self) -> Result<u64> {
        let mut size = 0;
        for dir in fs::read_dir(&self.root).map_err(|_| IO)?.flatten() {
            let name = dir.file_name();
            let id = name.to_string_lossy();
            if !valid_id(&id) {
                continue;
            }
            files::checked(&dir.path())?;
            for entry in fs::read_dir(dir.path()).map_err(|_| IO)?.flatten() {
                let path = entry.path();
                let name = entry.file_name();
                let n = name.to_string_lossy();
                if !(n.strip_suffix(".tmp").is_some_and(valid_id)
                    || n.strip_suffix(".evb")
                        .is_some_and(|s| s.parse::<u64>().is_ok_and(|v| v.to_string() == s)))
                {
                    continue;
                }
                if self
                    .index
                    .profiles
                    .iter()
                    .any(|p| p.path(&self.root) == path)
                {
                    size += entry.metadata().map(|m| m.len()).unwrap_or_default();
                } else if files::open(&path).is_ok() {
                    let _ = fs::remove_file(path);
                }
            }
        }
        Ok(size)
    }
    pub fn save(mut self, mut p: Profile, mut s: Snapshot, marker: Option<bool>) -> Result<()> {
        if !valid_id(&p.id) {
            return Err(BAD);
        }
        s.prepare()?;
        p.rev = p.rev.checked_add(1).ok_or(BAD)?;
        p.updated_at = unix_timestamp();
        s.id = p.id.clone();
        s.rev = p.rev;
        s.schema = 1;
        let mut bytes = (s.xml.len() as u32).to_le_bytes().to_vec();
        bytes.extend_from_slice(s.xml.as_bytes());
        serde_json::to_writer(&mut bytes, &s).map_err(|_| IO)?;
        if bytes.len() > 10 * MIB {
            return Err(IO);
        }
        let protected = dpapi::protect_bytes(&bytes).map_err(|_| IO)?;
        if protected.len() > 11 * MIB || self.collect()? + protected.len() as u64 > 256 * MIB as u64
        {
            return Err("Free some build storage first.");
        }
        let dir = self.root.join(&p.id);
        if !dir.exists() {
            fs::create_dir(&dir).map_err(|_| IO)?
        }
        files::checked(&dir)?;
        let tmp = dir.join(format!("{}.tmp", Uuid::new_v4()));
        let target = p.path(&self.root);
        if target.exists() {
            return Err(IO);
        }
        let mut f = File::create_new(&tmp).map_err(|_| IO)?;
        let written = f.write_all(&protected).and_then(|_| f.sync_all());
        drop(f);
        if written.and_then(|_| fs::rename(&tmp, &target)).is_err() {
            let _ = fs::remove_file(tmp);
            return Err(IO);
        }
        p.sha256 = hash(&protected);
        let result = (|| {
            p.load(&self.root)?;
            self.index.profiles.retain(|old| old.id != p.id);
            if p.active {
                self.index.select(&p)
            }
            self.index.profiles.push(p);
            self.commit(marker)
        })();
        if result.is_err() {
            let _ = fs::remove_file(target);
        }
        result
    }
    pub fn commit(mut self, marker: Option<bool>) -> Result<()> {
        self.index.validate()?;
        self.index.generation = self.index.generation.checked_add(1).ok_or(BAD)?;
        let json = serde_json::to_string(&self.index).map_err(|_| BAD)?;
        if json.len() > 131072 {
            return Err(IO);
        }
        self.db
            .commit_build_index(
                self.previous.as_deref(),
                &json,
                if self.index.profiles.is_empty() {
                    Some(false)
                } else {
                    marker
                },
            )
            .map_err(|_| STALE)?;
        let _ = self.collect();
        Ok(())
    }
}
