//! Watchy core: local calendar, log format, recording filter, configs and groups. Times are epoch milliseconds (i64).
//!
//! Log line format (UTF-8, one record per line, tab-separated, `\t \n \r \` escaped in text fields):
//!   `W <start_ms> <end_ms> <exe> <title>`  foreground window of a recorded program
//!   `A <start_ms> <end_ms>`                no keyboard / mouse input for the idle timeout (away), from the last input
//!   `S <ms> <text>`                        watcher start or settings change
//! Long spans are written in chunks (<= 30 s); readers only add durations.

pub mod time;
pub mod logfmt;
pub mod paths;
pub mod filter;
pub mod state;
pub mod numbers;
pub mod sources;
pub mod config;
pub mod attr;
pub mod win32;
pub mod names;

/// Names of some common programs; other exes keep their file name without `.exe`.
const KNOWN: [(&str, &str); 24] = [
    ("acad.exe", "AutoCAD"), ("excel.exe", "Excel"), ("winword.exe", "Word"), ("powerpnt.exe", "PowerPoint"),
    ("outlook.exe", "Outlook"), ("pdfxedit.exe", "PDF-XChange"), ("acrobat.exe", "Acrobat"),
    ("fsviewer.exe", "FastStone"), ("chrome.exe", "Chrome"), ("firefox.exe", "Firefox"), ("msedge.exe", "Edge"),
    ("code.exe", "VS Code"), ("explorer.exe", "Проводник"), ("telegram.exe", "Telegram"), ("discord.exe", "Discord"),
    ("steam.exe", "Steam"), ("resolve.exe", "DaVinci Resolve"), ("adobe premiere pro.exe", "Premiere Pro"),
    ("photoshop.exe", "Photoshop"), ("blender.exe", "Blender"), ("obs64.exe", "OBS"), ("claude.exe", "Claude"),
    ("notepad.exe", "Блокнот"), ("watchy.exe", "Watchy"),
];

/// Display name of an exe: the user's name (`names`), else a known name, else the file name without `.exe`.
pub fn app_label(exe: &str) -> String {
    names::get(exe).unwrap_or_else(|| default_label(exe))
}

/// Display name of an exe without the user's names.
pub fn default_label(exe: &str) -> String {
    let e = exe.to_ascii_lowercase();
    if let Some((_, n)) = KNOWN.iter().find(|k| k.0 == e) {
        return n.to_string();
    }
    exe.strip_suffix(".exe").or_else(|| exe.strip_suffix(".EXE")).unwrap_or(exe).to_string()
}

/// Alphabetical by display name, unique.
pub fn app_order(apps: &mut Vec<String>) {
    apps.sort_by_key(|a| a.to_lowercase());
    apps.dedup();
}

/// h:mm, nearest minute; "" for nothing, "<0:01" under a minute.
pub fn hm(ms: i64) -> String {
    if ms <= 0 {
        return String::new();
    }
    if ms < 60_000 {
        return "<0:01".into();
    }
    let m = (ms + 30_000) / 60_000;
    format!("{}:{:02}", m / 60, m % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn labels_and_hm() {
        assert_eq!(app_label("ACAD.EXE"), "AutoCAD");
        assert_eq!(app_label("someapp.exe"), "someapp");
        assert_eq!(hm(0), "");
        assert_eq!(hm(5_000), "<0:01");
        assert_eq!(hm(60_000), "0:01");
        assert_eq!(hm(89_000), "0:01");
        assert_eq!(hm(90_000), "0:02");
        assert_eq!(hm(3_600_000 + 29_000), "1:00");
        let mut a = vec!["zz".to_string(), "FastStone".into(), "AutoCAD".into(), "abc".into(), "abc".into()];
        app_order(&mut a);
        assert_eq!(a, ["abc", "AutoCAD", "FastStone", "zz"]);
    }
}
