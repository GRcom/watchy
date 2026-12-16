//! Own window frame, as Argus has it: no system title bar, the nav row is the title bar. Its empty part moves the
//! window (a double click maximizes or restores it), the window buttons sit at its right end, thin strips along the
//! edges resize the window, and Windows 11 draws rounded corners and a 1 px border (DWM).

use crate::ui::{mix, pal};
use eframe::egui::{
    self, pos2, vec2, Color32, CursorIcon, Id, PointerButton, Rect, ResizeDirection, Sense, Stroke, Ui,
    ViewportCommand,
};
use watchy_core::win32;

/// Height of the title bar (the nav row).
pub const BAR_H: f32 = 44.0;
/// Width of one window button (as Windows draws them).
const BUTTON_W: f32 = 46.0;
/// Width of the three window buttons.
pub const BUTTONS_W: f32 = 3.0 * BUTTON_W;
/// Resize strip along an edge, and the square at a corner.
const EDGE: f32 = 5.0;
const CORNER: f32 = 10.0;
/// Close button hover (Windows close red) and its pressed shade.
const CLOSE_RED: Color32 = Color32::from_rgb(0xC4, 0x2B, 0x1C);
const CLOSE_RED_DOWN: Color32 = Color32::from_rgb(0xA8, 0x25, 0x18);

pub fn maximized(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().maximized.unwrap_or(false))
}

/// The empty part of the title bar: drag moves the window, a double click maximizes or restores it. Call it before
/// the widgets of the bar, so they lie above it.
pub fn drag_area(ui: &mut Ui, rect: Rect) {
    let r = ui.interact(rect, Id::unique("watchy-title-bar"), Sense::click_and_drag());
    if r.double_clicked() {
        let m = maximized(ui.ctx());
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!m));
    } else if r.drag_started_by(PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Button {
    Minimize,
    Maximize,
    Restore,
    Close,
}

/// Minimize, maximize or restore, close: at the right end of `rect` (BUTTONS_W × BAR_H).
pub fn window_buttons(ui: &mut Ui, rect: Rect) {
    let max = if maximized(ui.ctx()) { Button::Restore } else { Button::Maximize };
    let items = [(Button::Minimize, "Свернуть"), (max, if max == Button::Restore { "Свернуть в окно" } else {
        "Развернуть" }), (Button::Close, "Закрыть")];
    for (i, (b, hint)) in items.into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.max.x - BUTTON_W * (3 - i) as f32, rect.min.y), vec2(BUTTON_W, BAR_H));
        if window_button(ui, r, b).on_hover_text(hint).clicked() {
            let ctx = ui.ctx();
            match b {
                Button::Minimize => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
                Button::Maximize => ctx.send_viewport_cmd(ViewportCommand::Maximized(true)),
                Button::Restore => ctx.send_viewport_cmd(ViewportCommand::Maximized(false)),
                Button::Close => ctx.send_viewport_cmd(ViewportCommand::Close),
            }
        }
    }
}

fn window_button(ui: &mut Ui, rect: Rect, b: Button) -> egui::Response {
    let p = pal(ui);
    let resp = ui.interact(rect, Id::unique(("watchy-window-button", b as u8)), Sense::click());
    let down = resp.is_pointer_button_down_on();
    let (bg, ink) = match (b, resp.hovered(), down) {
        (Button::Close, true, true) => (CLOSE_RED_DOWN, Color32::WHITE),
        (Button::Close, true, false) => (CLOSE_RED, Color32::WHITE),
        (_, true, true) => (mix(p.text, p.side, 0.10), p.text),
        (_, true, false) => (p.hover, p.text),
        _ => (Color32::TRANSPARENT, p.text),
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, bg);
    // glyphs 10 px wide, 1 px lines on pixel centres, as the Windows caption buttons
    let px = |v: f32| painter.round_to_pixel_center(v);
    let (cx, cy) = (px(rect.center().x), px(rect.center().y));
    let s = Stroke::new(1.0, ink);
    match b {
        Button::Minimize => {
            painter.line_segment([pos2(cx - 5.0, cy), pos2(cx + 5.0, cy)], s);
        }
        Button::Maximize => {
            painter.rect_stroke(Rect::from_min_max(pos2(cx - 5.0, cy - 5.0), pos2(cx + 5.0, cy + 5.0)), 1.0, s,
                                egui::StrokeKind::Middle);
        }
        Button::Restore => {
            painter.rect_stroke(Rect::from_min_max(pos2(cx - 5.0, cy - 3.0), pos2(cx + 3.0, cy + 5.0)), 1.0, s,
                                egui::StrokeKind::Middle);
            painter.line_segment([pos2(cx - 3.0, cy - 3.0), pos2(cx - 3.0, cy - 5.0)], s);
            painter.line_segment([pos2(cx - 3.0, cy - 5.0), pos2(cx + 5.0, cy - 5.0)], s);
            painter.line_segment([pos2(cx + 5.0, cy - 5.0), pos2(cx + 5.0, cy + 3.0)], s);
            painter.line_segment([pos2(cx + 5.0, cy + 3.0), pos2(cx + 3.0, cy + 3.0)], s);
        }
        Button::Close => {
            painter.line_segment([pos2(cx - 5.0, cy - 5.0), pos2(cx + 5.0, cy + 5.0)], s);
            painter.line_segment([pos2(cx - 5.0, cy + 5.0), pos2(cx + 5.0, cy - 5.0)], s);
        }
    }
    resp
}

/// Resize strips along the window edges, above everything else; call at the end of the frame. Nothing while the
/// window is maximized or full screen.
pub fn resize_edges(ctx: &egui::Context) {
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false)) {
        return;
    }
    let r = ctx.content_rect();
    let (l, t, rr, b) = (r.min.x, r.min.y, r.max.x, r.max.y);
    use ResizeDirection as D;
    // edges first, corners last: the widget added last wins where they overlap
    let strips = [
        (Rect::from_min_max(pos2(l, t), pos2(rr, t + EDGE)), D::North, CursorIcon::ResizeNorth),
        (Rect::from_min_max(pos2(l, b - EDGE), pos2(rr, b)), D::South, CursorIcon::ResizeSouth),
        (Rect::from_min_max(pos2(l, t), pos2(l + EDGE, b)), D::West, CursorIcon::ResizeWest),
        (Rect::from_min_max(pos2(rr - EDGE, t), pos2(rr, b)), D::East, CursorIcon::ResizeEast),
        (Rect::from_min_max(pos2(l, t), pos2(l + CORNER, t + CORNER)), D::NorthWest, CursorIcon::ResizeNorthWest),
        (Rect::from_min_max(pos2(rr - CORNER, t), pos2(rr, t + CORNER)), D::NorthEast, CursorIcon::ResizeNorthEast),
        (Rect::from_min_max(pos2(l, b - CORNER), pos2(l + CORNER, b)), D::SouthWest, CursorIcon::ResizeSouthWest),
        (Rect::from_min_max(pos2(rr - CORNER, b - CORNER), pos2(rr, b)), D::SouthEast, CursorIcon::ResizeSouthEast),
    ];
    egui::Area::new(Id::unique("watchy-resize-edges")).order(egui::Order::Foreground).fixed_pos(r.min)
        .show(ctx, |ui| {
            let pressed = ui.input(|i| i.pointer.primary_pressed());
            for (i, (rect, dir, icon)) in strips.into_iter().enumerate() {
                let resp = ui.interact(rect, Id::unique(("watchy-resize", i)), Sense::drag());
                if resp.hovered() {
                    ctx.set_cursor_icon(icon);
                    if pressed {
                        ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
                    }
                }
            }
        });
}

/// Windows 11 corners and border of the own window: set once the window exists, again when the border colour
/// changes (theme).
#[derive(Default)]
pub struct Dwm {
    hwnd: isize,
    border: Option<Color32>,
}

impl Dwm {
    pub fn sync(&mut self, title: &str, border: Color32) {
        if self.hwnd == 0 {
            self.hwnd = win32::own_window(title);
        }
        if self.hwnd != 0 && self.border != Some(border) {
            let rgb = (border.r() as u32) << 16 | (border.g() as u32) << 8 | border.b() as u32;
            win32::dwm_frame(self.hwnd, Some(rgb));
            self.border = Some(border);
        }
    }
}
