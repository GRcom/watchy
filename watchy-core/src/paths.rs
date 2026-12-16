//! Data folder and its files.
//!
//! Folder: env `WATCHY_DIR`; else a `data` folder next to the exe (portable install); else `%APPDATA%\Watchy`.
//! Files: `programs.txt` (recording filter), `settings.txt` (key = value: `idle_s`, `poll_ms`, `active`),
//! `log\YYYY-MM-DD.tsv`, `configs\<id>.json`, `state\<id>.current.tsv`, `watcher.log` (errors), `timer.txt`,
//! `focus.tsv` and `focus.run` (pomodoro timer, `focus`), `fixes.tsv` (corrections, `fixes`), `view.txt` (view
//! settings of the windows, `prefs`).

use std::collections::BTreeMap;
use std::path::PathBuf;

pub fn data_dir() -> PathBuf {
    if let Ok(d) = std::env::var("WATCHY_DIR") {
        if !d.trim().is_empty() {
            return PathBuf::from(d);
        }
    }
    if let Some(p) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("data"))).filter(|p| p.is_dir()) {
        return p;
    }
    let base = std::env::var("APPDATA").or_else(|_| std::env::var("USERPROFILE")).map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    base.join("Watchy")
}

pub fn log_dir() -> PathBuf {
    data_dir().join("log")
}

pub fn programs_file() -> PathBuf {
    data_dir().join("programs.txt")
}

/// The user's names of programs (`names`).
pub fn names_file() -> PathBuf {
    data_dir().join("names.txt")
}

pub fn settings_file() -> PathBuf {
    data_dir().join("settings.txt")
}

pub fn configs_dir() -> PathBuf {
    data_dir().join("configs")
}

pub fn current_file(config_id: &str) -> PathBuf {
    data_dir().join("state").join(format!("{config_id}.current.tsv"))
}

/// Settings of the pomodoro timer (`focus`).
pub fn timer_file() -> PathBuf {
    data_dir().join("timer.txt")
}

/// Work sessions of the pomodoro timer with their notes (`focus`).
pub fn focus_file() -> PathBuf {
    data_dir().join("focus.tsv")
}

/// The work session that runs now (`focus`).
pub fn focus_run_file() -> PathBuf {
    data_dir().join("focus.run")
}

/// Corrections of recorded time (`fixes`).
pub fn fixes_file() -> PathBuf {
    data_dir().join("fixes.tsv")
}

/// View settings of the windows (`prefs`).
pub fn view_file() -> PathBuf {
    data_dir().join("view.txt")
}

pub fn watcher_log() -> PathBuf {
    data_dir().join("watcher.log")
}

/// `key = value` lines, `#` comments.
pub fn parse_settings(text: &str) -> BTreeMap<String, String> {
    text.lines().filter_map(|l| {
        let l = l.trim();
        if l.starts_with('#') {
            return None;
        }
        let (k, v) = l.split_once('=')?;
        Some((k.trim().to_ascii_lowercase(), v.trim().to_string()))
    }).collect()
}

pub fn read_settings() -> BTreeMap<String, String> {
    std::fs::read_to_string(settings_file()).map(|t| parse_settings(&t)).unwrap_or_default()
}

/// Sets one key and rewrites the file (other keys kept).
pub fn write_setting(key: &str, value: &str) -> std::io::Result<()> {
    let mut m = read_settings();
    m.insert(key.to_ascii_lowercase(), value.to_string());
    let mut s = String::from("# Watchy settings: idle_s (away after this many seconds without input), poll_ms, active (config)\n");
    for (k, v) in &m {
        s.push_str(&format!("{k} = {v}\n"));
    }
    std::fs::create_dir_all(data_dir())?;
    std::fs::write(settings_file(), s)
}

pub fn num(cfg: &BTreeMap<String, String>, key: &str, default: i64) -> i64 {
    cfg.get(key).and_then(|v| v.parse().ok()).unwrap_or(default)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings() {
        let c = parse_settings("# c\nactive = мои-группы\nidle_s=120\n");
        assert_eq!(c["active"], "мои-группы");
        assert_eq!(num(&c, "idle_s", 180), 120);
        assert_eq!(num(&c, "poll_ms", 1000), 1000);
    }
}
