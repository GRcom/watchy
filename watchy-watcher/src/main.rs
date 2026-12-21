//! watchy-watcher: records the foreground window of the recorded programs and the away (idle) periods into
//! `<data>\log\YYYY-MM-DD.tsv` (format: watchy-core crate docs). No window. Read-only towards every other program: it
//! only asks Windows which window is in front and when the last input happened.
//!
//! Settings are re-read on the fly: `programs.txt` (recording filter), `settings.txt` (`idle_s = 180`, `poll_ms = 1000`).
//! One instance per session (named mutex). Errors go to `watcher.log`.

#![cfg_attr(not(test), windows_subsystem = "windows")]

use std::io::Write;
use watchy_core::filter::Filter;
use watchy_core::logfmt::{self, Rec};
use watchy_core::{paths, time, update};

const CHUNK_MS: i64 = 30_000; // open spans are written at least every 30 s (data lost on a hard kill <= 30 s)
const JUMP_MS: i64 = 5_000; // a longer gap between polls = sleep / hibernate / stall: spans end at their last poll
const JUMP_POLLS: i64 = 3; // with a slow `poll_ms` the gap must also be longer than this many polls

struct Span {
    start: i64,
    last: i64,
}

struct WinSpan {
    span: Span,
    exe: String,
    title: String,
}

/// State machine of the watcher, free of Win32 so it can be tested.
#[derive(Default)]
pub struct Tracker {
    win: Option<WinSpan>,
    afk: Option<Span>,
    prev: Option<i64>,
    /// poll interval (`poll_ms`)
    pub poll_ms: i64,
}

impl Tracker {
    /// One poll: `now` epoch ms, `idle_ms` since the last input, `fg` = (exe lower case, title) of the foreground window
    /// if it is an allowed app. Returns the records to append.
    pub fn tick(&mut self, now: i64, idle_ms: i64, idle_limit_ms: i64, fg: Option<(String, String)>) -> Vec<Rec> {
        let mut out = Vec::new();
        if let Some(p) = self.prev {
            if now - p > JUMP_MS.max(JUMP_POLLS * self.poll_ms) || now < p {
                self.flush_all(&mut out, None);
            }
        }
        self.prev = Some(now);

        // away: from the last input on
        if idle_ms >= idle_limit_ms {
            match &mut self.afk {
                Some(a) => a.last = now,
                None => self.afk = Some(Span { start: now - idle_ms, last: now }),
            }
        } else if let Some(a) = self.afk.take() {
            let end = (now - idle_ms).max(a.start);
            out.push(Rec::Afk { s: a.start, e: end });
        }

        // foreground window
        let same = matches!((&self.win, &fg), (Some(w), Some((x, t))) if &w.exe == x && &w.title == t);
        if same {
            self.win.as_mut().unwrap().span.last = now;
        } else {
            if let Some(w) = self.win.take() {
                // the change happened between the last poll and now: end at now (flood), as the poll gap is normal
                out.push(Rec::Win { s: w.span.start, e: now.max(w.span.start), exe: w.exe, title: w.title });
            }
            if let Some((exe, title)) = fg {
                self.win = Some(WinSpan { span: Span { start: now, last: now }, exe, title });
            }
        }

        // chunks: keep at most CHUNK_MS unwritten
        if let Some(w) = &mut self.win {
            if now - w.span.start >= CHUNK_MS {
                out.push(Rec::Win { s: w.span.start, e: now, exe: w.exe.clone(), title: w.title.clone() });
                w.span.start = now;
            }
        }
        if let Some(a) = &mut self.afk {
            if now - a.start >= CHUNK_MS {
                out.push(Rec::Afk { s: a.start, e: now });
                a.start = now;
            }
        }
        out
    }

    /// End all open spans at their last poll (sleep, shutdown) or at `at`.
    pub fn flush_all(&mut self, out: &mut Vec<Rec>, at: Option<i64>) {
        if let Some(w) = self.win.take() {
            let e = at.unwrap_or(w.span.last).max(w.span.start);
            if e > w.span.start {
                out.push(Rec::Win { s: w.span.start, e, exe: w.exe, title: w.title });
            }
        }
        if let Some(a) = self.afk.take() {
            let e = at.unwrap_or(a.last).max(a.start);
            if e > a.start {
                out.push(Rec::Afk { s: a.start, e });
            }
        }
    }
}

use watchy_core::win32;

fn log_error(msg: &str) {
    let p = paths::watcher_log();
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let now = time::now_ms();
        let _ = writeln!(f, "{} {} {msg}", time::local_date(now), time::clock(now));
    }
}

struct Config {
    filter: Filter,
    idle_ms: i64,
    poll_ms: u64,
    stamp: (std::time::SystemTime, std::time::SystemTime),
}

fn mtime(p: &std::path::Path) -> std::time::SystemTime {
    std::fs::metadata(p).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH)
}

fn stamps() -> (std::time::SystemTime, std::time::SystemTime) {
    (mtime(&paths::programs_file()), mtime(&paths::settings_file()))
}

impl Config {
    fn load() -> Config {
        let set = paths::read_settings();
        Config {
            filter: Filter::load(),
            idle_ms: paths::num(&set, "idle_s", 180).clamp(10, 3600) * 1000,
            poll_ms: paths::num(&set, "poll_ms", 1000).clamp(200, 10_000) as u64,
            stamp: stamps(),
        }
    }

    fn changed(&self) -> bool {
        self.stamp != stamps()
    }

    fn describe(&self) -> String {
        let f = &self.filter;
        if f.all {
            format!("all programs, not: {}", f.exclude.iter().cloned().collect::<Vec<_>>().join(","))
        } else {
            format!("only: {}", f.include.iter().cloned().collect::<Vec<_>>().join(","))
        }
    }
}

fn write(recs: &[Rec]) {
    if recs.is_empty() {
        return;
    }
    let dir = paths::log_dir();
    // a record goes to the file of its start day
    let mut by_day: Vec<(time::Date, Vec<Rec>)> = Vec::new();
    for r in recs {
        let s = match r {
            Rec::Win { s, .. } | Rec::Afk { s, .. } => *s,
            Rec::Start { t, .. } => *t,
        };
        let d = time::local_date(s);
        match by_day.iter_mut().find(|x| x.0 == d) {
            Some(x) => x.1.push(r.clone()),
            None => by_day.push((d, vec![r.clone()])),
        }
    }
    for (d, v) in by_day {
        if let Err(e) = logfmt::append(&dir, d, &v) {
            log_error(&format!("write {}: {e}", dir.display()));
        }
    }
}

fn main() {
    if !win32::single_instance(win32::WATCHER_MUTEX) {
        return; // another watcher is running
    }
    let _ = std::fs::create_dir_all(paths::log_dir());
    if !paths::programs_file().exists() {
        let _ = std::fs::write(paths::programs_file(), Filter::default_new().format());
    }
    let mut cfg = Config::load();
    write(&[Rec::Start { t: time::now_ms(), text: format!("watchy-watcher {} {}", env!("CARGO_PKG_VERSION"),
                                                          cfg.describe()) }]);
    let mut tr = Tracker::default();
    let mut n: u64 = 0;
    // an update of this install folder asks the watcher to stop: the open spans are written first
    let stop = std::env::current_exe().ok().and_then(|p| p.parent().and_then(|d| win32::Event::open(&update::stop_event_name(d))));
    loop {
        n += 1;
        if stop.as_ref().is_some_and(|e| e.is_set()) {
            let mut rest = Vec::new();
            tr.flush_all(&mut rest, None);
            rest.push(Rec::Start { t: time::now_ms(), text: "watchy-watcher stopped for an update".into() });
            write(&rest);
            return;
        }
        if n % 5 == 0 && cfg.changed() {
            cfg = Config::load();
            write(&[Rec::Start { t: time::now_ms(), text: format!("settings {}", cfg.describe()) }]);
        }
        let fg = win32::foreground().filter(|(exe, _)| cfg.filter.allows(exe));
        tr.poll_ms = cfg.poll_ms as i64;
        let recs = tr.tick(time::now_ms(), win32::idle_ms(), cfg.idle_ms, fg);
        write(&recs);
        std::thread::sleep(std::time::Duration::from_millis(cfg.poll_ms));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fg(x: &str, t: &str) -> Option<(String, String)> {
        Some((x.into(), t.into()))
    }

    fn run(tr: &mut Tracker, steps: &[(i64, i64, Option<(String, String)>)]) -> Vec<Rec> {
        steps.iter().flat_map(|(now, idle, f)| tr.tick(*now, *idle, 180_000, f.clone())).collect()
    }

    #[test]
    fn spans_change_and_flood() {
        let mut tr = Tracker::default();
        let out = run(&mut tr, &[(0, 0, fg("cad.exe", "a.dwg")), (1000, 0, fg("cad.exe", "a.dwg")),
                                 (2000, 0, fg("fsviewer.exe", "1.jpg")), (3000, 0, fg("fsviewer.exe", "2.jpg")),
                                 (4000, 0, None), (5000, 0, None)]);
        assert_eq!(out, vec![Rec::Win { s: 0, e: 2000, exe: "cad.exe".into(), title: "a.dwg".into() },
                             Rec::Win { s: 2000, e: 3000, exe: "fsviewer.exe".into(), title: "1.jpg".into() },
                             Rec::Win { s: 3000, e: 4000, exe: "fsviewer.exe".into(), title: "2.jpg".into() }]);
    }

    #[test]
    fn chunks_every_30_s() {
        let mut tr = Tracker::default();
        let steps: Vec<_> = (0..=65).map(|i| (i * 1000, 0, fg("excel.exe", "t.xlsx"))).collect();
        let out = run(&mut tr, &steps);
        assert_eq!(out, vec![Rec::Win { s: 0, e: 30_000, exe: "excel.exe".into(), title: "t.xlsx".into() },
                             Rec::Win { s: 30_000, e: 60_000, exe: "excel.exe".into(), title: "t.xlsx".into() }]);
        let mut rest = Vec::new();
        tr.flush_all(&mut rest, None);
        assert_eq!(rest, vec![Rec::Win { s: 60_000, e: 65_000, exe: "excel.exe".into(), title: "t.xlsx".into() }]);
    }

    #[test]
    fn afk_retroactive_and_end_at_input() {
        let mut tr = Tracker::default();
        // input stops at 10 s; idle reaches 180 s at 190 s; input again at 250 s
        let mut steps = Vec::new();
        for t in 0..=260 {   // one poll per second (a longer step would count as a sleep jump)
            let idle = if t <= 10 { 0 } else if t < 250 { (t - 10) * 1000 } else { 0 };
            steps.push((t * 1000, idle, None));
        }
        let out = run(&mut tr, &steps);
        let afk: Vec<_> = out.iter().filter_map(|r| match r { Rec::Afk { s, e } => Some((*s, *e)), _ => None }).collect();
        // opened at 190 s retroactively from 10 s, written in chunks, closed by the input at 250 s
        assert_eq!(afk.first().unwrap().0, 10_000);
        assert_eq!(afk.last().unwrap().1, 250_000);
        assert_eq!(afk.iter().map(|x| x.1 - x.0).sum::<i64>(), 240_000);
    }

    #[test]
    fn sleep_jump_ends_spans_at_last_poll() {
        let mut tr = Tracker::default();
        let out = run(&mut tr, &[(0, 0, fg("acad.exe", "a")), (1000, 0, fg("acad.exe", "a")),
                                 (3_600_000, 0, fg("acad.exe", "a")), (3_601_000, 0, None)]);
        assert_eq!(out, vec![Rec::Win { s: 0, e: 1000, exe: "acad.exe".into(), title: "a".into() },
                             Rec::Win { s: 3_600_000, e: 3_601_000, exe: "acad.exe".into(), title: "a".into() }]);
    }

    /// The slowest allowed poll (10 s) records the work, and a sleep still ends the span at its last poll.
    #[test]
    fn slow_poll_records_and_sees_a_sleep() {
        let mut tr = Tracker { poll_ms: 10_000, ..Default::default() };
        let mut steps: Vec<_> = (0..=100).map(|i| (i * 10_000, 0, fg("acad.exe", "a"))).collect();
        steps.push((3_600_000, 0, None));
        let out = run(&mut tr, &steps);
        let ms: i64 = out.iter().map(|r| match r { Rec::Win { s, e, .. } => e - s, _ => 0 }).sum();
        assert_eq!(ms, 1_000_000);
    }
}
