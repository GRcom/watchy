//! Numbers in window titles (project / order / site numbers) for configs with «groups by number».
//!
//! Tokens: 5-9 digit numbers, codes like AB1234 (2 letters + 3-5 digits), other ids of 5+ chars with a digit
//! ([A-Za-z0-9_-]). Whole tokens only, case-insensitive. Several known tokens in one title: the longest wins, then the
//! first one in the title. Known tokens come from the config's sources (sources.rs); several tokens can name one group.

use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Num,
    Code,
    Other,
}

fn is_code(t: &str) -> bool {
    let b = t.as_bytes();
    b.len() >= 5 && b.len() <= 7 && b[0].is_ascii_alphabetic() && b[1].is_ascii_alphabetic()
        && b[2..].iter().all(|c| c.is_ascii_digit())
}

fn kind(t: &str) -> Kind {
    if t.bytes().all(|c| c.is_ascii_digit()) {
        Kind::Num
    } else if is_code(t) {
        Kind::Code
    } else {
        Kind::Other
    }
}

/// Token usable to identify a group, trimmed, or None.
pub fn usable(tok: &str) -> Option<String> {
    let t = tok.trim();
    let n = t.len();
    let all_digits = n > 0 && t.bytes().all(|c| c.is_ascii_digit());
    if (all_digits && (5..=9).contains(&n)) || is_code(t) {
        return Some(t.to_string());
    }
    if n >= 5 && t.bytes().any(|c| c.is_ascii_digit())
        && t.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-') {
        return Some(t.to_string());
    }
    None
}

/// 8 digits that read as a date 1990-2099 (YYYYMMDD): not a number of a group.
fn is_date(t: &str) -> bool {
    if t.len() != 8 || !t.bytes().all(|c| c.is_ascii_digit()) {
        return false;
    }
    let y: u32 = t[..4].parse().unwrap_or(0);
    let m: u32 = t[4..6].parse().unwrap_or(0);
    let d: u32 = t[6..].parse().unwrap_or(0);
    (1990..=2099).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d)
}

/// Numbers / codes in a text: 5-9 digit numbers (dates YYYYMMDD skipped) and codes of 2 letters + 3-5 digits, each not
/// glued to other letters / digits.
pub fn tokens_in(text: &str) -> Vec<String> {
    let b = text.as_bytes();
    let n = b.len();
    let digits_from = |i: usize| (i..n).take_while(|&j| b[j].is_ascii_digit()).count();
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        let prev_alnum = i > 0 && b[i - 1].is_ascii_alphanumeric();
        let prev_digit = i > 0 && b[i - 1].is_ascii_digit();
        if !prev_alnum && i + 2 < n && b[i].is_ascii_alphabetic() && b[i + 1].is_ascii_alphabetic() {
            let l = digits_from(i + 2);
            if (3..=5).contains(&l) {
                out.push(text[i..i + 2 + l].to_string());
                i += 2 + l;
                continue;
            }
        }
        if !prev_digit && b[i].is_ascii_digit() {
            let l = digits_from(i);
            if (5..=9).contains(&l) && !is_date(&text[i..i + l]) {
                out.push(text[i..i + l].to_string());
            }
            i += l.max(1);
            continue;
        }
        i += 1;
    }
    out
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub group: String,
    pub tag: String,
    prio: i32,
}

#[derive(Default, Clone, Debug)]
pub struct NumberIndex {
    tokens: BTreeMap<String, Entry>, // key: token lower case
    pub warnings: Vec<String>,
    /// group -> folder name it came from (shown as a label)
    pub names: BTreeMap<String, String>,
}

impl NumberIndex {
    /// Adds `tok` as a name of `group`. On a conflict the higher `prio` wins (equal: the first one stays).
    pub fn add(&mut self, tok: &str, group: &str, tag: &str, prio: i32) {
        let Some(tok) = usable(tok) else { return };
        let key = tok.to_ascii_lowercase();
        if let Some(old) = self.tokens.get(&key) {
            if old.group != group {
                if prio > old.prio {
                    self.warnings.push(format!("{tok}: {group} instead of {}", old.group));
                } else {
                    self.warnings.push(format!("{tok}: {} kept, not {group}", old.group));
                    return;
                }
            } else if old.prio >= prio {
                return;
            }
        }
        self.tokens.insert(key, Entry { group: group.into(), tag: tag.into(), prio });
    }

    pub fn known(&self, tok: &str) -> Option<&Entry> {
        self.tokens.get(&tok.to_ascii_lowercase())
    }

    pub fn resolve(&self, tok: &str) -> Option<String> {
        self.known(tok).map(|e| e.group.clone())
    }

    pub fn tag_of(&self, group: &str) -> Option<String> {
        self.tokens.values().find(|e| e.group == group).map(|e| e.tag.clone()).filter(|t| !t.is_empty())
    }

    pub fn len(&self) -> usize {
        self.tokens.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tokens.is_empty()
    }

    /// A folder name: unknown tokens join the group of a known token of the same folder, or form a group of their own.
    pub fn add_folder(&mut self, folder: &str) {
        let toks = tokens_in(folder);
        let known = toks.iter().find_map(|t| self.known(t).cloned());
        let (group, tag) = match (&known, toks.first()) {
            (Some(e), _) => (e.group.clone(), e.tag.clone()),
            (None, Some(t)) => (t.clone(), String::new()),
            _ => return,
        };
        for t in &toks {
            if self.known(t).is_none() {
                self.add(t, &group, &tag, 0);
            }
        }
        self.names.entry(group).or_insert_with(|| folder.to_string());
    }

    /// Every group once: (group, tag, all its tokens), sorted by group.
    pub fn groups(&self) -> Vec<(String, String, Vec<String>)> {
        let mut m: BTreeMap<&str, (String, Vec<String>)> = BTreeMap::new();
        for (tok, e) in &self.tokens {
            let x = m.entry(e.group.as_str()).or_insert_with(|| (e.tag.clone(), Vec::new()));
            x.1.push(tok.clone());
        }
        m.into_iter().map(|(s, (f, t))| (s.to_string(), f, t)).collect()
    }

    /// (group, token) of the most specific known token in the title.
    pub fn match_title(&self, title: &str) -> Option<(String, String)> {
        let low = title.to_lowercase();
        let b = low.as_bytes();
        let mut best: Option<(usize, usize, &Entry, &String)> = None; // (len, pos, entry, token)
        for (tok, e) in &self.tokens {
            let k = kind(tok);
            let mut from = 0;
            while let Some(p) = low[from..].find(tok.as_str()) {
                let pos = from + p;
                let end = pos + tok.len();
                let before = if pos > 0 { Some(b[pos - 1]) } else { None };
                let after = b.get(end).copied();
                let ok = match k {
                    Kind::Num => !before.is_some_and(|c| c.is_ascii_digit()) && !after.is_some_and(|c| c.is_ascii_digit()),
                    Kind::Code => !before.is_some_and(|c| c.is_ascii_alphanumeric()) && !after.is_some_and(|c| c.is_ascii_digit()),
                    Kind::Other => !before.is_some_and(|c| c.is_ascii_alphanumeric())
                        && !after.is_some_and(|c| c.is_ascii_alphanumeric()),
                };
                if ok {
                    let better = match best {
                        None => true,
                        Some((bl, bp, _, _)) => tok.len() > bl || (tok.len() == bl && pos < bp),
                    };
                    if better {
                        best = Some((tok.len(), pos, e, tok));
                    }
                    break; // first valid hit of this token is enough
                }
                from = pos + 1;
            }
        }
        best.map(|(_, _, e, t)| (e.group.clone(), t.clone()))
    }

    /// Group of a title: a known token; with `known_only == false` also the first number / code in the title.
    pub fn find(&self, title: &str, known_only: bool) -> Option<String> {
        if let Some((g, _)) = self.match_title(title) {
            return Some(g);
        }
        if known_only {
            return None;
        }
        tokens_in(title).into_iter().next().map(|t| self.resolve(&t).unwrap_or(t))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn sample() -> NumberIndex {
        let mut s = NumberIndex::default();
        s.add("400500", "400500", "A", 2);
        for t in ["100200300", "556677", "KL0042"] {
            s.add(t, "100200300", "A", 2);
        }
        for t in ["300400_500600700", "300400", "500600700"] {
            s.add(t, "300400_500600700", "A", 1);
        }
        for t in ["2003004", "QR0707"] {
            s.add(t, "2003004", "B", 2);
        }
        s.add("1111111", "1111111", "B", 1);
        s.add("556677", "1111111", "B", 1);
        for f in ["12. 100200300_Musterstadt_Nord", "34. QR0707-2003004", "9999999 Neu"] {
            s.add_folder(f);
        }
        s
    }

    #[test]
    fn tokens_and_folders() {
        assert_eq!(tokens_in("34. QR0707-2003004"), ["QR0707", "2003004"]);
        assert_eq!(tokens_in("12. 100200300_Musterstadt_Nord"), ["100200300"]);
        assert_eq!(tokens_in("1131883 W&A"), ["1131883"]);
        assert_eq!(tokens_in("XQR0707 12345678901 ab123"), ["ab123"]);
        assert_eq!(tokens_in("556677_20261116_Plan_AA.dwg"), ["556677"]); // the date is skipped
        assert_eq!(usable("W_6314").as_deref(), Some("W_6314"));
        assert_eq!(usable("1234"), None);
        assert_eq!(usable("SY2514").as_deref(), Some("SY2514"));
    }

    #[test]
    fn matching() {
        let s = sample();
        let m = |t: &str| s.match_title(t).map(|x| x.0);
        assert_eq!(m("Autodesk AutoCAD 2026 - [400500_20261110_Plan.dwg]").as_deref(), Some("400500"));
        assert_eq!(m("4005000.dwg"), None);
        assert_eq!(m("20261110_Plan.pdf"), None);
        assert_eq!(m("IMG_0268.JPG"), None);
        assert_eq!(m("556677_Tabelle.xlsx - Excel").as_deref(), Some("100200300"));
        assert_eq!(m("100200300 vs 400500.pdf").as_deref(), Some("100200300"));
        assert_eq!(m("400500 und 300400.pdf").as_deref(), Some("400500"));
        assert_eq!(m("E:\\Fotos\\qr0707\\IMG_1.jpg").as_deref(), Some("2003004"));
        assert_eq!(m("kl0042-Plan.dwg").as_deref(), Some("100200300"));
        assert_eq!(m("XKL00421.dwg"), None);
        assert_eq!(m("300400_500600700_Plan.pdf").as_deref(), Some("300400_500600700"));
        assert_eq!(m("9999999 Neu Plan.pdf").as_deref(), Some("9999999"));
        assert_eq!(m("Nord 400500 – Ansicht.dwg").as_deref(), Some("400500"));
        assert_eq!(s.resolve("QR0707").as_deref(), Some("2003004"));
        assert_eq!(s.tag_of("9999999"), None);
        assert_eq!(s.tag_of("2003004").as_deref(), Some("B"));
        assert!(s.warnings.iter().any(|w| w.contains("556677")));
        assert_eq!(s.find("Angebot 777888.pdf", true), None);
        assert_eq!(s.find("Angebot 777888.pdf", false).as_deref(), Some("777888"));
        assert_eq!(s.find("Angebot kl0042.pdf", false).as_deref(), Some("100200300"));
    }
}
