//! Fluent-style controls drawn by hand: command bar buttons, nav items,
//! search box, check boxes, radio buttons, drop-downs and menu items.

use super::icons::{self, Icon};
use super::theme::{Palette, font, over, semibold};
use eframe::egui::{self, Align2, Color32, CornerRadius, CursorIcon, Id, Rect, Response, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, pos2, vec2};

pub fn text_width(ui: &Ui, text: &str, f: egui::FontId) -> f32 {
    ui.painter().layout_no_wrap(text.to_string(), f, Color32::WHITE).size().x
}

/// Subtle (transparent) square icon button.
pub fn icon_button(ui: &mut Ui, p: &Palette, icon: Icon, size: Vec2, icon_size: f32, enabled: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let painter = ui.painter();
    if enabled && resp.is_pointer_button_down_on() {
        painter.rect_filled(rect, 4, p.pressed);
    } else if enabled && resp.hovered() {
        painter.rect_filled(rect, 4, p.hover);
    }
    icons::paint(painter, icon, Rect::from_center_size(rect.center(), Vec2::splat(icon_size)), if enabled { p.text } else { p.disabled });
    resp
}

/// Command bar button: icon + label, transparent background.
pub fn command_button(ui: &mut Ui, p: &Palette, icon: Icon, label: &str, enabled: bool, show_label: bool) -> Response {
    let f = font(13.0);
    let tw = if show_label { text_width(ui, label, f.clone()) } else { 0.0 };
    let w = if show_label { 12.0 + 16.0 + 8.0 + tw + 12.0 } else { 40.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 32.0), if enabled { Sense::click() } else { Sense::hover() });
    let painter = ui.painter();
    if enabled && resp.is_pointer_button_down_on() {
        painter.rect_filled(rect, 4, p.pressed);
    } else if enabled && resp.hovered() {
        painter.rect_filled(rect, 4, p.hover);
    }
    let color = if enabled { p.text } else { p.disabled };
    let ix = if show_label { rect.min.x + 12.0 + 8.0 } else { rect.center().x };
    icons::paint(painter, icon, Rect::from_center_size(pos2(ix, rect.center().y), Vec2::splat(16.0)), color);
    if show_label {
        painter.text(pos2(rect.min.x + 36.0, rect.center().y), Align2::LEFT_CENTER, label, f, color);
    }
    let resp = if !show_label { resp.on_hover_text(label) } else { resp };
    resp
}

/// Left navigation item with the accent "pill" when selected.
pub fn nav_item(ui: &mut Ui, p: &Palette, icon: Icon, label: &str, selected: bool, expanded: bool, width: f32) -> Response {
    let (outer, resp) = ui.allocate_exact_size(vec2(width, 40.0), Sense::click());
    let rect = Rect::from_min_max(pos2(outer.min.x + 4.0, outer.min.y + 2.0), pos2(outer.max.x - 4.0, outer.max.y - 2.0));
    let painter = ui.painter();
    if resp.is_pointer_button_down_on() {
        painter.rect_filled(rect, 4, p.pressed);
    } else if selected || resp.hovered() {
        painter.rect_filled(rect, 4, if selected && resp.hovered() { over(p.base, p.pressed) } else { p.hover });
    }
    if selected {
        let pill = Rect::from_center_size(pos2(rect.min.x + 1.5, rect.center().y), vec2(3.0, 16.0));
        painter.rect_filled(pill, 2, p.accent);
    }
    icons::paint(painter, icon, Rect::from_center_size(pos2(rect.min.x + 20.0, rect.center().y), Vec2::splat(16.0)), p.text);
    if expanded {
        painter.text(pos2(rect.min.x + 44.0, rect.center().y), Align2::LEFT_CENTER, label, font(14.0), p.text);
    }
    if !expanded { resp.on_hover_text(label) } else { resp }
}

/// The title bar search box. Returns the TextEdit response.
pub fn search_box(ui: &mut Ui, p: &Palette, text: &mut String, rect: Rect, id: Id) -> Response {
    let painter = ui.painter();
    let focused = ui.memory(|m| m.has_focus(id));
    let hovered = ui.rect_contains_pointer(rect);
    let fill = if focused { p.input_bg } else if hovered { over(p.control, p.hover) } else { p.control };
    painter.rect_filled(rect, 4, fill);
    painter.rect_stroke(rect, 4, Stroke::new(1.0, p.control_stroke), StrokeKind::Inside);
    if focused {
        let line = Rect::from_min_max(pos2(rect.min.x + 1.0, rect.max.y - 2.0), pos2(rect.max.x - 1.0, rect.max.y - 0.0));
        painter.rect_filled(line, CornerRadius { nw: 0, ne: 0, sw: 4, se: 4 }, p.accent);
    }
    icons::paint(painter, Icon::Search, Rect::from_center_size(pos2(rect.min.x + 18.0, rect.center().y), Vec2::splat(14.0)), p.text2);
    let edit_rect = Rect::from_min_max(pos2(rect.min.x + 34.0, rect.min.y + 1.0), pos2(rect.max.x - 30.0, rect.max.y - 1.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(edit_rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let hint = egui::RichText::new("Type a name, publisher, or PID to search").color(p.text2).font(font(13.0));
    let resp = TextEdit::singleline(text)
        .id(id)
        .hint_text(hint)
        .frame(egui::Frame::NONE)
        .font(font(13.0))
        .text_color(p.text)
        .desired_width(edit_rect.width())
        .vertical_align(egui::Align::Center)
        .show(&mut child)
        .response
        .response;
    if !text.is_empty() {
        let cr = Rect::from_center_size(pos2(rect.max.x - 16.0, rect.center().y), vec2(24.0, 22.0));
        let r = ui.interact(cr, id.with("clear"), Sense::click());
        if r.hovered() {
            ui.painter().rect_filled(cr, 4, p.hover);
        }
        icons::paint(ui.painter(), Icon::Close, Rect::from_center_size(cr.center(), Vec2::splat(10.0)), p.text2);
        if r.clicked() {
            text.clear();
        }
    }
    resp
}

/// Standard / accent push buttons used in dialogs.
pub fn button(ui: &mut Ui, p: &Palette, label: &str, accent: bool, enabled: bool, min_w: f32) -> Response {
    let f = font(13.0);
    let w = (text_width(ui, label, f.clone()) + 32.0).max(min_w);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 32.0), if enabled { Sense::click() } else { Sense::hover() });
    let painter = ui.painter();
    let down = enabled && resp.is_pointer_button_down_on();
    let hov = enabled && resp.hovered();
    if accent {
        let fill = if !enabled { p.disabled } else if down { p.accent.gamma_multiply(0.85) } else if hov { p.accent_hover } else { p.accent };
        painter.rect_filled(rect, 4, fill);
        painter.text(rect.center(), Align2::CENTER_CENTER, label, f, p.on_accent);
    } else {
        let fill = if down { over(p.control, p.pressed) } else if hov { p.control_hover } else { p.control };
        painter.rect_filled(rect, 4, fill);
        painter.rect_stroke(rect, 4, Stroke::new(1.0, p.control_stroke), StrokeKind::Inside);
        painter.hline(rect.min.x + 4.0..=rect.max.x - 4.0, rect.max.y - 0.5, Stroke::new(1.0, p.control_bottom));
        painter.text(rect.center(), Align2::CENTER_CENTER, label, f, if enabled { p.text } else { p.disabled });
    }
    if hov {
        ui.ctx().set_cursor_icon(CursorIcon::Default);
    }
    resp
}

pub fn checkbox(ui: &mut Ui, p: &Palette, value: &mut bool, label: &str) -> Response {
    let f = font(13.0);
    let tw = text_width(ui, label, f.clone());
    let (rect, mut resp) = ui.allocate_exact_size(vec2(20.0 + 8.0 + tw + 4.0, 32.0), Sense::click());
    if resp.clicked() {
        *value = !*value;
        resp.mark_changed();
    }
    let painter = ui.painter();
    let b = Rect::from_center_size(pos2(rect.min.x + 10.0, rect.center().y), vec2(20.0, 20.0));
    if *value {
        painter.rect_filled(b, 4, if resp.hovered() { p.accent_hover } else { p.accent });
        icons::paint(painter, Icon::Check, b.shrink(4.0), p.on_accent);
    } else {
        painter.rect_filled(b, 4, if resp.hovered() { over(p.control, p.hover) } else { p.control });
        painter.rect_stroke(b, 4, Stroke::new(1.0, p.text3), StrokeKind::Inside);
    }
    painter.text(pos2(b.max.x + 8.0, rect.center().y), Align2::LEFT_CENTER, label, f, p.text);
    resp
}

pub fn radio(ui: &mut Ui, p: &Palette, selected: bool, label: &str) -> Response {
    let f = font(13.0);
    let tw = text_width(ui, label, f.clone());
    let (rect, resp) = ui.allocate_exact_size(vec2(20.0 + 8.0 + tw + 4.0, 32.0), Sense::click());
    let painter = ui.painter();
    let c = pos2(rect.min.x + 10.0, rect.center().y);
    if selected {
        painter.circle_filled(c, 10.0, p.accent);
        painter.circle_filled(c, if resp.hovered() { 5.0 } else { 4.0 }, p.on_accent);
    } else {
        painter.circle_filled(c, 10.0, if resp.hovered() { over(p.control, p.hover) } else { p.control });
        painter.circle_stroke(c, 9.5, Stroke::new(1.0, p.text3));
    }
    painter.text(pos2(c.x + 18.0, rect.center().y), Align2::LEFT_CENTER, label, f, p.text);
    resp
}

/// Combo box styled like a WinUI ComboBox. Returns the newly picked index.
pub fn dropdown(ui: &mut Ui, p: &Palette, id: Id, current: usize, options: &[&str], width: f32) -> Option<usize> {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    let painter = ui.painter();
    let fill = if resp.hovered() { p.control_hover } else { p.control };
    painter.rect_filled(rect, 4, fill);
    painter.rect_stroke(rect, 4, Stroke::new(1.0, p.control_stroke), StrokeKind::Inside);
    painter.hline(rect.min.x + 4.0..=rect.max.x - 4.0, rect.max.y - 0.5, Stroke::new(1.0, p.control_bottom));
    painter.text(pos2(rect.min.x + 11.0, rect.center().y), Align2::LEFT_CENTER, options.get(current).copied().unwrap_or(""), font(13.0), p.text);
    icons::paint(painter, Icon::ChevronDown, Rect::from_center_size(pos2(rect.max.x - 18.0, rect.center().y), Vec2::splat(10.0)), p.text2);
    let mut picked = None;
    let popup_id = id.with("popup");
    if resp.clicked() {
        egui::Popup::toggle_id(ui.ctx(), popup_id);
    }
    egui::Popup::from_response(&resp)
        .id(popup_id)
        .open_memory(None)
        .width(width)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClick)
        .show(|ui| {
            ui.set_min_width(width - 8.0);
            for (i, o) in options.iter().enumerate() {
                if menu_item(ui, p, None, o, true, Some(i == current)) {
                    picked = Some(i);
                }
            }
        });
    picked
}

/// A menu entry. `check`: Some(true) shows a check mark. Closes the menu when clicked.
pub fn menu_item(ui: &mut Ui, p: &Palette, icon: Option<Icon>, label: &str, enabled: bool, check: Option<bool>) -> bool {
    let w = ui.available_width().max(180.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 30.0), if enabled { Sense::click() } else { Sense::hover() });
    let painter = ui.painter();
    if enabled && resp.hovered() {
        painter.rect_filled(rect, 4, p.hover);
    }
    let color = if enabled { p.text } else { p.disabled };
    let mut x = rect.min.x + 12.0;
    if let Some(c) = check {
        if c {
            icons::paint(painter, Icon::Check, Rect::from_center_size(pos2(x + 6.0, rect.center().y), Vec2::splat(12.0)), color);
        }
        x += 24.0;
    }
    if let Some(i) = icon {
        icons::paint(painter, i, Rect::from_center_size(pos2(x + 7.0, rect.center().y), Vec2::splat(15.0)), color);
        x += 28.0;
    } else if check.is_none() {
        x += 0.0;
    }
    painter.text(pos2(x, rect.center().y), Align2::LEFT_CENTER, label, font(13.0), color);
    let clicked = enabled && resp.clicked();
    if clicked {
        ui.close();
    }
    clicked
}

pub fn menu_separator(ui: &mut Ui, p: &Palette) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 9.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, p.divider));
}

/// Submenu entry (label + chevron) that opens a nested menu.
pub fn submenu(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.menu_button(label, |ui| {
        ui.set_min_width(180.0);
        add(ui);
    });
}

pub fn heading(ui: &mut Ui, p: &Palette, text: &str, size: f32) {
    let g = ui.painter().layout_no_wrap(text.to_string(), semibold(size), p.text);
    let (rect, _) = ui.allocate_exact_size(g.size(), Sense::hover());
    ui.painter().galley(rect.min, g, p.text);
}

pub fn label(ui: &mut Ui, text: &str, size: f32, color: Color32) -> Response {
    let g = ui.painter().layout_no_wrap(text.to_string(), font(size), color);
    let (rect, resp) = ui.allocate_exact_size(g.size(), Sense::hover());
    ui.painter().galley(rect.min, g, color);
    resp
}
