//! Window time -> groups of one config.
//!
//! Pipeline: log records -> window segments (flood 2 s, AFK removed) -> cut at current-group changes -> one group per
//! segment, rules in this order:
//! 1. not in the config's scope -> `Off` (counted as a program only, group "");
//! 2. current group set in the window -> `Manual`;
//! 3. a group rule: file, title, app -> `FileRule`, `TitleRule`, `AppRule`;
//! 4. groups by number (if on): the main program's window with a group within ±anchor minutes -> `Anchor` (most time
//!    in the window, then the nearest); the window's own number -> `Number`; the previous window with a group within
//!    carry minutes -> `Carry`;
//! 5. the config's fallback group -> `None`.
//! The main program's own group is its rule group, else its number, so a drawing without a number that has a file rule
//! still pulls the windows near it into its group.

use crate::config::{Config, RuleKind};
use crate::logfmt::Rec;
use crate::numbers::NumberIndex;
use crate::state::{self, current_at};
use crate::time::{split_days, split_hours, Date};
use crate::app_label;
use std::collections::BTreeMap;

pub const FLOOD_MS: i64 = 2_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum How {
    Manual,
    FileRule,
    TitleRule,
    AppRule,
    Anchor,
    Number,
    Carry,
    None,
    Off,
}

impl How {
    pub const ALL: [How; 9] = [How::Manual, How::FileRule, How::TitleRule, How::AppRule, How::Anchor, How::Number,
                               How::Carry, How::None, How::Off];
    pub fn key(self) -> &'static str {
        match self {
            How::Manual => "current",
            How::FileRule => "file",
            How::TitleRule => "title",
            How::AppRule => "app",
            How::Anchor => "anchor",
            How::Number => "number",
            How::Carry => "carry",
            How::None => "none",
            How::Off => "off",
        }
    }
    fn of(kind: RuleKind) -> How {
        match kind {
            RuleKind::File => How::FileRule,
            RuleKind::Title => How::TitleRule,
            RuleKind::App => How::AppRule,
        }
    }
    /// The time went to a real group (not the fallback, not out of scope).
    pub fn grouped(self) -> bool {
        !matches!(self, How::None | How::Off)
    }
}

#[derive(Clone, Debug)]
pub struct Seg {
    pub s: i64,
    pub e: i64,
    pub exe: String,  // lower case
    pub app: String,  // display label
    pub title: String,
    pub file: String, // file name in the title (state::file_name)
    pub own: String,  // group of the window itself (its rule, else its number), "" if none
    pub group: String,
    pub how: How,
}

pub fn merge(mut iv: Vec<(i64, i64)>) -> Vec<(i64, i64)> {
    iv.retain(|x| x.1 > x.0);
    iv.sort();
    let mut out: Vec<(i64, i64)> = Vec::new();
    for (s, e) in iv {
        match out.last_mut() {
            Some(l) if s <= l.1 => l.1 = l.1.max(e),
            _ => out.push((s, e)),
        }
    }
    out
}

/// [lo, hi) minus the (merged) AFK intervals.
pub fn active_from_afk(afk: &[(i64, i64)], lo: i64, hi: i64) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    let mut cur = lo;
    for &(s, e) in &merge(afk.to_vec()) {
        if e <= cur {
            continue;
        }
        if s >= hi {
            break;
        }
        if s > cur {
            out.push((cur, s.min(hi)));
        }
        cur = cur.max(e);
    }
    if cur < hi {
        out.push((cur, hi));
    }
    out
}

/// Window events (s, e, exe, title) -> pieces inside [lo, hi) and inside `active`. Never overlapping; an event is
/// stretched to the next one when the gap is <= FLOOD_MS.
pub fn window_segments(win: &[(i64, i64, String, String)], active: &[(i64, i64)], lo: i64, hi: i64) -> Vec<Seg> {
    let mut ev: Vec<&(i64, i64, String, String)> = win.iter().collect();
    ev.sort_by_key(|w| w.0);
    let mut out = Vec::new();
    let mut prev_end = i64::MIN;
    for (i, w) in ev.iter().enumerate() {
        let mut e0 = w.1;
        if let Some(n) = ev.get(i + 1) {
            if n.0 - e0 >= 0 && n.0 - e0 <= FLOOD_MS {
                e0 = n.0;
            }
        }
        let s = w.0.max(prev_end).max(lo);
        let e = e0.min(hi);
        prev_end = prev_end.max(e0);
        if e <= s {
            continue;
        }
        let app = app_label(&w.2);
        let exe = w.2.to_ascii_lowercase();
        let file = state::file_name(&w.3);
        for &(a, b) in active {
            if b <= s {
                continue;
            }
            if a >= e {
                break;
            }
            out.push(Seg { s: a.max(s), e: b.min(e), exe: exe.clone(), app: app.clone(), title: w.3.clone(),
                           file: file.clone(), own: String::new(), group: String::new(), how: How::None });
        }
    }
    out
}

/// Records of the log -> (window events, AFK intervals).
pub fn split_records(recs: &[Rec]) -> (Vec<(i64, i64, String, String)>, Vec<(i64, i64)>) {
    let mut win = Vec::new();
    let mut afk = Vec::new();
    for r in recs {
        match r {
            Rec::Win { s, e, exe, title } => win.push((*s, *e, exe.clone(), title.clone())),
            Rec::Afk { s, e } => afk.push((*s, *e)),
            Rec::Start { .. } => {}
        }
    }
    (win, afk)
}

/// Cuts segments at the change points of the current group, so each piece has one current group.
pub fn split_at(segs: Vec<Seg>, points: &[i64]) -> Vec<Seg> {
    if points.is_empty() {
        return segs;
    }
    let mut out = Vec::with_capacity(segs.len());
    for sg in segs {
        let mut cur = sg.s;
        let i = points.partition_point(|&p| p <= sg.s);
        for &p in points[i..].iter().take_while(|&&p| p < sg.e) {
            out.push(Seg { s: cur, e: p, ..sg.clone() });
            cur = p;
        }
        out.push(Seg { s: cur, ..sg });
    }
    out
}

/// Assigns the group of every segment (rules in the module docs). Segments come back sorted by start.
pub fn assign(segs: &mut [Seg], cfg: &Config, idx: &NumberIndex, current: &[(i64, String)]) {
    segs.sort_by_key(|x| x.s);
    let nb = &cfg.numbers;
    for sg in segs.iter_mut() {
        sg.group.clear();
        if !cfg.in_scope(&sg.exe) {
            sg.how = How::Off;
            sg.own.clear();
            continue;
        }
        match cfg.rule_for(&sg.exe, &sg.title, &sg.file) {
            Some((g, kind)) => {
                sg.own = g.to_string();
                sg.how = How::of(kind);
            }
            None => {
                sg.own = if nb.applies(&sg.exe) { idx.find(&sg.title, nb.known_only).unwrap_or_default() }
                         else { String::new() };
                sg.how = How::None;
            }
        }
    }
    let anchor_ms = if nb.enabled && !nb.anchor_app.is_empty() { nb.anchor_min * 60_000 } else { 0 };
    let carry_ms = if nb.enabled { nb.carry_min * 60_000 } else { 0 };
    let anchors: Vec<(i64, i64, String)> = segs.iter()
        .filter(|x| x.how != How::Off && x.exe == nb.anchor_app && !x.own.is_empty())
        .map(|x| (x.s, x.e, x.own.clone())).collect();
    let mut last: Option<(String, i64)> = None;
    for sg in segs.iter_mut() {
        if sg.how == How::Off {
            continue;
        }
        if let Some(c) = current_at(current, sg.s) {
            sg.group = c.to_string();
            sg.how = How::Manual;
        } else if matches!(sg.how, How::FileRule | How::TitleRule | How::AppRule) {
            sg.group = sg.own.clone();
        } else {
            let numbered = nb.applies(&sg.exe);
            let mut found: Option<String> = None;
            if numbered && anchor_ms > 0 && !anchors.is_empty() {
                let (lo, hi) = (sg.s - anchor_ms, sg.e + anchor_ms);
                let mut weight: BTreeMap<&str, (i64, i64)> = BTreeMap::new(); // group -> (overlap, -distance)
                let start = anchors.partition_point(|a| a.1 <= lo);
                for a in &anchors[start..] {
                    if a.0 >= hi {
                        break;
                    }
                    let ov = a.1.min(hi) - a.0.max(lo);
                    if ov > 0 {
                        let dist = 0.max(a.0 - sg.e).max(sg.s - a.1);
                        let w = weight.entry(a.2.as_str()).or_insert((0, i64::MIN));
                        w.0 += ov;
                        w.1 = w.1.max(-dist);
                    }
                }
                found = weight.iter().max_by(|x, y| x.1.cmp(y.1).then(x.0.cmp(y.0))).map(|x| x.0.to_string());
            }
            if let Some(g) = found {
                sg.group = g;
                sg.how = How::Anchor;
            } else if !sg.own.is_empty() {
                sg.group = sg.own.clone();
                sg.how = How::Number;
            } else if let Some((lg, _)) = last.as_ref().filter(|l| numbered && carry_ms > 0 && sg.s - l.1 <= carry_ms) {
                sg.group = lg.clone();
                sg.how = How::Carry;
            } else {
                sg.group = cfg.fallback.clone();
                sg.how = How::None;
            }
        }
        if sg.how != How::None && sg.how != How::Carry {
            last = Some((sg.group.clone(), sg.e));
        }
    }
}

pub type Key = (Date, String, String, How, String); // date, group, app, how, own

pub fn totals(segs: &[Seg]) -> BTreeMap<Key, i64> {
    let mut out = BTreeMap::new();
    for sg in segs {
        for (d, s, e) in split_days(sg.s, sg.e) {
            *out.entry((d, sg.group.clone(), sg.app.clone(), sg.how, sg.own.clone())).or_insert(0) += e - s;
        }
    }
    out
}

pub type HourKey = (Date, u32, String, String, How); // date, hour of the day, group, app, how

/// Time per day and hour of the day.
pub fn hours(segs: &[Seg]) -> BTreeMap<HourKey, i64> {
    let mut out = BTreeMap::new();
    for sg in segs {
        for (d, h, ms) in split_hours(sg.s, sg.e) {
            *out.entry((d, h, sg.group.clone(), sg.app.clone(), sg.how)).or_insert(0) += ms;
        }
    }
    out
}

pub struct Report {
    pub segs: Vec<Seg>,
    pub totals: BTreeMap<Key, i64>,
    pub hours: BTreeMap<HourKey, i64>,
}

/// Whole pipeline for local days [from, to].
pub fn build(recs: &[Rec], cfg: &Config, idx: &NumberIndex, current: &[(i64, String)], from: Date, to: Date) -> Report {
    let lo = crate::time::local_midnight(from);
    let hi = crate::time::local_midnight(to.add_days(1));
    let nb = &cfg.numbers;
    let pad = if nb.enabled { nb.anchor_min.max(nb.carry_min) * 60_000 } else { 0 };
    let (win, afk) = split_records(recs);
    let active = active_from_afk(&afk, lo - pad, hi + pad);
    let segs = window_segments(&win, &active, lo - pad, hi + pad);
    let points: Vec<i64> = current.iter().map(|x| x.0).collect();
    let mut segs = split_at(segs, &points);
    assign(&mut segs, cfg, idx, current);
    let segs: Vec<Seg> = segs.into_iter().filter(|x| x.e > lo && x.s < hi)
        .map(|mut x| { x.s = x.s.max(lo); x.e = x.e.min(hi); x }).collect();
    let totals = totals(&segs);
    let hours = hours(&segs);
    Report { segs, totals, hours }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Group, Numbers, Rule};
    use crate::time::local_ms;

    const D: Date = Date { y: 2026, m: 11, d: 18 };

    fn lt(h: u32, m: u32) -> i64 {
        local_ms(D, h, m, 0)
    }

    fn numbers_cfg(anchor_min: i64) -> Config {
        Config {
            scope: vec!["acad.exe".into(), "excel.exe".into(), "pdfxedit.exe".into(), "fsviewer.exe".into()],
            fallback: "без номера".into(),
            numbers: Numbers { enabled: true, known_only: true, anchor_app: "acad.exe".into(), anchor_min, carry_min: 30,
                               sources: Vec::new(), apps: Vec::new() },
            ..Config::empty("Номера")
        }
    }

    fn seg(s: i64, e: i64, exe: &str, title: &str) -> Seg {
        Seg { s, e, exe: exe.into(), app: app_label(exe), title: title.into(), file: state::file_name(title),
              own: String::new(), group: String::new(), how: How::None }
    }

    #[test]
    fn intervals_and_segments() {
        assert_eq!(merge(vec![(5, 7), (1, 3), (2, 4), (9, 9), (7, 8)]), vec![(1, 4), (5, 8)]);
        assert_eq!(active_from_afk(&[(100, 200), (150, 250)], 0, 300), vec![(0, 100), (250, 300)]);
        assert_eq!(active_from_afk(&[], 0, 10), vec![(0, 10)]);
        let w = |s, e, x: &str, t: &str| (s, e, x.to_string(), t.to_string());
        // photos flicked once per poll: each event is stretched to the next one
        let win = vec![w(0, 29_200, "acad.exe", "a.dwg"), w(30_000, 31_000, "FSViewer.exe", "IMG_1.JPG"),
                       w(32_000, 32_000, "FSViewer.exe", "IMG_2.JPG"), w(33_000, 33_000, "FSViewer.exe", "IMG_3.JPG"),
                       w(43_000, 47_000, "FSViewer.exe", "IMG_3.JPG"), w(49_000, 52_000, "EXCEL.EXE", "b.xlsx")];
        let got: Vec<(String, i64, i64)> = window_segments(&win, &[(0, 100_000)], 0, 100_000).into_iter()
            .map(|s| (s.title, s.s, s.e)).collect();
        assert_eq!(got, vec![("a.dwg".into(), 0, 30_000), ("IMG_1.JPG".into(), 30_000, 32_000),
                             ("IMG_2.JPG".into(), 32_000, 33_000), ("IMG_3.JPG".into(), 43_000, 49_000),
                             ("b.xlsx".into(), 49_000, 52_000)]);
        // AFK gap and clipping
        let k = 1000;
        let win = vec![w(-50 * k, 60 * k, "acad.exe", "x"), w(60 * k, 250 * k, "EXCEL.EXE", "y"),
                       w(255 * k, 280 * k, "FSViewer.exe", "p"), w(300 * k, 400 * k, "PDFXEdit.exe", "q")];
        let got: Vec<(String, i64, i64)> = window_segments(&win, &[(0, 100 * k), (200 * k, 320 * k)], 0, 310 * k)
            .into_iter().map(|s| (s.app, s.s / k, s.e / k)).collect();
        assert_eq!(got, vec![("AutoCAD".into(), 0, 60), ("Excel".into(), 60, 100), ("Excel".into(), 200, 250),
                             ("FastStone".into(), 255, 280), ("PDF-XChange".into(), 300, 310)]);
    }

    #[test]
    fn numbers_anchor_and_carry() {
        let idx = crate::numbers::tests::sample();
        let base = vec![seg(lt(9, 50), lt(10, 20), "acad.exe", "400500_Plan.dwg"),
                        seg(lt(10, 25), lt(10, 30), "fsviewer.exe", "IMG_0268.JPG"),
                        seg(lt(10, 30), lt(10, 40), "excel.exe", "556677 Tabelle.xlsx"),
                        seg(lt(11, 20), lt(11, 25), "fsviewer.exe", "IMG_0269.JPG")];
        let run = |v: &Vec<Seg>, anchor: i64| {
            let mut v = v.clone();
            assign(&mut v, &numbers_cfg(anchor), &idx, &[]);
            v.iter().map(|x| (x.group.clone(), x.how, x.own.clone())).collect::<Vec<_>>()
        };
        assert_eq!(run(&base, 0), vec![("400500".into(), How::Number, "400500".into()),
                                       ("400500".into(), How::Carry, "".into()),
                                       ("100200300".into(), How::Number, "100200300".into()),
                                       ("без номера".into(), How::None, "".into())]);
        assert_eq!(run(&base, 30), vec![("400500".into(), How::Anchor, "400500".into()),
                                        ("400500".into(), How::Anchor, "".into()),
                                        ("400500".into(), How::Anchor, "100200300".into()),
                                        ("без номера".into(), How::None, "".into())]);
        // a short look at another drawing does not move the time
        let sw = vec![seg(lt(9, 0), lt(10, 0), "acad.exe", "400500_Plan.dwg"),
                      seg(lt(10, 0), lt(10, 5), "acad.exe", "556677_Beispiel.dwg"),
                      seg(lt(10, 5), lt(10, 30), "acad.exe", "400500_Plan.dwg"),
                      seg(lt(10, 30), lt(10, 40), "acad.exe", "100200300_Plan.dwg"),
                      seg(lt(10, 40), lt(10, 45), "pdfxedit.exe", "400500_Plan.pdf"),
                      seg(lt(10, 45), lt(12, 0), "acad.exe", "100200300_Plan.dwg")];
        let got: Vec<String> = run(&sw, 30).into_iter().map(|x| x.0).collect();
        assert_eq!(got, ["400500", "400500", "400500", "100200300", "100200300", "100200300"]);
        // equal time: the nearer drawing
        let tie = vec![seg(lt(10, 0), lt(10, 10), "acad.exe", "400500_Plan.dwg"),
                       seg(lt(10, 10), lt(10, 12), "fsviewer.exe", "IMG_1.JPG"),
                       seg(lt(10, 18), lt(10, 20), "fsviewer.exe", "IMG_2.JPG"),
                       seg(lt(10, 20), lt(10, 30), "acad.exe", "2003004_Plan.dwg")];
        let got: Vec<String> = run(&tie, 30).into_iter().map(|x| x.0).collect();
        assert_eq!(got, ["400500", "400500", "2003004", "2003004"]);
        // every program in the config, numbers only in the work programs: a browser near the drawing keeps no group
        let mixed = vec![seg(lt(9, 0), lt(10, 0), "acad.exe", "400500_Plan.dwg"),
                         seg(lt(10, 0), lt(10, 10), "chrome.exe", "News 556677 - Google Chrome"),
                         seg(lt(10, 10), lt(10, 20), "fsviewer.exe", "IMG_7.JPG")];
        let mut cfg = numbers_cfg(30);
        cfg.scope.clear();
        cfg.numbers.apps = vec!["acad.exe".into(), "fsviewer.exe".into()];
        let mut v = mixed.clone();
        assign(&mut v, &cfg, &idx, &[]);
        let got: Vec<(String, How)> = v.iter().map(|x| (x.group.clone(), x.how)).collect();
        assert_eq!(got, vec![("400500".into(), How::Anchor), ("без номера".into(), How::None),
                             ("400500".into(), How::Anchor)]);
        cfg.numbers.apps.clear();
        let mut v = mixed;
        assign(&mut v, &cfg, &idx, &[]);
        assert_eq!(v[1].how, How::Anchor);
    }

    #[test]
    fn groups_rules_current_and_scope() {
        let idx = NumberIndex::default();
        let mut cfg = Config::example();
        cfg.groups.push(Group { name: "Проект X".into(), color: None,
                                rules: vec![Rule { kind: RuleKind::File, value: "Bericht.xlsx".into() }] });
        cfg.set_rule(RuleKind::App, "game.exe", Some("Игры"));
        let w = |a: i64, b: i64, x: &str, t: &str| Rec::Win { s: a, e: b, exe: x.into(), title: t.into() };
        let recs = vec![w(lt(9, 0), lt(9, 30), "EXCEL.EXE", "Bericht.xlsx - Excel"),
                        w(lt(9, 30), lt(10, 0), "EXCEL.EXE", "Liste.xlsx - Excel"),
                        w(lt(10, 0), lt(10, 20), "chrome.exe", "ChatGPT - Google Chrome"),
                        w(lt(10, 20), lt(10, 40), "chrome.exe", "Nachrichten - Google Chrome"),
                        w(lt(10, 40), lt(11, 0), "game.exe", "Game Client"),
                        w(lt(11, 0), lt(11, 30), "chrome.exe", "Nachrichten - Google Chrome"),
                        Rec::Afk { s: lt(9, 50), e: lt(10, 0) }];
        let current = vec![(lt(11, 10), "Видео".to_string()), (lt(11, 20), String::new())];
        let r = build(&recs, &cfg, &idx, &current, D, D);
        let get = |g: &str, how: How| r.totals.iter().filter(|(k, _)| k.1 == g && k.3 == how)
            .map(|(_, v)| *v).sum::<i64>() / 60_000;
        assert_eq!(get("Проект X", How::FileRule), 30); // the file rule beats the app rule of «Работа»
        assert_eq!(get("Работа", How::AppRule), 20); // 9:30-9:50, then AFK
        assert_eq!(get("ИИ", How::TitleRule), 20);
        assert_eq!(get("Игры", How::AppRule), 20);
        assert_eq!(get("Без группы", How::None), 20 + 10 + 10); // 10:20-10:40, 11:00-11:10, 11:20-11:30
        assert_eq!(get("Видео", How::Manual), 10);
        // a config for one program only: the rest is out of scope
        cfg.scope = vec!["excel.exe".into()];
        let r = build(&recs, &cfg, &idx, &[], D, D);
        let off: i64 = r.totals.iter().filter(|(k, _)| k.3 == How::Off).map(|(_, v)| *v).sum::<i64>() / 60_000;
        assert_eq!(off, 90);
        assert!(r.totals.keys().filter(|k| k.3 == How::Off).all(|k| k.1.is_empty()));
    }

    #[test]
    fn numbers_with_file_rule_and_current_group() {
        let idx = crate::numbers::tests::sample();
        let mut cfg = numbers_cfg(30);
        cfg.set_rule(RuleKind::File, "Neubau_Mast.dwg", Some("100200300"));
        cfg.set_rule(RuleKind::File, "Neubau_Mast", Some("100200300"));
        let w = |a: i64, b: i64, x: &str, t: &str| Rec::Win { s: a, e: b, exe: x.into(), title: t.into() };
        let recs = vec![w(lt(9, 0), lt(10, 0), "acad.exe", "Autodesk AutoCAD 2026 - [Neubau_Mast.dwg]"),
                        w(lt(10, 0), lt(10, 20), "EXCEL.EXE", "Tabelle.xlsx - Excel"),
                        w(lt(10, 20), lt(11, 0), "game.exe", "Game Client"),
                        w(lt(11, 0), lt(12, 0), "acad.exe", "Autodesk AutoCAD 2026 - [400500_AP.dwg]"),
                        w(lt(12, 0), lt(12, 30), "PDFXEdit.exe", "Neubau_Mast - PDF-XChange Editor")];
        let current = vec![(lt(11, 30), "2003004".to_string()), (lt(12, 10), String::new())];
        let r = build(&recs, &cfg, &idx, &current, D, D);
        let get = |g: &str, app: &str, how: How| r.totals.iter()
            .filter(|(k, _)| k.1 == g && k.2 == app && k.3 == how).map(|(_, v)| *v).sum::<i64>() / 60_000;
        assert_eq!(get("100200300", "AutoCAD", How::FileRule), 60); // drawing without a number, file rule
        assert_eq!(get("100200300", "Excel", How::Anchor), 20); // pulled by that drawing
        assert_eq!(get("", "game", How::Off), 40); // out of scope
        assert_eq!(get("400500", "AutoCAD", How::Anchor), 30); // 11:00-11:30
        assert_eq!(get("2003004", "AutoCAD", How::Manual), 30); // 11:30-12:00 the current group wins
        assert_eq!(get("2003004", "PDF-XChange", How::Manual), 10); // 12:00-12:10 also over the file rule
        assert_eq!(get("100200300", "PDF-XChange", How::FileRule), 20); // 12:10-12:30 ended: the file rule again
        assert_eq!(r.totals.values().sum::<i64>() / 60_000, 210);
    }
}
