//! View settings of both windows (`view.txt` in the data folder, `key = value` lines): simple or advanced mode, theme,
//! accent, contrast, text size, chart colours for colour vision, no animation, and the time under which a program
//! counts as rarely used, what to do with updates.

use crate::paths;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    System,
    Light,
    Dark,
}

impl Theme {
    pub const ALL: [Theme; 3] = [Theme::System, Theme::Light, Theme::Dark];
    pub fn key(self) -> &'static str {
        match self {
            Theme::System => "system",
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Theme::System => "Как в Windows",
            Theme::Light => "Светлая",
            Theme::Dark => "Тёмная",
        }
    }
}

/// The one accent colour of the windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accent {
    Blue,
    Teal,
    Violet,
    Pink,
    Orange,
    Green,
}

impl Accent {
    pub const ALL: [Accent; 6] = [Accent::Blue, Accent::Teal, Accent::Violet, Accent::Pink, Accent::Orange, Accent::Green];
    pub fn key(self) -> &'static str {
        match self {
            Accent::Blue => "blue",
            Accent::Teal => "teal",
            Accent::Violet => "violet",
            Accent::Pink => "pink",
            Accent::Orange => "orange",
            Accent::Green => "green",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Accent::Blue => "Синий",
            Accent::Teal => "Бирюзовый",
            Accent::Violet => "Фиолетовый",
            Accent::Pink => "Розовый",
            Accent::Orange => "Оранжевый",
            Accent::Green => "Зелёный",
        }
    }
}

/// Colours of the chart series (programs and groups).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colors {
    /// the usual set
    Standard,
    /// Okabe–Ito: told apart with red-green (protan, deutan) and blue-yellow (tritan) colour blindness
    Safe,
    /// shades of the accent plus labels: no colour needed to tell series apart
    Mono,
}

impl Colors {
    pub const ALL: [Colors; 3] = [Colors::Standard, Colors::Safe, Colors::Mono];
    pub fn key(self) -> &'static str {
        match self {
            Colors::Standard => "standard",
            Colors::Safe => "safe",
            Colors::Mono => "mono",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Colors::Standard => "Обычные",
            Colors::Safe => "Для дальтонизма",
            Colors::Mono => "Оттенки одного цвета",
        }
    }
}

/// What Watchy does with a new release on GitHub (`update.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Updates {
    /// check, download and install by itself; the window asks only to be reopened
    Auto,
    /// check and show «Обновить»
    Ask,
    /// never ask GitHub
    Off,
}

impl Updates {
    pub const ALL: [Updates; 3] = [Updates::Auto, Updates::Ask, Updates::Off];
    pub fn key(self) -> &'static str {
        match self {
            Updates::Auto => "auto",
            Updates::Ask => "ask",
            Updates::Off => "off",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Updates::Auto => "Ставить сами",
            Updates::Ask => "Спрашивать",
            Updates::Off => "Не проверять",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prefs {
    /// all tabs and settings (else the simple mode: only the main ones)
    pub advanced: bool,
    pub theme: Theme,
    pub accent: Accent,
    /// stronger text and borders, no faint grey text
    pub contrast: bool,
    /// text and controls size, percent (100–175)
    pub text: u32,
    pub colors: Colors,
    /// no animation of panels and switches
    pub still: bool,
    /// minutes per day with records: a program with less time in the period goes to «редкие программы» (0: never)
    pub rare_min: u32,
    pub updates: Updates,
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs { advanced: false, theme: Theme::System, accent: Accent::Blue, contrast: false, text: 100,
                colors: Colors::Standard, still: false, rare_min: 10,
                updates: Updates::Auto }
    }
}

/// Text sizes offered in the settings, percent.
pub const TEXT_SIZES: [u32; 5] = [100, 115, 130, 150, 175];

impl Prefs {
    pub fn parse(text: &str) -> Prefs {
        let m = paths::parse_settings(text);
        let d = Prefs::default();
        let b = |k: &str, def: bool| match m.get(k).map(|v| v.to_ascii_lowercase()) {
            Some(v) if ["1", "true", "yes", "on", "да"].contains(&v.as_str()) => true,
            Some(v) if ["0", "false", "no", "off", "нет"].contains(&v.as_str()) => false,
            _ => def,
        };
        let s = |k: &str| m.get(k).map(|v| v.to_ascii_lowercase()).unwrap_or_default();
        Prefs {
            advanced: s("mode") == "advanced",
            theme: Theme::ALL.into_iter().find(|t| t.key() == s("theme")).unwrap_or(d.theme),
            accent: Accent::ALL.into_iter().find(|a| a.key() == s("accent")).unwrap_or(d.accent),
            contrast: b("contrast", d.contrast),
            text: m.get("text").and_then(|v| v.trim_end_matches('%').trim().parse::<u32>().ok())
                .map(|v| v.clamp(100, 175)).unwrap_or(d.text),
            colors: Colors::ALL.into_iter().find(|c| c.key() == s("colors")).unwrap_or(d.colors),
            still: b("still", d.still),
            rare_min: m.get("rare_min").and_then(|v| v.parse::<u32>().ok()).map(|v| v.min(240)).unwrap_or(d.rare_min),
            updates: Updates::ALL.into_iter().find(|u| u.key() == s("updates")).unwrap_or(d.updates),
        }
    }

    pub fn format(&self) -> String {
        let yn = |x: bool| if x { "1" } else { "0" };
        format!("# Watchy view: mode simple|advanced, theme system|light|dark, accent, contrast, text (%), \
                 colors standard|safe|mono, still (no animation), rare_min (minutes per day), \
                 updates auto|ask|off\n\
                 mode = {}\ntheme = {}\naccent = {}\ncontrast = {}\ntext = {}\ncolors = {}\nstill = {}\nrare_min = {}\n\
                 updates = {}\n",
                if self.advanced { "advanced" } else { "simple" }, self.theme.key(), self.accent.key(),
                yn(self.contrast), self.text, self.colors.key(), yn(self.still), self.rare_min, self.updates.key())
    }

    pub fn load_from(dir: &Path) -> Prefs {
        std::fs::read_to_string(dir.join("view.txt")).map(|t| Prefs::parse(&t)).unwrap_or_default()
    }

    pub fn load() -> Prefs {
        Prefs::load_from(&paths::data_dir())
    }

    pub fn save_to(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        std::fs::write(dir.join("view.txt"), self.format())
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.save_to(&paths::data_dir())
    }

    /// Least time in a period with `days` days of records for a program to be shown on its own, ms.
    pub fn rare_ms(&self, days: usize) -> i64 {
        self.rare_min as i64 * 60_000 * days as i64
    }
}

/// Programs with less than `min_ms` in the period (`totals`: program, ms), except the ones in `keep`.
pub fn rare(totals: &[(String, i64)], min_ms: i64, keep: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = totals.iter().filter(|(a, ms)| *ms < min_ms && !keep.contains(&a.as_str()))
        .map(|(a, _)| a.clone()).collect();
    v.sort();
    v.dedup();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_limits() {
        let d = Prefs::default();
        assert!(!d.advanced && d.rare_min == 10);
        assert_eq!(Prefs::parse(&d.format()), d);
        let p = Prefs { advanced: true, theme: Theme::Dark, accent: Accent::Teal, contrast: true, text: 130,
                        colors: Colors::Safe, still: true, rare_min: 0, updates: Updates::Off };
        assert_eq!(Prefs::parse(&p.format()), p);
        let q = Prefs::parse("mode = ADVANCED\ntheme = sepia\ntext = 300%\nrare_min = 9999\ncolors = mono\n");
        assert!(q.advanced);
        assert_eq!((q.theme, q.text, q.rare_min, q.colors), (Theme::System, 175, 240, Colors::Mono));
        assert_eq!(Prefs::parse("text = 50"), Prefs { text: 100, ..d });
        assert_eq!(Prefs::parse("updates = ask").updates, Updates::Ask);
        assert_eq!(d.updates, Updates::Auto);
        assert_eq!(Prefs::parse(""), d);
    }

    #[test]
    fn rare_programs_by_period() {
        let p = Prefs::default();
        // one day: under 10 min is rare; a week with 5 days of records: under 50 min
        assert_eq!(p.rare_ms(1), 600_000);
        assert_eq!(p.rare_ms(5), 3_000_000);
        let t = vec![("AutoCAD".to_string(), 7_200_000), ("Paint".into(), 300_000), ("Telegram".into(), 2_000_000)];
        assert_eq!(rare(&t, p.rare_ms(1), &[]), ["Paint"]);
        assert_eq!(rare(&t, p.rare_ms(5), &[]), ["Paint", "Telegram"]);
        assert_eq!(rare(&t, p.rare_ms(5), &["Telegram"]), ["Paint"]); // a selected program stays on its own
        assert!(rare(&t, Prefs { rare_min: 0, ..p }.rare_ms(5), &[]).is_empty());
    }

    #[test]
    fn files() {
        let dir = std::env::temp_dir().join(format!("watchy-prefs-{}", std::process::id()));
        let p = Prefs { advanced: true, ..Prefs::default() };
        p.save_to(&dir).unwrap();
        assert_eq!(Prefs::load_from(&dir), p);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(Prefs::load_from(&dir), Prefs::default());
    }
}
