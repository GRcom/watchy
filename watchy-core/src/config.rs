//! Configs: how time is grouped. A config is one view over the same log, with its own groups, rules and options.
//! Several configs can exist; the window shows one (the active one) and switches between them. Each config is a JSON
//! file `<data>\configs\<id>.json`; export and import use the same JSON.
//!
//! Rules of a group: `app` (exe name), `title` (text in the window title, any case), `file` (file name from the title,
//! `state::file_name`). The most specific rule wins: file, then title, then app; on a tie the first group in the list.
//! `numbers` makes groups from numbers in titles (numbers.rs, sources.rs) with an optional main program (its window
//! decides the group of the other windows near it in time) and a carry-over to the next windows without a group.
//! `numbers.apps` limits all three to some programs (for example the work programs); the other programs of the
//! config get groups only from rules.

use crate::sources::{JsonSource, Source};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

pub const FORMAT: i64 = 1;
pub const EXT: &str = "json";

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum RuleKind {
    File,
    Title,
    App,
}

impl RuleKind {
    pub const ALL: [RuleKind; 3] = [RuleKind::App, RuleKind::Title, RuleKind::File];
    pub fn key(self) -> &'static str {
        match self {
            RuleKind::App => "app",
            RuleKind::Title => "title",
            RuleKind::File => "file",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            RuleKind::App => "Программа",
            RuleKind::Title => "В заголовке",
            RuleKind::File => "Файл",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub kind: RuleKind,
    pub value: String,
}

impl Rule {
    /// Normalized value for matching: lower case; an app without an extension gets `.exe`.
    pub fn norm(kind: RuleKind, v: &str) -> String {
        let v = v.trim().to_lowercase();
        if kind == RuleKind::App && !v.is_empty() && !v.contains('.') { format!("{v}.exe") } else { v }
    }

    pub fn matches(&self, exe: &str, title_low: &str, file_low: &str) -> bool {
        let v = Rule::norm(self.kind, &self.value);
        if v.is_empty() {
            return false;
        }
        match self.kind {
            RuleKind::App => exe == v,
            RuleKind::Title => title_low.contains(&v),
            RuleKind::File => file_low == v,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub name: String,
    pub color: Option<[u8; 3]>,
    pub rules: Vec<Rule>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Numbers {
    pub enabled: bool,
    pub known_only: bool,
    pub anchor_app: String,
    pub anchor_min: i64,
    pub carry_min: i64,
    pub sources: Vec<Source>,
    /// exe names (lower case) whose windows get groups by number, main program and carry; empty = every program
    pub apps: Vec<String>,
}

impl Default for Numbers {
    fn default() -> Self {
        Numbers { enabled: false, known_only: false, anchor_app: String::new(), anchor_min: 30, carry_min: 30,
                  sources: Vec::new(), apps: Vec::new() }
    }
}

impl Numbers {
    /// Groups by number apply to windows of this program.
    pub fn applies(&self, exe: &str) -> bool {
        self.enabled && (self.apps.is_empty() || self.apps.iter().any(|a| a == exe))
    }
}

/// Exe names of a JSON list: lower case, «.exe» added, empty ones left out.
fn exes_of(v: &Value, k: &str) -> Vec<String> {
    v.get(k).and_then(|x| x.as_array()).into_iter().flatten()
        .filter_map(|a| a.as_str().map(|s| Rule::norm(RuleKind::App, s))).filter(|s| !s.is_empty()).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// file stem in the configs folder; not part of the JSON
    pub id: String,
    pub name: String,
    pub note: String,
    /// exe names (lower case) this config groups; empty = every recorded program
    pub scope: Vec<String>,
    /// name for the time of in-scope programs that no rule assigns
    pub fallback: String,
    pub groups: Vec<Group>,
    pub numbers: Numbers,
}

pub const DEFAULT_FALLBACK: &str = "Без группы";

fn hex_color(s: &str) -> Option<[u8; 3]> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

fn str_of(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

fn int_of(v: &Value, k: &str, d: i64) -> i64 {
    v.get(k).and_then(|x| x.as_i64()).unwrap_or(d)
}

fn bool_of(v: &Value, k: &str) -> bool {
    v.get(k).and_then(|x| x.as_bool()).unwrap_or(false)
}

impl Config {
    pub fn empty(name: &str) -> Config {
        Config { id: String::new(), name: name.into(), note: String::new(), scope: Vec::new(),
                 fallback: DEFAULT_FALLBACK.into(), groups: Vec::new(), numbers: Numbers::default() }
    }

    /// First config on a new install: a few example groups to edit.
    pub fn example() -> Config {
        let g = |name: &str, color: u32, rules: &[(RuleKind, &str)]| Group {
            name: name.into(),
            color: Some([(color >> 16) as u8, (color >> 8) as u8, color as u8]),
            rules: rules.iter().map(|(k, v)| Rule { kind: *k, value: v.to_string() }).collect(),
        };
        use RuleKind::{App, Title};
        Config {
            note: "Пример. Поменяйте группы и правила под себя.".into(),
            groups: vec![
                g("Работа", 0x3E7BFA, &[(App, "excel.exe"), (App, "winword.exe"), (App, "powerpnt.exe"), (App, "outlook.exe")]),
                g("ИИ", 0x8E5CF7, &[(Title, "ChatGPT"), (Title, "Claude"), (Title, "Gemini"), (Title, "Perplexity"),
                                     (App, "claude.exe"), (App, "chatgpt.exe")]),
                g("Видео", 0xF08C1A, &[(App, "resolve.exe"), (App, "adobe premiere pro.exe"), (App, "capcut.exe"),
                                        (Title, "DaVinci Resolve")]),
                g("Общение", 0x14A5A0, &[(App, "telegram.exe"), (App, "discord.exe"), (App, "whatsapp.exe"),
                                          (App, "slack.exe")]),
                g("Игры", 0xE5484D, &[]),
            ],
            ..Config::empty("Мои группы")
        }
    }

    pub fn in_scope(&self, exe: &str) -> bool {
        self.scope.is_empty() || self.scope.iter().any(|a| a == exe)
    }

    /// Group and rule kind that assign a window, the most specific rule first.
    pub fn rule_for(&self, exe: &str, title: &str, file: &str) -> Option<(&str, RuleKind)> {
        let (t, f) = (title.to_lowercase(), file.to_lowercase());
        for kind in [RuleKind::File, RuleKind::Title, RuleKind::App] {
            for g in &self.groups {
                if g.rules.iter().any(|r| r.kind == kind && r.matches(exe, &t, &f)) {
                    return Some((g.name.as_str(), kind));
                }
            }
        }
        None
    }

    /// Group of the rule (kind, value), if one exists.
    pub fn rule_target(&self, kind: RuleKind, value: &str) -> Option<&str> {
        let v = Rule::norm(kind, value);
        self.groups.iter().find(|g| g.rules.iter().any(|r| r.kind == kind && Rule::norm(kind, &r.value) == v))
            .map(|g| g.name.as_str())
    }

    /// Moves the rule (kind, value) to `group` (created if missing), or removes it (`None`).
    pub fn set_rule(&mut self, kind: RuleKind, value: &str, group: Option<&str>) {
        let v = Rule::norm(kind, value);
        for g in &mut self.groups {
            g.rules.retain(|r| !(r.kind == kind && Rule::norm(kind, &r.value) == v));
        }
        let Some(name) = group.map(str::trim).filter(|s| !s.is_empty()) else { return };
        let value = if kind == RuleKind::App { v } else { value.trim().to_string() };
        match self.groups.iter_mut().find(|g| g.name == name) {
            Some(g) => g.rules.push(Rule { kind, value }),
            None => self.groups.push(Group { name: name.into(), color: None, rules: vec![Rule { kind, value }] }),
        }
    }

    pub fn group(&self, name: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.name == name)
    }

    pub fn to_value(&self) -> Value {
        let groups: Vec<Value> = self.groups.iter().map(|g| {
            let mut m = Map::new();
            m.insert("name".into(), json!(g.name));
            if let Some([r, gg, b]) = g.color {
                m.insert("color".into(), json!(format!("#{r:02X}{gg:02X}{b:02X}")));
            }
            let rules: Vec<Value> = g.rules.iter().map(|r| json!({ r.kind.key(): r.value })).collect();
            m.insert("rules".into(), Value::Array(rules));
            Value::Object(m)
        }).collect();
        let sources: Vec<Value> = self.numbers.sources.iter().map(|s| match s {
            Source::Folder(p) => json!({ "folder": p }),
            Source::Json(j) => {
                let mut m = Map::new();
                m.insert("json".into(), json!(j.path));
                m.insert("items".into(), json!(j.items));
                m.insert("id".into(), json!(j.id));
                m.insert("aliases".into(), json!(j.aliases));
                if !j.tag.is_empty() {
                    m.insert("tag".into(), json!(j.tag));
                }
                if !j.prefer_field.is_empty() {
                    m.insert("prefer".into(), json!({ j.prefer_field.clone(): j.prefer_value }));
                }
                Value::Object(m)
            }
        }).collect();
        let n = &self.numbers;
        json!({
            "watchy_config": FORMAT,
            "name": self.name,
            "note": self.note,
            "scope": self.scope,
            "fallback": self.fallback,
            "groups": groups,
            "numbers": {
                "enabled": n.enabled,
                "known_only": n.known_only,
                "anchor_app": n.anchor_app,
                "anchor_minutes": n.anchor_min,
                "carry_minutes": n.carry_min,
                "apps": n.apps,
                "sources": sources,
            },
        })
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&self.to_value()).unwrap_or_default() + "\n"
    }

    pub fn from_value(v: &Value) -> Result<Config, String> {
        if !v.is_object() {
            return Err("not a Watchy config (JSON object expected)".into());
        }
        let fmt = int_of(v, "watchy_config", 0);
        if fmt < 1 {
            return Err("not a Watchy config (no \"watchy_config\")".into());
        }
        if fmt > FORMAT {
            return Err(format!("config format {fmt} is newer than this Watchy ({FORMAT})"));
        }
        let mut groups = Vec::new();
        for g in v.get("groups").and_then(|x| x.as_array()).into_iter().flatten() {
            let name = str_of(g, "name").trim().to_string();
            if name.is_empty() {
                continue;
            }
            let mut rules = Vec::new();
            for r in g.get("rules").and_then(|x| x.as_array()).into_iter().flatten() {
                for kind in RuleKind::ALL {
                    if let Some(val) = r.get(kind.key()).and_then(|x| x.as_str()) {
                        rules.push(Rule { kind, value: val.to_string() });
                    }
                }
            }
            groups.push(Group { name, color: g.get("color").and_then(|c| c.as_str()).and_then(hex_color), rules });
        }
        let nv = v.get("numbers").cloned().unwrap_or(Value::Null);
        let mut sources = Vec::new();
        for s in nv.get("sources").and_then(|x| x.as_array()).into_iter().flatten() {
            if let Some(p) = s.get("folder").and_then(|x| x.as_str()) {
                sources.push(Source::Folder(p.to_string()));
            } else if let Some(p) = s.get("json").and_then(|x| x.as_str()) {
                let (pf, pv) = s.get("prefer").and_then(|x| x.as_object()).and_then(|m| m.iter().next())
                    .map(|(k, v)| (k.clone(), v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())))
                    .unwrap_or_default();
                sources.push(Source::Json(JsonSource {
                    path: p.to_string(), items: str_of(s, "items"), id: str_of(s, "id"),
                    aliases: s.get("aliases").and_then(|x| x.as_array()).into_iter().flatten()
                        .filter_map(|a| a.as_str().map(str::to_string)).collect(),
                    tag: str_of(s, "tag"), prefer_field: pf, prefer_value: pv,
                }));
            }
        }
        let fallback = str_of(v, "fallback");
        Ok(Config {
            id: String::new(),
            name: Some(str_of(v, "name")).filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "Конфиг".into()),
            note: str_of(v, "note"),
            scope: exes_of(v, "scope"),
            fallback: if fallback.trim().is_empty() { DEFAULT_FALLBACK.into() } else { fallback },
            groups,
            numbers: Numbers {
                enabled: bool_of(&nv, "enabled"),
                known_only: bool_of(&nv, "known_only"),
                anchor_app: str_of(&nv, "anchor_app").trim().to_lowercase(),
                anchor_min: int_of(&nv, "anchor_minutes", 30).clamp(0, 24 * 60),
                carry_min: int_of(&nv, "carry_minutes", 30).clamp(0, 24 * 60),
                sources,
                apps: exes_of(&nv, "apps"),
            },
        })
    }

    pub fn from_json(text: &str) -> Result<Config, String> {
        let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
        Config::from_value(&v)
    }
}

/// File-name friendly id from a name, unique among `taken`.
pub fn new_id(name: &str, taken: &[String]) -> String {
    let mut s = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            s.push(c);
        } else if !s.ends_with('-') {
            s.push('-');
        }
    }
    let s: String = s.trim_matches('-').chars().take(32).collect();
    let base = if s.is_empty() { "config".to_string() } else { s };
    let mut id = base.clone();
    let mut n = 2;
    while taken.iter().any(|t| t.eq_ignore_ascii_case(&id)) {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

pub fn path_of(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.{EXT}"))
}

/// All configs of a folder, sorted by name; unreadable files are reported, not loaded.
pub fn load_all(dir: &Path) -> (Vec<Config>, Vec<String>) {
    let mut out = Vec::new();
    let mut errs = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return (out, errs) };
    for e in rd.filter_map(|e| e.ok()) {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some(EXT) {
            continue;
        }
        let id = p.file_stem().and_then(|x| x.to_str()).unwrap_or("").to_string();
        match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| Config::from_json(&t)) {
            Ok(mut c) => {
                c.id = id;
                out.push(c);
            }
            Err(err) => errs.push(format!("{}: {err}", p.display())),
        }
    }
    out.sort_by_key(|c| c.name.to_lowercase());
    (out, errs)
}

pub fn save(dir: &Path, c: &Config) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(path_of(dir, &c.id), c.to_json())
}

pub fn remove(dir: &Path, id: &str) -> std::io::Result<()> {
    std::fs::remove_file(path_of(dir, id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trip_and_rules() {
        let mut c = Config::example();
        c.numbers = Numbers {
            enabled: true, known_only: true, anchor_app: "acad.exe".into(), anchor_min: 20, carry_min: 10,
            apps: vec!["acad.exe".into(), "excel.exe".into()],
            sources: vec![Source::Folder("D:\\Projects".into()),
                          Source::Json(JsonSource { path: "D:\\list.json".into(), items: "a.*.b".into(), id: "id".into(),
                                                    aliases: vec!["ids".into()], tag: "*".into(),
                                                    prefer_field: "status".into(), prefer_value: "active".into() })],
        };
        c.scope = vec!["acad.exe".into()];
        let back = Config::from_json(&c.to_json()).unwrap();
        assert_eq!(back, Config { id: String::new(), ..c.clone() });
        assert!(Config::from_json("{\"name\": \"x\"}").is_err());
        assert!(Config::from_json("{\"watchy_config\": 99}").is_err());

        let mut c = Config::example();
        assert_eq!(c.rule_for("chrome.exe", "ChatGPT - Google Chrome", "ChatGPT").map(|x| x.0), Some("ИИ"));
        assert_eq!(c.rule_for("excel.exe", "Plan.xlsx - Excel", "Plan.xlsx"), Some(("Работа", RuleKind::App)));
        c.set_rule(RuleKind::File, "Plan.xlsx", Some("Игры"));
        assert_eq!(c.rule_for("excel.exe", "Plan.xlsx - Excel", "plan.xlsx"), Some(("Игры", RuleKind::File)));
        c.set_rule(RuleKind::App, "Game", Some("Игры"));
        assert_eq!(c.rule_target(RuleKind::App, "game.exe"), Some("Игры"));
        c.set_rule(RuleKind::App, "game.exe", Some("100200300"));
        assert_eq!(c.rule_target(RuleKind::App, "GAME"), Some("100200300"));
        assert_eq!(c.groups.last().map(|g| g.name.as_str()), Some("100200300"));
        c.set_rule(RuleKind::App, "game.exe", None);
        assert_eq!(c.rule_target(RuleKind::App, "game.exe"), None);
        assert!(c.in_scope("anything.exe"));
    }

    #[test]
    fn ids() {
        assert_eq!(new_id("Мои группы", &[]), "мои-группы");
        assert_eq!(new_id("Мои группы", &["мои-группы".into()]), "мои-группы-2");
        assert_eq!(new_id("  !!  ", &[]), "config");
    }
}
