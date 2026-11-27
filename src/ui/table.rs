//! Virtualized, sortable, resizable table in the Task Manager style.

use super::icons::{self, Icon};
use super::theme::{Palette, font, semibold};
use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Galley, Id, Painter, Rect, Response, ScrollArea, Sense, Stroke, Ui, UiBuilder, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone)]
pub struct Col {
    pub id: &'static str,
    pub label: String,
    pub top: Option<String>,
    pub right: bool,
    pub width: f32,
    pub heat: f32,
    pub desc_first: bool,
}

impl Col {
    pub fn new(id: &'static str, label: impl Into<String>, width: f32) -> Self {
        Self { id, label: label.into(), top: None, right: false, width, heat: 0.0, desc_first: false }
    }
    pub fn right(mut self) -> Self {
        self.right = true;
        self.desc_first = true;
        self
    }
    pub fn top(mut self, t: Option<String>) -> Self {
        self.top = t;
        self
    }
    pub fn heat(mut self, h: f32) -> Self {
        self.heat = h;
        self
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct TableState {
    pub widths: BTreeMap<String, f32>,
    pub sort: Option<(String, bool)>,
    /// One-shot request to scroll the body to this y offset.
    #[serde(skip)]
    pub scroll_to: Option<f32>,
}

impl TableState {
    pub fn with_sort(col: &str, asc: bool) -> Self {
        Self { widths: BTreeMap::new(), sort: Some((col.to_string(), asc)), scroll_to: None }
    }
    pub fn sort_col(&self) -> Option<&str> {
        self.sort.as_ref().map(|s| s.0.as_str())
    }
    pub fn ascending(&self) -> bool {
        self.sort.as_ref().map(|s| s.1).unwrap_or(true)
    }
}

pub struct RowInfo<'a> {
    pub index: usize,
    pub rect: Rect,
    pub cells: &'a [Rect],
    pub resp: Response,
}

pub struct TableOut {
    pub sort_changed: bool,
    pub empty_clicked: bool,
}

pub const PAD: f32 = 10.0;

pub fn galley(ui: &Ui, text: &str, font: FontId, color: Color32, max_w: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = TextWrapping { max_width: max_w.max(1.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    ui.painter().layout_job(job)
}

/// Draw single-line text clipped with an ellipsis, vertically centered in `rect`.
pub fn cell_text(ui: &Ui, painter: &Painter, rect: Rect, text: &str, font: FontId, color: Color32, right: bool) {
    let g = galley(ui, text, font, color, rect.width() - PAD * 2.0);
    let y = rect.center().y - g.size().y / 2.0;
    let x = if right { rect.max.x - PAD - g.size().x } else { rect.min.x + PAD };
    painter.galley(pos2(x, y), g, color);
}

pub fn row_bg(painter: &Painter, rect: Rect, p: &Palette, selected: bool, hovered: bool) {
    if selected {
        painter.rect_filled(rect, 0, p.row_selected);
    } else if hovered {
        painter.rect_filled(rect, 0, p.row_hover);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn table(
    ui: &mut Ui,
    p: &Palette,
    id: Id,
    cols: &[Col],
    st: &mut TableState,
    header_h: f32,
    rows: &[(u64, f32)],
    mut paint_row: impl FnMut(&mut Ui, &RowInfo),
    mut header_menu: impl FnMut(&mut Ui),
) -> TableOut {
    let full = ui.available_rect_before_wrap();
    ui.allocate_rect(full, Sense::hover());
    let widths: Vec<f32> = cols.iter().map(|c| st.widths.get(c.id).copied().unwrap_or(c.width).max(36.0)).collect();
    let total_w: f32 = widths.iter().sum();
    let header_rect = Rect::from_min_size(full.min, vec2(full.width(), header_h));
    let body_rect = Rect::from_min_max(pos2(full.min.x, header_rect.max.y), full.max);

    let mut offsets = Vec::with_capacity(rows.len());
    let mut y = 0.0;
    for r in rows {
        offsets.push(y);
        y += r.1;
    }
    let total_h = y;
    let mut out = TableOut { sort_changed: false, empty_clicked: false };

    let mut body_ui = ui.new_child(UiBuilder::new().max_rect(body_rect).id_salt(id.with("body")));
    body_ui.spacing_mut().item_spacing = Vec2::ZERO;
    let mut area = ScrollArea::both().id_salt(id.with("scroll")).auto_shrink([false, false]);
    if let Some(y) = st.scroll_to.take() {
        area = area.vertical_scroll_offset(y);
    }
    let scroll = area
        .show_viewport(&mut body_ui, |ui, vp| {
            let content_w = total_w.max(ui.available_width());
            let content_h = total_h.max(ui.available_height());
            let origin = ui.min_rect().min;
            let bg = ui.interact(Rect::from_min_size(origin, vec2(content_w, content_h)), id.with("bg"), Sense::click());
            if bg.clicked() {
                out.empty_clicked = true;
            }
            let start = offsets.partition_point(|&o| o < vp.min.y).saturating_sub(1);
            let mut cells = Vec::with_capacity(cols.len());
            let mut i = start;
            while i < rows.len() && offsets[i] < vp.max.y {
                let rect = Rect::from_min_size(origin + vec2(0.0, offsets[i]), vec2(content_w, rows[i].1));
                cells.clear();
                let mut x = rect.min.x;
                for (ci, w) in widths.iter().enumerate() {
                    let w = if ci + 1 == widths.len() { (rect.max.x - x).max(*w) } else { *w };
                    cells.push(Rect::from_min_size(pos2(x, rect.min.y), vec2(w, rect.height())));
                    x += w;
                }
                let resp = ui.interact(rect, id.with(("row", rows[i].0)), Sense::click());
                paint_row(ui, &RowInfo { index: i, rect, cells: &cells, resp });
                i += 1;
            }
            ui.set_min_size(vec2(content_w, content_h));
        });
    let xoff = scroll.state.offset().x;

    // ---- header (drawn after the body so we know the horizontal offset)
    let painter = ui.painter_at(header_rect);
    painter.rect_filled(header_rect, 0, p.layer);
    let mut x = header_rect.min.x - xoff;
    let label_font = font(12.0);
    let top_font = semibold(15.0);
    for (ci, c) in cols.iter().enumerate() {
        let w = widths[ci];
        let cell = Rect::from_min_size(pos2(x, header_rect.min.y), vec2(w, header_h));
        x += w;
        let vis = cell.intersect(header_rect);
        if vis.width() <= 0.0 {
            continue;
        }
        let resp = ui.interact(vis, id.with(("h", c.id)), Sense::click());
        if c.heat > 0.0 {
            painter.rect_filled(cell, 0, p.heat(c.heat));
        }
        if resp.hovered() {
            painter.rect_filled(cell, 0, p.hover);
        }
        // separator
        painter.vline(cell.max.x - 0.5, cell.min.y + 4.0..=cell.max.y - 4.0, Stroke::new(1.0, p.divider));
        let sorted = st.sort.as_ref().filter(|s| s.0 == c.id).map(|s| s.1);
        if let Some(asc) = sorted {
            let r = Rect::from_center_size(pos2(cell.center().x, cell.min.y + 7.0), vec2(9.0, 9.0));
            icons::paint(&painter, if asc { Icon::ChevronUp } else { Icon::ChevronDown }, r, p.text2);
        }
        let inner = cell.shrink2(vec2(PAD, 0.0));
        let lg = galley(ui, &c.label, label_font.clone(), p.text2, inner.width());
        let (lx, align) = if c.right { (inner.max.x - lg.size().x, Align2::RIGHT_BOTTOM) } else { (inner.min.x, Align2::LEFT_BOTTOM) };
        let _ = align;
        if let Some(t) = &c.top {
            let ly = cell.max.y - 8.0 - lg.size().y;
            painter.galley(pos2(lx, ly), lg.clone(), p.text2);
            let tg = galley(ui, t, top_font.clone(), p.text, inner.width());
            let tx = if c.right { inner.max.x - tg.size().x } else { inner.min.x };
            painter.galley(pos2(tx, ly - tg.size().y + 1.0), tg, p.text);
        } else {
            let ly = if header_h > 40.0 { cell.max.y - 8.0 - lg.size().y } else { cell.center().y - lg.size().y / 2.0 + 2.0 };
            painter.galley(pos2(lx, ly), lg, p.text2);
        }
        if resp.clicked() {
            let asc = match &st.sort {
                Some((col, asc)) if col == c.id => !asc,
                _ => !c.desc_first,
            };
            st.sort = Some((c.id.to_string(), asc));
            out.sort_changed = true;
        }
        resp.context_menu(|ui| header_menu(ui));
        // resize grip
        let grip = Rect::from_center_size(pos2(cell.max.x, cell.center().y), vec2(8.0, header_h)).intersect(header_rect);
        let gr = ui.interact(grip, id.with(("grip", c.id)), Sense::drag());
        if gr.hovered() || gr.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeColumn);
        }
        if gr.dragged() {
            let nw = (w + gr.drag_delta().x).max(36.0);
            st.widths.insert(c.id.to_string(), nw);
        }
        if gr.double_clicked() {
            st.widths.remove(c.id);
        }
    }
    // remaining header area
    if x < header_rect.max.x {
        let rest = Rect::from_min_max(pos2(x.max(header_rect.min.x), header_rect.min.y), header_rect.max);
        let r = ui.interact(rest, id.with("hrest"), Sense::click());
        r.context_menu(|ui| header_menu(ui));
    }
    painter.hline(header_rect.x_range(), header_rect.max.y - 0.5, Stroke::new(1.0, p.divider));
    out
}

/// Expand/collapse chevron hit-target inside a cell. Returns true if clicked.
pub fn expander(ui: &mut Ui, painter: &Painter, center: egui::Pos2, id: Id, expanded: bool, p: &Palette) -> bool {
    let r = Rect::from_center_size(center, vec2(20.0, 20.0));
    let resp = ui.interact(r, id, Sense::click());
    if resp.hovered() {
        painter.rect_filled(r, 4, p.hover);
    }
    icons::paint(painter, if expanded { Icon::ChevronDown } else { Icon::ChevronRight }, Rect::from_center_size(center, vec2(10.0, 10.0)), p.text2);
    resp.clicked()
}
