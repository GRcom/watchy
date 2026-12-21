//! Pomodoro timer: settings, finished work sessions with a note, and a daily goal that changes in small steps.
//!
//! Files in the data folder (written only by the timer window, `watchy.exe --timer`):
//!   `timer.txt` — settings, `key = value` (see `Settings`)
//!   `focus.tsv` — one line per work session: `F <start_ms> <end_ms> <work_ms> <planned_min> <group> <note>`
//!                 (`work_ms` = running time without pauses; group and note are escaped like the log)
//!   `focus.run` — the session that runs now, the same line with `end_ms` = its last save (every 30 s); a timer that
//!                 starts and finds it (the last one was closed or crashed) moves it into `focus.tsv`
//!
//! Group: optional group of the session (a site number, a group of a config). While the session runs, the window
//! time without a group of its own (browser, mail, …) goes to it: `attr::assign`, `How::Focus`.
//!
//! Daily goal ("small steps"): it starts at `goal_start` sessions a day. After `step_days` days in a row with the goal
//! reached it grows by one (up to `goal_max`); after `step_days` days in a row below the goal it drops by one (not
//! below 1). Days without any session (weekend, holiday) do not count either way. Only full sessions (run to the end)
//! count for the goal; a stopped one is kept with its minutes.

use crate::logfmt::{escape, unescape};
use crate::paths;
use crate::time::{self, Date};
use std::collections::BTreeMap;
use std::path::Path;

/// A session counts as full when it ran at least this close to its planned length.
const FULL_SLACK_MS: i64 = 2_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub work_min: u32,
    pub short_min: u32,
    pub long_min: u32,
    /// a long break after every N work sessions
    pub long_every: u32,
    pub goal_start: u32,
    pub goal_max: u32,
    /// days in a row that move the goal up or down; 0 = the goal stays at `goal_start`
    pub step_days: u32,
    pub on_top: bool,
    pub sound: bool,
    /// a break starts by itself when a work session ends
    pub auto_break: bool,
    /// the next work session starts by itself when a break ends
    pub auto_work: bool,
    /// where the user left the timer window: top-left corner in screen pixels (None: bottom-right corner of the screen)
    pub pos: Option<(i32, i32)>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { work_min: 25, short_min: 5, long_min: 15, long_every: 4, goal_start: 3, goal_max: 12, step_days: 3,
                   on_top: true, sound: true, auto_break: true, auto_work: false, pos: None }
    }
}

impl Settings {
    pub fn parse(text: &str) -> Settings {
        let m = paths::parse_settings(text);
        let d = Settings::default();
        let n = |k: &str, def: u32, lo: u32, hi: u32| {
            m.get(k).and_then(|v| v.parse::<u32>().ok()).map(|v| v.clamp(lo, hi)).unwrap_or(def)
        };
        let b = |k: &str, def: bool| match m.get(k).map(|v| v.to_ascii_lowercase()) {
            Some(v) if ["1", "true", "yes", "on", "да"].contains(&v.as_str()) => true,
            Some(v) if ["0", "false", "no", "off", "нет"].contains(&v.as_str()) => false,
            _ => def,
        };
        let goal_start = n("goal_start", d.goal_start, 1, 50);
        Settings {
            work_min: n("work_min", d.work_min, 1, 180),
            short_min: n("short_min", d.short_min, 1, 60),
            long_min: n("long_min", d.long_min, 1, 120),
            long_every: n("long_every", d.long_every, 1, 20),
            goal_start,
            goal_max: n("goal_max", d.goal_max, 1, 50).max(goal_start),
            step_days: n("step_days", d.step_days, 0, 30),
            on_top: b("on_top", d.on_top),
            sound: b("sound", d.sound),
            auto_break: b("auto_break", d.auto_break),
            auto_work: b("auto_work", d.auto_work),
            pos: m.get("x").and_then(|x| x.parse().ok()).zip(m.get("y").and_then(|y| y.parse().ok())),
        }
    }

    pub fn format(&self) -> String {
        let yn = |x: bool| if x { "1" } else { "0" };
        let mut s = format!("# Watchy timer: minutes of work / short break / long break, long break after N sessions, daily goal\n\
                 work_min = {}\nshort_min = {}\nlong_min = {}\nlong_every = {}\n\
                 goal_start = {}\ngoal_max = {}\nstep_days = {}\n\
                 on_top = {}\nsound = {}\nauto_break = {}\nauto_work = {}\n",
                self.work_min, self.short_min, self.long_min, self.long_every, self.goal_start, self.goal_max,
                self.step_days, yn(self.on_top), yn(self.sound), yn(self.auto_break), yn(self.auto_work));
        if let Some((x, y)) = self.pos {
            s.push_str(&format!("# window position (screen pixels), written when the timer closes\nx = {x}\ny = {y}\n"));
        }
        s
    }

    pub fn load() -> Settings {
        std::fs::read_to_string(paths::timer_file()).map(|t| Settings::parse(&t)).unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(paths::data_dir())?;
        std::fs::write(paths::timer_file(), self.format())
    }
}

/// One work session.
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub s: i64,
    pub e: i64,
    /// running time without pauses
    pub work_ms: i64,
    pub planned_min: u32,
    pub group: String,
    pub note: String,
}

impl Session {
    pub fn full(&self) -> bool {
        self.work_ms + FULL_SLACK_MS >= self.planned_min as i64 * 60_000
    }

    pub fn day(&self) -> Date {
        time::local_date(self.s)
    }

    pub fn format(&self) -> String {
        format!("F\t{}\t{}\t{}\t{}\t{}\t{}\n", self.s, self.e, self.work_ms, self.planned_min, escape(self.group.trim()),
                escape(self.note.trim()))
    }

    pub fn parse(line: &str) -> Option<Session> {
        let mut f = line.trim_end_matches(['\r', '\n']).split('\t');
        if f.next()? != "F" {
            return None;
        }
        let s = f.next()?.parse().ok()?;
        let e = f.next()?.parse().ok()?;
        let work_ms = f.next()?.parse().ok()?;
        let planned_min = f.next()?.parse().ok()?;
        let group = unescape(f.next().unwrap_or(""));
        let note = unescape(f.next().unwrap_or(""));
        (e >= s && work_ms >= 0).then_some(Session { s, e, work_ms, planned_min, group, note })
    }
}

pub fn parse_sessions(text: &str) -> Vec<Session> {
    let mut v: Vec<Session> = text.lines().filter_map(Session::parse).collect();
    v.sort_by_key(|x| x.s);
    v
}

pub fn load_from(path: &Path) -> Vec<Session> {
    crate::logfmt::read_text(path).map(|t| parse_sessions(&t)).unwrap_or_default()
}

pub fn load() -> Vec<Session> {
    load_from(&paths::focus_file())
}

pub fn append_to(path: &Path, s: &Session) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::OpenOptions::new().create(true).append(true).open(path)?.write_all(s.format().as_bytes())
}

pub fn append(s: &Session) -> std::io::Result<()> {
    append_to(&paths::focus_file(), s)
}

/// Rewrites the whole file (used when a note is changed).
pub fn save_all_to(path: &Path, v: &[Session]) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension("tsv.tmp");
    std::fs::write(&tmp, v.iter().map(Session::format).collect::<String>())?;
    std::fs::rename(&tmp, path)
}

pub fn save_all(v: &[Session]) -> std::io::Result<()> {
    save_all_to(&paths::focus_file(), v)
}

/// The running session (`focus.run`), if a timer left one.
pub fn load_run_from(path: &Path) -> Option<Session> {
    crate::logfmt::read_text(path).ok().and_then(|t| t.lines().find_map(Session::parse))
}

pub fn load_run() -> Option<Session> {
    load_run_from(&paths::focus_run_file())
}

pub fn save_run_to(path: &Path, s: &Session) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(path, s.format())
}

pub fn save_run(s: &Session) -> std::io::Result<()> {
    save_run_to(&paths::focus_run_file(), s)
}

pub fn clear_run() {
    let _ = std::fs::remove_file(paths::focus_run_file());
}

/// Saved sessions plus the running one; `now`: the timer still runs, so the running session lasts until now.
pub fn with_running(mut v: Vec<Session>, run: Option<Session>, now: Option<i64>) -> Vec<Session> {
    if let Some(mut r) = run {
        if let Some(t) = now {
            r.e = r.e.max(t);
        }
        v.push(r);
        v.sort_by_key(|x| x.s);
    }
    v
}

/// (start, end, group) of the sessions with a group, sorted by start.
pub fn intervals(v: &[Session]) -> Vec<(i64, i64, String)> {
    let mut out: Vec<(i64, i64, String)> = v.iter().filter(|s| !s.group.trim().is_empty() && s.e > s.s)
        .map(|s| (s.s, s.e, s.group.trim().to_string())).collect();
    out.sort();
    out
}

/// Notes of the latest sessions, newest first, each once (for quick choice).
pub fn recent_notes(v: &[Session], n: usize) -> Vec<String> {
    recent(v, n, |s| &s.note)
}

/// Groups of the latest sessions, newest first, each once.
pub fn recent_groups(v: &[Session], n: usize) -> Vec<String> {
    recent(v, n, |s| &s.group)
}

fn recent(v: &[Session], n: usize, field: impl Fn(&Session) -> &String) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in v.iter().rev() {
        let t = field(s).trim();
        if !t.is_empty() && !out.iter().any(|o| o.to_lowercase() == t.to_lowercase()) {
            out.push(t.to_string());
            if out.len() == n {
                break;
            }
        }
    }
    out
}

/// Full sessions per day.
pub fn done_per_day(v: &[Session]) -> BTreeMap<Date, u32> {
    let mut m = BTreeMap::new();
    for s in v.iter().filter(|s| s.full()) {
        *m.entry(s.day()).or_insert(0) += 1;
    }
    m
}

/// Goal of one day and how it went.
#[derive(Clone, Debug, PartialEq)]
pub struct GoalDay {
    pub day: Date,
    pub done: u32,
    pub goal: u32,
}

/// Where the goal stands today.
#[derive(Clone, Debug, PartialEq)]
pub struct GoalNow {
    pub goal: u32,
    pub done: u32,
    /// days in a row (before today) with the goal reached / missed since the last change
    pub met_in_row: u32,
    pub missed_in_row: u32,
}

/// Goal of every past day with sessions (oldest first) and the goal of `today`. Today never changes the goal: it moves
/// only after a day is over.
pub fn goals(v: &[Session], st: &Settings, today: Date) -> (Vec<GoalDay>, GoalNow) {
    let per_day = done_per_day(v);
    let active: Vec<Date> = {
        let mut d: Vec<Date> = v.iter().map(Session::day).collect();
        d.sort();
        d.dedup();
        d
    };
    let (mut goal, mut met, mut missed) = (st.goal_start.max(1), 0u32, 0u32);
    let mut hist = Vec::new();
    for day in active.into_iter().filter(|d| *d < today) {
        let done = per_day.get(&day).copied().unwrap_or(0);
        hist.push(GoalDay { day, done, goal });
        if st.step_days == 0 {
            continue;
        }
        if done >= goal {
            met += 1;
            missed = 0;
            if met >= st.step_days {
                goal = (goal + 1).min(st.goal_max.max(st.goal_start));
                met = 0;
            }
        } else {
            missed += 1;
            met = 0;
            if missed >= st.step_days {
                goal = goal.saturating_sub(1).max(1);
                missed = 0;
            }
        }
    }
    let done = per_day.get(&today).copied().unwrap_or(0);
    (hist, GoalNow { goal, done, met_in_row: met, missed_in_row: missed })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ses(day: Date, h: u32, work_min: i64, planned: u32, note: &str) -> Session {
        let s = time::local_ms(day, h, 0, 0);
        Session { s, e: s + work_min * 60_000, work_ms: work_min * 60_000, planned_min: planned, group: String::new(),
                  note: note.into() }
    }

    #[test]
    fn settings_round_trip_and_limits() {
        let d = Settings::default();
        assert_eq!(Settings::parse(&d.format()), d);
        let s = Settings::parse("# x\nwork_min = 0\nshort_min=7\ngoal_start = 5\ngoal_max = 2\non_top = нет\nsound = off\nbad\n");
        assert_eq!((s.work_min, s.short_min, s.goal_start, s.goal_max), (1, 7, 5, 5));
        assert!(!s.on_top && !s.sound && s.auto_break);
        assert_eq!(Settings::parse(""), d);
        // the window position: both numbers or none; negative values are a monitor left of / above the main one
        let p = Settings { pos: Some((-1500, 640)), ..Settings::default() };
        assert_eq!(Settings::parse(&p.format()), p);
        assert_eq!(Settings::parse("x = 100\n").pos, None);
        assert_eq!(Settings::parse("x = 100\ny = abc\n").pos, None);
        assert!(!d.format().contains("\nx = "));
    }

    #[test]
    fn session_lines() {
        let d = Date::new(2026, 3, 2);
        let mut a = ses(d, 9, 25, 25, "Отчёт\tчасть 2");
        a.group = "100200300".into();
        let line = a.format();
        assert_eq!(Session::parse(&line), Some(a.clone()));
        assert!(a.full());
        a.work_ms -= 60_000;
        assert!(!a.full());
        assert_eq!(Session::parse("W\t1\t2\tx.exe\tt"), None);
        assert_eq!(Session::parse("F\t5\t1\t0\t25\t"), None); // end before start
        let text = format!("{}garbage\n{}", ses(d, 11, 25, 25, "b").format(), ses(d, 9, 25, 25, "a").format());
        let v = parse_sessions(&text);
        assert_eq!(v.iter().map(|x| x.note.as_str()).collect::<Vec<_>>(), ["a", "b"]);
    }

    #[test]
    fn files_and_notes() {
        let dir = std::env::temp_dir().join(format!("watchy-focus-{}", std::process::id()));
        let p = dir.join("focus.tsv");
        let d = Date::new(2026, 3, 2);
        append_to(&p, &ses(d, 9, 25, 25, "Чертёж")).unwrap();
        append_to(&p, &ses(d, 10, 25, 25, "чертёж")).unwrap();
        append_to(&p, &ses(d, 11, 10, 25, "Почта")).unwrap();
        let mut v = load_from(&p);
        assert_eq!(v.len(), 3);
        assert_eq!(recent_notes(&v, 5), ["Почта", "чертёж"]); // the newest spelling, case does not matter
        assert_eq!(recent_notes(&v, 1), ["Почта"]);
        v[2].note = "Письма".into();
        save_all_to(&p, &v).unwrap();
        assert_eq!(load_from(&p)[2].note, "Письма");
        assert_eq!(done_per_day(&v)[&d], 2);
        // the running session
        let r = dir.join("focus.run");
        assert_eq!(load_run_from(&r), None);
        let mut run = ses(d, 12, 5, 25, "Звонок");
        run.group = "QR0707".into();
        save_run_to(&r, &run).unwrap();
        save_run_to(&r, &run).unwrap(); // overwritten, not appended
        assert_eq!(load_run_from(&r), Some(run.clone()));
        let all = with_running(v.clone(), Some(run.clone()), Some(run.e + 60_000));
        assert_eq!(all.len(), 4);
        assert_eq!(all[3].e, run.e + 60_000);
        assert_eq!(intervals(&all), vec![(run.s, run.e + 60_000, "QR0707".to_string())]);
        assert_eq!(recent_groups(&all, 3), ["QR0707"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn goal_steps_up_and_down() {
        let st = Settings { goal_start: 2, goal_max: 3, step_days: 2, ..Settings::default() };
        let d0 = Date::new(2026, 3, 2);
        let day = |i: i64| d0.add_days(i);
        let mut v = Vec::new();
        let mut add = |i: i64, n: u32| for k in 0..n { v.push(ses(day(i), 8 + k, 25, 25, "")) };
        add(0, 2); // goal 2 reached
        add(1, 3); // reached: 2 days in a row -> goal 3
        // day 2: nothing (weekend) — does not count
        add(3, 3); // goal 3 reached
        add(4, 3); // reached again: would be 4, but goal_max is 3
        add(5, 1); // missed
        add(6, 2); // missed again -> goal 2
        add(7, 1); // today
        let (hist, now) = goals(&v, &st, day(7));
        assert_eq!(hist.iter().map(|g| (g.done, g.goal)).collect::<Vec<_>>(),
                   [(2, 2), (3, 2), (3, 3), (3, 3), (1, 3), (2, 3)]);
        assert_eq!(now, GoalNow { goal: 2, done: 1, met_in_row: 0, missed_in_row: 0 });
        // a stopped session does not count for the goal
        let mut w = vec![ses(day(0), 8, 12, 25, "")];
        w.push(ses(day(0), 9, 25, 25, ""));
        assert_eq!(goals(&w, &st, day(1)).0[0].done, 1);
        // step_days 0: the goal stays
        let fixed = Settings { step_days: 0, ..st.clone() };
        assert_eq!(goals(&v, &fixed, day(7)).1.goal, 2);
        // never below 1
        let low = Settings { goal_start: 1, goal_max: 5, step_days: 1, ..Settings::default() };
        let w = vec![ses(day(0), 8, 5, 25, "")];
        assert_eq!(goals(&w, &low, day(3)).1.goal, 1);
    }
}
