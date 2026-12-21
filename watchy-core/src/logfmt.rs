//! Log records and their tab-separated text form (see crate docs).

use crate::time::Date;
use std::io::Write;
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub enum Rec {
    Win { s: i64, e: i64, exe: String, title: String },
    Afk { s: i64, e: i64 },
    Start { t: i64, text: String },
}

pub fn escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '\t' => o.push_str("\\t"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            _ => o.push(c),
        }
    }
    o
}

pub fn unescape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            o.push(c);
            continue;
        }
        match it.next() {
            Some('t') => o.push('\t'),
            Some('n') => o.push('\n'),
            Some('r') => o.push('\r'),
            Some(x) => o.push(x),
            None => o.push('\\'),
        }
    }
    o
}

pub fn format(r: &Rec) -> String {
    match r {
        Rec::Win { s, e, exe, title } => format!("W\t{s}\t{e}\t{}\t{}\n", escape(exe), escape(title)),
        Rec::Afk { s, e } => format!("A\t{s}\t{e}\n"),
        Rec::Start { t, text } => format!("S\t{t}\t{}\n", escape(text)),
    }
}

pub fn parse(line: &str) -> Option<Rec> {
    let line = line.trim_end_matches(['\r', '\n']);
    let mut f = line.split('\t');
    let kind = f.next()?;
    let num = |x: Option<&str>| x.and_then(|v| v.parse::<i64>().ok());
    match kind {
        "W" => {
            let (s, e) = (num(f.next())?, num(f.next())?);
            let exe = unescape(f.next()?);
            let title = unescape(f.next().unwrap_or(""));
            (e >= s).then_some(Rec::Win { s, e, exe, title })
        }
        "A" => {
            let (s, e) = (num(f.next())?, num(f.next())?);
            (e >= s).then_some(Rec::Afk { s, e })
        }
        "S" => Some(Rec::Start { t: num(f.next())?, text: unescape(f.next().unwrap_or("")) }),
        _ => None,
    }
}

/// Text of a record file. A broken byte (hard power-off in the middle of a write) becomes U+FFFD and costs its line at
/// most; `read_to_string` would refuse the whole file.
pub fn read_text(path: &Path) -> std::io::Result<String> {
    std::fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned())
}

pub fn file_name(d: Date) -> String {
    format!("{d}.tsv")
}

/// Records of the day files from-1 ..= to+1 (a record lives in the file of its start day; chunks are short).
pub fn read_range(dir: &Path, from: Date, to: Date) -> Vec<Rec> {
    let mut out = Vec::new();
    let mut d = from.add_days(-1);
    while d <= to.add_days(1) {
        if let Ok(text) = read_text(&dir.join(file_name(d))) {
            out.extend(text.lines().filter_map(parse));
        }
        d = d.add_days(1);
    }
    out
}

pub fn append(dir: &Path, d: Date, recs: &[Rec]) -> std::io::Result<()> {
    if recs.is_empty() {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(dir.join(file_name(d)))?;
    let mut buf = String::new();
    for r in recs {
        buf.push_str(&format(r));
    }
    f.write_all(buf.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip() {
        let recs = [Rec::Win { s: 1, e: 2, exe: "acad.exe".into(), title: "a\tb\\c\nd – Süderel".into() },
                    Rec::Afk { s: 5, e: 9 }, Rec::Start { t: 3, text: "watchy-watcher 0.2.0".into() }];
        for r in &recs {
            let line = format(r);
            assert_eq!(line.matches('\n').count(), 1);
            assert_eq!(parse(&line).as_ref(), Some(r));
        }
        assert_eq!(parse("W\t5\t4\tx.exe\tt"), None);   // end before start
        assert_eq!(parse("garbage"), None);
        assert_eq!(parse("W\t1\t2\tx.exe"), Some(Rec::Win { s: 1, e: 2, exe: "x.exe".into(), title: String::new() }));
        let dir = std::env::temp_dir().join(format!("tlcore-test-{}", std::process::id()));
        let d = Date::new(2026, 11, 18);
        append(&dir, d, &recs[..2]).unwrap();
        append(&dir, d.add_days(1), &recs[2..]).unwrap();
        assert_eq!(read_range(&dir, d, d).len(), 3);
        assert_eq!(read_range(&dir, d.add_days(3), d.add_days(3)).len(), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_broken_byte_keeps_the_day() {
        let dir = std::env::temp_dir().join(format!("tlcore-byte-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let d = Date::new(2026, 12, 2);
        // a title cut inside a letter, then zeros and a record in one line (as seen after a power-off)
        std::fs::write(dir.join(file_name(d)),
                       b"W\t1\t2\tx.exe\ta\nW\t3\t4\tx.exe\t\xd0\n\0\0\0S\t5\tstart\nW\t6\t7\tx.exe\tb\n").unwrap();
        let got = read_range(&dir, d, d);
        std::fs::remove_dir_all(&dir).unwrap();
        let win = |s, e, t: &str| Rec::Win { s, e, exe: "x.exe".into(), title: t.into() };
        assert_eq!(got, vec![win(1, 2, "a"), win(3, 4, "\u{fffd}"), win(6, 7, "b")]);
    }
}
