use super::{codec::XML_LIMIT, facts, Build, Result};
use quick_xml::{escape::unescape, events::Event, Reader};
use std::{
    collections::{BTreeMap, HashSet},
    time::{Duration, Instant},
};

const INVALID: &str = "Choose a valid Path of Building 2 XML file.";
#[derive(Default)]
pub struct Node {
    pub name: String,
    attrs: BTreeMap<String, String>,
    text: String,
    children: Vec<Node>,
}
impl Node {
    pub fn get(&self, k: &str) -> &str {
        self.attrs.get(k).map(String::as_str).unwrap_or("")
    }
    fn all<'a>(&'a self, k: &'a str) -> impl Iterator<Item = &'a Node> {
        self.children.iter().filter(move |n| n.name == k)
    }
    pub fn one<'a>(&'a self, k: &str) -> Result<Option<&'a Node>> {
        let mut nodes = self.children.iter().filter(|n| n.name == k);
        let first = nodes.next();
        if nodes.next().is_some() {
            return Err(INVALID);
        }
        Ok(first)
    }
    fn set<'a>(&'a self, kind: &'a str, key: &str) -> Result<&'a Node> {
        let mut sets = BTreeMap::new();
        for n in self.all(kind) {
            if sets.len() >= 64 || n.get("id").is_empty() || sets.insert(n.get("id"), n).is_some() {
                return Err(INVALID);
            }
        }
        if sets.is_empty() {
            return Ok(self);
        }
        if sets.len() == 1 && self.get(key).is_empty() {
            return Ok(sets.values().next().unwrap());
        }
        sets.get(self.get(key)).copied().ok_or(INVALID)
    }
}
fn chars_ok(s: &str) -> bool {
    s.chars().all(|c| {
        matches!(c, '\t' | '\r' | '\n') || c >= ' ' && !matches!(c, '\u{fffe}' | '\u{ffff}')
    })
}
pub fn document(input: &str) -> Result<Node> {
    if input.len() > XML_LIMIT || !chars_ok(input) {
        return Err(INVALID);
    }
    let mut reader = Reader::from_str(input.trim_start_matches('\u{feff}'));
    reader.config_mut().check_comments = true;
    reader.config_mut().expand_empty_elements = true;
    let mut stack = vec![Node::default()];
    let start = Instant::now();
    let mut count = 0;
    let mut first = true;
    loop {
        let mut value = String::new();
        match reader.read_event().map_err(|_| INVALID)? {
            Event::Start(e) => {
                count += 1;
                if count > 120000 || stack.len() > 64 {
                    return Err(INVALID);
                }
                let mut node = Node {
                    name: e.name().as_ref().to_owned(),
                    ..Default::default()
                };
                if node.name == "include"
                    || node.name.ends_with(":include")
                    || node.name.len() > 256
                {
                    return Err(INVALID);
                }
                for a in e.attributes() {
                    let a = a.map_err(|_| INVALID)?;
                    if a.key.as_ref().len() > 256
                        || node.attrs.len() >= 96
                        || a.value.len() > 262144
                        || a.value.contains('<')
                    {
                        return Err(INVALID);
                    }
                    let text = unescape(&a.value).map_err(|_| INVALID)?;
                    if !chars_ok(&text) {
                        return Err(INVALID);
                    }
                    node.attrs
                        .insert(a.key.as_ref().to_owned(), text.into_owned());
                }
                stack.push(node)
            }
            Event::End(_) => {
                let n = stack.pop().ok_or(INVALID)?;
                stack.last_mut().ok_or(INVALID)?.children.push(n)
            }
            Event::Text(t) => value = t.xml10_content().into_owned(),
            Event::CData(t) if stack.len() > 1 => value = t.xml10_content().into_owned(),
            Event::GeneralRef(r) if stack.len() > 1 => {
                let raw = format!("&{};", &*r);
                value = unescape(&raw).map_err(|_| INVALID)?.into_owned()
            }
            Event::Decl(d) if first => {
                if d.version().is_err()
                    || d.encoding()
                        .is_some_and(|enc| !enc.is_ok_and(|e| e.eq_ignore_ascii_case("utf-8")))
                {
                    return Err(INVALID);
                }
            }
            Event::Comment(_) => {}
            Event::Eof => break,
            _ => return Err(INVALID),
        }
        first = false;
        if start.elapsed() > Duration::from_secs(5)
            || !chars_ok(&value)
            || stack.len() == 1 && !value.trim().is_empty()
        {
            return Err(INVALID);
        }
        let n = stack.last_mut().ok_or(INVALID)?;
        if n.text.len() + value.len() > if n.name == "Item" { 131072 } else { 262144 } {
            return Err(INVALID);
        }
        n.text.push_str(&value)
    }
    if stack.len() != 1 || stack[0].children.len() != 1 {
        return Err(INVALID);
    }
    Ok(stack[0].children.pop().unwrap())
}

pub fn parse(input: &str) -> Result<Build> {
    let root = document(input)?;
    if root.name != "PathOfBuilding2" {
        return Err(INVALID);
    }
    let build = root.one("Build")?.ok_or(INVALID)?;
    let mut b = Build {
        class_name: build.get("className").into(),
        ascendancy: build.get("ascendClassName").into(),
        level: build
            .get("level")
            .parse()
            .ok()
            .filter(|n| (1..=100).contains(n)),
        ..Default::default()
    };
    if b.ascendancy.is_empty() {
        b.ascendancy = build.get("ascendancy").into()
    }
    b.skill = build.get("mainSkillName").into();
    let mut conflicts = HashSet::new();
    for (i, node) in build.all("PlayerStat").enumerate() {
        if i >= 4096 {
            return Err(INVALID);
        }
        let key = node.get("stat");
        let value = node
            .get("value")
            .parse::<f64>()
            .ok()
            .filter(|x| x.abs() <= 1e15)
            .ok_or(INVALID)?;
        if key.len() > 80 {
            return Err(INVALID);
        }
        if !conflicts.contains(key)
            && b.stats
                .insert(key.to_owned(), value)
                .is_some_and(|old| old != value)
        {
            b.stats.remove(key);
            conflicts.insert(key);
        }
    }
    let mut included = build.all("FullDPSSkill");
    b.single_skill =
        included.next().is_some_and(|n| n.get("count") == "1") && included.next().is_none();
    if let Some(t) = root.one("Tree")? {
        let i = t.get("activeSpec").parse::<usize>().unwrap_or(1);
        b.tree = t
            .all("Spec")
            .nth(i.saturating_sub(1))
            .map(|n| n.get("treeVersion"))
            .unwrap_or("")
            .into()
    }
    if let Some(c) = root.one("Config")? {
        b.config = c.get("activeConfigSet").into()
    }
    if let Some(items) = root.one("Items")? {
        let set = items.set("ItemSet", "activeItemSet")?;
        b.item_set = set.get("id").into();
        b.weapon_set = [set, items]
            .iter()
            .map(|n| n.get("weaponSet"))
            .find(|v| !v.is_empty())
            .map_or_else(
                || {
                    Ok(
                        if [set, items]
                            .iter()
                            .any(|n| n.get("useSecondWeaponSet") == "true")
                        {
                            2
                        } else {
                            1
                        },
                    )
                },
                |s| s.parse().map_err(|_| INVALID),
            )?;
        if !(1..=3).contains(&b.weapon_set) {
            return Err(INVALID);
        }
        let mut entries = BTreeMap::new();
        for n in items.all("Item") {
            let id = n.get("id").parse::<u32>().map_err(|_| INVALID)?;
            if id == 0 || entries.len() >= 2048 || entries.insert(id, n).is_some() {
                return Err(INVALID);
            }
        }
        let mut names = HashSet::new();
        for n in set.all("Slot") {
            let name = n.get("name");
            if name.is_empty() || name.len() > 96 || !names.insert(name) || names.len() > 256 {
                return Err(INVALID);
            }
            let id = n.get("itemId").parse::<u32>().map_err(|_| INVALID)?;
            if id == 0 {
                continue;
            }
            let node = entries.get(&id).ok_or(INVALID)?;
            let slot = if name.starts_with("Weapon ") {
                let suffix = ["", " Swap", " Set 3"][(b.weapon_set - 1) as usize];
                match name.strip_suffix(suffix) {
                    Some(s @ ("Weapon 1" | "Weapon 2")) => s,
                    _ => continue,
                }
            } else {
                name
            };
            if !facts::slot_supported(slot) {
                continue;
            }
            let mut gear = facts::from_export(&node.text, slot)?;
            gear.active = n.get("active") == "true";
            b.gear.insert(slot.to_owned(), gear);
        }
    }
    if let Some(skills) = root.one("Skills")? {
        let set = skills.set("SkillSet", "activeSkillSet")?;
        b.skill_set = set.get("id").into();
        if set.all("Skill").count() > 2048 {
            return Err(INVALID);
        }
        let main = build
            .get("mainSkillIndex")
            .parse::<usize>()
            .or_else(|_| build.get("mainSocketGroup").parse())
            .unwrap_or(1);
        if let Some(skill) = set.all("Skill").nth(main.saturating_sub(1)) {
            let mut gems = skill.all("Gem").filter(|n| {
                n.get("enabled") != "false"
                    && !n.get("gemId").contains("Support")
                    && !n.get("skillId").contains("Support")
            });
            if skill.get("enabled") == "false"
                || skill.get(&format!("set{}", b.weapon_set)) == "false"
            {
                b.conflict = true
            }
            if let Some(gem) = gems.next() {
                if gems.next().is_none()
                    && matches!(skill.get("mainActiveSkill"), "" | "1")
                    && !b.conflict
                {
                    b.skill = gem.get("nameSpec").into();
                    b.skill_level = gem
                        .get("level")
                        .parse()
                        .ok()
                        .filter(|n| (1..=40).contains(n));
                }
            }
            if b.skill.is_empty() {
                b.skill = skill.get("label").into()
            }
        }
    }
    if !b.conflict {
        if let Some(skill) = facts::RULES.skills.get(&b.skill) {
            if skill.kind == "spell"
                || b.gear
                    .get("Weapon 1")
                    .is_some_and(|g| skill.weapons.contains(&g.kind))
            {
                b.inferred_offence = skill.kind.clone();
            }
        }
    }
    Ok(b)
}
