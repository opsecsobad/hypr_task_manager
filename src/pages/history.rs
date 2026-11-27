//! App history page: accumulated CPU time / network / disk per app.

use crate::app::{Action, Ctx, command_bar};
use crate::sys::AppHistEntry;
use crate::ui::controls;
use crate::ui::format;
use crate::ui::icons::Icon;
use crate::ui::table::{self, Col, RowInfo, cell_text, row_bg};
use crate::ui::theme::{font, over};
use eframe::egui::{Align2, Id, Rect, Sense, Ui, UiBuilder, Vec2, pos2, vec2};

#[derive(Default)]
pub struct State {
    selected: Option<String>,
}

impl State {
    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Ctx) {
        let p = cx.p.clone();
        let snap = cx.snap;
        command_bar(ui, &p, "App history", |ui, labels| {
            if controls::command_button(ui, &p, Icon::Trash, "Delete usage history", true, labels).clicked() {
                cx.actions.push(Action::ClearHistory);
            }
            if controls::command_button(ui, &p, Icon::RunTask, "Run new task", true, labels).clicked() {
                cx.actions.push(Action::RunTask);
            }
        });
        // Info line, like "Resource usage since 11/27/2026 for current user account."
        let r = ui.available_rect_before_wrap();
        let info = Rect::from_min_size(r.min, vec2(r.width(), 30.0));
        ui.allocate_rect(info, Sense::hover());
        let since = format::date(snap.app_history.since);
        ui.painter().text(pos2(info.min.x + 24.0, info.center().y), Align2::LEFT_CENTER, format!("Resource usage since {since} for current user account."), font(13.0), p.text2);
        let _ = UiBuilder::new();

        let all = cx.s.history_all;
        let mut list: Vec<(&String, &AppHistEntry)> = snap.app_history.entries.iter().filter(|(_, e)| (all || e.is_app) && cx.matches(&e.name)).collect();
        let col = cx.s.history_table.sort_col().unwrap_or("name").to_string();
        let asc = cx.s.history_table.ascending();
        list.sort_by(|a, b| {
            let o = match col.as_str() {
                "cpu" => a.1.cpu_time.partial_cmp(&b.1.cpu_time).unwrap_or(std::cmp::Ordering::Equal),
                "net" => a.1.net_bytes.cmp(&b.1.net_bytes),
                "disk" => a.1.disk_bytes.cmp(&b.1.disk_bytes),
                _ => std::cmp::Ordering::Equal,
            }
            .then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase()));
            if asc { o } else { o.reverse() }
        });
        let max_cpu = list.iter().map(|e| e.1.cpu_time).fold(1.0, f64::max);
        let max_net = list.iter().map(|e| e.1.net_bytes).max().unwrap_or(1).max(1) as f64;
        let max_disk = list.iter().map(|e| e.1.disk_bytes).max().unwrap_or(1).max(1) as f64;
        let cols = vec![
            Col::new("name", "Name", 320.0),
            Col::new("cpu", "CPU time", 110.0).right(),
            Col::new("net", "Network", 110.0).right(),
            Col::new("disk", "Disk", 110.0).right(),
        ];
        let rows: Vec<(u64, f32)> = list.iter().enumerate().map(|(i, _)| (i as u64, 28.0)).collect();
        let mut new_sel = self.selected.clone();
        let mut actions = Vec::new();
        table::table(
            ui,
            &p,
            Id::new("history_table"),
            &cols,
            &mut cx.s.history_table,
            38.0,
            &rows,
            |ui, ri: &RowInfo| {
                let (key, e) = list[ri.index];
                let painter = ui.painter().clone();
                let selected = self.selected.as_deref() == Some(key.as_str());
                let hovered = ri.resp.hovered();
                let mb = |b: u64| format!("{:.1} MB", b as f64 / 1_048_576.0);
                let heats = [(e.cpu_time / max_cpu).sqrt() as f32, (e.net_bytes as f64 / max_net).sqrt() as f32, (e.disk_bytes as f64 / max_disk).sqrt() as f32];
                for (ci, c) in cols.iter().enumerate() {
                    let cell = ri.cells[ci];
                    if ci > 0 {
                        let h = p.heat(heats[ci - 1] * 0.8);
                        let h = if selected { over(h, p.row_selected) } else if hovered { over(h, p.row_hover) } else { h };
                        painter.rect_filled(cell, 0, h);
                    } else {
                        row_bg(&painter, cell, &p, selected, hovered);
                    }
                    match c.id {
                        "name" => {
                            super::processes::paint_icon(ui, &painter, e.icon.as_deref(), false, Rect::from_center_size(pos2(cell.min.x + 22.0, cell.center().y), Vec2::splat(16.0)), &p);
                            cell_text(ui, &painter, Rect::from_min_max(pos2(cell.min.x + 30.0, cell.min.y), cell.max), &e.name, font(12.5), p.text, false);
                        }
                        "cpu" => cell_text(ui, &painter, cell, &format::cpu_time(e.cpu_time), font(12.5), p.text, true),
                        "net" => cell_text(ui, &painter, cell, &mb(e.net_bytes), font(12.5), p.text, true),
                        "disk" => cell_text(ui, &painter, cell, &mb(e.disk_bytes), font(12.5), p.text, true),
                        _ => {}
                    }
                }
                if ri.resp.clicked() || ri.resp.secondary_clicked() {
                    new_sel = Some(key.clone());
                }
                ri.resp.context_menu(|ui| {
                    ui.set_min_width(200.0);
                    if controls::menu_item(ui, &p, Some(Icon::Globe), "Search online", true, None) {
                        actions.push(Action::SearchOnline(e.name.clone()));
                    }
                });
            },
            |_ui| {},
        );
        self.selected = new_sel;
        cx.actions.extend(actions);
    }
}
