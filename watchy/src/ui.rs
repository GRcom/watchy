//! Look of the Watchy window: palette for light and dark (follows Windows), Segoe UI fonts, and small painted widgets:
//! card, panel, tile, nav item, segmented control, toggle, chip, legend, bar row, column chart, day timeline, time
//! table, group picker.
//! No chart crate: everything is drawn with the egui painter.

use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Layout, Margin,
                   Rect, Response, RichText, Sense, Shadow, Stroke, Ui};
use std::path::Path;
use watchy_core::hm;

pub const fn hex(x: u32) -> Color32 {
    Color32::from_rgb((x >> 16) as u8, (x >> 8) as u8, x as u8)
}

#[derive(Clone, Copy)]
pub struct Pal {
    pub bg: Color32,
    pub side: Color32,
    pub card: Color32,
    pub border: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub track: Color32,
    pub hover: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub on_accent: Color32,
    pub ok: Color32,
    pub bad: Color32,
    pub off: Color32, // toggle track when off
}

pub const LIGHT: Pal = Pal {
    bg: hex(0xF4F5F7), side: hex(0xFBFBFC), card: hex(0xFFFFFF), border: hex(0xE3E5E9), text: hex(0x1C2026),
    weak: hex(0x6B7280), track: hex(0xF0F2F5), hover: hex(0xE8EAEE), accent: hex(0x2F6FEB), accent_soft: hex(0xE6EEFD),
    on_accent: hex(0xFFFFFF), ok: hex(0x1E9E5A), bad: hex(0xD64545), off: hex(0xC9CED6),
};

pub const DARK: Pal = Pal {
    bg: hex(0x16171A), side: hex(0x1C1D21), card: hex(0x212328), border: hex(0x2F323A), text: hex(0xE6E8EB),
    weak: hex(0x9AA1AC), track: hex(0x2A2D34), hover: hex(0x30333B), accent: hex(0x6EA0FF), accent_soft: hex(0x23314D),
    on_accent: hex(0x0E1420), ok: hex(0x3CCB7F), bad: hex(0xFF6B6B), off: hex(0x4A4F59),
};

pub fn pal(ui: &Ui) -> Pal {
    if ui.visuals().dark_mode { DARK } else { LIGHT }
}

/// Semibold font (Segoe UI Semibold, else the regular one).
pub fn sb(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("sb".into()))
}

pub fn font(size: f32) -> FontId {
    FontId::proportional(size)
}

fn load_font(fonts: &mut egui::FontDefinitions, name: &str, file: &str) -> bool {
    match std::fs::read(Path::new("C:\\Windows\\Fonts").join(file)) {
        Ok(bytes) => {
            fonts.font_data.insert(name.into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
            true
        }
        Err(_) => false,
    }
}

pub fn setup(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let reg = load_font(&mut fonts, "segoe", "segoeui.ttf");
    let semi = load_font(&mut fonts, "segoe_sb", "seguisb.ttf");
    let sym = load_font(&mut fonts, "segoe_sym", "seguisym.ttf");
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut prop: Vec<String> = Vec::new();
    let mut bold: Vec<String> = Vec::new();
    if reg {
        prop.push("segoe".into());
    }
    if semi {
        bold.push("segoe_sb".into());
    } else if reg {
        bold.push("segoe".into());
    }
    for v in [&mut prop, &mut bold] {
        if sym {
            v.push("segoe_sym".into());
        }
        v.extend(fallback.iter().cloned());
    }
    fonts.families.insert(FontFamily::Proportional, prop);
    fonts.families.insert(FontFamily::Name("sb".into()), bold);
    if reg {
        fonts.families.entry(FontFamily::Monospace).or_default().push("segoe".into());
    }
    ctx.set_fonts(fonts);
    for (theme, p) in [(egui::Theme::Light, LIGHT), (egui::Theme::Dark, DARK)] {
        ctx.style_mut_of(theme, |s| style(s, p, theme == egui::Theme::Dark));
    }
    ctx.options_mut(|o| o.theme_preference = egui::ThemePreference::System);
}

fn style(s: &mut egui::Style, p: Pal, dark: bool) {
    use egui::TextStyle as T;
    s.text_styles = [(T::Heading, sb(22.0)), (T::Body, font(14.0)), (T::Button, font(14.0)), (T::Small, font(12.0)),
                     (T::Monospace, FontId::monospace(13.0))].into();
    s.spacing.item_spacing = vec2(8.0, 6.0);
    s.spacing.button_padding = vec2(12.0, 5.0);
    s.spacing.interact_size.y = 28.0;
    s.spacing.window_margin = Margin::same(12);
    s.spacing.menu_margin = Margin::same(8);
    let v = &mut s.visuals;
    v.panel_fill = p.bg;
    v.window_fill = p.card;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.extreme_bg_color = p.card;
    v.text_edit_bg_color = Some(p.card);
    v.faint_bg_color = p.track;
    v.code_bg_color = p.track;
    v.weak_text_color = Some(p.weak);
    v.hyperlink_color = p.accent;
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(10);
    let shadow = Shadow { offset: [0, 6], blur: 20, spread: 0, color: Color32::from_black_alpha(if dark { 110 } else { 30 }) };
    v.window_shadow = shadow;
    v.popup_shadow = shadow;
    v.selection.bg_fill = p.accent_soft;
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.striped = false;
    let r = CornerRadius::same(8);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.card;
    w.noninteractive.weak_bg_fill = p.card;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    w.noninteractive.corner_radius = r;
    w.inactive.bg_fill = p.track;
    w.inactive.weak_bg_fill = p.track;
    w.inactive.bg_stroke = Stroke::new(1.0, p.border);
    w.inactive.fg_stroke = Stroke::new(1.0, p.text);
    w.inactive.corner_radius = r;
    w.inactive.expansion = 0.0;
    w.hovered.bg_fill = p.hover;
    w.hovered.weak_bg_fill = p.hover;
    w.hovered.bg_stroke = Stroke::new(1.0, p.border);
    w.hovered.fg_stroke = Stroke::new(1.0, p.text);
    w.hovered.corner_radius = r;
    w.hovered.expansion = 0.0;
    w.active.bg_fill = p.accent_soft;
    w.active.weak_bg_fill = p.accent_soft;
    w.active.bg_stroke = Stroke::new(1.0, p.accent);
    w.active.fg_stroke = Stroke::new(1.0, p.accent);
    w.active.corner_radius = r;
    w.active.expansion = 0.0;
    w.open = w.hovered;
}

// ---------------- containers ----------------

/// "1:05", or "0:00" for no time.
pub fn hm0(ms: i64) -> String {
    if ms > 0 { hm(ms) } else { "0:00".into() }
}

/// Grey of the same lightness, faded into `bg`: the colour of a series that is not selected.
pub fn grey(c: Color32, bg: Color32) -> Color32 {
    let l = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    let mix = |b: u8| (l * 0.45 + b as f32 * 0.55).round() as u8;
    Color32::from_rgb(mix(bg.r()), mix(bg.g()), mix(bg.b()))
}

/// A grey series that is selected: darker on a light card, lighter on a dark one, so it differs from the greyed rest.
pub fn strong(c: Color32, bg: Color32) -> Color32 {
    let dark_bg = (bg.r() as u32 + bg.g() as u32 + bg.b() as u32) < 3 * 128;
    let f = |x: u8| if dark_bg { x as f32 + (255 - x) as f32 * 0.45 } else { x as f32 * 0.55 };
    Color32::from_rgb(f(c.r()) as u8, f(c.g()) as u8, f(c.b()) as u8)
}

/// Click on a chart: a series (by its name), a whole column (a day), or the empty space around the marks.
pub enum Click {
    Select(String),
    Column(usize),
    Clear,
}

pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    card_with(ui, 18, add)
}

pub fn card_with<R>(ui: &mut Ui, margin: i8, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = pal(ui);
    egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.border)).corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(margin))
        .show(ui, |ui| {
            let w = ui.available_width();
            ui.set_min_width(w);
            add(ui)
        }).inner
}

/// Inner panel on a card (a group in the editor, a number source, the edit box of a window).
pub fn panel<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = pal(ui);
    egui::Frame::new().fill(p.track).corner_radius(CornerRadius::same(10)).inner_margin(Margin::same(10))
        .show(ui, |ui| {
            let w = ui.available_width();
            ui.set_min_width(w);
            add(ui)
        }).inner
}

/// Single-line text field of the common look.
pub fn text_edit<'t>(text: &'t mut String, width: f32, hint: &str) -> egui::TextEdit<'t> {
    egui::TextEdit::singleline(text).desired_width(width).hint_text(hint.to_string()).margin(Margin::symmetric(8, 5))
}

pub fn card_head(ui: &mut Ui, title: &str, sub: &str) {
    let p = pal(ui);
    ui.label(RichText::new(title).font(sb(15.0)).color(p.text));
    if !sub.is_empty() {
        ui.label(RichText::new(sub).font(font(12.5)).color(p.weak));
    }
    ui.add_space(8.0);
}

/// Small upper-case caption.
pub fn caption(ui: &mut Ui, text: &str) {
    let p = pal(ui);
    ui.label(RichText::new(text.to_uppercase()).font(sb(11.0)).color(p.weak));
}

/// Fixed-width cell in a horizontal row.
pub fn cell<R>(ui: &mut Ui, w: f32, h: f32, right: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
    let layout = if right { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) };
    ui.allocate_ui_with_layout(vec2(w, h), layout, |ui| {
        ui.set_min_size(vec2(w, h));
        add(ui)
    }).inner
}

pub fn hline(ui: &mut Ui) {
    let p = pal(ui);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment([r.left_center(), r.right_center()], Stroke::new(1.0, p.border));
}

// ---------------- small widgets ----------------

pub fn dot(ui: &mut Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(10.0, 14.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 4.5, color);
}

pub fn tile(ui: &mut Ui, label: &str, value: &str, sub: &str, color: Color32) {
    let p = pal(ui);
    card(ui, |ui| {
        ui.horizontal(|ui| {
            dot(ui, color);
            ui.label(RichText::new(label).color(p.weak));
        });
        ui.label(RichText::new(value).font(sb(28.0)).color(p.text));
        ui.label(RichText::new(if sub.is_empty() { " " } else { sub }).font(font(12.5)).color(p.weak));
    });
}

fn pill(ui: &mut Ui, text: &str, fg: Color32, bg: Color32, sense: Sense) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_string(), font(12.0), fg);
    let size = galley.size() + vec2(16.0, 7.0);
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let bg = if resp.hovered() && sense.senses_click() { pal(ui).hover } else { bg };
    ui.painter().rect_filled(rect, CornerRadius::same((size.y / 2.0) as u8), bg);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, fg);
    resp
}

pub fn chip(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) -> Response {
    pill(ui, text, fg, bg, Sense::hover())
}

pub fn chip_button(ui: &mut Ui, text: &str) -> Response {
    let p = pal(ui);
    pill(ui, text, p.accent, p.accent_soft, Sense::click()).on_hover_cursor(CursorIcon::PointingHand)
}

pub fn primary(ui: &mut Ui, text: &str) -> Response {
    let p = pal(ui);
    ui.add(egui::Button::new(RichText::new(text).font(sb(14.0)).color(p.on_accent)).fill(p.accent).stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(8)).min_size(vec2(0.0, 30.0)))
        .on_hover_cursor(CursorIcon::PointingHand)
}

pub fn secondary(ui: &mut Ui, text: &str) -> Response {
    let p = pal(ui);
    ui.add(egui::Button::new(RichText::new(text).color(p.text)).fill(p.card).stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(8)).min_size(vec2(0.0, 30.0)))
        .on_hover_cursor(CursorIcon::PointingHand)
}

/// Text-only button (links like «Все группы →»).
pub fn link(ui: &mut Ui, text: &str) -> Response {
    let p = pal(ui);
    ui.add(egui::Button::new(RichText::new(text).color(p.accent)).frame(false)).on_hover_cursor(CursorIcon::PointingHand)
}

pub fn nav_item(ui: &mut Ui, selected: bool, icon: &str, text: &str) -> Response {
    let p = pal(ui);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, CornerRadius::same(9), p.accent_soft);
        painter.rect_filled(Rect::from_min_size(rect.min + vec2(0.0, 10.0), vec2(3.0, 18.0)), CornerRadius::same(2), p.accent);
    } else if resp.hovered() {
        painter.rect_filled(rect, CornerRadius::same(9), p.hover);
    }
    let fg = if selected { p.accent } else { p.text };
    painter.text(rect.left_center() + vec2(26.0, 0.0), Align2::CENTER_CENTER, icon, font(16.0), if selected { p.accent } else { p.weak });
    painter.text(rect.left_center() + vec2(46.0, 0.0), Align2::LEFT_CENTER, text, if selected { sb(14.0) } else { font(14.0) }, fg);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Segmented control; returns the clicked index.
pub fn segmented(ui: &mut Ui, items: &[&str], selected: Option<usize>) -> Option<usize> {
    let p = pal(ui);
    let mut clicked = None;
    egui::Frame::new().fill(p.track).stroke(Stroke::new(1.0, p.border)).corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            // inside a right-to-left layout the row is laid out from the right: add the items in reverse
            let rtl = ui.layout().prefer_right_to_left();
            ui.horizontal(|ui| {
                let order: Vec<usize> = if rtl { (0..items.len()).rev().collect() } else { (0..items.len()).collect() };
                for i in order {
                    let t = &items[i];
                    let sel = selected == Some(i);
                    let b = egui::Button::new(RichText::new(*t).color(if sel { p.text } else { p.weak })
                                                  .font(if sel { sb(13.5) } else { font(13.5) }))
                        .fill(if sel { p.card } else { Color32::TRANSPARENT })
                        .stroke(if sel { Stroke::new(1.0, p.border) } else { Stroke::NONE })
                        .corner_radius(CornerRadius::same(8)).min_size(vec2(0.0, 26.0));
                    if ui.add(b).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        clicked = Some(i);
                    }
                }
            });
        });
    clicked
}

pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let p = pal(ui);
    let (rect, mut resp) = ui.allocate_exact_size(vec2(38.0, 22.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(11), if *on { p.accent } else { p.off });
    let x = egui::lerp((rect.left() + 11.0)..=(rect.right() - 11.0), t);
    painter.circle_filled(pos2(x, rect.center().y), 8.0, Color32::WHITE);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Text field for a group plus matching groups as chips (the first `empty_count` of them while the field is empty).
/// Returns the chosen group on Enter or chip click. `opts`: (group, chip text, search text in lower case).
pub fn group_picker(ui: &mut Ui, id: &str, text: &mut String, opts: &[(String, String, String)], width: f32,
                    empty_count: usize) -> Option<String> {
    let r = ui.add(text_edit(text, width, "группа").id_salt(id));
    let mut out = None;
    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !text.trim().is_empty() {
        out = Some(text.trim().to_string());
    }
    let q = text.trim().to_lowercase();
    let hits: Vec<&(String, String, String)> = if q.is_empty() {
        opts.iter().take(empty_count.min(12)).collect()
    } else {
        opts.iter().filter(|o| o.2.contains(&q)).take(8).collect()
    };
    if !hits.is_empty() {
        ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::left_to_right(Align::Min).with_main_wrap(true), |ui| {
            ui.set_max_width(width);
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for h in hits {
                if chip_button(ui, &h.1).clicked() {
                    out = Some(h.0.clone());
                }
            }
        });
    }
    out
}

/// Small colour swatch button that cycles through `palette`.
pub fn swatch(ui: &mut Ui, color: &mut Color32, palette: &[Color32]) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
    ui.painter().rect_filled(rect, CornerRadius::same(6), *color);
    if resp.hovered() {
        ui.painter().rect_stroke(rect, CornerRadius::same(6), Stroke::new(2.0, pal(ui).text), egui::StrokeKind::Outside);
    }
    if resp.clicked() && !palette.is_empty() {
        let i = palette.iter().position(|c| c == color).map(|i| (i + 1) % palette.len()).unwrap_or(0);
        *color = palette[i];
    }
    resp.on_hover_text("Сменить цвет").on_hover_cursor(CursorIcon::PointingHand)
}

/// Small icon-like text button (×, ↑, ↓).
pub fn mini(ui: &mut Ui, text: &str, hint: &str) -> Response {
    let p = pal(ui);
    ui.add(egui::Button::new(RichText::new(text).color(p.weak)).fill(Color32::TRANSPARENT).stroke(Stroke::NONE)
        .min_size(vec2(24.0, 24.0))).on_hover_text(hint).on_hover_cursor(CursorIcon::PointingHand)
}

/// Danger button (delete).
pub fn danger(ui: &mut Ui, text: &str) -> Response {
    let p = pal(ui);
    ui.add(egui::Button::new(RichText::new(text).color(p.bad)).fill(p.card).stroke(Stroke::new(1.0, p.bad.gamma_multiply(0.5)))
        .corner_radius(CornerRadius::same(8)).min_size(vec2(0.0, 30.0)))
        .on_hover_cursor(CursorIcon::PointingHand)
}

/// Legend of the series; an item is clickable (it selects the series). `sel`: the selected series, shown in bold.
pub fn legend(ui: &mut Ui, items: &[(String, Color32)], sel: Option<&str>) -> Option<Click> {
    let p = pal(ui);
    let mut out = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (name, c) in items {
            let on = sel == Some(name.as_str());
            let g = ui.painter().layout_no_wrap(name.clone(), if on { sb(12.5) } else { font(12.5) },
                                                if on { p.text } else { p.weak });
            let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 22.0, 22.0), Sense::click());
            let painter = ui.painter();
            if resp.hovered() {
                painter.rect_filled(r, CornerRadius::same(6), p.hover);
            }
            painter.circle_filled(pos2(r.left() + 8.0, r.center().y), 4.5, *c);
            painter.galley(pos2(r.left() + 17.0, r.center().y - g.size().y / 2.0), g, p.text);
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                out = Some(Click::Select(name.clone()));
            }
        }
    });
    out
}

/// «● AutoCAD ×»: the selected series; a click clears the selection.
pub fn focus_chip(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let p = pal(ui);
    let g = ui.painter().layout_no_wrap(text.to_string(), sb(12.5), p.text);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 48.0, 26.0), Sense::click());
    let painter = ui.painter();
    painter.rect_filled(r, CornerRadius::same(13), if resp.hovered() { p.hover } else { p.accent_soft });
    painter.circle_filled(pos2(r.left() + 13.0, r.center().y), 4.5, color);
    painter.galley(pos2(r.left() + 23.0, r.center().y - g.size().y / 2.0), g, p.text);
    painter.text(pos2(r.right() - 13.0, r.center().y), Align2::CENTER_CENTER, "×", font(15.0), p.weak);
    resp.on_hover_text("Снять выделение (Esc)").on_hover_cursor(CursorIcon::PointingHand)
}

// ---------------- charts ----------------
//
// Every chart is clickable in the same way: a click on a mark selects its series (in the chart of the days: its day),
// a click beside the marks clears the selection. The caller greys what is not selected (`grey`) and keeps the
// selection.

#[derive(Clone)]
pub struct Part {
    pub name: String,
    pub ms: i64,
    pub color: Color32,
}

/// Tooltip body: title, one line per part, total.
pub fn breakdown(ui: &mut Ui, title: &str, parts: &[Part]) {
    let p = pal(ui);
    ui.label(RichText::new(title).font(sb(13.5)).color(p.text));
    let shown: Vec<&Part> = parts.iter().filter(|x| x.ms > 0).collect();
    egui::Grid::new("breakdown").num_columns(2).spacing([18.0, 3.0]).show(ui, |ui| {
        for part in &shown {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                dot(ui, part.color);
                ui.label(RichText::new(&part.name).color(p.text));
            });
            ui.label(RichText::new(hm(part.ms)).color(p.text));
            ui.end_row();
        }
        if shown.len() > 1 {
            ui.label(RichText::new("Всего").font(sb(13.5)).color(p.text));
            ui.label(RichText::new(hm(shown.iter().map(|x| x.ms).sum())).font(sb(13.5)).color(p.text));
            ui.end_row();
        }
    });
}

/// One row: label (+ chip, + second line), stacked bar scaled to `max_ms`, total time; tooltip with the parts. The row
/// is clickable (the caller selects what the row stands for).
pub fn bar_row(ui: &mut Ui, label: &str, sub: &str, chip_text: &str, parts: &[Part], max_ms: i64, weak: bool) -> Response {
    let p = pal(ui);
    let w = ui.available_width();
    let h = if sub.is_empty() { 32.0 } else { 42.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let painter = ui.painter();
    if resp.hovered() {
        painter.rect_filled(rect.expand2(vec2(6.0, 0.0)), CornerRadius::same(8), p.track);
    }
    let label_w = (w * 0.34).clamp(150.0, 320.0);
    let time_w = 58.0;
    let lr = Rect::from_min_size(rect.min, vec2(label_w - 14.0, h));
    let lp = painter.with_clip_rect(lr);
    let ty = if sub.is_empty() { rect.center().y } else { rect.top() + 13.0 };
    let fg = if weak { p.weak } else { p.text };
    let g = lp.layout_no_wrap(label.to_string(), sb(14.0), fg);
    let gw = g.size().x;
    lp.galley(pos2(lr.left(), ty - g.size().y / 2.0), g, fg);
    if !chip_text.is_empty() {
        let cg = lp.layout_no_wrap(chip_text.to_string(), font(11.0), p.weak);
        let cr = Rect::from_min_size(pos2(lr.left() + gw + 8.0, ty - 9.0), cg.size() + vec2(12.0, 4.0));
        lp.rect_filled(cr, CornerRadius::same(9), p.track);
        lp.rect_stroke(cr, CornerRadius::same(9), Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
        lp.galley(cr.center() - cg.size() / 2.0, cg, p.weak);
    }
    if !sub.is_empty() {
        lp.text(pos2(lr.left(), rect.top() + 31.0), Align2::LEFT_CENTER, sub, font(12.0), p.weak);
    }
    let br = Rect::from_min_max(pos2(rect.left() + label_w, rect.center().y - 6.0),
                                pos2(rect.right() - time_w - 10.0, rect.center().y + 6.0));
    painter.rect_filled(br, CornerRadius::same(6), p.track);
    let total: i64 = parts.iter().map(|x| x.ms.max(0)).sum();
    if total > 0 {
        let full = br.width() * (total as f32 / max_ms.max(1) as f32).min(1.0);
        let shown: Vec<&Part> = parts.iter().filter(|x| x.ms > 0).collect();
        let mut x = br.left();
        for (i, part) in shown.iter().enumerate() {
            let pw = full * part.ms as f32 / total as f32;
            let gap = if i + 1 < shown.len() && pw > 4.0 { 2.0 } else { 0.0 };
            let r = Rect::from_min_max(pos2(x, br.top()), pos2((x + pw - gap).max(x + 1.5), br.bottom()));
            painter.rect_filled(r, CornerRadius::same(4), part.color);
            x += pw;
        }
    }
    painter.text(pos2(rect.right(), rect.center().y), Align2::RIGHT_CENTER, hm0(total), sb(14.0), fg);
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if total > 0 {
        let title = label.to_string();
        let parts = parts.to_vec();
        resp.on_hover_ui(move |ui| breakdown(ui, &title, &parts))
    } else {
        resp
    }
}

pub struct Col {
    pub label: String,
    pub sub: String,
    /// tooltip title; empty = label and sub
    pub tip: String,
    pub parts: Vec<Part>,
}

/// Axis label: «0», «15 мин», «1 ч», «1,5 ч».
fn hours_text(h: f64) -> String {
    if h < 1e-9 {
        "0".into()
    } else if h < 1.0 - 1e-9 {
        format!("{} мин", (h * 60.0).round() as i64)
    } else if (h - h.round()).abs() < 1e-9 {
        format!("{} ч", h as i64)
    } else {
        format!("{:.1} ч", h).replace('.', ",")
    }
}

/// Stacked columns (one per day or hour) with a time grid and a tooltip per column. The axis goes at least to
/// `floor_ms`. `by_column`: a click picks the whole column, not the series under the pointer.
pub fn columns(ui: &mut Ui, cols: &[Col], height: f32, floor_ms: i64, by_column: bool) -> Option<Click> {
    let p = pal(ui);
    let w = ui.available_width();
    let (rect, area) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
    let plot = Rect::from_min_max(pos2(rect.left() + 48.0, rect.top() + 18.0), pos2(rect.right(), rect.bottom() - 36.0));
    let sum = |c: &Col| c.parts.iter().map(|x| x.ms.max(0)).sum::<i64>();
    let max_ms = cols.iter().map(sum).max().unwrap_or(0).max(floor_ms).max(60_000);
    let max_h = max_ms as f64 / 3.6e6;
    let step = [1.0 / 12.0, 1.0 / 6.0, 0.25, 0.5, 1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 24.0, 48.0, 96.0].into_iter()
        .find(|s| max_h / s <= 4.0 + 1e-9).unwrap_or(200.0);
    let top_h = (max_h / step).ceil().max(1.0) * step;
    let y_of = |h: f64| plot.bottom() - (h / top_h) as f32 * plot.height();
    let painter = ui.painter().clone();
    let mut g = 0.0;
    while g <= top_h + 1e-9 {
        let y = y_of(g);
        painter.line_segment([pos2(plot.left(), y), pos2(plot.right(), y)], Stroke::new(1.0, p.border));
        painter.text(pos2(plot.left() - 10.0, y), Align2::RIGHT_CENTER, hours_text(g), font(11.0), p.weak);
        g += step;
    }
    let n = cols.len().max(1);
    let slot = plot.width() / n as f32;
    let bw = (slot * 0.6).clamp(3.0, 44.0);
    let label_w = cols.iter().map(|c| painter.layout_no_wrap(c.label.clone(), font(12.0), p.text).size().x)
        .fold(0.0, f32::max) + 8.0;
    let every = (label_w.max(20.0) / slot).ceil().max(1.0) as usize;
    let mut click = None;
    for (i, c) in cols.iter().enumerate() {
        let cx = plot.left() + slot * (i as f32 + 0.5);
        let hit = Rect::from_min_max(pos2(cx - slot / 2.0, plot.top()), pos2(cx + slot / 2.0, rect.bottom()));
        let resp = ui.interact(hit, area.id.with(i), Sense::click());
        if resp.hovered() {
            painter.rect_filled(Rect::from_min_max(pos2(cx - slot / 2.0 + 2.0, plot.top() - 14.0),
                                                   pos2(cx + slot / 2.0 - 2.0, plot.bottom())),
                                CornerRadius::same(8), p.track);
        }
        let pointer = resp.hover_pos();
        let mut under = None;
        let shown: Vec<&Part> = c.parts.iter().filter(|x| x.ms > 0).collect();
        let mut y = plot.bottom();
        for (k, part) in shown.iter().enumerate() {
            let hgt = (part.ms as f64 / 3.6e6 / top_h) as f32 * plot.height();
            let r = Rect::from_min_max(pos2(cx - bw / 2.0, y - hgt), pos2(cx + bw / 2.0, y));
            let last = k + 1 == shown.len();
            let cr = if last { CornerRadius { nw: 5, ne: 5, sw: 0, se: 0 } } else { CornerRadius::ZERO };
            painter.rect_filled(r, cr, part.color);
            if !last && hgt > 3.0 {
                painter.line_segment([r.left_top(), r.right_top()], Stroke::new(1.0, p.card));
            }
            if pointer.is_some_and(|q| q.y >= r.top() - 1.0 && q.y <= r.bottom() + 1.0) {
                under = Some(part.name.clone());
            }
            y -= hgt;
        }
        let total = sum(c);
        if total >= 60_000 && slot >= 34.0 {
            painter.text(pos2(cx, y - 4.0), Align2::CENTER_BOTTOM, hm(total), font(11.0), p.weak);
        }
        if i % every == 0 {
            painter.text(pos2(cx, plot.bottom() + 7.0), Align2::CENTER_TOP, &c.label, font(12.0), p.text);
            if slot >= 34.0 && !c.sub.is_empty() {
                painter.text(pos2(cx, plot.bottom() + 22.0), Align2::CENTER_TOP, &c.sub, font(11.0), p.weak);
            }
        }
        if resp.clicked() {
            click = Some(match under.clone() {
                _ if by_column && total > 0 => Click::Column(i),
                Some(name) => Click::Select(name),
                None => Click::Clear,
            });
        }
        let pointing = if by_column { total > 0 } else { under.is_some() };
        let resp = if pointing { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
        if total > 0 {
            let title = if c.tip.is_empty() { format!("{} {}", c.label, c.sub) } else { c.tip.clone() };
            let parts = c.parts.clone();
            resp.on_hover_ui(move |ui| breakdown(ui, &title, &parts));
        }
    }
    click
}

pub struct Span {
    pub s: i64,
    pub e: i64,
    /// series of the span
    pub key: String,
    pub color: Color32,
    pub head: String,
    pub text: String,
}

/// One day as a horizontal strip from the first to the last active hour; tooltip for the piece under the pointer.
pub fn timeline(ui: &mut Ui, spans: &[Span], day_lo: i64) -> Option<Click> {
    let p = pal(ui);
    const H: i64 = 3_600_000;
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 70.0), Sense::click());
    let (Some(first), Some(last)) = (spans.iter().map(|s| s.s).min(), spans.iter().map(|s| s.e).max()) else { return None };
    let mut h0 = ((first - day_lo) / H).clamp(0, 23);
    let mut h1 = ((last - day_lo + H - 1) / H).clamp(h0 + 1, 24);
    while h1 - h0 < 4 {
        if h1 < 24 { h1 += 1 } else { h0 -= 1 }
    }
    let (lo, hi) = (day_lo + h0 * H, day_lo + h1 * H);
    let strip = Rect::from_min_max(pos2(rect.left(), rect.top() + 8.0), pos2(rect.right(), rect.top() + 40.0));
    let x_of = |t: i64| strip.left() + (t - lo) as f32 / (hi - lo) as f32 * strip.width();
    let painter = ui.painter();
    painter.rect_filled(strip, CornerRadius::same(8), p.track);
    let per_h = strip.width() / (h1 - h0) as f32;
    let every = if per_h >= 44.0 { 1 } else if per_h >= 22.0 { 2 } else { 3 };
    for h in h0..=h1 {
        let x = x_of(day_lo + h * H);
        painter.line_segment([pos2(x, strip.bottom() + 2.0), pos2(x, strip.bottom() + 6.0)], Stroke::new(1.0, p.border));
        if (h - h0) % every == 0 {
            painter.text(pos2(x, strip.bottom() + 9.0), Align2::CENTER_TOP, format!("{h:02}:00"), font(11.0), p.weak);
        }
    }
    let inner = strip.shrink2(vec2(0.0, 4.0));
    for s in spans {
        let (a, b) = (x_of(s.s.max(lo)), x_of(s.e.min(hi)));
        let r = Rect::from_min_max(pos2(a, inner.top()), pos2(b.max(a + 1.5), inner.bottom()));
        painter.rect_filled(r, CornerRadius::same(2), s.color);
    }
    let under = resp.hover_pos().filter(|pos| strip.contains(*pos)).and_then(|pos| {
        let t = lo + ((pos.x - strip.left()) / strip.width() * (hi - lo) as f32) as i64;
        let tol = ((hi - lo) as f32 / strip.width() * 2.0) as i64;
        spans.iter().find(|s| s.s - tol <= t && t <= s.e + tol)
    });
    let click = resp.clicked().then(|| match under { Some(s) => Click::Select(s.key.clone()), None => Click::Clear });
    if let Some(s) = under {
        let (head, text) = (s.head.clone(), s.text.clone());
        resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_ui_at_pointer(move |ui| {
            let p = pal(ui);
            ui.label(RichText::new(head).font(sb(13.5)).color(p.text));
            ui.label(RichText::new(text).color(p.weak));
        });
    }
    click
}

// ---------------- tables ----------------

pub struct Row {
    pub label: String,
    /// shown in grey (fallback, or not the selected series)
    pub dim: bool,
    pub vals: Vec<i64>,
}

/// Table of times: one column per head, «Всего» per row, «Итого» per column. `heads`: (name, grey); when some heads
/// are grey, the others are the selection and their caption is in the accent colour.
pub fn table(ui: &mut Ui, id: &str, first: &str, heads: &[(String, bool)], rows: &[Row]) {
    let p = pal(ui);
    let focus = heads.iter().any(|h| h.1);
    let head = |ui: &mut Ui, t: &str, c: Color32| ui.label(RichText::new(t.to_uppercase()).font(sb(11.0)).color(c));
    egui::Grid::new(id).striped(true).spacing([28.0, 8.0]).num_columns(heads.len() + 2).show(ui, |ui| {
        head(ui, first, p.weak);
        for (h, dim) in heads {
            head(ui, h, if focus && !dim { p.accent } else { p.weak });
        }
        head(ui, "Всего", p.weak);
        ui.end_row();
        let mut col = vec![0i64; heads.len()];
        for r in rows {
            let fg = if r.dim { p.weak } else { p.text };
            ui.label(RichText::new(&r.label).color(fg));
            for (j, v) in r.vals.iter().enumerate() {
                col[j] += v;
                let dim = r.dim || heads.get(j).is_some_and(|h| h.1);
                ui.label(RichText::new(hm(*v)).color(if dim { p.weak } else { p.text }));
            }
            ui.label(RichText::new(hm(r.vals.iter().sum())).font(sb(14.0)).color(fg));
            ui.end_row();
        }
        ui.label(RichText::new("Итого").font(sb(14.0)).color(p.text));
        for (j, v) in col.iter().enumerate() {
            ui.label(RichText::new(hm(*v)).font(sb(14.0)).color(if heads[j].1 { p.weak } else { p.text }));
        }
        ui.label(RichText::new(hm(col.iter().sum())).font(sb(14.0)).color(p.text));
        ui.end_row();
    });
}
