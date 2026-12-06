//! Current group of a config (set in the window, `<data>\state\<config id>.current.tsv`) and file names in titles.
//!
//! The current-group file is append-only, one change per line: `<ms>\t<group>`; an empty group ends the current group.
//! While a current group is set, all in-scope time of that config goes to it (it wins over every rule).

use std::io::Write;
use std::path::Path;

fn clean(s: &str) -> String {
    s.replace(['\t', '\r', '\n'], " ").trim().to_string()
}

/// Change points sorted by time; "" = no current group from then on.
pub fn parse_current(text: &str) -> Vec<(i64, String)> {
    let mut v: Vec<(i64, String)> = text.lines().filter_map(|l| {
        let (t, s) = l.split_once('\t').unwrap_or((l, ""));
        Some((t.trim().parse().ok()?, s.trim().to_string()))
    }).collect();
    v.sort_by_key(|x| x.0); // stable: the same ms keeps the file order, the later line wins
    v
}

pub fn load_current(path: &Path) -> Vec<(i64, String)> {
    std::fs::read_to_string(path).map(|t| parse_current(&t)).unwrap_or_default()
}

/// Current group at `t`, if one is set.
pub fn current_at(cur: &[(i64, String)], t: i64) -> Option<&str> {
    let i = cur.partition_point(|x| x.0 <= t);
    if i == 0 {
        return None;
    }
    Some(cur[i - 1].1.as_str()).filter(|s| !s.is_empty())
}

/// (since, group) of the current group now, if one is set.
pub fn current_now(cur: &[(i64, String)]) -> Option<(i64, String)> {
    cur.last().filter(|x| !x.1.is_empty()).cloned()
}

/// Sets (`Some`) or ends (`None`) the current group at `t`.
pub fn append_current(path: &Path, t: i64, group: Option<&str>) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(f, "{t}\t{}", group.map(clean).unwrap_or_default())
}

const NOISE: [&str; 18] = ["autocad", "autodesk", "excel", "pdf-xchange", "faststone", "editor", "viewer", "saved",
                           "gespeichert", "сохранено", "kompatibilitätsmodus", "compatibility mode", "google chrome",
                           "mozilla firefox", "microsoft edge", "visual studio code", "notepad++", "davinci resolve"];
const NOISE_EXACT: [&str; 4] = ["word", "microsoft word", "powerpoint", "notepad"];

fn looks_like_file(p: &str) -> bool {
    match p.rsplit_once('.') {
        Some((a, ext)) => !a.is_empty() && (2..=4).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()),
        None => false,
    }
}

fn is_noise(p: &str) -> bool {
    let l = p.trim().to_lowercase();
    l.is_empty() || NOISE_EXACT.contains(&l.as_str()) || (!looks_like_file(&l) && NOISE.iter().any(|k| l.contains(k)))
}

/// File name shown in a window title, or the title itself when there is none.
/// `Autodesk AutoCAD 2026 - [E:\x\Plan_A.dwg]` -> `Plan_A.dwg`; `Tabelle.xlsx - Excel` -> `Tabelle.xlsx`;
/// `Bericht - PDF-XChange Editor` -> `Bericht`.
pub fn file_name(title: &str) -> String {
    let t = title.trim();
    let mut s = t.to_string();
    let mut from_brackets = false;
    if let (Some(a), Some(b)) = (t.rfind('['), t.rfind(']')) {
        if a < b && t[..a].to_lowercase().contains("autocad") {
            s = t[a + 1..b].to_string();
            from_brackets = true;
        }
    }
    if !from_brackets {
        let mut parts: Vec<&str> = s.split(" - ").collect();
        while parts.len() > 1 && is_noise(parts[parts.len() - 1]) {
            parts.pop();
        }
        while parts.len() > 1 && is_noise(parts[0]) {
            parts.remove(0);
        }
        s = parts.join(" - ");
        // Excel: «name.xls  [Kompatibilitätsmodus]»
        if let Some(a) = s.rfind(" [") {
            if s.ends_with(']') && is_noise(&s[a + 2..s.len() - 1]) {
                s.truncate(a);
            }
        }
    }
    let s = s.rsplit(['\\', '/']).next().unwrap_or("").trim().trim_end_matches('*').trim().to_string();
    if s.is_empty() { t.to_string() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names() {
        assert_eq!(file_name("Autodesk AutoCAD 2026 - [556677_20261116_Plan_AA.dwg]"), "556677_20261116_Plan_AA.dwg");
        assert_eq!(file_name("Autodesk AutoCAD 2025 - [E:\\Pläne\\400500_Plan.dwg]"), "400500_Plan.dwg");
        assert_eq!(file_name("Autodesk AutoCAD 2026 - Drawing1.dwg"), "Drawing1.dwg");
        assert_eq!(file_name("100200300_Tabelle.xlsx - Excel"), "100200300_Tabelle.xlsx");
        assert_eq!(file_name("Excel_Vorlage.xlsx - Excel"), "Excel_Vorlage.xlsx");
        assert_eq!(file_name("Alt.xls  [Kompatibilitätsmodus] - Excel"), "Alt.xls");
        assert_eq!(file_name("556677_Vergleich - PDF-XChange Editor"), "556677_Vergleich");
        assert_eq!(file_name("Plan - Kopie.pdf - PDF-XChange Editor"), "Plan - Kopie.pdf");
        assert_eq!(file_name("IMG_0268.JPG"), "IMG_0268.JPG");
        assert_eq!(file_name("Game Client"), "Game Client");
        assert_eq!(file_name("Brief.docx - Word"), "Brief.docx");
        assert_eq!(file_name("ChatGPT - Google Chrome"), "ChatGPT");
        assert_eq!(file_name("main.rs - watchy - Visual Studio Code"), "main.rs - watchy");
        assert_eq!(file_name("DaVinci Resolve - Projekt"), "Projekt");
        assert_eq!(file_name("Password list - Notes"), "Password list - Notes");
        assert_eq!(file_name(""), "");
    }

    #[test]
    fn current_group() {
        let c = parse_current("100\tA\n50\t\n300\t\n200\tB\n");
        assert_eq!(current_at(&c, 10), None);
        assert_eq!(current_at(&c, 60), None);
        assert_eq!(current_at(&c, 100), Some("A"));
        assert_eq!(current_at(&c, 250), Some("B"));
        assert_eq!(current_at(&c, 300), None);
        assert_eq!(current_now(&c), None);
        let p = std::env::temp_dir().join(format!("watchy-cur-{}", std::process::id())).join("x.current.tsv");
        append_current(&p, 5, Some("Игры")).unwrap();
        assert_eq!(current_now(&load_current(&p)), Some((5, "Игры".into())));
        std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }
}
