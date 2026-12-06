//! The user's names of programs: `<data>\names.txt`, one `exe = Name` per line, `#` at the start of a line is a
//! comment. A name replaces the built-in one everywhere in the window (`app_label`); two programs with the same name
//! are counted as one program. The log keeps the exe names, so a name can be changed or removed at any time.

use crate::config::{Rule, RuleKind};
use std::collections::BTreeMap;
use std::sync::RwLock;

/// Names in use (exe in lower case -> name); the window loads them at start and after every change.
static NAMES: RwLock<BTreeMap<String, String>> = RwLock::new(BTreeMap::new());

pub fn parse(text: &str) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    for l in text.lines() {
        let l = l.trim_start_matches('\u{feff}').trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        if let Some((e, n)) = l.split_once('=') {
            let (e, n) = (Rule::norm(RuleKind::App, e), n.trim());
            if !e.is_empty() && !n.is_empty() {
                m.insert(e, n.to_string());
            }
        }
    }
    m
}

pub fn format(m: &BTreeMap<String, String>) -> String {
    let mut s = String::from("# Watchy: names of programs, «exe = Name». The same name for two programs counts them as one.\n");
    for (e, n) in m {
        s.push_str(&format!("{e} = {n}\n"));
    }
    s
}

pub fn load() -> BTreeMap<String, String> {
    std::fs::read_to_string(crate::paths::names_file()).map(|t| parse(&t)).unwrap_or_default()
}

pub fn save(m: &BTreeMap<String, String>) -> std::io::Result<()> {
    std::fs::create_dir_all(crate::paths::data_dir())?;
    std::fs::write(crate::paths::names_file(), format(m))
}

/// Replaces the names in use.
pub fn set(m: BTreeMap<String, String>) {
    if let Ok(mut n) = NAMES.write() {
        *n = m;
    }
}

pub fn current() -> BTreeMap<String, String> {
    NAMES.read().map(|n| n.clone()).unwrap_or_default()
}

/// The user's name of an exe (any case).
pub fn get(exe: &str) -> Option<String> {
    NAMES.read().ok().and_then(|n| n.get(&exe.to_lowercase()).cloned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_file_and_labels() {
        let m = parse("\u{feff}# names\nTestProg = Моя программа\nother.exe=  \nbad line\n  steamwebhelper.exe = Steam # web  \n");
        assert_eq!(m.get("testprog.exe").map(String::as_str), Some("Моя программа"));
        assert_eq!(m.get("steamwebhelper.exe").map(String::as_str), Some("Steam # web"));
        assert_eq!(m.len(), 2);
        assert_eq!(parse(&format(&m)), m);
        set(BTreeMap::from([("testprog.exe".to_string(), "Моя программа".to_string())]));
        assert_eq!(crate::app_label("TestProg.exe"), "Моя программа");
        assert_eq!(crate::default_label("testprog.exe"), "testprog");
        set(BTreeMap::new());
        assert_eq!(crate::app_label("testprog.exe"), "testprog");
    }
}
