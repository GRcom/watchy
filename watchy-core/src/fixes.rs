//! Corrections of recorded time (`fixes.tsv` in the data folder): a span of time, of every program or of one, goes to a
//! group or is not counted at all. The log itself never changes; removing a correction gives the old picture back.
//!
//! Line (tab-separated, text fields escaped as in the log):
//!   `X <start_ms> <end_ms> <exe, empty = every program> <group, empty = not counted> <made_ms> <config id>`
//! A later line wins over an earlier one where they overlap. A group goes as written into the config it was made in;
//! other configs take it only when it is one of their groups or a number they split by (`attr::fix_group`). A span
//! that is not counted is left out in every config.

use crate::logfmt::{escape, unescape};
use crate::paths;
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub struct Fix {
    pub s: i64,
    pub e: i64,
    /// lower-case exe; empty: every program
    pub exe: String,
    /// group the time goes to; empty: the time is not counted
    pub group: String,
    /// when the correction was made (also its id)
    pub made: i64,
    /// id of the config it was made in
    pub cfg: String,
}

impl Fix {
    pub fn drops(&self) -> bool {
        self.group.trim().is_empty()
    }

    /// Whether the correction applies to this program at this moment.
    pub fn covers(&self, exe: &str, t: i64) -> bool {
        self.s <= t && t < self.e && (self.exe.is_empty() || self.exe.eq_ignore_ascii_case(exe))
    }

    pub fn format(&self) -> String {
        format!("X\t{}\t{}\t{}\t{}\t{}\t{}\n", self.s, self.e, escape(self.exe.trim()), escape(self.group.trim()),
                self.made, escape(&self.cfg))
    }

    pub fn parse(line: &str) -> Option<Fix> {
        let mut f = line.trim_end_matches(['\r', '\n']).split('\t');
        if f.next()? != "X" {
            return None;
        }
        let s = f.next()?.parse().ok()?;
        let e = f.next()?.parse().ok()?;
        let exe = unescape(f.next().unwrap_or("")).to_ascii_lowercase();
        let group = unescape(f.next().unwrap_or(""));
        let made = f.next().and_then(|m| m.parse().ok()).unwrap_or(0);
        let cfg = unescape(f.next().unwrap_or(""));
        (e > s).then_some(Fix { s, e, exe, group, made, cfg })
    }
}

/// Corrections in file order (the order decides which wins).
pub fn parse_all(text: &str) -> Vec<Fix> {
    text.lines().filter_map(Fix::parse).collect()
}

pub fn load_from(path: &Path) -> Vec<Fix> {
    crate::logfmt::read_text(path).map(|t| parse_all(&t)).unwrap_or_default()
}

pub fn load() -> Vec<Fix> {
    load_from(&paths::fixes_file())
}

/// Rewrites the whole file (a new correction is added at the end, an undone one is left out).
pub fn save_all_to(path: &Path, v: &[Fix]) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension("tsv.tmp");
    std::fs::write(&tmp, v.iter().map(Fix::format).collect::<String>())?;
    std::fs::rename(&tmp, path)
}

pub fn save_all(v: &[Fix]) -> std::io::Result<()> {
    save_all_to(&paths::fixes_file(), v)
}

/// The correction that decides this moment of this program: the last one that covers it.
pub fn at<'a>(fixes: &'a [Fix], exe: &str, t: i64) -> Option<&'a Fix> {
    fixes.iter().rev().find(|f| f.covers(exe, t))
}

/// Start and end points of all corrections, sorted, no repeats.
pub fn points(fixes: &[Fix]) -> Vec<i64> {
    let mut v: Vec<i64> = fixes.iter().flat_map(|f| [f.s, f.e]).collect();
    v.sort();
    v.dedup();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fx(s: i64, e: i64, exe: &str, group: &str) -> Fix {
        Fix { s, e, exe: exe.into(), group: group.into(), made: 7, cfg: "work".into() }
    }

    #[test]
    fn lines_and_order() {
        let a = fx(10, 20, "chrome.exe", "100200300");
        assert_eq!(Fix::parse(&a.format()), Some(a.clone()));
        let b = fx(5, 30, "", "");
        assert!(b.drops() && !a.drops());
        assert_eq!(Fix::parse("X\t5\t5\t\t\t1"), None); // empty span
        assert_eq!(Fix::parse("F\t1\t2\t3"), None);
        let tab = fx(1, 2, "", "Отчёт\tчасть 2");
        assert_eq!(Fix::parse(&tab.format()), Some(tab));
        // the later line wins; a program correction leaves other programs alone
        let v = vec![a.clone(), b.clone()];
        assert_eq!(at(&v, "chrome.exe", 15), Some(&b));
        let v = vec![b.clone(), a.clone()];
        assert_eq!(at(&v, "CHROME.EXE", 15), Some(&a));
        assert_eq!(at(&v, "excel.exe", 15), Some(&b));
        assert_eq!(at(&v, "excel.exe", 30), None);
        assert_eq!(points(&v), [5, 10, 20, 30]);
    }

    #[test]
    fn file_round_trip() {
        let dir = std::env::temp_dir().join(format!("watchy-fixes-{}", std::process::id()));
        let path = dir.join("fixes.tsv");
        let v = vec![fx(1, 2, "", "Работа"), fx(3, 4, "telegram.exe", "")];
        save_all_to(&path, &v).unwrap();
        assert_eq!(load_from(&path), v);
        save_all_to(&path, &v[1..]).unwrap();
        assert_eq!(load_from(&path), v[1..]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The window rewrites the file after a change: corrections lost while reading would be lost for good.
    #[test]
    fn a_broken_byte_keeps_the_other_corrections() {
        let p = std::env::temp_dir().join(format!("watchy-fixes-byte-{}.tsv", std::process::id()));
        let (a, b) = (fx(10, 20, "chrome.exe", "100200300"), fx(30, 40, "", "Обучение"));
        let mut bytes = a.format().into_bytes();
        bytes.extend_from_slice(b"X\t21\t22\t\xd0\n");
        bytes.extend_from_slice(b.format().as_bytes());
        std::fs::write(&p, bytes).unwrap();
        let got = load_from(&p);
        std::fs::remove_file(&p).unwrap();
        assert!(got.contains(&a) && got.contains(&b), "{got:?}");
    }
}
