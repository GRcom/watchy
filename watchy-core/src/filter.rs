//! Which programs the watcher records: `programs.txt`, one rule per line, `#` comments, compared in lower case.
//!   `*`          record every program
//!   `-name.exe`  never record this one (with `*`)
//!   `name.exe`   record this one (without `*`: only the listed ones)

use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Filter {
    pub all: bool,
    pub include: BTreeSet<String>,
    pub exclude: BTreeSet<String>,
}

/// System windows that are not activity (lock screen, start menu, search, input panels).
pub const SYSTEM: [&str; 6] = ["lockapp.exe", "searchhost.exe", "searchapp.exe", "shellexperiencehost.exe",
                               "startmenuexperiencehost.exe", "textinputhost.exe"];

impl Filter {
    /// New install: every program except the system windows.
    pub fn default_new() -> Filter {
        Filter { all: true, include: BTreeSet::new(), exclude: SYSTEM.iter().map(|s| s.to_string()).collect() }
    }

    pub fn parse(text: &str) -> Filter {
        let mut f = Filter::default();
        for l in text.lines() {
            let l = l.split('#').next().unwrap_or("").trim().to_lowercase();
            if l.is_empty() {
                continue;
            }
            if l == "*" {
                f.all = true;
            } else if let Some(x) = l.strip_prefix('-') {
                f.exclude.insert(x.trim().to_string());
            } else {
                f.include.insert(l);
            }
        }
        f
    }

    pub fn format(&self) -> String {
        let mut s = String::from("# Watchy: which programs are recorded. «*» = every program, «-name.exe» = never this one,\n\
                                  # «name.exe» = this one (without «*»: only the listed ones). The watcher re-reads this file.\n");
        if self.all {
            s.push_str("*\n");
        }
        for x in &self.include {
            s.push_str(x);
            s.push('\n');
        }
        for x in &self.exclude {
            s.push('-');
            s.push_str(x);
            s.push('\n');
        }
        s
    }

    pub fn allows(&self, exe: &str) -> bool {
        if self.all { !self.exclude.contains(exe) } else { self.include.contains(exe) }
    }

    /// Turns one program on or off in the current mode.
    pub fn set(&mut self, exe: &str, on: bool) {
        let e = exe.to_lowercase();
        if on {
            self.exclude.remove(&e);
            if !self.all {
                self.include.insert(e);
            }
        } else {
            self.include.remove(&e);
            if self.all {
                self.exclude.insert(e);
            }
        }
    }

    pub fn load() -> Filter {
        match std::fs::read_to_string(crate::paths::programs_file()) {
            Ok(t) => Filter::parse(&t),
            Err(_) => Filter::default_new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes() {
        let f = Filter::parse("# x\nACAD.exe\n\n excel.exe  # note\n");
        assert!(f.allows("acad.exe") && f.allows("excel.exe") && !f.allows("game.exe"));
        let mut f = Filter::default_new();
        assert!(f.allows("game.exe") && !f.allows("lockapp.exe"));
        f.set("game.exe", false);
        assert!(!f.allows("game.exe"));
        f.set("game.exe", true);
        assert!(f.allows("game.exe"));
        assert_eq!(Filter::parse(&f.format()), f);
        let mut l = Filter::parse("acad.exe\n");
        l.set("excel.exe", true);
        assert!(l.allows("excel.exe"));
    }
}
