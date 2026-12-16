//! Pomodoro timer window (`watchy.exe --timer`): a small window that can stay on top of the others.
//!
//! Work and breaks follow `focus::Settings`. A work session is written to `focus.tsv` when it ends (also when it is
//! stopped early, if it ran at least a minute); while it runs, `focus.run` holds it and is saved every 30 s, so the
//! main window counts it live and a crash loses at most 30 s. Each session has an optional group (a site number, a
//! group of a config: the window time without a group of its own goes to it) and a note («чем занимаюсь»).
//! The note and group of the last finished session can be changed afterwards (the file is rewritten).
//! The ticking runs in `App::logic`, which eframe also calls while the window is minimized.

use crate::ui::{self, pal, sb};
use eframe::egui::{self, vec2, Color32, CornerRadius, CursorIcon, Margin, RichText, Sense, Stroke};
use std::path::{Path, PathBuf};
use std::time::Duration;
use watchy_core::focus::{self, GoalNow, Session, Settings};
use watchy_core::prefs::Prefs;
use watchy_core::{config, paths, time, win32};

/// Fixed window title: a second `--timer` brings this window to the front by it.
pub const TITLE: &str = "Watchy · таймер";
/// A work session shorter than this is not saved when it is stopped.
const MIN_SAVE_MS: i64 = 60_000;
/// How often the running session is saved to `focus.run`.
const RUN_SAVE_MS: i64 = 30_000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    Work,
    Short,
    Long,
}

impl Phase {
    fn name(self) -> &'static str {
        match self {
            Phase::Work => "Работа",
            Phase::Short => "Перерыв",
            Phase::Long => "Длинный перерыв",
        }
    }
}

/// A phase that runs, is paused, or waits for its start.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub phase: Phase,
    pub planned_ms: i64,
    /// wall clock of the first start; None: not started yet
    pub started: Option<i64>,
    /// running time before the last resume
    pub acc_ms: i64,
    /// Some(t) while it runs (resumed at t)
    pub resumed: Option<i64>,
}

impl Run {
    fn new(phase: Phase, st: &Settings) -> Run {
        let min = match phase {
            Phase::Work => st.work_min,
            Phase::Short => st.short_min,
            Phase::Long => st.long_min,
        };
        Run { phase, planned_ms: min as i64 * 60_000, started: None, acc_ms: 0, resumed: None }
    }

    pub fn running(&self) -> bool {
        self.resumed.is_some()
    }

    pub fn elapsed(&self, now: i64) -> i64 {
        self.acc_ms + self.resumed.map_or(0, |r| (now - r).max(0))
    }

    pub fn left(&self, now: i64) -> i64 {
        (self.planned_ms - self.elapsed(now)).max(0)
    }

    fn start(&mut self, now: i64) {
        if self.resumed.is_none() {
            self.started.get_or_insert(now);
            self.resumed = Some(now);
        }
    }

    fn pause(&mut self, now: i64) {
        if let Some(r) = self.resumed.take() {
            self.acc_ms += (now - r).max(0);
        }
    }
}

/// What a step of the timer asks the window to do.
#[derive(Debug, PartialEq)]
pub enum Signal {
    None,
    /// a phase ran out: sound and attention
    Ended(Phase),
}

/// "24:59"; the last second shows as 0:01, not 0:00.
pub fn mmss(ms: i64) -> String {
    let s = (ms.max(0) + 999) / 1000;
    format!("{}:{:02}", s / 60, s % 60)
}

/// "25 мин", "1 ч 05 мин"
pub fn minutes(ms: i64) -> String {
    let m = (ms.max(0) + 30_000) / 60_000;
    if m >= 60 { format!("{} ч {:02} мин", m / 60, m % 60) } else { format!("{m} мин") }
}

/// Timer state and its files (all in `dir`, the data folder).
pub struct Timer {
    dir: PathBuf,
    pub st: Settings,
    pub run: Run,
    /// full work sessions since the last long break
    pub in_row: u32,
    pub sessions: Vec<Session>,
    pub group: String,
    pub note: String,
    /// group / note changed since the last save of `focus.run`
    dirty: bool,
    run_saved: i64,
    /// the last finished session of this window (its note can still be changed): start ms
    pub last: Option<i64>,
    /// editing the last session: (group, note)
    edit_last: Option<(String, String)>,
    /// settings panel open: the values being edited
    draft: Option<Settings>,
    /// groups for quick choice: recent ones, then the active config's groups
    picks: Vec<String>,
    status: String,
    /// level the window has now (None: not set yet)
    on_top_now: Option<bool>,
    /// the window (0: not placed yet), where it was placed, where it is now (screen pixels)
    hwnd: isize,
    placed_at: Option<(i32, i32)>,
    pos_now: Option<(i32, i32)>,
    /// `view.txt` as last applied (the main window changes it) and when it was last looked at
    view_mtime: Option<std::time::SystemTime>,
    view_checked: i64,
    /// `focus.tsv` as last read (the main window can change or delete sessions)
    focus_mtime: Option<std::time::SystemTime>,
}

impl Timer {
    pub fn new_in(dir: &Path) -> Timer {
        let st = std::fs::read_to_string(dir.join("timer.txt")).map(|t| Settings::parse(&t)).unwrap_or_default();
        let focus_file = dir.join("focus.tsv");
        let mut status = String::new();
        // a session left by a closed or crashed timer goes into the file
        if let Some(r) = focus::load_run_from(&dir.join("focus.run")) {
            if r.work_ms >= MIN_SAVE_MS {
                if let Err(e) = focus::append_to(&focus_file, &r) {
                    status = format!("Прошлая сессия не сохранена: {e}");
                }
            }
            let _ = std::fs::remove_file(dir.join("focus.run"));
        }
        let sessions = focus::load_from(&focus_file);
        let note = focus::recent_notes(&sessions, 1).pop().unwrap_or_default();
        let run = Run::new(Phase::Work, &st);
        let mut t = Timer { dir: dir.to_path_buf(), st, run, in_row: 0, sessions, group: String::new(), note, dirty: false,
                            run_saved: 0, last: None, edit_last: None, draft: None, picks: Vec::new(), status,
                            on_top_now: None, hwnd: 0, placed_at: None, pos_now: None, view_mtime: None,
                            view_checked: 0, focus_mtime: None };
        t.rebuild_picks();
        t
    }

    fn rebuild_picks(&mut self) {
        let mut v = focus::recent_groups(&self.sessions, 6);
        let set = paths::parse_settings(&std::fs::read_to_string(self.dir.join("settings.txt")).unwrap_or_default());
        let (configs, _) = config::load_all(&self.dir.join("configs"));
        let cfg = set.get("active").and_then(|a| configs.iter().find(|c| &c.id == a)).or(configs.first());
        if let Some(c) = cfg {
            for g in &c.groups {
                if !v.iter().any(|x| x == &g.name) {
                    v.push(g.name.clone());
                }
            }
        }
        v.truncate(10);
        self.picks = v;
    }

    pub fn goal(&self, now: i64) -> GoalNow {
        focus::goals(&self.sessions, &self.st, time::local_date(now)).1
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    fn running_session(&self, now: i64) -> Option<Session> {
        (self.run.phase == Phase::Work).then_some(())?;
        let s = self.run.started?;
        Some(Session { s, e: now, work_ms: self.run.elapsed(now), planned_min: (self.run.planned_ms / 60_000) as u32,
                       group: self.group.trim().to_string(), note: self.note.trim().to_string() })
    }

    fn save_run(&mut self, now: i64) {
        if let Some(s) = self.running_session(now) {
            if let Err(e) = focus::save_run_to(&self.file("focus.run"), &s) {
                self.status = format!("Сессия не сохранена: {e}");
            }
        }
        self.run_saved = now;
        self.dirty = false;
    }

    fn clear_run(&self) {
        let _ = std::fs::remove_file(self.file("focus.run"));
    }

    /// Ends the work phase: saves the session (a full one, or a stopped one of at least a minute).
    fn finish_work(&mut self, now: i64, full: bool) {
        if let Some(mut s) = self.running_session(now) {
            if full {
                s.work_ms = s.work_ms.max(self.run.planned_ms);
            }
            if full || s.work_ms >= MIN_SAVE_MS {
                match focus::append_to(&self.file("focus.tsv"), &s) {
                    Ok(()) => {
                        self.last = Some(s.s);
                        self.sessions.push(s);
                    }
                    Err(e) => self.status = format!("Сессия не сохранена: {e}"),
                }
            }
        }
        self.clear_run();
        if full {
            self.in_row += 1;
        }
    }

    fn next_break(&self) -> Phase {
        if self.in_row > 0 && self.in_row % self.st.long_every.max(1) == 0 { Phase::Long } else { Phase::Short }
    }

    /// ▶: start or continue the phase.
    pub fn start(&mut self, now: i64) {
        self.run.start(now);
        self.save_run(now);
    }

    /// ⏸
    pub fn pause(&mut self, now: i64) {
        self.run.pause(now);
        self.save_run(now);
    }

    /// ⏹: ends whatever runs; the next phase is work, not started.
    pub fn stop(&mut self, now: i64) {
        if self.run.phase == Phase::Work {
            self.finish_work(now, false);
        } else if self.run.phase == Phase::Long {
            self.in_row = 0;
        }
        self.run = Run::new(Phase::Work, &self.st);
    }

    /// ⏭: work ends now and the break starts; a break ends now and work starts.
    pub fn next(&mut self, now: i64) {
        if self.run.phase == Phase::Work {
            let full = self.run.left(now) == 0;
            self.finish_work(now, full);
            self.run = Run::new(self.next_break(), &self.st);
        } else {
            if self.run.phase == Phase::Long {
                self.in_row = 0;
            }
            self.run = Run::new(Phase::Work, &self.st);
        }
        self.start(now);
    }

    /// Clock step: ends a phase that ran out; saves the running session now and then.
    pub fn tick(&mut self, now: i64) -> Signal {
        if self.run.running() && self.run.left(now) == 0 {
            let ended = self.run.phase;
            // the phase ended at its planned time, even if this step comes later (sleep, a hidden window)
            let at = self.run.resumed.map_or(now, |r| r + self.run.planned_ms - self.run.acc_ms).min(now);
            if ended == Phase::Work {
                self.finish_work(at, true);
                self.run = Run::new(self.next_break(), &self.st);
                if self.st.auto_break {
                    self.run.start(at);
                }
            } else {
                if ended == Phase::Long {
                    self.in_row = 0;
                }
                self.run = Run::new(Phase::Work, &self.st);
                if self.st.auto_work {
                    self.start(at);
                }
            }
            return Signal::Ended(ended);
        }
        if self.run.phase == Phase::Work && self.run.started.is_some()
            && (self.dirty || now - self.run_saved >= RUN_SAVE_MS) {
            self.save_run(now);
        }
        Signal::None
    }

    pub fn set_settings(&mut self, st: Settings) {
        if let Err(e) = std::fs::create_dir_all(&self.dir).and_then(|_| std::fs::write(self.file("timer.txt"), st.format())) {
            self.status = format!("Настройки не сохранены: {e}");
        }
        self.st = st;
        if self.run.started.is_none() {
            self.run = Run::new(self.run.phase, &self.st);
        }
    }

    /// Changes group and note of the session that started at `s` (re-read from the file, then rewritten).
    pub fn edit_session(&mut self, s: i64, group: &str, note: &str) {
        let path = self.file("focus.tsv");
        let mut v = focus::load_from(&path);
        let Some(x) = v.iter_mut().find(|x| x.s == s) else {
            self.status = "Сессия не найдена в файле".into();
            return;
        };
        x.group = group.trim().to_string();
        x.note = note.trim().to_string();
        match focus::save_all_to(&path, &v) {
            Ok(()) => {
                self.sessions = v;
                self.rebuild_picks();
            }
            Err(e) => self.status = format!("Пометка не сохранена: {e}"),
        }
    }

    fn last_session(&self) -> Option<&Session> {
        let s = self.last?;
        self.sessions.iter().find(|x| x.s == s)
    }

    // ---------------- window ----------------

    fn apply_level(&mut self, ctx: &egui::Context) {
        if self.on_top_now != Some(self.st.on_top) {
            let level = if self.st.on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
            self.on_top_now = Some(self.st.on_top);
        }
    }

    /// First frame: the window goes where the user left it, else into the bottom-right corner of the screen. Windows
    /// would put it near the top-left corner, over the tabs of the main Watchy window, and it stays on top.
    fn place(&mut self) {
        if self.hwnd == 0 {
            self.hwnd = win32::find_window(TITLE);
            if self.hwnd == 0 {
                return;
            }
            win32::place_window(self.hwnd, self.st.pos, 16);
            self.placed_at = win32::window_pos(self.hwnd);
        }
        if let Some(p) = win32::window_pos(self.hwnd) {
            self.pos_now = Some(p);
        }
    }

    /// Closing: a window the user moved keeps its place for the next start (`x`, `y` in `timer.txt`).
    fn save_pos(&mut self) {
        if self.pos_now.is_none() || self.pos_now == self.placed_at {
            return;
        }
        self.st.pos = self.pos_now;
        let _ = std::fs::create_dir_all(&self.dir).and_then(|_| std::fs::write(self.file("timer.txt"), self.st.format()));
    }

    fn icon_button(ui: &mut egui::Ui, text: &str, on: bool, hint: &str) -> egui::Response {
        let p = pal(ui);
        let (fg, bg) = if on { (p.accent, p.accent_soft) } else { (p.weak, Color32::TRANSPARENT) };
        ui.add(egui::Button::new(RichText::new(text).font(ui::font(15.0)).color(fg)).fill(bg).stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(8)).min_size(vec2(30.0, 28.0)))
            .on_hover_text(hint).on_hover_cursor(CursorIcon::PointingHand)
    }

    fn bar(ui: &mut egui::Ui, frac: f32, color: Color32) {
        let p = pal(ui);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
        ui.painter().rect_filled(r, CornerRadius::same(3), p.track);
        let mut f = r;
        f.set_width(r.width() * frac.clamp(0.0, 1.0));
        if f.width() > 0.5 {
            ui.painter().rect_filled(f, CornerRadius::same(3), color);
        }
    }

    fn field(ui: &mut egui::Ui, id: &str, text: &mut String, hint: &str) -> egui::Response {
        let w = ui.available_width();
        ui.add(ui::text_edit(text, w, hint).id_salt(id))
    }

    fn main_view(&mut self, ui: &mut egui::Ui, now: i64) {
        let p = pal(ui);
        let goal = self.goal(now);
        let work = self.run.phase == Phase::Work;
        let color = if work { p.accent } else { p.ok };
        ui.horizontal(|ui| {
            let label = if self.run.started.is_none() && work { "Готов к работе" } else { self.run.phase.name() };
            ui::chip(ui, label, color, color.gamma_multiply(0.14));
            if self.run.started.is_some() && !self.run.running() {
                ui::chip(ui, "пауза", p.weak, p.track);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if Self::icon_button(ui, "⚙", false, "Настройки таймера").clicked() {
                    self.draft = Some(self.st.clone());
                }
                let mut st = self.st.clone();
                if Self::icon_button(ui, "📌", st.on_top, if st.on_top { "Окно поверх всех окон: выключить" }
                                                         else { "Держать окно поверх всех окон" }).clicked() {
                    st.on_top = !st.on_top;
                    self.set_settings(st);
                }
            });
        });
        ui.add_space(2.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(mmss(self.run.left(now))).font(sb(52.0)).color(p.text));
        });
        let frac = self.run.elapsed(now) as f32 / self.run.planned_ms.max(1) as f32;
        Self::bar(ui, frac, color);
        ui.add_space(6.0);
        // today's goal
        ui.horizontal(|ui| {
            let met = goal.done >= goal.goal;
            let text = format!("Сегодня: {} из {}", goal.done, goal.goal);
            let r = ui.label(RichText::new(text).font(sb(13.5)).color(if met { p.ok } else { p.text }));
            let step = self.st.step_days;
            let hint = if step == 0 {
                format!("Цель — {} полных сессий в день, она не меняется (шаг выключен в настройках).", goal.goal)
            } else {
                format!("Полная сессия — работа до конца, без остановки. Цель растёт на 1 после {step} дней подряд с \
                         выполненной целью (сейчас подряд: {}) и снижается на 1 после {step} дней подряд без неё \
                         (сейчас: {}). Дни без сессий не считаются. Пределы: от 1 до {}.",
                        goal.met_in_row, goal.missed_in_row, self.st.goal_max)
            };
            r.on_hover_text(hint);
            if met {
                ui.label(RichText::new("цель выполнена, дальше — по желанию").font(ui::font(12.0)).color(p.weak));
            }
        });
        ui.add_space(6.0);
        // what the session is about
        let r1 = Self::field(ui, "group", &mut self.group, "площадка или группа (можно пусто)");
        if !self.picks.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                let q = self.group.trim().to_lowercase();
                let picks: Vec<String> = self.picks.iter().filter(|g| q.is_empty() || g.to_lowercase().contains(&q))
                    .filter(|g| g.as_str() != self.group.trim()).take(5).cloned().collect();
                for g in picks {
                    if ui::chip_button(ui, &g).clicked() {
                        self.group = g;
                        self.dirty = true;
                    }
                }
            });
        }
        let r2 = Self::field(ui, "note", &mut self.note, "чем занимаюсь");
        if r1.changed() || r2.changed() {
            self.dirty = true;
        }
        ui.add_space(8.0);
        // buttons
        ui.horizontal(|ui| {
            let main = if self.run.running() { "⏸ Пауза" } else if self.run.started.is_some() { "▶ Продолжить" }
                       else if work { "▶ Начать" } else { "▶ Начать перерыв" };
            if ui::primary(ui, main).clicked() {
                if self.run.running() { self.pause(now) } else { self.start(now) }
            }
            let next_hint = if work { "Закончить работу сейчас и начать перерыв" } else { "Пропустить перерыв и начать работу" };
            if ui::secondary(ui, "⏭").on_hover_text(next_hint).clicked() {
                self.next(now);
            }
            let stop_hint = if work { "Остановить. Сессия от минуты сохраняется, но в цель не идёт" }
                            else { "Остановить перерыв" };
            if self.run.started.is_some() && ui::secondary(ui, "⏹").on_hover_text(stop_hint).clicked() {
                self.stop(now);
            }
        });
        // the last session: its note can still be changed
        if let Some(s) = self.last_session().cloned() {
            ui.add_space(8.0);
            ui::hline(ui);
            ui.add_space(4.0);
            match self.edit_last.take() {
                None => {
                    ui.horizontal(|ui| {
                        let mark = if s.full() { "✓" } else { "◔" };
                        let what = [s.group.as_str(), s.note.as_str()].iter().filter(|x| !x.is_empty()).cloned()
                            .collect::<Vec<_>>().join(" · ");
                        let text = format!("{mark} {}–{} · {}{}", &time::clock(s.s)[..5], &time::clock(s.e)[..5],
                                           minutes(s.work_ms), if what.is_empty() { String::new() } else { format!(" · {what}") });
                        ui.add(egui::Label::new(RichText::new(text).font(ui::font(12.5)).color(p.weak)).truncate());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui::mini(ui, "✎", "Изменить пометку прошлой сессии").clicked() {
                                self.edit_last = Some((s.group.clone(), s.note.clone()));
                            }
                        });
                    });
                }
                Some((mut g, mut n)) => {
                    ui.label(RichText::new("Пометка прошлой сессии").font(ui::font(12.0)).color(p.weak));
                    Self::field(ui, "last_group", &mut g, "площадка или группа");
                    Self::field(ui, "last_note", &mut n, "чем занимался");
                    let mut keep = true;
                    ui.horizontal(|ui| {
                        if ui::primary(ui, "Сохранить").clicked() {
                            self.edit_session(s.s, &g, &n);
                            keep = false;
                        }
                        if ui::secondary(ui, "Отмена").clicked() {
                            keep = false;
                        }
                    });
                    if keep {
                        self.edit_last = Some((g, n));
                    }
                }
            }
        }
        if !self.status.is_empty() {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(&self.status).font(ui::font(12.0)).color(p.bad));
                if ui::link(ui, "×").clicked() {
                    self.status.clear();
                }
            });
        }
    }

    fn settings_view(&mut self, ui: &mut egui::Ui) {
        let p = pal(ui);
        let Some(d) = self.draft.as_mut() else { return };
        ui.label(RichText::new("Настройки таймера").font(sb(15.0)).color(p.text));
        ui.add_space(6.0);
        let num = |ui: &mut egui::Ui, label: &str, v: &mut u32, lo: u32, hi: u32, suffix: &str| {
            ui.label(RichText::new(label).color(p.text));
            ui.add(egui::DragValue::new(v).range(lo..=hi).suffix(suffix));
            ui.end_row();
        };
        let advanced = ui::view().advanced;
        egui::Grid::new("timer_settings").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            num(ui, "Работа", &mut d.work_min, 1, 180, " мин");
            num(ui, "Перерыв", &mut d.short_min, 1, 60, " мин");
            if advanced {
                num(ui, "Длинный перерыв", &mut d.long_min, 1, 120, " мин");
                num(ui, "Длинный — после каждых", &mut d.long_every, 1, 20, " сессий");
            }
        });
        let toggle = |ui: &mut egui::Ui, label: &str, v: &mut bool| {
            ui.horizontal(|ui| {
                ui::toggle(ui, v);
                ui.label(RichText::new(label).color(p.text));
            });
        };
        ui.add_space(8.0);
        if !advanced {
            toggle(ui, "Звук в конце работы и перерыва", &mut d.sound);
            toggle(ui, "Окно поверх всех окон", &mut d.on_top);
            ui.add_space(6.0);
            ui.label(RichText::new("Длинный перерыв, цель на день и автозапуск — в расширенном режиме: Watchy → \
                                    «Настройки».").font(ui::font(12.0)).color(p.faint));
            return;
        }
        ui::caption(ui, "Цель на день");
        egui::Grid::new("timer_goal").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            num(ui, "Начать с", &mut d.goal_start, 1, 50, " сессий");
            num(ui, "Не больше", &mut d.goal_max, 1, 50, " сессий");
            num(ui, "Шаг цели — через", &mut d.step_days, 0, 30, " дн. подряд");
        });
        ui.label(RichText::new("Цель меняется на 1: растёт после стольких дней подряд с выполненной целью, снижается \
                                после стольких дней подряд без неё. 0 — цель не меняется.")
            .font(ui::font(12.0)).color(p.weak));
        ui.add_space(8.0);
        toggle(ui, "Звук в конце работы и перерыва", &mut d.sound);
        toggle(ui, "Перерыв начинается сам", &mut d.auto_break);
        toggle(ui, "Работа после перерыва начинается сама", &mut d.auto_work);
        toggle(ui, "Окно поверх всех окон", &mut d.on_top);
    }

    /// Buttons under the settings, always visible.
    fn settings_footer(&mut self, ui: &mut egui::Ui) {
        let (mut save, mut cancel) = (false, false);
        ui.horizontal(|ui| {
            save = ui::primary(ui, "Сохранить").clicked();
            cancel = ui::secondary(ui, "Отмена").clicked();
        });
        if save {
            if let Some(mut d) = self.draft.take() {
                d.goal_max = d.goal_max.max(d.goal_start);
                self.set_settings(d);
            }
        } else if cancel {
            self.draft = None;
        }
    }
}

impl eframe::App for Timer {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = time::now_ms();
        if let Signal::Ended(phase) = self.tick(now) {
            if self.st.sound {
                win32::beep();
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
            if phase == Phase::Work {
                self.edit_last = None;
            }
        }
        self.apply_level(ctx);
        self.place();
        // view settings changed in the main window take effect here within a second
        if now - self.view_checked >= 1000 {
            self.view_checked = now;
            let file = self.dir.join("view.txt");
            let m = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
            if m != self.view_mtime {
                if self.view_mtime.is_some() || m.is_some() {
                    ui::apply(ctx, &Prefs::load_from(&self.dir));
                }
                self.view_mtime = m;
            }
            let m = std::fs::metadata(self.file("focus.tsv")).and_then(|m| m.modified()).ok();
            if m != self.focus_mtime {
                if self.focus_mtime.is_some() {
                    self.sessions = focus::load_from(&self.file("focus.tsv"));
                    self.rebuild_picks();
                }
                self.focus_mtime = m;
            }
        }
        let wait = if self.run.running() { 250 } else { 1000 };
        ctx.request_repaint_after(Duration::from_millis(wait));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let p = pal(ui);
        let now = time::now_ms();
        if self.draft.is_some() {
            egui::Panel::bottom("timer_foot").show_separator_line(false)
                .frame(egui::Frame::new().fill(p.bg).inner_margin(Margin { left: 14, right: 14, top: 8, bottom: 12 }))
                .show(ui, |ui| self.settings_footer(ui));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.bg).inner_margin(Margin { left: 14, right: 14, top: 10, bottom: 10 }))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    if self.draft.is_some() { self.settings_view(ui) } else { self.main_view(ui, now) }
                });
            });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // closing the window ends a running work session like ⏹
        if self.run.phase == Phase::Work && self.run.started.is_some() {
            self.stop(time::now_ms());
        }
        self.save_pos();
    }
}

/// `watchy.exe --timer`: one timer window; a second start brings it to the front.
pub fn run() -> eframe::Result {
    if !win32::single_instance(win32::TIMER_MUTEX) {
        win32::activate(TITLE);
        return Ok(());
    }
    let dir = paths::data_dir();
    let st = std::fs::read_to_string(dir.join("timer.txt")).map(|t| Settings::parse(&t)).unwrap_or_default();
    let level = if st.on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([340.0, 380.0]).with_min_inner_size([300.0, 300.0])
            .with_title(TITLE).with_icon(crate::icon()).with_maximize_button(false).with_window_level(level),
        ..Default::default()
    };
    eframe::run_native("watchy-timer", opts, Box::new(move |cc| {
        ui::setup(&cc.egui_ctx);
        if std::env::var("WATCHY_THEME").as_deref() == Ok("dark") {
            cc.egui_ctx.set_theme(egui::Theme::Dark); // visual checks only
        }
        let mut t = Timer::new_in(&dir);
        t.on_top_now = Some(st.on_top);
        // visual checks only: WATCHY_TIMER=settings opens the settings panel; =run starts work 7 minutes ago and shows
        // the last saved session as this window's last one
        match std::env::var("WATCHY_TIMER").as_deref() {
            Ok("settings") => t.draft = Some(t.st.clone()),
            Ok("run") => {
                t.last = t.sessions.last().map(|x| x.s);
                t.start(time::now_ms() - 7 * 60_000);
            }
            _ => {}
        }
        Ok(Box::new(t))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("watchy-timer-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    const M: i64 = 60_000;

    #[test]
    fn clock_texts() {
        assert_eq!(mmss(25 * M), "25:00");
        assert_eq!(mmss(1), "0:01");
        assert_eq!(mmss(0), "0:00");
        assert_eq!(mmss(61_500), "1:02");
        assert_eq!(minutes(25 * M - 10_000), "25 мин");
        assert_eq!(minutes(65 * M), "1 ч 05 мин");
    }

    #[test]
    fn work_break_cycle_and_files() {
        let dir = tmp("cycle");
        std::fs::write(dir.join("timer.txt"), "work_min = 25\nshort_min = 5\nlong_min = 15\nlong_every = 2\n\
                                               auto_break = 1\nauto_work = 0\n").unwrap();
        let mut t = Timer::new_in(&dir);
        let t0 = time::local_ms(time::Date::new(2026, 3, 2), 9, 0, 0);
        t.group = "100200300".into();
        t.note = "Чертёж".into();
        t.start(t0);
        assert!(focus::load_run_from(&dir.join("focus.run")).is_some());
        // pause 5 minutes after 10 minutes of work
        t.pause(t0 + 10 * M);
        assert_eq!(t.tick(t0 + 15 * M), Signal::None);
        t.start(t0 + 15 * M);
        assert_eq!(t.run.left(t0 + 20 * M), 10 * M); // 10 + 5 minutes ran
        // the step comes late (sleep): the session ends at its planned time
        assert_eq!(t.tick(t0 + 45 * M), Signal::Ended(Phase::Work));
        let v = focus::load_from(&dir.join("focus.tsv"));
        assert_eq!(v.len(), 1);
        assert_eq!((v[0].s, v[0].e, v[0].work_ms, v[0].group.as_str(), v[0].note.as_str()),
                   (t0, t0 + 30 * M, 25 * M, "100200300", "Чертёж"));
        assert!(v[0].full());
        assert!(focus::load_run_from(&dir.join("focus.run")).is_none());
        // the short break started by itself at the end of work
        assert_eq!((t.run.phase, t.run.started), (Phase::Short, Some(t0 + 30 * M)));
        assert_eq!(t.tick(t0 + 46 * M), Signal::Ended(Phase::Short));
        assert_eq!((t.run.phase, t.run.running()), (Phase::Work, false)); // auto_work is off
        // second session: full -> a long break
        t.start(t0 + 50 * M);
        assert_eq!(t.tick(t0 + 75 * M), Signal::Ended(Phase::Work));
        assert_eq!(t.run.phase, Phase::Long);
        t.next(t0 + 80 * M); // skip the long break
        assert_eq!((t.run.phase, t.in_row), (Phase::Work, 0));
        // stopped after 30 s: not saved; after 3 minutes: saved, not full
        t.stop(t0 + 80 * M + 30_000);
        assert_eq!(focus::load_from(&dir.join("focus.tsv")).len(), 2);
        t.start(t0 + 90 * M);
        t.stop(t0 + 93 * M);
        let v = focus::load_from(&dir.join("focus.tsv"));
        assert_eq!(v.len(), 3);
        assert!(!v[2].full());
        assert_eq!(t.goal(t0).done, 2);
        // the note of the last session changes afterwards
        t.edit_session(v[2].s, "", "Почта");
        assert_eq!(focus::load_from(&dir.join("focus.tsv"))[2].note, "Почта");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn left_session_is_saved_on_start() {
        let dir = tmp("left");
        let s = Session { s: 1_000, e: 1_000 + 12 * M, work_ms: 12 * M, planned_min: 25, group: "Работа".into(),
                          note: "Отчёт".into() };
        focus::save_run_to(&dir.join("focus.run"), &s).unwrap();
        let t = Timer::new_in(&dir);
        assert_eq!(t.sessions, vec![s]);
        assert!(!dir.join("focus.run").exists());
        assert_eq!(t.note, "Отчёт"); // the last note is offered again
        // the settings change the length of a phase that has not started
        let mut t = t;
        t.set_settings(Settings { work_min: 15, ..Settings::default() });
        assert_eq!(t.run.planned_ms, 15 * M);
        assert_eq!(Settings::parse(&std::fs::read_to_string(dir.join("timer.txt")).unwrap()).work_min, 15);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
