//! Pickers of the Watchy window: program (open windows first, any exe can be typed) and date (text field plus a month
//! calendar).

use crate::ui::{caption, font, link, mini, pal, sb, text_edit};
use eframe::egui::{self, pos2, vec2, Color32, CornerRadius, CursorIcon, Rect, Response, RichText, Sense, Stroke, Ui};
use watchy_core::time::{self, Date};

fn exe_norm(v: &str) -> String {
    let v = v.trim().to_lowercase();
    if !v.is_empty() && !v.contains('.') { format!("{v}.exe") } else { v }
}

/// Name of a program and its exe: only the exe when the name is just the file name, only the name when it differs
/// from the file name in case only («Chrome»).
pub fn app_names(exe: &str) -> (String, Option<String>) {
    let l = watchy_core::app_label(exe);
    let stem = exe.trim_end_matches(".exe");
    if l == stem {
        (exe.to_string(), None)
    } else if l.eq_ignore_ascii_case(stem) {
        (l, None)
    } else {
        (l, Some(exe.to_string()))
    }
}

/// «AutoCAD · acad.exe», or the exe alone.
pub fn app_text(exe: &str) -> String {
    match app_names(exe) {
        (l, Some(e)) => format!("{l}  ·  {e}"),
        (l, None) => l,
    }
}

/// Program picker: programs with open windows first, then the other known ones; any other exe can be typed at the
/// bottom. Returns true when the value changed.
pub fn app_picker(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, value: &mut String, open: &[String], known: &[String],
                  width: f32) -> bool {
    let p = pal(ui);
    let id = ui.make_persistent_id(id);
    let shown = if value.trim().is_empty() { RichText::new("выбрать программу…").color(p.weak) }
                else { RichText::new(app_text(value)).color(p.text) };
    let mut changed = false;
    egui::ComboBox::from_id_salt(id).width(width).height(380.0).selected_text(shown)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            ui.set_min_width(width.max(240.0));
            let mut pick = |ui: &mut Ui, exe: &str| {
                if ui.selectable_label(value.as_str() == exe, app_text(exe)).clicked() {
                    *value = exe.to_string();
                    changed = true;
                    ui.close();
                }
            };
            if !open.is_empty() {
                caption(ui, "Открытые окна");
                for e in open {
                    pick(ui, e);
                }
            }
            let others: Vec<&String> = known.iter().filter(|e| !open.contains(e)).collect();
            if !others.is_empty() {
                ui.add_space(6.0);
                caption(ui, "Другие программы");
                for e in others {
                    pick(ui, e);
                }
            }
            ui.separator();
            caption(ui, "Другая программа");
            let mut buf: String = ui.data_mut(|d| d.get_temp::<String>(id).unwrap_or_default());
            ui.horizontal(|ui| {
                let r = ui.add(text_edit(&mut buf, 160.0, "program.exe"));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.button("OK").clicked() || enter) && !buf.trim().is_empty() {
                    *value = exe_norm(&buf);
                    changed = true;
                    buf.clear();
                    ui.close();
                }
            });
            ui.data_mut(|d| d.insert_temp(id, buf));
        });
    changed
}

const MONTHS: [&str; 12] = ["январь", "февраль", "март", "апрель", "май", "июнь", "июль", "август", "сентябрь",
                            "октябрь", "ноябрь", "декабрь"];

/// «20.11.2026», «20.11» (this year) or «2026-11-20».
pub fn parse_date(s: &str) -> Option<Date> {
    let s = s.trim();
    if let Some(d) = Date::parse(s) {
        return Some(d);
    }
    let parts: Vec<&str> = s.split('.').map(str::trim).filter(|x| !x.is_empty()).collect();
    let num = |x: &str| x.parse::<u32>().ok();
    let (d, m, y) = match parts.as_slice() {
        [d, m] => (num(d)?, num(m)?, time::today().y),
        [d, m, y] => {
            let y = num(y)? as i32;
            (num(d)?, num(m)?, if y < 100 { 2000 + y } else { y })
        }
        _ => return None,
    };
    ((1..=12).contains(&m) && d >= 1 && d <= time::days_in_month(y, m)).then(|| Date::new(y, m, d))
}

fn calendar_icon(ui: &mut Ui) -> Response {
    let p = pal(ui);
    let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    let painter = ui.painter();
    if resp.hovered() {
        painter.rect_filled(rect, CornerRadius::same(8), p.hover);
    }
    let r = Rect::from_center_size(rect.center() + vec2(0.0, 1.0), vec2(16.0, 14.0));
    let s = Stroke::new(1.5, if resp.hovered() { p.accent } else { p.weak });
    painter.rect_stroke(r, CornerRadius::same(3), s, egui::StrokeKind::Inside);
    painter.line_segment([pos2(r.left(), r.top() + 4.5), pos2(r.right(), r.top() + 4.5)], s);
    for x in [r.left() + 4.5, r.right() - 4.5] {
        painter.line_segment([pos2(x, r.top() - 2.5), pos2(x, r.top() + 1.5)], s);
    }
    resp.on_hover_text("Календарь").on_hover_cursor(CursorIcon::PointingHand)
}

/// Date field: type a date and press Enter (or leave the field), or pick it in the calendar. `cur` is the date shown,
/// `range` is highlighted. Returns the new date.
pub fn date_field(ui: &mut Ui, id: &str, text: &mut String, cur: Date, range: (Date, Date)) -> Option<Date> {
    let p = pal(ui);
    let mut out = None;
    let r = ui.add(text_edit(text, 88.0, "ДД.ММ.ГГГГ").id_salt(id));
    if r.lost_focus() {
        match parse_date(text) {
            Some(d) if d != cur => out = Some(d),
            _ => *text = cur.dmy(),
        }
    }
    let btn = calendar_icon(ui);
    let mid = ui.make_persistent_id((id, "month"));
    if btn.clicked() {
        ui.data_mut(|d| d.insert_temp(mid, (cur.y, cur.m)));
    }
    // visual checks only: WATCHY_OPEN=<field id> opens that calendar once at start
    let once = mid.with("opened");
    if std::env::var("WATCHY_OPEN").as_deref() == Ok(id) && !ui.data(|d| d.get_temp::<bool>(once).unwrap_or(false)) {
        ui.data_mut(|d| d.insert_temp(once, true));
        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&btn));
    }
    egui::Popup::from_toggle_button_response(&btn).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            let (mut y, mut m) = ui.data_mut(|d| d.get_temp::<(i32, u32)>(mid).unwrap_or((cur.y, cur.m)));
            ui.horizontal(|ui| {
                if mini(ui, "‹", "Предыдущий месяц").clicked() {
                    if m == 1 {
                        m = 12;
                        y -= 1;
                    } else {
                        m -= 1;
                    }
                }
                ui.add_sized([150.0, 24.0], egui::Label::new(RichText::new(format!("{} {y}", MONTHS[m as usize - 1]))
                    .font(sb(14.0)).color(p.text)));
                if mini(ui, "›", "Следующий месяц").clicked() {
                    if m == 12 {
                        m = 1;
                        y += 1;
                    } else {
                        m += 1;
                    }
                }
            });
            let today = time::today();
            egui::Grid::new((id, "grid")).spacing([2.0, 2.0]).show(ui, |ui| {
                for w in ["пн", "вт", "ср", "чт", "пт", "сб", "вс"] {
                    ui.add_sized([30.0, 18.0], egui::Label::new(RichText::new(w).font(font(11.0)).color(p.weak)));
                }
                ui.end_row();
                let lead = Date::new(y, m, 1).weekday() as usize;
                for _ in 0..lead {
                    ui.add_sized([30.0, 26.0], egui::Label::new(""));
                }
                for d in 1..=time::days_in_month(y, m) {
                    let date = Date::new(y, m, d);
                    let sel = date == cur;
                    let in_range = date >= range.0 && date <= range.1;
                    let (fg, bg) = if sel { (p.on_accent, p.accent) } else if in_range { (p.accent, p.accent_soft) }
                                   else { (p.text, Color32::TRANSPARENT) };
                    let stroke = if date == today && !sel { Stroke::new(1.0, p.accent) } else { Stroke::NONE };
                    let b = egui::Button::new(RichText::new(d.to_string()).color(fg).font(font(12.5))).fill(bg)
                        .stroke(stroke).corner_radius(CornerRadius::same(6));
                    if ui.add_sized([30.0, 26.0], b).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        out = Some(date);
                        ui.close();
                    }
                    if (lead + d as usize) % 7 == 0 {
                        ui.end_row();
                    }
                }
            });
            ui.add_space(4.0);
            if link(ui, "Сегодня").clicked() {
                out = Some(today);
                ui.close();
            }
            ui.data_mut(|d| d.insert_temp(mid, (y, m)));
        });
    if let Some(d) = out {
        *text = d.dmy();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_names() {
        assert_eq!(parse_date("20.11.2026"), Some(Date::new(2026, 11, 20)));
        assert_eq!(parse_date("2026-11-20"), Some(Date::new(2026, 11, 20)));
        assert_eq!(parse_date("1.2.26"), Some(Date::new(2026, 2, 1)));
        assert_eq!(parse_date("31.02.2026"), None);
        assert_eq!(parse_date("x"), None);
        assert_eq!(parse_date("5.3").map(|d| (d.d, d.m)), Some((5, 3)));
        assert_eq!(exe_norm(" Game "), "game.exe");
        assert_eq!(app_text("acad.exe"), "AutoCAD  ·  acad.exe");
        assert_eq!(app_text("game.exe"), "game.exe");
        assert_eq!(app_text("chrome.exe"), "Chrome");
    }
}
