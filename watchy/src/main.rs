//! Watchy window (egui): time per program, group and day; configs with groups and rules (create, edit, import, export);
//! current group; which programs are recorded; watcher status. Data folder and files: `watchy_core::paths`.

#![cfg_attr(not(test), windows_subsystem = "windows")]

mod chrome;
mod pickers;
mod timer;
mod ui;
mod update;

use eframe::egui::{self, vec2, Color32, CornerRadius, Margin, RichText};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};
use ui::{hex, hm0, pal, sb, Part};
use watchy_core::attr::{self, How, Report};
use watchy_core::config::{self, Config, Group, Rule, RuleKind};
use watchy_core::filter::Filter;
use watchy_core::fixes::{self, Fix};
use watchy_core::focus::{self, Session};
use watchy_core::numbers::NumberIndex;
use watchy_core::prefs::{self, Accent, Colors, Prefs, Theme};
use watchy_core::sources::{self, JsonSource, Source};
use watchy_core::state;
use watchy_core::time::{self, Date};
use watchy_core::{app_label, app_order, default_label, hm, names, paths, win32};

// ---------------- colours and text ----------------

/// Colours a config can give its groups (the config editor); the charts take theirs from `ui::chart`.
const GROUP_COLORS: [Color32; 10] = [hex(0x3E7BFA), hex(0xE5484D), hex(0x2FA36B), hex(0xF08C1A), hex(0x8E5CF7),
                                     hex(0x14A5A0), hex(0xE0549B), hex(0xB8860B), hex(0x0EA5E9), hex(0x5B7A99)];
const FALLBACK_COLOR: Color32 = hex(0xA3AAB5);
const OFF_COLOR: Color32 = hex(0xCBD2DC);
const REST_COLOR: Color32 = hex(0x7D8694);
/// Series names of the charts in group mode besides the groups themselves.
const REST: &str = "другие группы";
const OFF_NAME: &str = "другие программы";
/// Series of the programs with little time in the period (`prefs::rare`), in program mode.
const RARE: &str = "редкие программы";
/// Groups shown one by one in the charts; the others are summed as «другие группы».
const TOP_GROUPS: usize = 8;
const HINT: &str = "Наведите курсор — подробности. Щелчок выделяет программу или группу, остальные становятся серыми.";
const HINT_DAYS: &str = "Щелчок по дню показывает этот день ниже, щелчок по названию внизу выделяет программу или группу.";

fn plural<'a>(n: usize, forms: [&'a str; 3]) -> &'a str {
    let (a, b) = (n % 10, n % 100);
    if a == 1 && b != 11 {
        forms[0]
    } else if (2..=4).contains(&a) && !(12..=14).contains(&b) {
        forms[1]
    } else {
        forms[2]
    }
}

/// Seconds between automatic refreshes of the report.
const REFRESH_S: u64 = 30;
const WD: [&str; 7] = ["пн", "вт", "ср", "чт", "пт", "сб", "вс"];

fn dm(d: Date) -> String {
    format!("{:02}.{:02}", d.d, d.m)
}

/// «18.11 чт»
fn day_name(d: Date) -> String {
    format!("{} {}", dm(d), WD[d.weekday() as usize])
}

fn hhmm(ms: i64) -> String {
    time::clock(ms)[..5].to_string()
}

fn when(ms: i64) -> String {
    let d = time::local_date(ms);
    if d == time::today() { hhmm(ms) } else { format!("{} {}", dm(d), hhmm(ms)) }
}

/// «9:30», «09:30», «9.30», «930», «24:00» -> (hours, minutes).
fn parse_hm(t: &str) -> Option<(u32, u32)> {
    let t = t.trim().replace(['.', ' '], ":");
    let (h, m) = match t.split_once(':') {
        Some((h, m)) => (h.parse::<u32>().ok()?, if m.is_empty() { 0 } else { m.parse::<u32>().ok()? }),
        None if t.len() >= 3 && t.len() <= 4 => (t[..t.len() - 2].parse().ok()?, t[t.len() - 2..].parse().ok()?),
        None => (t.parse().ok()?, 0),
    };
    (m < 60 && (h < 24 || (h == 24 && m == 0))).then_some((h, m))
}

/// A status text that reports a failure (shown red with ⚠ in the status bar).
fn is_error(s: &str) -> bool {
    let l = s.to_lowercase();
    ["не удалось", "не сохран", "не отмен", "не измен", "не удал", "нельзя", "не конфиг", "не запуст", "выберите",
     "ошибк"].iter().any(|x| l.contains(x))
}

/// «12. 100200300_Musterstadt_Nord» -> «Musterstadt Nord» (folder name without the list number and the group number).
fn short_name(folder: &str, group: &str) -> String {
    let t = folder.trim();
    let t = match t.split_once(". ") {
        Some((n, rest)) if n.chars().all(|c| c.is_ascii_digit()) => rest,
        _ => t,
    };
    let t = t.replace(group, " ").replace('_', " ");
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = t.trim_matches(|c: char| c == '-' || c == '.' || c == ' ').to_string();
    if t.chars().count() > 28 { format!("{}…", t.chars().take(27).collect::<String>()) } else { t }
}

fn how_short(h: How) -> &'static str {
    match h {
        How::Fix => "правка",
        How::Manual => "текущая группа",
        How::Focus => "таймер",
        How::FileRule => "правило «файл»",
        How::TitleRule => "правило «заголовок»",
        How::AppRule => "правило «программа»",
        How::Anchor => "по главной программе",
        How::Number => "по номеру",
        How::Carry => "по соседству",
        How::None | How::Off => "",
    }
}

const PRESETS: [&str; 7] = ["Сегодня", "Вчера", "Неделя", "Прош. неделя", "Месяц", "Прош. месяц", "Всё время"];

/// Day of the oldest log file, else today.
fn first_log_date() -> Date {
    std::fs::read_dir(paths::log_dir()).ok().into_iter().flatten().filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".tsv")).and_then(Date::parse))
        .min().unwrap_or_else(time::today)
}

fn preset_range(i: usize) -> (Date, Date) {
    let t = time::today();
    if i == 6 {
        return (first_log_date().min(t), t);
    }
    let monday = t.add_days(-(t.weekday() as i64));
    let first = Date::new(t.y, t.m, 1);
    let pf = first.add_days(-1);
    let pf = Date::new(pf.y, pf.m, 1);
    match i {
        0 => (t, t),
        1 => (t.add_days(-1), t.add_days(-1)),
        2 => (monday, t),
        3 => (monday.add_days(-7), monday.add_days(-1)),
        4 => (first, t),
        _ => (pf, first.add_days(-1)),
    }
}

fn rgb(c: Color32) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

// ---------------- colours of names ----------------

/// Colour of a name: the palette slot of a hash of the name, or the next slot not `taken` yet. The same name gets the
/// same colour in every period and after every refresh (only a clash with a colour already taken moves it).
fn name_color(name: &str, palette: &[Color32], taken: &mut BTreeSet<[u8; 3]>) -> Color32 {
    let h = name.to_lowercase().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    let n = palette.len();
    let start = (h % n as u64) as usize;
    let c = (0..n).map(|i| palette[(start + i) % n]).find(|c| !taken.contains(&rgb(*c))).unwrap_or(palette[start]);
    taken.insert(rgb(c));
    c
}

/// The standard colours with the config's own ones (the config editor).
fn standard_chart() -> ui::Chart {
    ui::Chart { names: GROUP_COLORS.to_vec(), fixed: Vec::new(), config_colors: true }
}

/// Colours of the groups of a config: the colour set in the config (when the chart colours allow it), else one by
/// name (in the order of the config).
fn config_group_colors(groups: &[Group], ch: &ui::Chart) -> (BTreeMap<String, Color32>, BTreeSet<[u8; 3]>) {
    let own = |g: &Group| g.color.filter(|_| ch.config_colors);
    let mut taken: BTreeSet<[u8; 3]> = groups.iter().filter_map(own).collect();
    let mut m = BTreeMap::new();
    for g in groups {
        let c = match own(g) {
            Some([r, gg, b]) => Color32::from_rgb(r, gg, b),
            None => name_color(&g.name, &ch.names, &mut taken),
        };
        m.entry(g.name.clone()).or_insert(c);
    }
    (m, taken)
}

// ---------------- chart series ----------------

/// What every chart splits time by: programs, or groups (the longest groups and the selected one by name; the other
/// groups together, the fallback and out-of-config time as series of their own).
struct Series {
    by_group: bool,
    top: Vec<String>,
    fb: String,
    /// programs summed as «редкие программы» (program mode only)
    rare: BTreeSet<String>,
}

impl Series {
    /// Series of a group row.
    fn group(&self, g: &str) -> String {
        if g == self.fb || self.top.iter().any(|t| t == g) { g.to_string() } else { REST.to_string() }
    }

    fn key(&self, g: &str, app: &str, how: How) -> String {
        if !self.by_group {
            if self.rare.contains(app) { RARE.to_string() } else { app.to_string() }
        } else if how == How::Off {
            OFF_NAME.to_string()
        } else if how == How::None {
            self.fb.clone()
        } else {
            self.group(g)
        }
    }
}

/// Time per (column, series); `rows` are (column, group, app, how, ms).
fn cells<'a, K: Ord + Copy>(s: &Series, rows: impl Iterator<Item = (K, &'a str, &'a str, How, i64)>)
                            -> BTreeMap<(K, String), i64> {
    let mut m = BTreeMap::new();
    for (k, g, app, how, ms) in rows {
        *m.entry((k, s.key(g, app, how))).or_insert(0) += ms;
    }
    m
}

// ---------------- editing helpers ----------------

/// Exe names as the config keeps them: lower case, «.exe» added, sorted, no repeats.
fn exes(v: &[String]) -> Vec<String> {
    let mut v: Vec<String> = v.iter().map(|s| Rule::norm(RuleKind::App, s)).filter(|s| !s.is_empty()).collect();
    v.sort();
    v.dedup();
    v
}

/// «<all_label> | Только выбранные» and, for the second, a switch per program (the chosen ones first). `known`:
/// programs to offer; system windows only when already chosen.
fn program_choice(ui: &mut egui::Ui, id: &str, all_label: &str, only: &mut bool, chosen: &mut Vec<String>,
                  known: &[String]) {
    let p = pal(ui);
    if let Some(i) = ui::segmented(ui, &[all_label, "Только выбранные"], Some(*only as usize)) {
        *only = i == 1;
    }
    if !*only {
        return;
    }
    ui.add_space(4.0);
    let mut list: Vec<String> = known.to_vec();
    for s in chosen.iter() {
        if !list.contains(s) {
            list.push(s.clone());
        }
    }
    list.retain(|e| !watchy_core::filter::SYSTEM.contains(&e.as_str()) || chosen.contains(e));
    list.sort_by_key(|e| (!chosen.contains(e), app_label(e).to_lowercase()));
    let ncol = ((ui.available_width() / 210.0) as usize).max(1);
    egui::Grid::new(id).num_columns(ncol).spacing([18.0, 8.0]).show(ui, |ui| {
        for (k, exe) in list.iter().enumerate() {
            let mut on = chosen.contains(exe);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if ui::toggle(ui, &mut on).changed() {
                    if on { chosen.push(exe.clone()) } else { chosen.retain(|x| x != exe) }
                }
                ui.allocate_ui_with_layout(vec2(150.0, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(app_label(exe)).color(p.text)).truncate())
                        .on_hover_text(exe.as_str());
                });
            });
            if (k + 1) % ncol == 0 {
                ui.end_row();
            }
        }
    });
}

/// JSON-source fields that are lists are edited as text: aliases as «a, b», prefer as «field=value».
fn to_edit(mut c: Config) -> Config {
    for s in &mut c.numbers.sources {
        if let Source::Json(j) = s {
            j.aliases = vec![j.aliases.join(", ")];
            if !j.prefer_field.is_empty() {
                j.prefer_field = format!("{}={}", j.prefer_field, j.prefer_value);
            }
            j.prefer_value.clear();
        }
    }
    c
}

fn from_edit(mut c: Config) -> Config {
    c.name = c.name.trim().to_string();
    if c.name.is_empty() {
        c.name = "Конфиг".into();
    }
    if c.fallback.trim().is_empty() {
        c.fallback = config::DEFAULT_FALLBACK.into();
    }
    c.scope = exes(&c.scope);
    c.numbers.apps = exes(&c.numbers.apps);
    c.groups.retain(|g| !g.name.trim().is_empty());
    for g in &mut c.groups {
        g.name = g.name.trim().to_string();
        g.rules.retain(|r| !r.value.trim().is_empty());
        for r in &mut g.rules {
            r.value = if r.kind == RuleKind::App { Rule::norm(RuleKind::App, &r.value) } else { r.value.trim().to_string() };
        }
    }
    c.numbers.anchor_app = Rule::norm(RuleKind::App, &c.numbers.anchor_app);
    c.numbers.sources.retain(|s| match s {
        Source::Folder(p) => !p.trim().is_empty(),
        Source::Json(j) => !j.path.trim().is_empty(),
    });
    for s in &mut c.numbers.sources {
        match s {
            Source::Folder(p) => *p = p.trim().to_string(),
            Source::Json(j) => {
                j.path = j.path.trim().to_string();
                j.aliases = j.aliases.join(",").split(',').map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect();
                let pf = std::mem::take(&mut j.prefer_field);
                if let Some((f, v)) = pf.split_once('=') {
                    j.prefer_field = f.trim().to_string();
                    j.prefer_value = v.trim().to_string();
                }
            }
        }
    }
    c
}

// ---------------- app ----------------

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Overview,
    Groups,
    Days,
    Windows,
    Focus,
    Fixes,
    Programs,
    Configs,
    Details,
    Settings,
}

/// (tab, name, key for `WATCHY_TAB`, shown in the simple mode)
const TABS: [(Tab, &str, &str, bool); 10] = [
    (Tab::Overview, "Обзор", "overview", true), (Tab::Groups, "Группы", "groups", true),
    (Tab::Days, "По дням", "days", true), (Tab::Windows, "Окна", "windows", false),
    (Tab::Focus, "Таймер", "timer", true), (Tab::Fixes, "Правка", "fixes", true),
    (Tab::Programs, "Программы", "programs", false), (Tab::Configs, "Конфиги", "configs", false),
    (Tab::Details, "Детали", "details", false), (Tab::Settings, "Настройки", "settings", true),
];

struct WinRow {
    key: String,
    name: String,
    exe: String,
    app: String,
    ms: i64,
    group: String,
    how: How,
}

enum Act {
    Tab(Tab),
    /// charts by group (true) or by program
    Mode(bool),
    /// select a series in that mode (None clears; the selected one again clears)
    Pick(bool, Option<String>),
    /// select a day of the period (None clears; the selected one again clears)
    Day(Option<Date>),
    Period(Date, Date),
    Preset(usize),
    Current(Option<String>),
    Rule(RuleKind, String, Option<String>),
    Edit(Option<String>),
    Activate(usize),
    EditConfig(usize),
    NewConfig,
    Duplicate(usize),
    Delete(usize),
    Export(usize),
    Import,
    SaveDraft,
    DiscardDraft,
    CheckSources,
    PickSource(usize),
    SaveFilter,
    /// name of a program (None: back to the built-in name)
    Rename(String, Option<String>),
    StartWatcher,
    ExportCsv,
    /// open the timer window (or bring it to the front)
    OpenTimer,
    /// a new correction of recorded time
    AddFix(Fix),
    /// undo the correction with this index in `fixes`
    RemoveFix(usize),
    /// timer session (by its start): new group and note
    EditSession(i64, String, String),
    DeleteSession(i64),
    /// close the session editor without saving
    SessCancel,
    UpdateCheck,
    UpdateInstall(watchy_core::update::Release),
    /// open the new window after an update and close this one
    Reopen,
}

struct View {
    configs: Vec<Config>,
    active: usize,
    idx: NumberIndex,
    idx_built: Instant,
    current: Vec<(i64, String)>,
    picks: Vec<(String, String, String)>,
    from: Date,
    to: Date,
    from_s: String,
    to_s: String,
    preset: Option<usize>,
    tab: Tab,
    /// charts split time by group (else by program)
    by_group: bool,
    /// selected series of the charts (a program, or a group / «другие группы» / fallback / «другие программы»)
    sel: Option<String>,
    /// mode the user had before a selection switched it (a group picked while the charts were by program, or the
    /// other way round); clearing the selection goes back to it
    mode_before: Option<bool>,
    /// selected day of a longer period: the cards below the chart of the days and the other tabs show only this day
    day: Option<Date>,
    report: Option<Report>,
    built: Instant,
    last_rec: Option<i64>,
    app_colors: BTreeMap<String, Color32>,
    group_colors: BTreeMap<String, Color32>,
    filter: Filter,
    known_exes: BTreeSet<String>,
    open_exes: Vec<String>,
    open_at: Instant,
    new_app: String,
    /// Programs tab: exe being renamed and the text of its name
    rename: Option<String>,
    rename_text: String,
    cur_text: String,
    edit: Option<String>,
    edit_text: String,
    draft: Option<(usize, Config)>,
    /// editor: the config splits only the chosen programs (else every recorded one)
    draft_only: bool,
    /// editor: numbers, main program and carry only in the chosen programs
    draft_nb_only: bool,
    draft_check: String,
    confirm_delete: Option<usize>,
    status: String,
    acts: Vec<Act>,
    scroll_once: Option<f32>,
    /// timer sessions (saved ones plus the running one)
    focus: Vec<Session>,
    /// the user's corrections of recorded time
    fixes: Vec<Fix>,
    /// view settings (`view.txt`) and the theme the window has now
    view: Prefs,
    dark: bool,
    /// «Правка»: the form of a new correction
    fix_day: Date,
    fix_day_s: String,
    fix_from: String,
    fix_to: String,
    fix_exe: String,
    fix_drop: bool,
    fix_group: String,
    /// «Правка»: the chosen day as it counts now (built on demand, dropped by every rebuild)
    fix_report: Option<(Date, Report)>,
    /// «Таймер»: session being edited (start, group, note) and the one asked to delete
    sess_edit: Option<(i64, String, String)>,
    sess_delete: Option<i64>,
    /// updates from GitHub releases, when the window started, the phase seen last frame, a check asked by the user
    updater: update::Updater,
    started: i64,
    upd_seen: update::Phase,
    upd_manual: bool,
    /// close the window next frame (after «Перезапустить»)
    close_now: bool,
    /// Windows 11 corners and border of the own frame
    dwm: chrome::Dwm,
}

impl View {
    fn new() -> View {
        let dir = paths::configs_dir();
        let (mut configs, errs) = config::load_all(&dir);
        if configs.is_empty() {
            let mut c = Config::example();
            c.id = config::new_id(&c.name, &[]);
            let _ = config::save(&dir, &c);
            configs.push(c);
        }
        let set = paths::read_settings();
        let active = set.get("active").and_then(|a| configs.iter().position(|c| &c.id == a)).unwrap_or(0);
        let t = time::today();
        let filter = Filter::load();
        names::set(names::load());
        let open = win32::window_exes();
        let mut known: BTreeSet<String> = filter.include.iter().chain(filter.exclude.iter()).cloned().collect();
        known.extend(open.iter().cloned());
        let mut v = View {
            configs, active, idx: NumberIndex::default(), idx_built: Instant::now(), current: Vec::new(),
            picks: Vec::new(), from: t, to: t, from_s: t.dmy(), to_s: t.dmy(), preset: Some(0),
            tab: Tab::Overview, by_group: false, sel: None, mode_before: None, day: None, report: None, built: Instant::now(),
            last_rec: None, app_colors: BTreeMap::new(), group_colors: BTreeMap::new(), filter, known_exes: known,
            open_exes: open, open_at: Instant::now(), new_app: String::new(), rename: None, rename_text: String::new(), cur_text: String::new(), edit: None, edit_text: String::new(), draft: None,
            draft_only: false, draft_nb_only: false, draft_check: String::new(), confirm_delete: None,
            status: if errs.is_empty() { String::new() } else { format!("Не прочитаны: {}", errs.join("; ")) },
            acts: Vec::new(),
            scroll_once: std::env::var("WATCHY_SCROLL").ok().and_then(|x| x.parse().ok()),
            focus: Vec::new(),
            fixes: Vec::new(),
            view: Prefs::load(), dark: false, fix_day: t, fix_day_s: t.dmy(), fix_from: String::new(), fix_to: String::new(),
            fix_exe: String::new(), fix_drop: false, fix_group: String::new(), fix_report: None, sess_edit: None, sess_delete: None,
            updater: update::Updater::new(), started: time::now_ms(), upd_seen: update::Phase::Idle, upd_manual: false,
            close_now: false,
            dwm: chrome::Dwm::default(),
        };
        // start view for visual checks only: WATCHY_TAB=configs, WATCHY_PRESET=2
        if let Ok(t) = std::env::var("WATCHY_TAB") {
            if let Some(x) = TABS.iter().find(|x| x.2 == t) {
                v.tab = x.0;
            }
        }
        // visual checks only: WATCHY_GROUPS=1 (charts by group), WATCHY_SEL=<series> (selected series)
        v.by_group = std::env::var("WATCHY_GROUPS").is_ok();
        v.sel = std::env::var("WATCHY_SEL").ok();
        v.reload_index();
        match std::env::var("WATCHY_PRESET").ok().and_then(|x| x.parse::<usize>().ok()).filter(|i| *i < PRESETS.len()) {
            Some(i) => {
                let (a, b) = preset_range(i);
                v.set_period(a, b);
                v.preset = Some(i);
            }
            None => v.rebuild(),
        }
        v.day = std::env::var("WATCHY_DAY").ok().and_then(|x| Date::parse(&x)); // visual checks only
        v.rename = std::env::var("WATCHY_RENAME").ok(); // visual checks only
        if v.tab == Tab::Configs && std::env::var("WATCHY_EDIT").is_ok() {
            v.open_editor(v.active);
        }
        v
    }

    fn cfg(&self) -> &Config {
        &self.configs[self.active.min(self.configs.len() - 1)]
    }

    fn reload_index(&mut self) {
        let n = &self.cfg().numbers;
        self.idx = if n.enabled { sources::build_index(&n.sources) } else { NumberIndex::default() };
        self.idx_built = Instant::now();
    }

    fn rebuild(&mut self) {
        if self.idx_built.elapsed() > Duration::from_secs(300) {
            self.reload_index();
        }
        let recs = watchy_core::logfmt::read_range(&paths::log_dir(), self.from, self.to);
        self.last_rec = recs.iter().filter_map(|r| match r {
            watchy_core::logfmt::Rec::Win { e, .. } | watchy_core::logfmt::Rec::Afk { e, .. } => Some(*e),
            _ => None,
        }).max();
        let cfg = self.cfg().clone();
        self.current = state::load_current(&paths::current_file(&cfg.id));
        let timer_on = win32::mutex_exists(win32::TIMER_MUTEX);
        self.focus = focus::with_running(focus::load(), focus::load_run(), timer_on.then(time::now_ms));
        self.fixes = fixes::load();
        self.fix_report = None;
        let r = attr::build(&recs, &cfg, &self.idx, &self.current, &focus::intervals(&self.focus), &self.fixes, self.from,
                            self.to);
        self.recolor(&r);
        for s in &r.segs {
            if !self.known_exes.contains(&s.exe) {
                self.known_exes.insert(s.exe.clone());
            }
        }
        if self.day.is_some_and(|d| d < self.from || d > self.to) {
            self.day = None;
        }
        // a selection that is not in the new report would grey everything
        if let Some(k) = &self.sel {
            let present = if self.by_group {
                k == REST || k == OFF_NAME || *k == cfg.fallback || r.totals.keys().any(|x| &x.1 == k)
            } else {
                r.totals.keys().any(|x| &x.2 == k)
            };
            if !present {
                self.clear_sel();
            }
        }
        self.report = Some(r);
        self.built = Instant::now();
        self.rebuild_picks();
    }

    /// Colours of the programs and groups of a report for the chart colours and theme in use.
    fn recolor(&mut self, r: &Report) {
        let ch = ui::chart(self.dark);
        // program colours: fixed for some programs, else by name (they do not move when other programs come)
        let apps: BTreeSet<String> = r.totals.keys().map(|k| k.2.clone()).collect();
        let mut taken = BTreeSet::new();
        self.app_colors.clear();
        for sg in &r.segs {
            if let Some(f) = ch.fixed.iter().find(|f| f.0 == sg.exe) {
                self.app_colors.entry(sg.app.clone()).or_insert(f.1);
            }
        }
        for a in &apps {
            if !self.app_colors.contains_key(a) {
                self.app_colors.insert(a.clone(), name_color(a, &ch.names, &mut taken));
            }
        }
        // group colours: the config's groups first (as the editor shows them), then the other groups by name
        let (mut gc, mut taken) = config_group_colors(&self.cfg().groups, &ch);
        let others: BTreeSet<String> = r.totals.keys().filter(|k| k.3.grouped() && !gc.contains_key(&k.1))
            .map(|k| k.1.clone()).collect();
        for g in others {
            let c = name_color(&g, &ch.names, &mut taken);
            gc.insert(g, c);
        }
        self.group_colors = gc;
    }

    fn rebuild_picks(&mut self) {
        let mut picks = Vec::new();
        let mut seen = BTreeSet::new();
        let cfg = self.cfg().clone();
        for g in &cfg.groups {
            if seen.insert(g.name.clone()) {
                picks.push((g.name.clone(), g.name.clone(), g.name.to_lowercase()));
            }
        }
        for (g, tag, toks) in self.idx.groups() {
            if !seen.insert(g.clone()) {
                continue;
            }
            let name = self.idx.names.get(&g).map(|n| short_name(n, &g)).unwrap_or_default();
            let chip = if !name.is_empty() { format!("{g} · {name}") } else if !tag.is_empty() { format!("{g} · {tag}") }
                       else { g.clone() };
            let hay = format!("{g} {} {}", toks.join(" "), self.idx.names.get(&g).cloned().unwrap_or_default()).to_lowercase();
            picks.push((g, chip, hay));
        }
        if let Some(r) = &self.report {
            for k in r.totals.keys() {
                if k.3.grouped() && seen.insert(k.1.clone()) {
                    picks.push((k.1.clone(), k.1.clone(), k.1.to_lowercase()));
                }
            }
        }
        self.picks = picks;
    }

    fn set_period(&mut self, from: Date, to: Date) {
        self.from = from;
        self.to = to;
        self.from_s = from.dmy();
        self.to_s = to.dmy();
        self.preset = (0..PRESETS.len()).find(|&i| preset_range(i) == (from, to));
        self.rebuild();
    }

    fn canon(&self, s: &str) -> String {
        let t = s.trim();
        if self.cfg().group(t).is_some() {
            return t.to_string();
        }
        self.idx.resolve(t).unwrap_or_else(|| t.to_string())
    }

    fn gcolor(&self, g: &str) -> Color32 {
        if g == self.cfg().fallback {
            return FALLBACK_COLOR;
        }
        if g.is_empty() {
            return OFF_COLOR;
        }
        self.group_colors.get(g).copied().unwrap_or(FALLBACK_COLOR)
    }

    fn acolor(&self, app: &str) -> Color32 {
        self.app_colors.get(app).copied().unwrap_or(hex(0x8A93A3))
    }

    fn gsub(&self, g: &str) -> String {
        self.idx.names.get(g).map(|n| short_name(n, g)).unwrap_or_default()
    }

    fn gtag(&self, g: &str) -> String {
        self.idx.tag_of(g).unwrap_or_default()
    }

    fn save_config(&mut self, i: usize) -> bool {
        match config::save(&paths::configs_dir(), &self.configs[i]) {
            Ok(()) => true,
            Err(e) => {
                self.status = format!("Не удалось сохранить конфиг: {e}");
                false
            }
        }
    }

    fn open_editor(&mut self, i: usize) {
        let c = to_edit(self.configs[i].clone());
        self.draft_only = !c.scope.is_empty();
        self.draft_nb_only = !c.numbers.apps.is_empty();
        self.draft_check.clear();
        self.draft = Some((i, c));
        self.tab = Tab::Configs;
    }

    fn reload_configs(&mut self, select_id: Option<String>) {
        let active_id = select_id.unwrap_or_else(|| self.cfg().id.clone());
        let (configs, _) = config::load_all(&paths::configs_dir());
        if !configs.is_empty() {
            self.configs = configs;
        }
        self.active = self.configs.iter().position(|c| c.id == active_id).unwrap_or(0);
    }

    fn apply(&mut self) {
        for a in std::mem::take(&mut self.acts) {
            match a {
                Act::Tab(t) => self.tab = t,
                Act::Mode(by) => {
                    self.mode_before = None;
                    if by != self.by_group {
                        self.by_group = by;
                        self.sel = None;
                    }
                }
                Act::Day(d) => self.day = if d.is_some() && d == self.day { None } else { d },
                Act::Pick(by, key) => {
                    if key.is_none() || (by == self.by_group && key == self.sel) {
                        self.clear_sel();
                    } else {
                        if by != self.by_group {
                            self.mode_before.get_or_insert(self.by_group);
                            self.by_group = by;
                        }
                        self.sel = key;
                    }
                }
                Act::Period(a, b) => self.set_period(a, b),
                Act::Preset(i) => {
                    let (a, b) = preset_range(i);
                    self.set_period(a, b);
                    self.preset = Some(i);
                }
                Act::Current(g) => {
                    let g = g.map(|s| self.canon(&s)).filter(|s| !s.is_empty());
                    let path = paths::current_file(&self.cfg().id);
                    self.status = match state::append_current(&path, time::now_ms(), g.as_deref()) {
                        Ok(()) => match &g {
                            Some(s) => format!("Текущая группа: {s}. Всё время этого конфига идёт в неё."),
                            None => "Текущая группа снята. Время снова делится по правилам.".into(),
                        },
                        Err(e) => format!("Не удалось записать {}: {e}", path.display()),
                    };
                    self.cur_text.clear();
                    self.rebuild();
                }
                Act::Rule(kind, value, group) => {
                    let group = group.map(|s| self.canon(&s));
                    let i = self.active;
                    self.configs[i].set_rule(kind, &value, group.as_deref());
                    if self.save_config(i) {
                        self.status = match &group {
                            Some(g) => format!("Правило: {} «{value}» → {g}.", kind.label()),
                            None => format!("Правило для «{value}» убрано."),
                        };
                    }
                    self.edit = None;
                    self.edit_text.clear();
                    self.rebuild();
                }
                Act::Edit(k) => {
                    self.edit_text.clear();
                    self.edit = k;
                }
                Act::Activate(i) => {
                    self.active = i;
                    self.clear_sel();
                    let _ = paths::write_setting("active", &self.configs[i].id);
                    self.edit = None;
                    self.reload_index();
                    self.rebuild();
                    self.status = format!("Конфиг «{}».", self.configs[i].name);
                }
                Act::EditConfig(i) => self.open_editor(i),
                Act::NewConfig => {
                    let ids: Vec<String> = self.configs.iter().map(|c| c.id.clone()).collect();
                    let mut c = Config::empty("Новый конфиг");
                    c.id = config::new_id(&c.name, &ids);
                    if config::save(&paths::configs_dir(), &c).is_ok() {
                        let id = c.id.clone();
                        self.reload_configs(None);
                        if let Some(i) = self.configs.iter().position(|x| x.id == id) {
                            self.open_editor(i);
                        }
                    }
                }
                Act::Duplicate(i) => {
                    let ids: Vec<String> = self.configs.iter().map(|c| c.id.clone()).collect();
                    let mut c = self.configs[i].clone();
                    c.name = format!("{} (копия)", c.name);
                    c.id = config::new_id(&c.name, &ids);
                    if config::save(&paths::configs_dir(), &c).is_ok() {
                        self.reload_configs(None);
                        self.status = format!("Создана копия «{}».", c.name);
                    }
                }
                Act::Delete(i) => {
                    self.confirm_delete = None;
                    if self.configs.len() <= 1 {
                        self.status = "Последний конфиг удалить нельзя.".into();
                        continue;
                    }
                    let c = self.configs[i].clone();
                    match config::remove(&paths::configs_dir(), &c.id) {
                        Ok(()) => {
                            let keep = if i == self.active { None } else { Some(self.cfg().id.clone()) };
                            self.reload_configs(keep);
                            if self.draft.as_ref().is_some_and(|d| d.0 == i) {
                                self.draft = None;
                            }
                            let _ = paths::write_setting("active", &self.cfg().id.clone());
                            self.reload_index();
                            self.rebuild();
                            self.status = format!("Конфиг «{}» удалён.", c.name);
                        }
                        Err(e) => self.status = format!("Не удалось удалить: {e}"),
                    }
                }
                Act::Export(i) => {
                    let c = &self.configs[i];
                    if let Some(p) = win32::save_file("Экспорт конфига", &[("Конфиг Watchy", "*.json")],
                                                      &format!("{}.watchy.json", c.name), "json") {
                        self.status = match std::fs::write(&p, c.to_json()) {
                            Ok(()) => format!("Конфиг сохранён: {p}"),
                            Err(e) => format!("Не удалось записать {p}: {e}"),
                        };
                    }
                }
                Act::Import => {
                    let Some(p) = win32::open_file("Импорт конфига", &[("Конфиг Watchy", "*.json"), ("Все файлы", "*.*")])
                    else { continue };
                    match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| Config::from_json(&t)) {
                        Ok(mut c) => {
                            if self.configs.iter().any(|x| x.name == c.name) {
                                c.name = format!("{} (импорт)", c.name);
                            }
                            let ids: Vec<String> = self.configs.iter().map(|c| c.id.clone()).collect();
                            c.id = config::new_id(&c.name, &ids);
                            match config::save(&paths::configs_dir(), &c) {
                                Ok(()) => {
                                    self.reload_configs(None);
                                    self.status = format!("Импортирован конфиг «{}».", c.name);
                                }
                                Err(e) => self.status = format!("Не удалось сохранить: {e}"),
                            }
                        }
                        Err(e) => self.status = format!("Это не конфиг Watchy: {e}"),
                    }
                }
                Act::SaveDraft => {
                    let Some((i, d)) = self.draft.take() else { continue };
                    let mut c = from_edit(d);
                    if !self.draft_only {
                        c.scope.clear();
                    }
                    if !self.draft_nb_only {
                        c.numbers.apps.clear();
                    }
                    let missing = if self.draft_only && c.scope.is_empty() { "«Все записываемые»" }
                                  else if self.draft_nb_only && c.numbers.enabled && c.numbers.apps.is_empty() {
                                      "«Во всех программах конфига» для номеров"
                                  } else { "" };
                    if !missing.is_empty() {
                        self.status = format!("Выберите хотя бы одну программу или {missing}.");
                        self.draft = Some((i, to_edit(c)));
                        continue;
                    }
                    c.id = self.configs[i].id.clone();
                    self.configs[i] = c;
                    if self.save_config(i) {
                        self.status = format!("Конфиг «{}» сохранён.", self.configs[i].name);
                    }
                    let id = self.configs[i].id.clone();
                    self.reload_configs(Some(self.cfg().id.clone()));
                    if self.cfg().id == id {
                        self.reload_index();
                    }
                    self.rebuild();
                }
                Act::DiscardDraft => self.draft = None,
                Act::CheckSources => {
                    if let Some((_, d)) = &self.draft {
                        let c = from_edit(d.clone());
                        let idx = sources::build_index(&c.numbers.sources);
                        self.draft_check = format!("Известно номеров: {}, групп: {}.{}", idx.len(), idx.groups().len(),
                            if idx.warnings.is_empty() { String::new() }
                            else { format!(" Замечания: {}", idx.warnings.iter().take(5).cloned().collect::<Vec<_>>().join("; ")) });
                    }
                }
                Act::PickSource(k) => {
                    if let Some((_, d)) = &mut self.draft {
                        match d.numbers.sources.get_mut(k) {
                            Some(Source::Folder(p)) => {
                                if let Some(x) = win32::pick_folder("Папка с подпапками проектов") {
                                    *p = x;
                                }
                            }
                            Some(Source::Json(j)) => {
                                if let Some(x) = win32::open_file("JSON со списком", &[("JSON", "*.json"), ("Все файлы", "*.*")]) {
                                    j.path = x;
                                }
                            }
                            None => {}
                        }
                    }
                }
                Act::SaveFilter => {
                    let _ = std::fs::create_dir_all(paths::data_dir());
                    self.status = match std::fs::write(paths::programs_file(), self.filter.format()) {
                        Ok(()) => "Сохранено. Watcher перечитает список примерно за 5 секунд.".into(),
                        Err(e) => format!("Не удалось записать список программ: {e}"),
                    };
                }
                Act::StartWatcher => {
                    let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("watchy-watcher.exe")));
                    self.status = match exe.map(|e| std::process::Command::new(&e).spawn()) {
                        Some(Ok(_)) => "Watcher запущен.".into(),
                        Some(Err(e)) => format!("Watcher не запустился: {e}"),
                        None => "Не найден watchy-watcher.exe рядом с watchy.exe.".into(),
                    };
                }
                Act::ExportCsv => self.status = self.export_csv(),
                Act::OpenTimer => {
                    if !(win32::mutex_exists(win32::TIMER_MUTEX) && win32::activate(timer::TITLE)) {
                        let r = std::env::current_exe().and_then(|e| std::process::Command::new(e).arg("--timer").spawn());
                        if let Err(e) = r {
                            self.status = format!("Таймер не запустился: {e}");
                        }
                    }
                }
                Act::AddFix(f) => {
                    let mut v = fixes::load();
                    v.push(f.clone());
                    self.status = match fixes::save_all(&v) {
                        Ok(()) => {
                            self.fix_from.clear();
                            self.fix_to.clear();
                            format!("Правка сохранена: {}.", self.fix_text(&f))
                        }
                        Err(e) => format!("Правка не сохранена: {e}"),
                    };
                    self.rebuild();
                }
                Act::RemoveFix(i) => {
                    let mut v = self.fixes.clone();
                    if i < v.len() {
                        let f = v.remove(i);
                        self.status = match fixes::save_all(&v) {
                            Ok(()) => format!("Правка отменена: {}.", self.fix_text(&f)),
                            Err(e) => format!("Правка не отменена: {e}"),
                        };
                    }
                    self.rebuild();
                }
                Act::EditSession(start, group, note) => {
                    let mut v = focus::load();
                    if let Some(x) = v.iter_mut().find(|x| x.s == start) {
                        x.group = group.trim().to_string();
                        x.note = note.trim().to_string();
                        self.status = match focus::save_all(&v) {
                            Ok(()) => format!("Сессия {} изменена.", when(start)),
                            Err(e) => format!("Сессия не изменена: {e}"),
                        };
                    }
                    self.sess_edit = None;
                    self.rebuild();
                }
                Act::SessCancel => self.sess_edit = None,
                Act::UpdateCheck => {
                    self.upd_manual = true;
                    self.updater.check();
                }
                Act::UpdateInstall(r) => self.updater.install(r),
                Act::Reopen => match update::reopen() {
                    Ok(()) => self.close_now = true,
                    Err(e) => self.status = format!("Новое окно не открылось: {e}"),
                },
                Act::DeleteSession(start) => {
                    let mut v = focus::load();
                    v.retain(|x| x.s != start);
                    self.status = match focus::save_all(&v) {
                        Ok(()) => format!("Сессия {} удалена.", when(start)),
                        Err(e) => format!("Сессия не удалена: {e}"),
                    };
                    self.sess_delete = None;
                    self.rebuild();
                }
                Act::Rename(exe, name) => {
                    let mut m = names::current();
                    let label = match name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty() && *n != default_label(&exe)) {
                        Some(n) => {
                            m.insert(exe.clone(), n.clone());
                            n
                        }
                        None => {
                            m.remove(&exe);
                            default_label(&exe)
                        }
                    };
                    self.status = match names::save(&m) {
                        Ok(()) => format!("{exe} теперь называется «{label}»."),
                        Err(e) => format!("Не удалось записать {}: {e}", paths::names_file().display()),
                    };
                    names::set(m);
                    self.rename = None;
                    self.rebuild();
                }
            }
        }
    }

    // ---------------- aggregates ----------------

    /// Totals of the period, or of the selected day only.
    fn totals(&self) -> impl Iterator<Item = (&attr::Key, &i64)> + '_ {
        let day = self.day;
        self.report.iter().flat_map(|r| r.totals.iter()).filter(move |(k, _)| day.is_none_or(|d| k.0 == d))
    }

    /// Window segments of the period, or of the selected day only.
    fn segs(&self) -> impl Iterator<Item = &attr::Seg> + '_ {
        let (lo, hi) = match self.day {
            Some(d) => (time::local_midnight(d), time::local_midnight(d.add_days(1))),
            None => (i64::MIN, i64::MAX),
        };
        self.report.iter().flat_map(|r| r.segs.iter()).filter(move |s| s.e > lo && s.s < hi)
    }

    /// «Программы · 18.11 чт» while a day is selected.
    fn for_day(&self, title: &str) -> String {
        match self.day {
            Some(d) => format!("{title} · {}", day_name(d)),
            None => title.to_string(),
        }
    }

    /// Groups by time (the fallback last), apps, (group, app) -> ms. Out-of-scope time is left out.
    fn per_group(&self) -> (Vec<String>, Vec<String>, BTreeMap<(String, String), i64>) {
        let mut cells: BTreeMap<(String, String), i64> = BTreeMap::new();
        let mut tot: BTreeMap<String, i64> = BTreeMap::new();
        let mut apps = Vec::new();
        for ((_, g, app, how, _), ms) in self.totals() {
            if *how == How::Off {
                continue;
            }
            *cells.entry((g.clone(), app.clone())).or_insert(0) += ms;
            *tot.entry(g.clone()).or_insert(0) += ms;
            apps.push(app.clone());
        }
        app_order(&mut apps);
        let fb = self.cfg().fallback.clone();
        let mut groups: Vec<String> = tot.keys().cloned().collect();
        groups.sort_by_key(|g| (*g == fb, -tot[g], g.clone()));
        (groups, apps, cells)
    }

    /// All programs with their time, longest first; flag = in the config's scope.
    fn per_app(&self) -> Vec<(String, i64, bool)> {
        let mut m: BTreeMap<String, (i64, bool)> = BTreeMap::new();
        for ((_, _, app, how, _), ms) in self.totals() {
            let x = m.entry(app.clone()).or_insert((0, true));
            x.0 += ms;
            x.1 = *how != How::Off;
        }
        let mut v: Vec<(String, i64, bool)> = m.into_iter().map(|(a, (ms, s))| (a, ms, s)).collect();
        v.sort_by_key(|x| -x.1);
        v
    }

    // ---------------- chart series and selection ----------------

    fn series(&self) -> Series {
        let fb = self.cfg().fallback.clone();
        let mut gt: BTreeMap<&str, i64> = BTreeMap::new();
        if let Some(r) = &self.report {
            for ((_, g, _, how, _), ms) in &r.totals {
                if how.grouped() {
                    *gt.entry(g.as_str()).or_insert(0) += ms;
                }
            }
        }
        let mut order: Vec<(&str, i64)> = gt.into_iter().collect();
        order.sort_by_key(|x| -x.1);
        let mut top: Vec<String> = order.into_iter().take(TOP_GROUPS).map(|x| x.0.to_string()).collect();
        // a selected group outside the longest ones gets a series of its own
        if let (true, Some(k)) = (self.by_group, &self.sel) {
            if !top.contains(k) && k != REST && k != OFF_NAME && *k != fb {
                top.push(k.clone());
            }
        }
        // programs with little time go to «редкие программы»: less than rare_min per day with records (only when at
        // least two of them; a selected program stays on its own)
        let mut rare = BTreeSet::new();
        if let (false, Some(r)) = (self.by_group, &self.report) {
            let mut per: BTreeMap<&str, i64> = BTreeMap::new();
            let mut days = BTreeSet::new();
            for ((d, _, app, _, _), ms) in &r.totals {
                *per.entry(app.as_str()).or_insert(0) += ms;
                days.insert(*d);
            }
            let totals: Vec<(String, i64)> = per.into_iter().map(|(a, ms)| (a.to_string(), ms)).collect();
            let keep: Vec<&str> = self.sel.as_deref().into_iter().collect();
            let v = prefs::rare(&totals, self.view.rare_ms(days.len()), &keep);
            if v.len() >= 2 {
                rare = v.into_iter().collect();
            }
        }
        Series { by_group: self.by_group, top, fb, rare }
    }

    fn scolor(&self, s: &Series, key: &str) -> Color32 {
        if !s.by_group {
            return if key == RARE { REST_COLOR } else { self.acolor(key) };
        }
        match key {
            REST => REST_COLOR,
            OFF_NAME => OFF_COLOR,
            k => self.gcolor(k),
        }
    }

    /// Series with time in legend order (programs by name; groups by time, then the others, fallback, out of config).
    fn legend(&self, s: &Series) -> Vec<(String, Color32)> {
        let mut t: BTreeMap<String, i64> = BTreeMap::new();
        if let Some(r) = &self.report {
            for ((_, g, app, how, _), ms) in &r.totals {
                *t.entry(s.key(g, app, *how)).or_insert(0) += ms;
            }
        }
        let order: Vec<String> = if s.by_group {
            s.top.iter().cloned().chain([REST.to_string(), s.fb.clone(), OFF_NAME.to_string()]).collect()
        } else {
            self.app_colors.keys().cloned().chain([RARE.to_string()]).collect()
        };
        order.into_iter().filter(|k| t.get(k).is_some_and(|v| *v > 0)).map(|k| {
            let c = self.scolor(s, &k);
            (k, c)
        }).collect()
    }

    /// No selection any more; a mode the selection switched goes back.
    fn clear_sel(&mut self) {
        self.sel = None;
        if let Some(m) = self.mode_before.take() {
            self.by_group = m;
        }
    }

    /// True when something else is selected.
    fn dimmed(&self, key: &str) -> bool {
        self.sel.as_ref().is_some_and(|s| s != key)
    }

    /// Colour of a series on a card with background `bg`: grey when another series is selected.
    fn tint(&self, key: &str, c: Color32, bg: Color32) -> Color32 {
        if self.dimmed(key) {
            ui::grey(c, bg)
        } else if self.sel.is_some() && [FALLBACK_COLOR, REST_COLOR, OFF_COLOR].contains(&c) {
            ui::strong(c, bg)
        } else {
            c
        }
    }

    fn tinted(&self, legend: &[(String, Color32)], bg: Color32) -> Vec<(String, Color32)> {
        legend.iter().map(|(k, c)| (k.clone(), self.tint(k, *c, bg))).collect()
    }

    /// Stack of a column: one part per legend series.
    fn stack(&self, legend: &[(String, Color32)], bg: Color32, ms: impl Fn(&str) -> i64) -> Vec<Part> {
        legend.iter().map(|(k, c)| Part { name: k.clone(), ms: ms(k), color: self.tint(k, *c, bg) }).collect()
    }

    fn day_cols(&self, s: &Series, legend: &[(String, Color32)], bg: Color32) -> Vec<ui::Col> {
        let Some(r) = &self.report else { return Vec::new() };
        let cell = cells(s, r.totals.iter().map(|((d, g, a, h, _), ms)| (*d, g.as_str(), a.as_str(), *h, *ms)));
        self.days().into_iter().map(|d| {
            let mut parts = self.stack(legend, bg, |k| *cell.get(&(d, k.to_string())).unwrap_or(&0));
            if self.day.is_some_and(|f| f != d) {
                for x in &mut parts {
                    x.color = ui::grey(x.color, bg);
                }
            }
            ui::Col { label: dm(d), sub: WD[d.weekday() as usize].into(), tip: String::new(), parts }
        }).collect()
    }

    /// Hours of the day, like the hour bars of ActivityWatch; several days are summed per hour (only the selected day
    /// while one is selected).
    fn hour_cols(&self, s: &Series, legend: &[(String, Color32)], bg: Color32) -> Vec<ui::Col> {
        let Some(r) = &self.report else { return Vec::new() };
        let day = self.day;
        let cell = cells(s, r.hours.iter().filter(|(k, _)| day.is_none_or(|d| k.0 == d))
            .map(|((_, h, g, a, how), ms)| (*h, g.as_str(), a.as_str(), *how, *ms)));
        (0..24u32).map(|h| ui::Col {
            label: format!("{h:02}"), sub: String::new(), tip: format!("{h:02}:00–{:02}:00", h + 1),
            parts: self.stack(legend, bg, |k| *cell.get(&(h, k.to_string())).unwrap_or(&0)),
        }).collect()
    }

    /// Pieces of the day timeline: neighbouring segments of the same series, program and file are joined.
    fn spans(&self, s: &Series, bg: Color32) -> Vec<ui::Span> {
        let mut out: Vec<(ui::Span, String, String)> = Vec::new(); // span, app, file
        for g in self.segs() {
            let key = s.key(&g.group, &g.app, g.how);
            if let Some((l, app, file)) = out.last_mut() {
                if l.e <= g.s && g.s - l.e <= 2_000 && l.key == key && *app == g.app && *file == g.file {
                    l.e = g.e;
                    continue;
                }
            }
            let group = if g.how == How::Off { OFF_NAME.to_string() } else { g.group.clone() };
            let color = self.tint(&key, self.scolor(s, &key), bg);
            out.push((ui::Span { s: g.s, e: g.e, key, color, head: format!("{} · {group}", g.app), text: g.file.clone() },
                      g.app.clone(), g.file.clone()));
        }
        out.into_iter().map(|(mut x, _, _)| {
            x.text = format!("{}\n{}–{} · {}", x.text, hhmm(x.s), hhmm(x.e), hm0(x.e - x.s));
            x
        }).collect()
    }

    /// A chart click selects that series in the current mode, a click beside the marks clears the selection.
    fn on_click(&self, c: Option<ui::Click>, acts: &mut Vec<Act>) {
        match c {
            Some(ui::Click::Select(k)) => acts.push(Act::Pick(self.by_group, Some(k))),
            Some(ui::Click::Clear) => acts.push(Act::Pick(self.by_group, None)),
            Some(ui::Click::Column(_)) | None => {}
        }
    }

    /// Card title with the «Программы | Группы» switch at the right.
    fn chart_head(&self, ui: &mut egui::Ui, title: &str, sub: &str, acts: &mut Vec<Act>) {
        ui.horizontal_top(|ui| {
            // the subtitle wraps before the switch
            let w = (ui.available_width() - 250.0).max(200.0);
            ui.allocate_ui_with_layout(vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_max_width(w);
                ui::card_head(ui, title, sub);
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if let Some(i) = ui::segmented(ui, &["Программы", "Группы"], Some(self.by_group as usize)) {
                    acts.push(Act::Mode(i == 1));
                }
            });
        });
    }

    /// Program rows, longest first, each bar split by the chart series. A click selects the program.
    fn app_rows(&self, ui: &mut egui::Ui, s: &Series, legend: &[(String, Color32)], limit: usize, acts: &mut Vec<Act>) {
        let p = pal(ui);
        let apps = self.per_app();
        let (shown, rare): (Vec<&(String, i64, bool)>, Vec<&(String, i64, bool)>) =
            apps.iter().partition(|x| !s.rare.contains(&x.0));
        let rare_ms: i64 = rare.iter().map(|x| x.1).sum();
        let max = shown.iter().map(|x| x.1).chain([rare_ms]).max().unwrap_or(1);
        let cell = cells(s, self.totals().map(|((_, g, a, h, _), ms)| (a.as_str(), g.as_str(), a.as_str(), *h, *ms)));
        for (a, _, in_scope) in shown.iter().take(limit) {
            let parts = self.stack(legend, p.card, |k| *cell.get(&(a.as_str(), k.to_string())).unwrap_or(&0));
            let dim = !s.by_group && self.dimmed(a);
            if ui::bar_row(ui, a, if *in_scope { "" } else { OFF_NAME }, "", &parts, max, dim).clicked() {
                acts.push(Act::Pick(false, Some(a.clone())));
            }
        }
        if shown.len() > limit {
            ui.label(RichText::new(format!("и ещё {}", shown.len() - limit)).color(p.weak));
        }
        if !rare.is_empty() {
            let parts = self.stack(legend, p.card, |k| {
                rare.iter().map(|x| *cell.get(&(x.0.as_str(), k.to_string())).unwrap_or(&0)).sum()
            });
            let names: Vec<&str> = rare.iter().map(|x| x.0.as_str()).collect();
            let sub = if names.len() > 5 { format!("{}…", names[..5].join(", ")) } else { names.join(", ") };
            let label = format!("Редкие программы ({})", rare.len());
            let dim = !s.by_group && self.dimmed(RARE);
            let hint = format!("Меньше {} мин на день с записями. Порог — во вкладке «Настройки».", self.view.rare_min);
            if ui::bar_row(ui, &label, &sub, "", &parts, max, dim).on_hover_text(hint).clicked() {
                acts.push(Act::Pick(false, Some(RARE.to_string())));
            }
        }
    }

    /// Group rows (longest first, the fallback last): by program, the bar is split by program; by group, it has the
    /// group's colour. A click selects the group. `limit`: a short list with a link to the «Группы» tab.
    fn group_rows(&self, ui: &mut egui::Ui, s: &Series, legend: &[(String, Color32)], limit: Option<usize>,
                  acts: &mut Vec<Act>) {
        let p = pal(ui);
        let (groups, apps, cells) = self.per_group();
        if groups.is_empty() {
            ui.label(RichText::new("Нет времени в программах этого конфига.").color(p.weak));
            return;
        }
        let ms = |g: &String, a: &str| *cells.get(&(g.clone(), a.to_string())).unwrap_or(&0);
        let total = |g: &String| apps.iter().map(|a| ms(g, a)).sum::<i64>();
        let max = groups.iter().map(total).max().unwrap_or(1);
        for g in groups.iter().take(limit.unwrap_or(usize::MAX)) {
            let key = s.group(g);
            let parts = if s.by_group {
                vec![Part { name: g.clone(), ms: total(g), color: self.tint(&key, self.gcolor(g), p.card) }]
            } else {
                self.stack(legend, p.card, |a| ms(g, a))
            };
            let sub = if limit.is_none() { self.gsub(g) } else { String::new() };
            let dim = *g == s.fb || (s.by_group && self.dimmed(&key));
            if ui::bar_row(ui, g, &sub, &self.gtag(g), &parts, max, dim).clicked() {
                acts.push(Act::Pick(true, Some(g.clone())));
            }
        }
        if let Some(n) = limit {
            if groups.len() > n {
                ui.add_space(4.0);
                if ui::link(ui, &format!("Все группы ({}) →", groups.len())).clicked() {
                    acts.push(Act::Tab(Tab::Groups));
                }
            }
        }
    }

    fn days(&self) -> Vec<Date> {
        let mut v = Vec::new();
        let mut d = self.from;
        while d <= self.to {
            v.push(d);
            d = d.add_days(1);
        }
        v
    }

    // ---------------- frame ----------------

    /// Tabs of the mode in use (the simple mode shows the main ones only).
    fn visible(&self, t: Tab) -> bool {
        self.view.advanced || TABS.iter().any(|x| x.0 == t && x.3)
    }

    /// Nav row: the name, the page tabs, re-reading the records at the right.
    /// Nav row = the title bar of the window (own frame, `chrome`): brand, tabs, data time, window buttons.
    fn nav(&mut self, ui: &mut egui::Ui) {
        let p = pal(ui);
        let mut refresh = false;
        ui.set_min_height(chrome::BAR_H);
        let full = ui.max_rect();
        let bar = egui::Rect::from_min_size(egui::pos2(full.min.x - 16.0, full.min.y),
                                            vec2(full.width() + 16.0, chrome::BAR_H));
        chrome::drag_area(ui, bar);
        let buttons = egui::Rect::from_min_max(egui::pos2(bar.max.x - chrome::BUTTONS_W, bar.min.y), bar.max);
        let rest = egui::Rect::from_min_max(egui::pos2(full.min.x, bar.min.y), egui::pos2(buttons.min.x - 8.0, bar.max.y));
        let row = egui::UiBuilder::new().max_rect(rest).layout(egui::Layout::left_to_right(egui::Align::Center));
        ui.scope_builder(row, |ui| {
            // tabs that do not fit (large text, narrow window) are cut here, never drawn over the window buttons
            let clip = rest.intersect(ui.clip_rect());
            ui.set_clip_rect(clip);
            // brand painted, not a label: a selectable label would catch the drag that moves the window
            let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), egui::Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(6), p.accent);
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "◷", ui::font(14.0), p.on_accent);
            let g = ui.painter().layout_no_wrap("Watchy".into(), sb(13.5), p.text);
            let (r, _) = ui.allocate_exact_size(g.size(), egui::Sense::hover());
            ui.painter().galley(r.min, g, p.text);
            ui.add_space(12.0);
            ui.spacing_mut().item_spacing.x = 2.0;
            // tabs that do not fit (large text, narrow window) go into «Ещё»
            let shown: Vec<(Tab, &str)> = TABS.iter().filter(|t| self.visible(t.0)).map(|t| (t.0, t.1)).collect();
            let width = |ui: &egui::Ui, s: &str| ui.painter().layout_no_wrap(s.to_string(), sb(14.0), p.text).size().x + 22.0;
            let mut room = rest.max.x - ui.cursor().min.x;
            if self.timed() {
                room -= ui.painter().layout_no_wrap("данные на 00:00".into(), ui::font(12.0), p.faint).size().x + 52.0;
            }
            let mut fit = shown.len();
            if shown.iter().map(|t| width(ui, t.1)).sum::<f32>() > room {
                room -= width(ui, "Настройки ▾");
                let mut used = 0.0;
                fit = shown.iter().take_while(|t| {
                    used += width(ui, t.1);
                    used <= room
                }).count();
            }
            for &(t, name) in &shown[..fit] {
                if ui::tab(ui, self.tab == t, name).clicked() {
                    self.acts.push(Act::Tab(t));
                }
            }
            if fit < shown.len() {
                let more = &shown[fit..];
                let cur = more.iter().find(|t| t.0 == self.tab).map(|t| t.1);
                let btn = ui::tab(ui, cur.is_some(), &format!("{} ▾", cur.unwrap_or("Ещё")))
                    .on_hover_text("Вкладки, которым не хватило места в строке");
                egui::Popup::menu(&btn).show(|ui| {
                    for &(t, name) in more {
                        if ui.selectable_label(self.tab == t, name).clicked() {
                            self.acts.push(Act::Tab(t));
                            ui.close();
                        }
                    }
                });
            }
            if self.timed() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let hint = format!("Перечитать записи. Окно обновляется само каждые {REFRESH_S} с, если в периоде \
                                        есть сегодняшний день.");
                    refresh = ui::ghost(ui, "↻", &hint).clicked();
                    let at = time::clock(time::now_ms() - self.built.elapsed().as_millis() as i64);
                    ui.add(egui::Label::new(RichText::new(format!("данные на {}", &at[..5])).font(ui::font(12.0))
                        .color(p.faint)).selectable(false));
                });
            }
        });
        chrome::window_buttons(ui, buttons);
        if refresh {
            self.rebuild();
        }
    }

    /// Status bar: version, watcher, last record, mode; the last notice (✓ or ⚠ with its text).
    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let p = pal(ui);
        let running = win32::mutex_exists(win32::WATCHER_MUTEX);
        ui.horizontal(|ui| {
            ui.set_min_height(34.0);
            ui::chip(ui, concat!("Watchy ", env!("CARGO_PKG_VERSION")), p.weak, p.track);
            ui.add_space(6.0);
            let (c, text) = if running { (p.ok, "Запись идёт") } else { (p.bad, "Watcher не запущен") };
            ui::dot(ui, c);
            ui.label(RichText::new(text).font(ui::font(12.0)).color(p.text));
            if !running && ui::ghost(ui, "Запустить", "Запустить watchy-watcher.exe из папки программы").clicked() {
                self.acts.push(Act::StartWatcher);
            }
            if let Some(t) = self.last_rec {
                ui.label(RichText::new(format!("· последняя запись {}", when(t))).font(ui::font(12.0)).color(p.faint));
            }
            ui.label(RichText::new(if self.view.advanced { "· расширенный режим" } else { "· простой режим" })
                .font(ui::font(12.0)).color(p.faint));
            match self.updater.phase() {
                update::Phase::Found(r) => {
                    ui.add_space(8.0);
                    ui::chip(ui, &format!("Есть версия {}", r.tag.trim_start_matches('v')), p.accent, p.accent_soft);
                    if ui::ghost(ui, "Обновить", "Скачать и установить новую версию с GitHub").clicked() {
                        self.acts.push(Act::UpdateInstall(r));
                    }
                }
                update::Phase::Installing(t) => {
                    ui.add_space(8.0);
                    ui.label(RichText::new(format!("обновляю до {}…", t.trim_start_matches('v'))).font(ui::font(12.0))
                        .color(p.faint));
                }
                update::Phase::Installed(t, _) => {
                    ui.add_space(8.0);
                    ui::chip(ui, &format!("Установлена {}", t.trim_start_matches('v')), p.ok, p.track);
                    if ui::ghost(ui, "Перезапустить", "Открыть новую версию окна и закрыть эту").clicked() {
                        self.acts.push(Act::Reopen);
                    }
                }
                _ => {}
            }
            if !self.status.is_empty() {
                ui.add_space(10.0);
                let err = is_error(&self.status);
                let (icon, c) = if err { ("⚠", p.bad) } else { ("✓", p.ok) };
                ui.label(RichText::new(icon).color(c));
                let w = (ui.available_width() - 34.0).max(60.0);
                ui.allocate_ui_with_layout(vec2(w, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_max_width(w);
                    ui.add(egui::Label::new(RichText::new(&self.status).font(ui::font(12.0))
                        .color(if err { p.bad } else { p.weak })).truncate()).on_hover_text(&self.status);
                });
                if ui::ghost(ui, "×", "Скрыть сообщение").clicked() {
                    self.status.clear();
                }
            }
        });
    }

    /// Right rail of the pages with time: the current group, the timer of today, the config (advanced mode).
    fn rail(&mut self, ui: &mut egui::Ui) {
        let p = pal(ui);
        egui::ScrollArea::vertical().id_salt("rail").auto_shrink(false).show(ui, |ui| {
            ui.add_space(8.0);
            self.current_card(ui);
            ui.add_space(8.0);
            let st = focus::Settings::load();
            let (_, now) = focus::goals(&self.focus, &st, time::today());
            let open = win32::mutex_exists(win32::TIMER_MUTEX);
            ui::card_with(ui, 14, |ui| {
                ui::caption(ui, "Таймер");
                ui.label(RichText::new(format!("{} из {}", now.done, now.goal)).font(sb(20.0)).color(p.text));
                ui.label(RichText::new("полных сессий сегодня, цель дня").font(ui::font(12.0)).color(p.faint));
                ui.add_space(4.0);
                if ui::secondary(ui, if open { "Показать таймер" } else { "Открыть таймер" }).clicked() {
                    self.acts.push(Act::OpenTimer);
                }
            });
            if self.view.advanced {
                ui.add_space(8.0);
                ui::card_with(ui, 14, |ui| {
                    ui::caption(ui, "Конфиг");
                    let mut sel = self.active;
                    let w = ui.available_width();
                    egui::ComboBox::from_id_salt("config").width(w).selected_text(self.cfg().name.clone())
                        .show_ui(ui, |ui| {
                            for (i, c) in self.configs.iter().enumerate() {
                                ui.selectable_value(&mut sel, i, c.name.as_str());
                            }
                        });
                    if sel != self.active {
                        self.acts.push(Act::Activate(sel));
                    }
                });
            }
        });
    }

    fn current_card(&mut self, ui: &mut egui::Ui) {
        let p = pal(ui);
        let cfg_name = self.cfg().name.clone();
        let few = self.cfg().groups.len();
        ui::card_with(ui, 14, |ui| {
            let w = ui.available_width();
            ui::caption(ui, "Текущая группа");
            match state::current_now(&self.current) {
                Some((since, g)) => {
                    ui.label(RichText::new(&g).font(sb(19.0)).color(p.accent));
                    let name = self.gsub(&g);
                    if !name.is_empty() {
                        ui.label(RichText::new(name).font(ui::font(12.5)).color(p.text));
                    }
                    ui.label(RichText::new(format!("с {} · {}", when(since), hm0(time::now_ms() - since)))
                        .font(ui::font(12.0)).color(p.weak));
                    ui.add_space(4.0);
                    if ui::secondary(ui, "Закончить").clicked() {
                        self.acts.push(Act::Current(None));
                    }
                }
                None => {
                    ui.label(RichText::new(format!("Не выбрана: время делится по правилам конфига «{cfg_name}»."))
                        .font(ui::font(12.0)).color(p.weak));
                    ui.add_space(2.0);
                    if let Some(s) = ui::group_picker(ui, "current", &mut self.cur_text, &self.picks, w, few) {
                        self.acts.push(Act::Current(Some(s)));
                    }
                    if ui::primary(ui, "Начать").clicked() && !self.cur_text.trim().is_empty() {
                        self.acts.push(Act::Current(Some(self.cur_text.trim().to_string())));
                    }
                }
            }
        });
    }

    /// Tabs that show time of a period in one config (the others hide the period, the rail and the config choice).
    fn timed(&self) -> bool {
        !matches!(self.tab, Tab::Programs | Tab::Configs | Tab::Settings | Tab::Fixes)
    }

    /// Period row of the pages with time: the selection chips and the dates, then the presets.
    fn header(&mut self, ui: &mut egui::Ui) {
        let p = pal(ui);
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui::caption(ui, "Период");
            if self.from == self.to {
                ui.label(RichText::new(day_name(self.from)).font(ui::font(12.5)).color(p.weak));
            }
            if let Some(d) = self.day {
                ui.add_space(8.0);
                if ui::focus_chip(ui, &day_name(d), p.accent).clicked() {
                    self.acts.push(Act::Day(None));
                }
            }
            if let Some(k) = self.sel.clone() {
                ui.add_space(6.0);
                let c = self.scolor(&self.series(), &k);
                if ui::focus_chip(ui, &k, c).clicked() {
                    self.acts.push(Act::Pick(self.by_group, None));
                }
            }
            // date range at the right end of the row
            ui.add_space((ui.available_width() - 330.0).max(8.0));
            let range = (self.from, self.to);
            ui.label(RichText::new("с").color(p.weak));
            if let Some(a) = pickers::date_field(ui, "from", &mut self.from_s, self.from, range) {
                self.acts.push(Act::Period(a, self.to.max(a)));
            }
            ui.add_space(4.0);
            ui.label(RichText::new("по").color(p.weak));
            if let Some(b) = pickers::date_field(ui, "to", &mut self.to_s, self.to, range) {
                self.acts.push(Act::Period(self.from.min(b), b));
            }
        });
        ui.add_space(6.0);
        if let Some(i) = ui::segmented(ui, &PRESETS, self.preset) {
            self.acts.push(Act::Preset(i));
        }
        ui.add_space(10.0);
    }

    // ---------------- tabs ----------------

    fn tab_overview(&mut self, ui: &mut egui::Ui) {
        let p = pal(ui);
        let Some(r) = &self.report else { return };
        let cfg = self.cfg();
        let (mut all, mut grouped, mut none_ms, mut off_ms) = (0, 0, 0, 0);
        let mut ngroups = BTreeSet::new();
        let mut apps_t: BTreeMap<String, i64> = BTreeMap::new();
        for ((_, g, app, how, _), ms) in &r.totals {
            all += ms;
            *apps_t.entry(app.clone()).or_insert(0) += ms;
            match how {
                How::Off => off_ms += ms,
                How::None => none_ms += ms,
                _ => {
                    grouped += ms;
                    ngroups.insert(g.clone());
                }
            }
        }
        let ndays = self.days().len();
        let n = ngroups.len();
        let top_app = apps_t.iter().max_by_key(|x| x.1).map(|x| x.0.clone()).unwrap_or_else(|| "нет".into());
        ui.columns(4, |c| {
            ui::tile(&mut c[0], "Всего", &hm0(all), &format!("{ndays} {}", plural(ndays, ["день", "дня", "дней"])), p.accent);
            ui::tile(&mut c[1], "В группах", &hm0(grouped), &format!("{n} {}", plural(n, ["группа", "группы", "групп"])),
                     p.ok);
            ui::tile(&mut c[2], &cfg.fallback, &hm0(none_ms), "ни одно правило не подошло", FALLBACK_COLOR);
            if cfg.scope.is_empty() {
                let na = apps_t.len();
                ui::tile(&mut c[3], "Программы", &na.to_string(), &format!("больше всего: {top_app}"), OFF_COLOR);
            } else {
                ui::tile(&mut c[3], "Другие программы", &hm0(off_ms), "конфиг их не делит по группам", OFF_COLOR);
            }
        });
        ui.add_space(12.0);
        if all == 0 {
            ui::card(ui, |ui| ui::card_head(ui, "Записей нет", "За этот период watcher ничего не записал."));
            return;
        }
        let s = self.series();
        let legend = self.legend(&s);
        let one_day = self.from == self.to;
        let mut acts = Vec::new();
        ui::card(ui, |ui| {
            if one_day {
                self.chart_head(ui, "Лента дня", HINT, &mut acts);
                let click = ui::timeline(ui, &self.spans(&s, p.card), time::local_midnight(self.from));
                self.on_click(click, &mut acts);
            } else {
                self.chart_head(ui, "По дням", HINT_DAYS, &mut acts);
                let days = self.days();
                match ui::columns(ui, &self.day_cols(&s, &legend, p.card), 230.0, 60_000, true) {
                    Some(ui::Click::Column(i)) => acts.push(Act::Day(days.get(i).copied())),
                    Some(ui::Click::Clear) => acts.push(Act::Day(None)),
                    _ => {}
                }
            }
            let click = ui::legend(ui, &self.tinted(&legend, p.card), self.sel.as_deref());
            self.on_click(click, &mut acts);
        });
        let day_scale = one_day || self.day.is_some();
        if let (false, Some(d)) = (one_day, self.day) {
            ui.add_space(12.0);
            ui::card(ui, |ui| {
                ui::card_head(ui, &self.for_day("Лента дня"), "Когда и что было открыто в выбранный день.");
                let click = ui::timeline(ui, &self.spans(&s, p.card), time::local_midnight(d));
                self.on_click(click, &mut acts);
            });
        }
        if self.view.advanced {
            ui.add_space(12.0);
            ui::card(ui, |ui| {
                ui::card_head(ui, &self.for_day("По часам"), if day_scale { "Сколько минут каждого часа было занято." }
                                                            else { "Сумма за все дни периода по часам суток." });
                let click = ui::columns(ui, &self.hour_cols(&s, &legend, p.card), 210.0,
                                        if day_scale { 3_600_000 } else { 60_000 }, false);
                self.on_click(click, &mut acts);
            });
        }
        ui.add_space(12.0);
        ui.columns(2, |c| {
            ui::card(&mut c[0], |ui| {
                ui::card_head(ui, &self.for_day("Программы"), "");
                self.app_rows(ui, &s, &legend, 12, &mut acts);
            });
            ui::card(&mut c[1], |ui| {
                ui::card_head(ui, &self.for_day("Группы"), "");
                self.group_rows(ui, &s, &legend, Some(6), &mut acts);
            });
        });
        self.acts.extend(acts);
    }

    fn tab_groups(&mut self, ui: &mut egui::Ui) {
        let p = pal(ui);
        let (groups, apps, cells) = self.per_group();
        if groups.is_empty() {
            ui::card(ui, |ui| ui::card_head(ui, "Нет времени в группах", "Программы этого конфига за период не открывались."));
            return;
        }
        let s = self.series();
        let legend = self.legend(&s);
        let mut acts = Vec::new();
        ui::card(ui, |ui| {
            self.chart_head(ui, &self.for_day("Время по группам"), HINT, &mut acts);
            let click = ui::legend(ui, &self.tinted(&legend, p.card), self.sel.as_deref());
            self.on_click(click, &mut acts);
            ui.add_space(4.0);
            self.group_rows(ui, &s, &legend, None, &mut acts);
        });
        ui.add_space(12.0);
        ui::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Таблица").font(sb(15.0)).color(p.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui::secondary(ui, "Сохранить CSV…").clicked() {
                        acts.push(Act::ExportCsv);
                    }
                });
            });
            ui.add_space(6.0);
            let heads: Vec<(String, bool)> = apps.iter().map(|a| (a.clone(), !s.by_group && self.dimmed(a))).collect();
            let rows: Vec<ui::Row> = groups.iter().map(|g| {
                let t = self.gtag(g);
                ui::Row { label: if t.is_empty() { g.clone() } else { format!("{g}  {t}") },
                          dim: *g == s.fb || (s.by_group && self.dimmed(&s.group(g))),
                          vals: apps.iter().map(|a| *cells.get(&(g.clone(), a.clone())).unwrap_or(&0)).collect() }
            }).collect();
            ui::table(ui, "groups_grid", "Группа", &heads, &rows);
        });
        self.acts.extend(acts);
    }

    /// Table of the days; the chart of the days is on the overview.
    fn tab_days(&mut self, ui: &mut egui::Ui) {
        let p = pal(ui);
        let Some(r) = &self.report else { return };
        let s = self.series();
        let legend = self.legend(&s);
        let cell = cells(&s, r.totals.iter().map(|((d, g, a, h, _), ms)| (*d, g.as_str(), a.as_str(), *h, *ms)));
        let mut acts = Vec::new();
        ui::card(ui, |ui| {
            self.chart_head(ui, if s.by_group { "Время по дням и группам" } else { "Время по дням и программам" },
                            "Столбики по дням — на «Обзоре», там же щелчок по дню выбирает день. Щелчок по названию выделяет программу или группу.", &mut acts);
            let click = ui::legend(ui, &self.tinted(&legend, p.card), self.sel.as_deref());
            self.on_click(click, &mut acts);
            ui.add_space(6.0);
            let heads: Vec<(String, bool)> = legend.iter().map(|(k, _)| (k.clone(), self.dimmed(k))).collect();
            let rows: Vec<ui::Row> = self.days().into_iter().filter_map(|d| {
                let vals: Vec<i64> = legend.iter().map(|(k, _)| *cell.get(&(d, k.clone())).unwrap_or(&0)).collect();
                (vals.iter().sum::<i64>() > 0)
                    .then(|| ui::Row { label: day_name(d), dim: self.day.is_some_and(|f| f != d), vals })
            }).collect();
            ui::table(ui, "days_grid", "День", &heads, &rows);
        });
        self.acts.extend(acts);
    }

    fn win_rows(&self) -> Vec<WinRow> {
        struct Acc {
            name: String,
            apps: BTreeMap<(String, String), i64>,
            groups: BTreeMap<(String, How), i64>,
            ms: i64,
        }
        let mut m: BTreeMap<String, Acc> = BTreeMap::new();
        for s in self.segs().filter(|s| s.how != How::Off) {
            let a = m.entry(s.file.to_lowercase()).or_insert_with(|| Acc {
                name: s.file.clone(), apps: BTreeMap::new(), groups: BTreeMap::new(), ms: 0 });
            let d = s.e - s.s;
            a.ms += d;
            *a.apps.entry((s.exe.clone(), s.app.clone())).or_insert(0) += d;
            *a.groups.entry((s.group.clone(), s.how)).or_insert(0) += d;
        }
        let mut v: Vec<WinRow> = m.into_iter().map(|(key, a)| {
            let (exe, app) = a.apps.iter().max_by_key(|x| x.1).map(|x| x.0.clone()).unwrap_or_default();
            let ((group, how), _) = a.groups.iter().max_by_key(|x| x.1).map(|(k, v)| (k.clone(), *v))
                .unwrap_or(((String::new(), How::None), 0));
            WinRow { key, name: a.name, exe, app, ms: a.ms, group, how }
        }).collect();
        v.sort_by_key(|x| -x.ms);
        v
    }

    fn tab_windows(&mut self, ui: &mut egui::Ui) {
        let p = pal(ui);
        let rows = self.win_rows();
        let few = self.cfg().groups.len();
        let mut acts = Vec::new();
        ui::card(ui, |ui| {
            ui::card_head(ui, &self.for_day("Окна и файлы"),
                          "«Группа…»: правило для этого файла или для всей программы; действует всегда, в прошлом и \
                           будущем. Текущая группа (слева) главнее правил. Все правила — во вкладке «Конфиги».");
            if rows.is_empty() {
                ui.label(RichText::new("Программы этого конфига за период не открывались.").color(p.weak));
            }
            let w = ui.available_width();
            let (app_w, time_w, grp_w, act_w) = (118.0, 56.0, 250.0, 110.0);
            let file_w = (w - app_w - time_w - grp_w - act_w - 4.0 * 8.0).max(140.0);
            let fb = self.cfg().fallback.clone();
            for (i, row) in rows.iter().take(300).enumerate() {
                if i > 0 {
                    ui::hline(ui);
                }
                ui.horizontal(|ui| {
                    ui::cell(ui, app_w, 34.0, false, |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui::dot(ui, self.acolor(&row.app));
                        ui.label(RichText::new(&row.app).font(ui::font(12.5)).color(p.weak));
                    });
                    ui::cell(ui, file_w, 34.0, false, |ui| {
                        ui.add(egui::Label::new(RichText::new(&row.name).color(p.text)).truncate()).on_hover_text(&row.name);
                    });
                    ui::cell(ui, time_w, 34.0, true, |ui| {
                        ui.label(RichText::new(hm0(row.ms)).font(sb(14.0)).color(p.text));
                    });
                    ui::cell(ui, grp_w, 34.0, false, |ui| {
                        if row.group == fb {
                            ui.label(RichText::new(&fb).color(p.weak));
                        } else {
                            let (fg, bg) = if matches!(row.how, How::Fix | How::Manual | How::Focus | How::FileRule | How::TitleRule
                                                                | How::AppRule)
                                           { (p.accent, p.accent_soft) } else { (p.text, p.track) };
                            ui::chip(ui, &row.group, fg, bg);
                            ui.label(RichText::new(how_short(row.how)).font(ui::font(12.0)).color(p.weak));
                        }
                    });
                    ui::cell(ui, act_w, 34.0, true, |ui| {
                        if self.edit.as_deref() != Some(row.key.as_str()) && ui::secondary(ui, "Группа…").clicked() {
                            acts.push(Act::Edit(Some(row.key.clone())));
                        }
                    });
                });
                if self.edit.as_deref() == Some(row.key.as_str()) {
                    let rule = self.cfg().rule_target(RuleKind::File, &row.key).map(str::to_string);
                    let app_rule = self.cfg().rule_target(RuleKind::App, &row.exe).map(str::to_string);
                    ui::panel(ui, |ui| {
                        ui.label(RichText::new(format!("Группа для «{}»", row.name)).font(sb(13.5)).color(p.text));
                        let chosen = ui::group_picker(ui, &format!("edit-{}", row.key), &mut self.edit_text, &self.picks,
                                                      280.0, few);
                        let target = chosen.clone().or_else(|| Some(self.edit_text.trim().to_string()).filter(|s| !s.is_empty()));
                        ui.horizontal_wrapped(|ui| {
                            let has = target.is_some();
                            if ui::primary(ui, "Это окно / файл").clicked() && has {
                                acts.push(Act::Rule(RuleKind::File, row.name.clone(), target.clone()));
                            }
                            if ui::secondary(ui, &format!("Вся программа «{}»", row.app)).clicked() && has {
                                acts.push(Act::Rule(RuleKind::App, row.exe.clone(), target.clone()));
                            }
                            if rule.is_some() && ui::secondary(ui, "Убрать правило файла").clicked() {
                                acts.push(Act::Rule(RuleKind::File, row.name.clone(), None));
                            }
                            if let Some(g) = &app_rule {
                                if ui::secondary(ui, &format!("Убрать «{}» → {g}", row.app)).clicked() {
                                    acts.push(Act::Rule(RuleKind::App, row.exe.clone(), None));
                                }
                            }
                            if ui::secondary(ui, "Отмена").clicked() {
                                acts.push(Act::Edit(None));
                            }
                        });
                        if !target.is_some() {
                            ui.label(RichText::new("Выберите группу или введите новое название.").font(ui::font(12.0)).color(p.weak));
                        }
                    });
                }
            }
            if rows.len() > 300 {
                ui.label(RichText::new(format!("Показаны 300 из {}.", rows.len())).color(p.weak));
            }
        });
        self.acts.extend(acts);
    }

    fn tab_programs(&mut self, ui: &mut egui::Ui) {
        let p = pal(ui);
        let running = win32::mutex_exists(win32::WATCHER_MUTEX);
        let mut acts = Vec::new();
        ui::card(ui, |ui| {
            ui::card_head(ui, "Какие программы записывать",
                          "Watcher записывает окно, которое впереди, только для отмеченных программ. Заголовки окон \
                           остаются на этом компьютере. ✎ — другое имя программы (сохраняется сразу); одинаковое имя \
                           у двух программ объединяет их в отчётах.");
            if let Some(i) = ui::segmented(ui, &["Все программы", "Только выбранные"], Some(!self.filter.all as usize)) {
                let all = i == 0;
                if all != self.filter.all {
                    let rec: Vec<String> = self.known_exes.iter().filter(|e| self.filter.allows(e)).cloned().collect();
                    self.filter.all = all;
                    if !all {
                        self.filter.include = rec.into_iter().collect();
                    }
                }
            }
            ui.add_space(8.0);
            let w = ui.available_width();
            let name_w = (w - 110.0 - 16.0).max(180.0);
            ui.horizontal(|ui| {
                ui::cell(ui, name_w, 22.0, false, |ui| ui::caption(ui, "Программа"));
                ui::cell(ui, 110.0, 22.0, false, |ui| ui::caption(ui, "Запись"));
            });
            let mut order: Vec<String> = self.known_exes.iter().cloned().collect();
            order.sort_by_key(|e| (!self.filter.allows(e), app_label(e).to_lowercase()));
            for (i, exe) in order.iter().enumerate() {
                if i > 0 {
                    ui::hline(ui);
                }
                let mut on = self.filter.allows(exe);
                ui.horizontal(|ui| {
                    ui::cell(ui, name_w, 34.0, false, |ui| {
                        if self.rename.as_deref() == Some(exe.as_str()) {
                            let id = ui.make_persistent_id(("rename", exe));
                            let r = ui.add(ui::text_edit(&mut self.rename_text, 220.0, &default_label(exe)).id(id));
                            if !ui.data(|d| d.get_temp::<bool>(id).unwrap_or(false)) {
                                r.request_focus(); // the field gets the focus once, when it opens
                                ui.data_mut(|d| d.insert_temp(id, true));
                            }
                            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if ui::primary(ui, "Сохранить").clicked() || enter {
                                acts.push(Act::Rename(exe.clone(), Some(self.rename_text.clone())));
                            }
                            if names::get(exe).is_some() && ui::secondary(ui, "Как было").clicked() {
                                acts.push(Act::Rename(exe.clone(), None));
                            }
                            if ui::link(ui, "Отмена").clicked() {
                                self.rename = None;
                            }
                            ui.label(RichText::new(exe.as_str()).font(ui::font(12.0)).color(p.weak));
                        } else {
                            let (label, file) = pickers::app_names(exe);
                            ui.label(RichText::new(label).color(p.text));
                            if let Some(f) = file {
                                ui.label(RichText::new(f).font(ui::font(12.0)).color(p.weak));
                            }
                            if ui::mini(ui, "✎", "Переименовать").clicked() {
                                let id = ui.make_persistent_id(("rename", exe));
                                ui.data_mut(|d| d.remove::<bool>(id));
                                self.rename = Some(exe.clone());
                                self.rename_text = names::get(exe).unwrap_or_default();
                            }
                        }
                    });
                    ui::cell(ui, 110.0, 34.0, false, |ui| {
                        if ui::toggle(ui, &mut on).changed() {
                            self.filter.set(exe, on);
                        }
                    });
                });
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Добавить в список:").color(p.weak));
                let known: Vec<String> = self.known_exes.iter().cloned().collect();
                if pickers::app_picker(ui, "add_app", &mut self.new_app, &self.open_exes, &known, 260.0) {
                    let e = Rule::norm(RuleKind::App, &self.new_app);
                    if !e.is_empty() && !e.contains(['\\', '/']) {
                        self.known_exes.insert(e.clone());
                        self.filter.set(&e, true);
                        self.status = format!("«{}» записывается; нажмите «Сохранить».", app_label(&e));
                    }
                    self.new_app.clear();
                }
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui::primary(ui, "Сохранить").clicked() {
                    acts.push(Act::SaveFilter);
                }
                if !running && ui::secondary(ui, "Запустить watcher").clicked() {
                    acts.push(Act::StartWatcher);
                }
            });
        });
        ui.add_space(12.0);
        ui::card(ui, |ui| {
            ui::card_head(ui, "Где лежат данные", "");
            ui.label(RichText::new(format!("Записи, конфиги и настройки: {}", paths::data_dir().display())).color(p.weak));
        });
        self.acts.extend(acts);
    }

    fn tab_configs(&mut self, ui: &mut egui::Ui) {
        let p = pal(ui);
        let mut acts = Vec::new();
        ui::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| ui::card_head(ui, "Конфиги",
                    "Конфиг — свой набор групп и правил для того же учёта времени. Окно показывает один, \
                     переключать — сверху справа."));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if ui::secondary(ui, "Импорт…").clicked() {
                        acts.push(Act::Import);
                    }
                    if ui::primary(ui, "Новый конфиг").clicked() {
                        acts.push(Act::NewConfig);
                    }
                });
            });
            for (i, c) in self.configs.iter().enumerate() {
                if i > 0 {
                    ui::hline(ui);
                }
                let rules: usize = c.groups.iter().map(|g| g.rules.len()).sum();
                let sub = format!("{} {} · {} {} · {}{}", c.groups.len(), plural(c.groups.len(), ["группа", "группы", "групп"]),
                                  rules, plural(rules, ["правило", "правила", "правил"]),
                                  if c.scope.is_empty() { "все программы".to_string() } else { format!("программ: {}", c.scope.len()) },
                                  if c.numbers.enabled { " · группы по номеру" } else { "" });
                ui.horizontal(|ui| {
                    let left_w = (ui.available_width() - 520.0).max(220.0);
                    ui.allocate_ui_with_layout(vec2(left_w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.set_max_width(left_w);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&c.name).font(sb(15.0)).color(p.text));
                            if i == self.active {
                                ui::chip(ui, "показан", p.accent, p.accent_soft);
                            }
                        });
                        if !c.note.is_empty() {
                            ui.add(egui::Label::new(RichText::new(&c.note).font(ui::font(12.5)).color(p.text)).truncate())
                                .on_hover_text(&c.note);
                        }
                        ui.label(RichText::new(sub).font(ui::font(12.0)).color(p.weak));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.confirm_delete == Some(i) {
                            if ui::secondary(ui, "Нет").clicked() {
                                self.confirm_delete = None;
                            }
                            if ui::danger(ui, "Точно удалить").clicked() {
                                acts.push(Act::Delete(i));
                            }
                        } else {
                            if self.configs.len() > 1 && ui::mini(ui, "🗑", "Удалить").clicked() {
                                self.confirm_delete = Some(i);
                            }
                            if ui::secondary(ui, "Экспорт…").clicked() {
                                acts.push(Act::Export(i));
                            }
                            if ui::secondary(ui, "Копия").clicked() {
                                acts.push(Act::Duplicate(i));
                            }
                            if ui::secondary(ui, "Изменить").clicked() {
                                acts.push(Act::EditConfig(i));
                            }
                            if i != self.active && ui::primary(ui, "Показать").clicked() {
                                acts.push(Act::Activate(i));
                            }
                        }
                    });
                });
            }
        });
        if self.draft.is_some() {
            ui.add_space(12.0);
            self.editor(ui, &mut acts);
        }
        self.acts.extend(acts);
    }

    fn editor(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        let p = pal(ui);
        let known: Vec<String> = self.known_exes.iter().cloned().collect();
        let open = self.open_exes.clone();
        let draft_only = &mut self.draft_only;
        let nb_only = &mut self.draft_nb_only;
        let check = self.draft_check.clone();
        let Some((_, d)) = &mut self.draft else { return };
        ui::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| ui::card_head(ui, &format!("Изменение: {}", d.name), "Изменения применяются после «Сохранить»."));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if ui::secondary(ui, "Отмена").clicked() {
                        acts.push(Act::DiscardDraft);
                    }
                    if ui::primary(ui, "Сохранить").clicked() {
                        acts.push(Act::SaveDraft);
                    }
                });
            });
            egui::Grid::new("cfg_head").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                ui.label(RichText::new("Название").color(p.weak));
                ui.add(ui::text_edit(&mut d.name, 360.0, ""));
                ui.end_row();
                ui.label(RichText::new("Описание").color(p.weak));
                ui.add(ui::text_edit(&mut d.note, 520.0, ""));
                ui.end_row();
                ui.label(RichText::new("Остальное время").color(p.weak))
                    .on_hover_text("Название для времени программ конфига, которому не подошло ни одно правило");
                ui.add(ui::text_edit(&mut d.fallback, 240.0, ""));
                ui.end_row();
            });

            ui.add_space(14.0);
            ui::caption(ui, "Какие программы делить по группам");
            program_choice(ui, "scope_grid", "Все записываемые", draft_only, &mut d.scope, &known);
            if *draft_only {
                ui.label(RichText::new("Остальные программы тоже видны: как «другие программы», без групп, главной программы \
                                        и номеров.")
                    .font(ui::font(12.0)).color(p.weak));
            }

            ui.add_space(14.0);
            ui::caption(ui, "Группы и правила");
            ui.label(RichText::new("Правило «Файл» точнее «В заголовке», а оно точнее «Программа». При равенстве решает группа выше \
                                    в списке.").font(ui::font(12.0)).color(p.weak));
            ui.add_space(4.0);
            let mut del_group = None;
            let mut move_group: Option<(usize, bool)> = None;
            let auto = config_group_colors(&d.groups, &standard_chart()).0;
            let n = d.groups.len();
            for (gi, g) in d.groups.iter_mut().enumerate() {
                ui::panel(ui, |ui| {
                    ui.horizontal(|ui| {
                        let mut c = auto.get(&g.name).copied().unwrap_or(GROUP_COLORS[gi % GROUP_COLORS.len()]);
                        if ui::swatch(ui, &mut c, &GROUP_COLORS).clicked() {
                            g.color = Some(rgb(c));
                        }
                        ui.add(ui::text_edit(&mut g.name, 260.0, "название группы").font(sb(14.0)));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui::mini(ui, "×", "Удалить группу").clicked() {
                                del_group = Some(gi);
                            }
                            if gi + 1 < n && ui::mini(ui, "↓", "Ниже").clicked() {
                                move_group = Some((gi, false));
                            }
                            if gi > 0 && ui::mini(ui, "↑", "Выше").clicked() {
                                move_group = Some((gi, true));
                            }
                        });
                    });
                    let mut del_rule = None;
                    for (ri, r) in g.rules.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.add_space(30.0);
                            egui::ComboBox::from_id_salt(("rk", gi, ri)).width(130.0).selected_text(r.kind.label())
                                .show_ui(ui, |ui| {
                                    for k in RuleKind::ALL {
                                        ui.selectable_value(&mut r.kind, k, k.label());
                                    }
                                });
                            match r.kind {
                                RuleKind::App => {
                                    pickers::app_picker(ui, ("rv", gi, ri), &mut r.value, &open, &known, 300.0);
                                }
                                k => {
                                    let hint = if k == RuleKind::Title { "текст в заголовке окна" } else { "имя файла" };
                                    ui.add(ui::text_edit(&mut r.value, 300.0, hint));
                                }
                            }
                            if ui::mini(ui, "×", "Удалить правило").clicked() {
                                del_rule = Some(ri);
                            }
                        });
                    }
                    if let Some(ri) = del_rule {
                        g.rules.remove(ri);
                    }
                    ui.horizontal(|ui| {
                        ui.add_space(30.0);
                        if ui::link(ui, "+ правило").clicked() {
                            g.rules.push(Rule { kind: RuleKind::App, value: String::new() });
                        }
                        if g.rules.is_empty() {
                            ui.label(RichText::new("без правил группу можно выбрать только вручную или во вкладке «Окна»")
                                .font(ui::font(12.0)).color(p.weak));
                        }
                    });
                });
                ui.add_space(6.0);
            }
            if let Some(gi) = del_group {
                d.groups.remove(gi);
            }
            if let Some((gi, up)) = move_group {
                let j = if up { gi - 1 } else { gi + 1 };
                d.groups.swap(gi, j);
            }
            if ui::secondary(ui, "+ Группа").clicked() {
                let c = GROUP_COLORS[d.groups.len() % GROUP_COLORS.len()];
                d.groups.push(Group { name: String::new(), color: Some(rgb(c)), rules: vec![Rule { kind: RuleKind::App, value: String::new() }] });
            }

            ui.add_space(16.0);
            ui::caption(ui, "Группы по номеру в названии");
            ui.horizontal(|ui| {
                ui::toggle(ui, &mut d.numbers.enabled);
                ui.label(RichText::new("Номер в имени файла или в заголовке (5–9 цифр или код вроде AB1234) — это группа")
                    .color(p.text));
            });
            if d.numbers.enabled {
                let fb = d.fallback.clone();
                let nb = &mut d.numbers;
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui::toggle(ui, &mut nb.known_only);
                    ui.label(RichText::new("Только известные номера (из источников ниже)").color(p.text));
                });
                ui.add_space(4.0);
                ui.label(RichText::new("В каких программах искать номер, главную программу и соседство").color(p.text));
                program_choice(ui, "nb_apps_grid", "Во всех программах конфига", nb_only, &mut nb.apps, &known);
                if *nb_only {
                    ui.label(RichText::new(format!("Остальные программы конфига получают группу только по правилам, \
                                                    иначе их время идёт в «{fb}».")).font(ui::font(12.0)).color(p.weak));
                }
                ui.add_space(4.0);
                egui::Grid::new("nb_grid").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                    ui.label(RichText::new("Главная программа").color(p.weak))
                        .on_hover_text("Окна других программ рядом по времени с её окном идут в группу её окна");
                    ui.horizontal(|ui| {
                        pickers::app_picker(ui, "anchor_app", &mut nb.anchor_app, &open, &known, 220.0);
                        if !nb.anchor_app.is_empty() && ui::mini(ui, "×", "Без главной программы").clicked() {
                            nb.anchor_app.clear();
                        }
                        ui.label(RichText::new("±").color(p.weak));
                        ui.add(egui::DragValue::new(&mut nb.anchor_min).range(0..=240).suffix(" мин"));
                    });
                    ui.end_row();
                    ui.label(RichText::new("По соседству").color(p.weak))
                        .on_hover_text("Окно без номера идёт в группу предыдущего окна, если прошло не больше");
                    ui.add(egui::DragValue::new(&mut nb.carry_min).range(0..=240).suffix(" мин"));
                    ui.end_row();
                });
                ui.add_space(6.0);
                ui.label(RichText::new("Источники номеров").font(sb(13.5)).color(p.text));
                ui.label(RichText::new("Папка: каждая подпапка — группа, номера в её имени — номера группы. JSON: список, где \
                                        «Список» — путь к записям (* — любой ключ), «Номер» — поле с названием группы, \
                                        «Другие номера» — поля через запятую, «Метка» — поле или *, «Приоритет» — поле=значение.")
                    .font(ui::font(12.0)).color(p.weak));
                let mut del = None;
                for (si, s) in nb.sources.iter_mut().enumerate() {
                    ui::panel(ui, |ui| {
                        match s {
                            Source::Folder(path) => {
                                ui.horizontal(|ui| {
                                    ui::chip(ui, "Папка", p.text, p.card);
                                    ui.add(ui::text_edit(path, 460.0, ""));
                                    if ui::secondary(ui, "Обзор…").clicked() {
                                        acts.push(Act::PickSource(si));
                                    }
                                    if ui::mini(ui, "×", "Убрать источник").clicked() {
                                        del = Some(si);
                                    }
                                });
                            }
                            Source::Json(j) => {
                                ui.horizontal(|ui| {
                                    ui::chip(ui, "JSON", p.text, p.card);
                                    ui.add(ui::text_edit(&mut j.path, 460.0, ""));
                                    if ui::secondary(ui, "Обзор…").clicked() {
                                        acts.push(Act::PickSource(si));
                                    }
                                    if ui::mini(ui, "×", "Убрать источник").clicked() {
                                        del = Some(si);
                                    }
                                });
                                if j.aliases.is_empty() {
                                    j.aliases.push(String::new());
                                }
                                let field = |ui: &mut egui::Ui, label: &str, v: &mut String, w: f32, hint: &str| {
                                    ui::cell(ui, 110.0, 28.0, false, |ui| ui.label(RichText::new(label).color(p.weak)));
                                    ui.add(ui::text_edit(v, w, hint));
                                };
                                ui.horizontal(|ui| {
                                    field(ui, "Список", &mut j.items, 220.0, "items.*.list");
                                    ui.add_space(12.0);
                                    field(ui, "Номер", &mut j.id, 160.0, "id");
                                });
                                ui.horizontal(|ui| {
                                    field(ui, "Другие номера", &mut j.aliases[0], 220.0, "ids, code");
                                    ui.add_space(12.0);
                                    field(ui, "Метка", &mut j.tag, 160.0, "* или поле");
                                });
                                ui.horizontal(|ui| {
                                    field(ui, "Приоритет", &mut j.prefer_field, 220.0, "status=active");
                                });
                            }
                        }
                    });
                    ui.add_space(4.0);
                }
                if let Some(si) = del {
                    nb.sources.remove(si);
                }
                ui.horizontal(|ui| {
                    if ui::secondary(ui, "+ Папка").clicked() {
                        nb.sources.push(Source::Folder(String::new()));
                    }
                    if ui::secondary(ui, "+ JSON-файл").clicked() {
                        nb.sources.push(Source::Json(JsonSource { aliases: vec![String::new()], ..JsonSource::default() }));
                    }
                    if ui::secondary(ui, "Проверить источники").clicked() {
                        acts.push(Act::CheckSources);
                    }
                });
                if !check.is_empty() {
                    ui.label(RichText::new(&check).font(ui::font(12.5)).color(p.accent));
                }
            }
        });
    }

    /// «18.11 чт 09:00–10:30, все программы → 100200300»
    fn fix_text(&self, f: &Fix) -> String {
        let d = time::local_date(f.s);
        let end = if time::local_date(f.e - 1) == d && f.e == time::local_midnight(d.add_days(1)) { "24:00".to_string() }
                  else { hhmm(f.e) };
        let what = if f.exe.is_empty() { "все программы".to_string() } else { app_label(&f.exe) };
        let to = if f.drops() { "не учитывается".to_string() } else { format!("→ {}", f.group) };
        format!("{} {}–{end}, {what} {to}", day_name(d), hhmm(f.s))
    }

    /// The span of the form: (start, end) in ms, or what is wrong.
    fn fix_span(&self) -> Result<(i64, i64), &'static str> {
        let d = self.fix_day;
        let at = |t: &str| parse_hm(t).map(|(h, m)| if h == 24 { time::local_midnight(d.add_days(1)) }
                                                    else { time::local_ms(d, h, m, 0) });
        match (at(&self.fix_from), at(&self.fix_to)) {
            (Some(s), Some(e)) if e > s => Ok((s, e)),
            (Some(_), Some(_)) => Err("Конец промежутка должен быть позже начала."),
            _ => Err("Введите начало и конец, например 09:00 и 10:30."),
        }
    }

    fn tab_settings(&mut self, ui: &mut egui::Ui) {
        let p = pal(ui);
        let mut v = self.view;
        let dark = self.dark;
        ui::card(ui, |ui| {
            ui::card_head(ui, "Режим", "");
            ui::setting_row(ui, "Расширенный режим",
                            "Все вкладки и настройки: окна, программы, конфиги, детали, график по часам, выбор конфига. \
                             Выключено — только главное.", |ui| {
                ui::toggle(ui, &mut v.advanced);
            });
        });
        ui.add_space(12.0);
        ui::card(ui, |ui| {
            ui::card_head(ui, "Вид", "Меняется сразу, здесь и в окне таймера.");
            ui::setting_row(ui, "Тема", "«Как в Windows» следует за светлой или тёмной темой системы.", |ui| {
                let labels = Theme::ALL.map(|t| t.label());
                if let Some(i) = ui::segmented(ui, &labels, Theme::ALL.iter().position(|t| *t == v.theme)) {
                    v.theme = Theme::ALL[i];
                }
            });
            ui::hline(ui);
            ui::setting_row(ui, "Акцент", v.accent.label(), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for a in Accent::ALL.iter().rev() {
                    if ui::color_choice(ui, ui::accent_color(*a, dark), v.accent == *a, a.label()).clicked() {
                        v.accent = *a;
                    }
                }
            });
            ui::hline(ui);
            ui::setting_row(ui, "Размер текста", "Крупнее текст и кнопки: для слабого зрения или большого экрана вдали.", |ui| {
                let labels: Vec<String> = prefs::TEXT_SIZES.iter().map(|t| format!("{t} %")).collect();
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                if let Some(i) = ui::segmented(ui, &refs, prefs::TEXT_SIZES.iter().position(|t| *t == v.text)) {
                    v.text = prefs::TEXT_SIZES[i];
                }
            });
            ui::hline(ui);
            ui::setting_row(ui, "Высокий контраст", "Чёрный или белый фон, яркий текст и чёткие рамки.", |ui| {
                ui::toggle(ui, &mut v.contrast);
            });
            ui::hline(ui);
            ui::setting_row(ui, "Без анимации", "Переключатели и панели меняются сразу, без движения.", |ui| {
                ui::toggle(ui, &mut v.still);
            });
        });
        ui.add_space(12.0);
        ui::card(ui, |ui| {
            ui::card_head(ui, "Цвета графиков", "Цвет никогда не единственный признак: каждая программа и группа подписана в \
                                                 легенде и в подсказке при наведении.");
            let sub = match v.colors {
                Colors::Standard => "Яркие цвета; у AutoCAD, Excel и ещё нескольких программ свой цвет.",
                Colors::Safe => "Набор Окабе — Ито: различим при красно-зелёном и сине-жёлтом дальтонизме. Цвета групп \
                                 из конфигов не используются.",
                Colors::Mono => "Оттенки акцента: различаются светлотой, подходят и без цветового зрения.",
            };
            ui::setting_row(ui, "Набор цветов", sub, |ui| {
                let labels = Colors::ALL.map(|c| c.label());
                if let Some(i) = ui::segmented(ui, &labels, Colors::ALL.iter().position(|c| *c == v.colors)) {
                    v.colors = Colors::ALL[i];
                }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (i, c) in ui::chart(dark).names.iter().take(8).enumerate() {
                    ui::dot(ui, *c);
                    ui.label(RichText::new(format!("Группа {}", i + 1)).font(ui::font(12.0)).color(p.weak));
                    ui.add_space(8.0);
                }
            });
        });
        ui.add_space(12.0);
        ui::card(ui, |ui| {
            ui::card_head(ui, "Списки программ", "");
            ui::setting_row(ui, "Редкие программы",
                            "Программа, у которой за период меньше этого времени на каждый день с записями, идёт в одну \
                             строку «Редкие программы». За неделю с пятью днями записей при 10 мин — меньше 50 мин. \
                             0 — показывать все.", |ui| {
                ui.add(egui::DragValue::new(&mut v.rare_min).range(0..=240).suffix(" мин в день"));
            });
        });
        ui.add_space(12.0);
        let mut acts = Vec::new();
        ui::card(ui, |ui| {
            ui::card_head(ui, "Обновления", &format!("Установлена версия {}. Новые версии берутся из релизов GitHub ({}).",
                                                     env!("CARGO_PKG_VERSION"), watchy_core::update::REPO));
            let sub = match v.updates {
                prefs::Updates::Auto => "Новая версия скачивается и ставится сама; окно попросит перезапуск.",
                prefs::Updates::Ask => "Новая версия показывается внизу окна с кнопкой «Обновить».",
                prefs::Updates::Off => "Watchy не обращается к GitHub.",
            };
            ui::setting_row(ui, "Новые версии", sub, |ui| {
                let labels = prefs::Updates::ALL.map(|u| u.label());
                if let Some(i) = ui::segmented(ui, &labels, prefs::Updates::ALL.iter().position(|u| *u == v.updates)) {
                    v.updates = prefs::Updates::ALL[i];
                }
            });
            ui.add_space(6.0);
            let ph = self.updater.phase();
            ui.horizontal(|ui| {
                let busy = matches!(ph, update::Phase::Checking | update::Phase::Installing(_));
                if ui.add_enabled(!busy, egui::Button::new("Проверить сейчас")).on_disabled_hover_text("Проверка уже идёт")
                    .clicked() {
                    acts.push(Act::UpdateCheck);
                }
                let (text, c) = match &ph {
                    update::Phase::Idle => ("Ещё не проверялось.".to_string(), p.faint),
                    update::Phase::Checking => ("Проверяю…".to_string(), p.faint),
                    update::Phase::UpToDate(t) => (format!("Установлена последняя версия (проверено {}).", when(*t)), p.weak),
                    update::Phase::Found(r) => (format!("Есть версия {}.", r.tag.trim_start_matches('v')), p.accent),
                    update::Phase::Installing(t) => (format!("Ставлю {}…", t.trim_start_matches('v')), p.faint),
                    update::Phase::Installed(t, w) => (format!("Установлена {}: {w}.", t.trim_start_matches('v')), p.ok),
                    update::Phase::Failed(e) => (e.clone(), p.bad),
                };
                ui.label(RichText::new(text).font(ui::font(12.5)).color(c));
            });
            if let update::Phase::Found(r) = &ph {
                if !r.notes.trim().is_empty() {
                    ui.add_space(4.0);
                    let notes: String = r.notes.lines().take(12).collect::<Vec<_>>().join("\n");
                    ui.label(RichText::new(notes).font(ui::font(12.5)).color(p.weak));
                }
                if ui::primary(ui, "Обновить").clicked() {
                    acts.push(Act::UpdateInstall(r.clone()));
                }
            }
            if let Err(e) = update::install_dir() {
                ui.label(RichText::new(format!("Обновление не работает здесь: {e}.")).font(ui::font(12.0)).color(p.faint));
            }
        });
        self.acts.extend(acts);
        ui.add_space(12.0);
        ui::card(ui, |ui| {
            ui::card_head(ui, "Где лежат данные", "");
            ui.label(RichText::new(format!("Записи, конфиги и настройки: {}", paths::data_dir().display()))
                .font(ui::font(12.5)).color(p.weak));
        });
        if v != self.view {
            ui::apply(ui.ctx(), &v);
            let mode = v.advanced != self.view.advanced;
            self.view = v;
            self.status = match v.save() {
                Ok(()) if mode && v.advanced => "Включён расширенный режим: все вкладки и настройки.".into(),
                Ok(()) if mode => "Включён простой режим: только главные вкладки.".into(),
                Ok(()) => "Настройки вида сохранены.".into(),
                Err(e) => format!("Настройки не сохранены: {e}"),
            };
            if let Some(r) = self.report.take() {
                self.recolor(&r);
                self.report = Some(r);
            }
        }
    }

    fn tab_fixes(&mut self, ui: &mut egui::Ui) {
        let p = pal(ui);
        let d = self.fix_day;
        if self.fix_report.as_ref().map(|x| x.0) != Some(d) {
            let recs = watchy_core::logfmt::read_range(&paths::log_dir(), d, d);
            let cfg = self.cfg().clone();
            let r = attr::build(&recs, &cfg, &self.idx, &self.current, &focus::intervals(&self.focus), &self.fixes, d, d);
            self.fix_report = Some((d, r));
        }
        let segs: Vec<attr::Seg> = self.fix_report.as_ref().map(|x| x.1.segs.clone()).unwrap_or_default();
        let few = self.cfg().groups.len();
        let today = time::today();
        let mut acts = Vec::new();
        ui::card(ui, |ui| {
            ui::card_head(ui, "Новая правка", "Время за промежуток идёт в другую группу или не учитывается совсем. Записи \
                                               watcher не меняются: правку можно отменить ниже.");
            ui.horizontal(|ui| {
                ui.label(RichText::new("День").color(p.weak));
                if let Some(x) = pickers::date_field(ui, "fix_day", &mut self.fix_day_s, self.fix_day,
                                                     (first_log_date().min(today), today)) {
                    self.fix_day = x;
                }
                ui.add_space(10.0);
                ui.label(RichText::new("с").color(p.weak));
                ui.add(ui::text_edit(&mut self.fix_from, 60.0, "чч:мм"));
                ui.label(RichText::new("по").color(p.weak));
                ui.add(ui::text_edit(&mut self.fix_to, 60.0, "чч:мм"));
                ui.add_space(10.0);
                ui.label(RichText::new("Программа").color(p.weak));
                let mut exes: Vec<(String, String)> = segs.iter().map(|g| (g.exe.clone(), g.app.clone())).collect();
                exes.sort_by_key(|x| x.1.to_lowercase());
                exes.dedup();
                let shown = if self.fix_exe.is_empty() { "Все программы".to_string() } else { app_label(&self.fix_exe) };
                egui::ComboBox::from_id_salt("fix_exe").width(170.0).selected_text(shown).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.fix_exe, String::new(), "Все программы");
                    for (exe, app) in &exes {
                        ui.selectable_value(&mut self.fix_exe, exe.clone(), app.as_str());
                    }
                });
            });
            ui.add_space(8.0);
            if let Some(i) = ui::segmented(ui, &["Отнести к группе", "Не учитывать"], Some(self.fix_drop as usize)) {
                self.fix_drop = i == 1;
            }
            ui.add_space(6.0);
            if !self.fix_drop {
                if let Some(g) = ui::group_picker(ui, "fix_group", &mut self.fix_group, &self.picks, 320.0, few) {
                    self.fix_group = g;
                }
            }
            ui.add_space(6.0);
            let span = self.fix_span();
            match &span {
                Ok((s, e)) => {
                    let ms: i64 = segs.iter().filter(|g| self.fix_exe.is_empty() || g.exe == self.fix_exe)
                        .map(|g| (g.e.min(*e) - g.s.max(*s)).max(0)).sum();
                    ui.label(RichText::new(format!("Сейчас в этом промежутке учтено {}.", hm0(ms))).font(ui::font(12.5))
                        .color(p.weak));
                }
                Err(t) => {
                    ui.label(RichText::new(*t).font(ui::font(12.5)).color(p.faint));
                }
            }
            ui.add_space(4.0);
            if ui::primary(ui, "Сохранить правку").clicked() {
                let group = self.canon(&self.fix_group);
                match span {
                    Err(t) => self.status = format!("Правка не сохранена: {t}"),
                    Ok(_) if !self.fix_drop && group.is_empty() => {
                        self.status = "Правка не сохранена: выберите группу или «Не учитывать».".into();
                    }
                    Ok((s, e)) => acts.push(Act::AddFix(Fix {
                        s, e, exe: self.fix_exe.clone(), group: if self.fix_drop { String::new() } else { group },
                        made: time::now_ms(), cfg: self.cfg().id.clone(),
                    })),
                }
            }
        });
        ui.add_space(12.0);
        ui::card(ui, |ui| {
            ui::card_head(ui, &format!("Учтено за {}", day_name(d)),
                          "Как время считается сейчас, с правками. «Выбрать» подставляет промежуток и программу в форму.");
            // neighbouring pieces of the same program, window and group are joined
            let mut rows: Vec<attr::Seg> = Vec::new();
            for g in &segs {
                if let Some(l) = rows.last_mut() {
                    if g.s - l.e <= 60_000 && l.exe == g.exe && l.file == g.file && l.group == g.group && l.how == g.how {
                        l.e = g.e;
                        continue;
                    }
                }
                rows.push(g.clone());
            }
            if rows.is_empty() {
                ui.label(RichText::new("В этот день записей нет.").color(p.faint));
                return;
            }
            let fb = self.cfg().fallback.clone();
            egui::Grid::new("fix_rows").striped(true).spacing([18.0, 6.0]).show(ui, |ui| {
                for h in ["Время", "Программа", "Окно", "Группа", ""] {
                    ui::caption(ui, h);
                }
                ui.end_row();
                for g in rows.iter().filter(|g| g.e - g.s >= 30_000).take(300) {
                    ui.label(RichText::new(format!("{}–{} · {}", hhmm(g.s), hhmm(g.e), hm0(g.e - g.s))).color(p.text));
                    ui.label(RichText::new(&g.app).color(p.text));
                    let file = if g.file.chars().count() > 40 { format!("{}…", g.file.chars().take(39).collect::<String>()) }
                               else { g.file.clone() };
                    ui.label(RichText::new(file).font(ui::font(12.5)).color(p.weak)).on_hover_text(&g.file);
                    ui.horizontal(|ui| {
                        if g.how == How::Off {
                            ui.label(RichText::new(OFF_NAME).color(p.faint));
                        } else if g.group == fb {
                            ui.label(RichText::new(&fb).color(p.weak));
                        } else {
                            let (fg, bg) = if g.how == How::Fix { (p.accent, p.accent_soft) } else { (p.text, p.track) };
                            ui::chip(ui, &g.group, fg, bg);
                        }
                        let how = how_short(g.how);
                        if !how.is_empty() {
                            ui.label(RichText::new(how).font(ui::font(12.0)).color(p.faint));
                        }
                    });
                    if ui::secondary(ui, "Выбрать").clicked() {
                        self.fix_from = hhmm(g.s);
                        self.fix_to = if g.e >= time::local_midnight(d.add_days(1)) { "24:00".into() } else { hhmm(g.e) };
                        self.fix_exe = g.exe.clone();
                    }
                    ui.end_row();
                }
            });
        });
        ui.add_space(12.0);
        ui::card(ui, |ui| {
            ui::card_head(ui, "Сделанные правки", "Новые сверху. Где промежутки пересекаются, главнее позже сделанная.");
            if self.fixes.is_empty() {
                ui.label(RichText::new("Правок пока нет.").color(p.faint));
                return;
            }
            let names: BTreeMap<&str, &str> = self.configs.iter().map(|c| (c.id.as_str(), c.name.as_str())).collect();
            for (i, f) in self.fixes.iter().enumerate().rev() {
                if i + 1 < self.fixes.len() {
                    ui::hline(ui);
                }
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(RichText::new(self.fix_text(f)).color(if f.drops() { p.bad } else { p.text }));
                        let other = if f.cfg != self.cfg().id && !f.group.is_empty() {
                            format!(" · сделана в конфиге «{}»", names.get(f.cfg.as_str()).copied().unwrap_or("удалён"))
                        } else { String::new() };
                        ui.label(RichText::new(format!("сделана {}{other}", when(f.made))).font(ui::font(12.0)).color(p.faint));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui::secondary(ui, "Отменить").clicked() {
                            acts.push(Act::RemoveFix(i));
                        }
                    });
                });
            }
        });
        self.acts.extend(acts);
    }

    fn tab_focus(&mut self, ui: &mut egui::Ui) {
        let p = pal(ui);
        let st = focus::Settings::load();
        let today = time::today();
        let (hist, now) = focus::goals(&self.focus, &st, today);
        let (lo, hi) = match self.day { Some(d) => (d, d), None => (self.from, self.to) };
        let list: Vec<&Session> = self.focus.iter().filter(|x| (lo..=hi).contains(&x.day())).rev().collect();
        let full = list.iter().filter(|x| x.full()).count();
        let work: i64 = list.iter().map(|x| x.work_ms).sum();
        ui.columns(4, |c| {
            ui::tile(&mut c[0], "Сегодня", &format!("{} из {}", now.done, now.goal), "полных сессий, цель дня", p.accent);
            ui::tile(&mut c[1], "Сессий", &list.len().to_string(), &format!("полных: {full}"), p.ok);
            ui::tile(&mut c[2], "Время в сессиях", &hm0(work), "без пауз", p.warn);
            let sub = if st.step_days == 0 { "цель не меняется".to_string() }
                      else { format!("цель +1 после {} дн. подряд", st.step_days) };
            ui::tile(&mut c[3], "Дней с целью подряд", &now.met_in_row.to_string(), &sub, OFF_COLOR);
        });
        ui.add_space(12.0);
        let one_day = lo == hi;
        let mut open = false;
        let mut acts = Vec::new();
        let (mut edit, mut delete) = (self.sess_edit.clone(), self.sess_delete);
        ui::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_max_width((ui.available_width() - 190.0).max(200.0));
                    ui::card_head(ui, &self.for_day("Сессии таймера"),
                                  "Сессия с площадкой или группой забирает время окон без своей группы (браузер, почта…). \
                                   «Изменить» исправляет группу и пометку, «Удалить» убирает сессию, записанную по ошибке.");
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    open = ui::primary(ui, "◔ Открыть таймер").clicked();
                });
            });
            if list.is_empty() {
                ui.label(RichText::new("За этот период сессий нет.").color(p.weak));
                return;
            }
            let segs = self.report.as_ref().map(|r| r.segs.as_slice()).unwrap_or(&[]);
            let few = self.configs.get(self.active).map(|c| c.groups.len()).unwrap_or(0);
            let (picks, edit, delete) = (&self.picks, &mut edit, &mut delete);
            egui::Grid::new("focus_grid").striped(true).spacing([18.0, 8.0]).show(ui, |ui| {
                for h in ["Когда", "Работа", "Площадка / группа", "Пометка", "Программы в это время", ""] {
                    ui::caption(ui, h);
                }
                ui.end_row();
                for x in &list {
                    let when = format!("{}{}–{}", if one_day { String::new() } else { format!("{} ", dm(x.day())) },
                                       &time::clock(x.s)[..5], &time::clock(x.e)[..5]);
                    ui.label(RichText::new(when).color(p.text));
                    let (mark, hint) = if x.full() { ("✓", "полная сессия: идёт в цель") }
                                       else { ("◔", "остановлена раньше: в цель не идёт") };
                    ui.label(RichText::new(format!("{mark} {}", hm0(x.work_ms))).font(sb(14.0)).color(p.text)).on_hover_text(hint);
                    if let Some((s0, g, n)) = edit.as_mut().filter(|e| e.0 == x.s) {
                        let s0 = *s0;
                        if let Some(v) = ui::group_picker(ui, &format!("sess_group_{s0}"), g, picks, 200.0, few) {
                            *g = v;
                        }
                        ui.add(ui::text_edit(n, 220.0, "пометка"));
                        ui.label("");
                        ui.horizontal(|ui| {
                            if ui::primary(ui, "Сохранить").clicked() {
                                acts.push(Act::EditSession(s0, g.clone(), n.clone()));
                            }
                            if ui::secondary(ui, "Отмена").clicked() {
                                acts.push(Act::SessCancel);
                            }
                        });
                        ui.end_row();
                        continue;
                    }
                    if x.group.is_empty() {
                        ui.label(RichText::new("—").color(p.weak));
                    } else {
                        ui::chip(ui, &x.group, p.accent, p.accent_soft);
                    }
                    let note = if x.note.chars().count() > 48 { format!("{}…", x.note.chars().take(47).collect::<String>()) }
                               else if x.note.is_empty() { "—".to_string() } else { x.note.clone() };
                    ui.label(RichText::new(note).color(p.text)).on_hover_text(&x.note);
                    let mut apps: BTreeMap<&str, i64> = BTreeMap::new();
                    for sg in segs.iter().filter(|sg| sg.e > x.s && sg.s < x.e) {
                        *apps.entry(sg.app.as_str()).or_insert(0) += sg.e.min(x.e) - sg.s.max(x.s);
                    }
                    let mut apps: Vec<(&str, i64)> = apps.into_iter().filter(|a| a.1 >= 30_000).collect();
                    apps.sort_by_key(|a| -a.1);
                    let text = apps.iter().take(3).map(|(a, ms)| format!("{a} {}", hm0(*ms))).collect::<Vec<_>>().join(" · ");
                    ui.label(RichText::new(if text.is_empty() { "—".to_string() } else { text }).font(ui::font(12.5)).color(p.weak));
                    ui.horizontal(|ui| {
                        if *delete == Some(x.s) {
                            ui.label(RichText::new("Удалить сессию?").color(p.bad));
                            if ui::danger(ui, "Да, удалить").clicked() {
                                acts.push(Act::DeleteSession(x.s));
                            }
                            if ui::secondary(ui, "Отмена").clicked() {
                                *delete = None;
                            }
                        } else {
                            if ui::secondary(ui, "Изменить").clicked() {
                                *edit = Some((x.s, x.group.clone(), x.note.clone()));
                                *delete = None;
                            }
                            if ui::ghost(ui, "🗑", "Удалить сессию: время перестанет идти в её группу и в цель дня").clicked() {
                                *delete = Some(x.s);
                                *edit = None;
                            }
                        }
                    });
                    ui.end_row();
                }
            });
        });
        (self.sess_edit, self.sess_delete) = (edit, delete);
        if open {
            acts.push(Act::OpenTimer);
        }
        self.acts.extend(acts);
        if !hist.is_empty() {
            ui.add_space(12.0);
            ui::card(ui, |ui| {
                ui::card_head(ui, "Цель по дням", "Последние дни с сессиями: полные сессии и цель того дня.");
                egui::Grid::new("goal_grid").striped(true).spacing([28.0, 6.0]).show(ui, |ui| {
                    for g in hist.iter().rev().take(14) {
                        ui.label(RichText::new(format!("{} {}", dm(g.day), WD[g.day.weekday() as usize])).color(p.text));
                        ui.label(RichText::new(format!("{} из {}", g.done, g.goal)).font(sb(14.0)).color(p.text));
                        let (t, c) = if g.done >= g.goal { ("✓ цель выполнена", p.ok) } else { ("не выполнена", p.weak) };
                        ui.label(RichText::new(t).color(c));
                        ui.end_row();
                    }
                });
            });
        }
    }

    fn tab_details(&mut self, ui: &mut egui::Ui) {
        let p = pal(ui);
        let cfg = self.cfg();
        let nb = &cfg.numbers;
        let names = [(How::Fix, "правка (исправлено вручную)".to_string()),
                     (How::Manual, "текущая группа (выбрана вручную)".to_string()),
                     (How::Focus, "сессия таймера (окна без своей группы)".to_string()),
                     (How::FileRule, "правило «Файл»".to_string()),
                     (How::TitleRule, "правило «В заголовке»".to_string()),
                     (How::AppRule, "правило «Программа»".to_string()),
                     (How::Anchor, format!("по главной программе ({}, ±{} мин)", app_label(&nb.anchor_app), nb.anchor_min)),
                     (How::Number, "по номеру в названии".to_string()),
                     (How::Carry, format!("по соседству (≤ {} мин после окна с группой)", nb.carry_min)),
                     (How::None, format!("{} (ни одно правило не подошло)", cfg.fallback)),
                     (How::Off, format!("{OFF_NAME} (конфиг не делит их по группам)"))];
        ui::card(ui, |ui| {
            ui::card_head(ui, &self.for_day("Как разделено время"), "Правила по порядку: первое подходящее решает.");
            egui::Grid::new("how_grid").striped(true).spacing([28.0, 8.0]).show(ui, |ui| {
                for (h, name) in &names {
                    let v: i64 = self.totals().filter(|(k, _)| k.3 == *h).map(|(_, v)| *v).sum();
                    if v > 0 {
                        ui.label(RichText::new(name).color(p.text));
                        ui.label(RichText::new(hm(v)).font(sb(14.0)));
                        ui.end_row();
                    }
                }
            });
        });
        let mut other: BTreeMap<(String, String, String), i64> = BTreeMap::new();
        for ((_, g, app, how, own), v) in self.totals() {
            if matches!(how, How::Anchor | How::Manual) && !own.is_empty() && own != g {
                *other.entry((g.clone(), own.clone(), app.clone())).or_insert(0) += v;
            }
        }
        if !other.is_empty() {
            ui.add_space(12.0);
            ui::card(ui, |ui| {
                ui::card_head(ui, "Окна другой группы, отнесённые к текущей или главной",
                              "Например, открыт файл другого проекта для сравнения.");
                egui::Grid::new("other_grid").striped(true).spacing([28.0, 8.0]).show(ui, |ui| {
                    for h in ["Отнесено к", "Своя группа окна", "Программа", "Время"] {
                        ui::caption(ui, h);
                    }
                    ui.end_row();
                    let mut rows: Vec<_> = other.into_iter().collect();
                    rows.sort_by_key(|x| -x.1);
                    for ((g, own, app), v) in rows {
                        ui.label(g);
                        ui.label(own);
                        ui.label(app);
                        ui.label(hm(v));
                        ui.end_row();
                    }
                });
            });
        }
        let mut nos: BTreeMap<(String, String), i64> = BTreeMap::new();
        for s in self.segs().filter(|s| s.how == How::None) {
            *nos.entry((s.app.clone(), s.title.clone())).or_insert(0) += s.e - s.s;
        }
        if !nos.is_empty() {
            ui.add_space(12.0);
            ui::card(ui, |ui| {
                ui::card_head(ui, &format!("{}: заголовки окон", cfg.fallback), "Группу можно выбрать во вкладке «Окна».");
                let mut rows: Vec<_> = nos.into_iter().collect();
                rows.sort_by_key(|x| -x.1);
                egui::Grid::new("nos_grid").striped(true).spacing([28.0, 8.0]).show(ui, |ui| {
                    for ((app, title), v) in rows.into_iter().take(20) {
                        ui.label(RichText::new(app).color(p.weak));
                        ui.label(if title.is_empty() { "(пусто)".to_string() } else { title });
                        ui.label(hm(v));
                        ui.end_row();
                    }
                });
            });
        }
        if nb.enabled && !self.idx.warnings.is_empty() {
            ui.add_space(12.0);
            ui::card(ui, |ui| {
                ui::card_head(ui, "Замечания по источникам номеров", "");
                for w in self.idx.warnings.iter().take(20) {
                    ui.label(RichText::new(w).font(ui::font(12.5)).color(p.weak));
                }
            });
        }
    }

    fn export_csv(&self) -> String {
        let Some(r) = &self.report else { return "Нет данных.".into() };
        let name = if self.from == self.to { format!("watchy_{}.csv", self.from) }
                   else { format!("watchy_{}_{}.csv", self.from, self.to) };
        let Some(path) = win32::save_file("Сохранить CSV", &[("CSV", "*.csv")], &name, "csv") else { return String::new() };
        let mut s = String::from("\u{feff}date;group;tag;program;rule;own_group;seconds;hours\r\n");
        for ((d, g, app, how, own), v) in &r.totals {
            s.push_str(&format!("{d};{g};{};{app};{};{own};{};{}\r\n", self.gtag(g), how.key(), (v + 500) / 1000,
                                format!("{:.2}", *v as f64 / 3.6e6).replace('.', ",")));
        }
        match std::fs::write(&path, s) {
            Ok(()) => format!("CSV: {path}"),
            Err(e) => format!("CSV не записан: {e}"),
        }
    }
}

impl eframe::App for View {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if matches!(self.tab, Tab::Configs | Tab::Programs) && self.open_at.elapsed() > Duration::from_secs(3) {
            self.open_exes = win32::window_exes();
            self.known_exes.extend(self.open_exes.iter().cloned());
            self.open_at = Instant::now();
        }
        // auto refresh every 30 s; after midnight a preset («Сегодня», «Неделя», «Всё время» …) moves with the date
        if self.built.elapsed() > Duration::from_secs(REFRESH_S) {
            match self.preset.map(|i| (i, preset_range(i))).filter(|(_, r)| *r != (self.from, self.to)) {
                Some((i, (a, b))) => {
                    self.set_period(a, b);
                    self.preset = Some(i);
                }
                None if self.to >= time::today() => self.rebuild(),
                None => self.built = Instant::now(),
            }
        }
        ui.ctx().request_repaint_after(Duration::from_secs(REFRESH_S));
        self.updater.tick(self.view.updates, self.started);
        let ph = self.updater.phase();
        if ph != self.upd_seen {
            match &ph {
                update::Phase::Failed(e) if self.upd_manual || !e.starts_with("Обновления не проверены") => {
                    self.status = e.clone();
                }
                update::Phase::Installed(t, w) => {
                    self.status = format!("Watchy {} установлен ({w}). «Перезапустить» внизу открывает новое окно.",
                                          t.trim_start_matches('v'));
                }
                update::Phase::UpToDate(_) if self.upd_manual => {
                    self.status = format!("Установлена последняя версия {}.", env!("CARGO_PKG_VERSION"));
                }
                _ => {}
            }
            if !matches!(ph, update::Phase::Checking) {
                self.upd_manual = false;
            }
            self.upd_seen = ph.clone();
        }
        if matches!(ph, update::Phase::Checking | update::Phase::Installing(_)) {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
        if self.close_now {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.sel.is_some() { self.clear_sel() } else { self.day = None }
        }
        let p = pal(ui);
        let dark = ui.visuals().dark_mode;
        if dark != self.dark {
            self.dark = dark;
            if let Some(r) = self.report.take() {
                self.recolor(&r);
                self.report = Some(r);
            }
        }
        if !self.visible(self.tab) {
            self.tab = Tab::Overview;
        }
        egui::Panel::top("nav").show_separator_line(false)
            .frame(egui::Frame::new().fill(p.side).inner_margin(Margin { left: 16, right: 0, top: 0, bottom: 0 }))
            .show(ui, |ui| self.nav(ui));
        egui::Panel::bottom("status").show_separator_line(false)
            .frame(egui::Frame::new().fill(p.side).inner_margin(Margin { left: 16, right: 16, top: 0, bottom: 0 }))
            .show(ui, |ui| self.status_bar(ui));
        if self.timed() {
            // the rail of the design code is 348 px; narrower with large text or a small window
            let rail = if ui.ctx().content_rect().width() < 1150.0 { 280.0 } else { 348.0 };
            egui::Panel::right("rail").resizable(false).exact_size(rail).show_separator_line(false)
                .frame(egui::Frame::new().fill(p.bg).inner_margin(Margin { left: 0, right: 16, top: 0, bottom: 0 }))
                .show(ui, |ui| self.rail(ui));
            egui::Panel::top("head").show_separator_line(false)
                .frame(egui::Frame::new().fill(p.bg).inner_margin(Margin { left: 16, right: 8, top: 0, bottom: 0 }))
                .show(ui, |ui| self.header(ui));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.bg).inner_margin(Margin { left: 16, right: 8, top: 0, bottom: 0 }))
            .show(ui, |ui| {
                let mut area = egui::ScrollArea::vertical().auto_shrink(false);
                if let Some(y) = self.scroll_once.take() {
                    area = area.vertical_scroll_offset(y); // visual checks only (WATCHY_SCROLL)
                }
                area.show(ui, |ui| {
                    ui.set_max_width(ui.available_width() - 8.0);
                    if !self.timed() {
                        ui.add_space(12.0);
                    }
                    match self.tab {
                        Tab::Overview => self.tab_overview(ui),
                        Tab::Groups => self.tab_groups(ui),
                        Tab::Days => self.tab_days(ui),
                        Tab::Windows => self.tab_windows(ui),
                        Tab::Programs => self.tab_programs(ui),
                        Tab::Configs => self.tab_configs(ui),
                        Tab::Details => self.tab_details(ui),
                        Tab::Focus => self.tab_focus(ui),
                        Tab::Fixes => self.tab_fixes(ui),
                        Tab::Settings => self.tab_settings(ui),
                    }
                    ui.add_space(24.0);
                });
            });
        self.apply();
        chrome::resize_edges(ui.ctx());
        self.dwm.sync("Watchy", ui::mix(p.text, p.bg, 0.15));
    }
}

fn icon() -> egui::IconData {
    egui::IconData { rgba: include_bytes!("../../assets/icon_64.rgba").to_vec(), width: 64, height: 64 }
}

fn main() -> eframe::Result {
    if std::env::args().any(|a| a == "--timer") {
        return timer::run();
    }
    update::clean_old();
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 820.0]).with_min_inner_size([1040.0, 640.0])
            .with_title("Watchy").with_icon(icon())
            .with_decorations(false), // own title bar (`chrome`): the nav row with the window buttons
        ..Default::default()
    };
    eframe::run_native("watchy", opts, Box::new(|cc| {
        ui::setup(&cc.egui_ctx);
        if std::env::var("WATCHY_THEME").as_deref() == Ok("dark") {
            cc.egui_ctx.set_theme(egui::Theme::Dark); // visual checks only
        }
        Ok(Box::new(View::new()))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_and_names() {
        assert_eq!(plural(1, ["день", "дня", "дней"]), "день");
        assert_eq!(plural(3, ["день", "дня", "дней"]), "дня");
        assert_eq!(plural(11, ["день", "дня", "дней"]), "дней");
        assert_eq!(plural(22, ["день", "дня", "дней"]), "дня");
        assert_eq!(short_name("12. 100200300_Musterstadt_Nord", "100200300"), "Musterstadt Nord");
        assert_eq!(short_name("34. QR0707-2003004", "2003004"), "QR0707");
    }

    #[test]
    fn colours_by_name() {
        // the same name gets the same colour whatever else is around
        let a = name_color("400500", &GROUP_COLORS, &mut BTreeSet::new());
        let mut taken = BTreeSet::new();
        name_color("Игры", &GROUP_COLORS, &mut taken);
        let b = name_color("400500", &GROUP_COLORS, &mut BTreeSet::new());
        assert_eq!(a, b);
        // a clash takes the next free colour
        let mut taken = BTreeSet::from([rgb(a)]);
        assert_ne!(name_color("400500", &GROUP_COLORS, &mut taken), a);
        // the config colour wins; a group without one gets the same colour as in the editor
        let groups = vec![Group { name: "Работа".into(), color: Some([1, 2, 3]), rules: Vec::new() },
                          Group { name: "Игры".into(), color: None, rules: Vec::new() }];
        let (m, _) = config_group_colors(&groups, &standard_chart());
        assert_eq!(m["Работа"], Color32::from_rgb(1, 2, 3));
        assert_eq!(m["Игры"], config_group_colors(&groups, &standard_chart()).0["Игры"]);
        // colours for colour blindness leave the config's own colours out
        let safe = ui::Chart { names: GROUP_COLORS[..3].to_vec(), fixed: Vec::new(), config_colors: false };
        assert!(GROUP_COLORS[..3].contains(&config_group_colors(&groups, &safe).0["Работа"]));
    }

    #[test]
    fn selection_gives_back_the_mode() {
        let dir = std::env::temp_dir().join(format!("watchy-test-{}", std::process::id()));
        unsafe { std::env::set_var("WATCHY_DIR", &dir) };
        let mut v = View::new();
        assert!(!v.by_group);
        // a group picked while the charts are by program switches them to groups …
        v.acts.push(Act::Pick(true, Some("Работа".into())));
        v.apply();
        assert!(v.by_group && v.sel.as_deref() == Some("Работа"));
        // … a program picked then switches back, and clearing returns to the mode the user had
        v.acts.push(Act::Pick(false, Some("Excel".into())));
        v.apply();
        assert!(!v.by_group);
        v.acts.push(Act::Pick(true, Some("Работа".into())));
        v.acts.push(Act::Pick(true, None));
        v.apply();
        assert!(!v.by_group && v.sel.is_none());
        // the same item clicked again clears too; a mode the user set stays
        v.acts.push(Act::Mode(true));
        v.acts.push(Act::Pick(true, Some("Игры".into())));
        v.acts.push(Act::Pick(true, Some("Игры".into())));
        v.apply();
        assert!(v.by_group && v.sel.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn edit_round_trip() {
        let mut c = Config::example();
        c.numbers.sources = vec![Source::Json(JsonSource { path: " D:\\a.json ".into(), items: "x.*".into(), id: "id".into(),
                                                           aliases: vec!["ids".into(), "code".into()], tag: "*".into(),
                                                           prefer_field: "status".into(), prefer_value: "active".into() }),
                                 Source::Folder("  ".into())];
        c.groups[0].rules.push(Rule { kind: RuleKind::App, value: " Game ".into() });
        let e = to_edit(c.clone());
        match &e.numbers.sources[0] {
            Source::Json(j) => {
                assert_eq!(j.aliases, vec!["ids, code".to_string()]);
                assert_eq!(j.prefer_field, "status=active");
            }
            _ => panic!(),
        }
        let back = from_edit(e);
        assert_eq!(back.numbers.sources.len(), 1);
        match &back.numbers.sources[0] {
            Source::Json(j) => {
                assert_eq!(j.path, "D:\\a.json");
                assert_eq!(j.aliases, vec!["ids".to_string(), "code".to_string()]);
                assert_eq!((j.prefer_field.as_str(), j.prefer_value.as_str()), ("status", "active"));
            }
            _ => panic!(),
        }
        assert!(back.groups[0].rules.iter().any(|r| r.value == "game.exe"));
    }

    #[test]
    fn times_and_notices() {
        assert_eq!(parse_hm("9:30"), Some((9, 30)));
        assert_eq!(parse_hm("09.05"), Some((9, 5)));
        assert_eq!(parse_hm("930"), Some((9, 30)));
        assert_eq!(parse_hm("1415"), Some((14, 15)));
        assert_eq!(parse_hm("8"), Some((8, 0)));
        assert_eq!(parse_hm("24:00"), Some((24, 0)));
        assert_eq!(parse_hm("24:10"), None);
        assert_eq!(parse_hm("9:75"), None);
        assert_eq!(parse_hm("утро"), None);
        assert!(is_error("Правка не сохранена: доступ запрещён"));
        assert!(is_error("Последний конфиг удалить нельзя."));
        assert!(!is_error("Правка сохранена: 18.11 чт 09:00–10:30, все программы → Игры."));
        assert!(!is_error("Настройки вида сохранены."));
    }

    #[test]
    fn simple_mode_tabs() {
        let simple: Vec<&str> = TABS.iter().filter(|x| x.3).map(|x| x.1).collect();
        assert_eq!(simple, ["Обзор", "Группы", "По дням", "Таймер", "Правка", "Настройки"]);
        let keys: BTreeSet<&str> = TABS.iter().map(|x| x.2).collect();
        assert_eq!(keys.len(), TABS.len());
    }
}
