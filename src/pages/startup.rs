//! Startup apps page: XDG autostart + Hyprland exec-once entries.

use crate::app::{Action, Ctx, command_bar};
use crate::sys::startup::{self, StartupItem};
use crate::ui::controls::{self, menu_item, menu_separator};
use crate::ui::icons::Icon;
use crate::ui::table::{self, Col, RowInfo, cell_text, row_bg};
use crate::ui::theme::font;
use eframe::egui::{Align2, Id, Rect, Sense, Ui, Vec2, pos2, vec2};
use std::sync::{Arc, Mutex};

type Loaded = (Vec<StartupItem>, Option<f64>);

#[derive(Default)]
pub struct State {
    items: Option<Vec<StartupItem>>,
    bios: Option<f64>,
    loading: Option<Arc<Mutex<Option<Loaded>>>>,
    selected: Option<String>,
}

pub const ALL_COLS: &[(&str, &str, f32)] = &[
    ("name", "Name", 280.0),
    ("publisher", "Publisher", 200.0),
    ("status", "Status", 110.0),
    ("impact", "Startup impact", 130.0),
    ("kind", "Startup type", 150.0),
    ("running", "Running now", 110.0),
    ("cmdline", "Command line", 380.0),
];

impl State {
    pub fn reload(&mut self) {
        self.items = None;
        self.loading = None;
    }

    fn ensure_loaded(&mut self, cx: &Ctx) {
        if self.items.is_some() {
            return;
        }
        if let Some(l) = &self.loading {
            let taken = l.lock().unwrap().take();
            if let Some((items, bios)) = taken {
                self.items = Some(items);
                self.bios = bios;
                self.loading = None;
            }
            return;
        }
        let slot = Arc::new(Mutex::new(None));
        let slot2 = slot.clone();
        let db = cx.snap.db.clone();
        let mut running: Vec<String> = cx.snap.procs.iter().map(|p| p.name.clone()).collect();
        running.sort();
        running.dedup();
        std::thread::spawn(move || {
            let items = startup::load(&db, &running);
            let bios = startup::bios_time();
            *slot2.lock().unwrap() = Some((items, bios));
        });
        self.loading = Some(slot);
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Ctx) {
        self.ensure_loaded(cx);
        if self.loading.is_some() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }
        let p = cx.p.clone();
        let items: Vec<StartupItem> = self.items.clone().unwrap_or_default();
        let sel = self.selected.as_ref().and_then(|k| items.iter().find(|i| &i.key == k)).cloned();
        let mut reload = false;
        command_bar(ui, &p, "Startup apps", |ui, labels| {
            if controls::command_button(ui, &p, Icon::Info, "Properties", sel.is_some(), labels).clicked() {
                cx.actions.push(Action::StartupProperties(sel.clone().unwrap()));
            }
            let enabled = sel.as_ref().map(|s| s.enabled).unwrap_or(false);
            if controls::command_button(ui, &p, Icon::Block, "Disable", sel.is_some() && enabled, labels).clicked() {
                cx.actions.push(Action::StartupToggle(sel.clone().unwrap(), false));
            }
            if controls::command_button(ui, &p, Icon::Check, "Enable", sel.is_some() && !enabled, labels).clicked() {
                cx.actions.push(Action::StartupToggle(sel.clone().unwrap(), true));
            }
            if controls::command_button(ui, &p, Icon::Restart, "Refresh", true, false).clicked() {
                reload = true;
            }
            if controls::command_button(ui, &p, Icon::RunTask, "Run new task", true, labels).clicked() {
                cx.actions.push(Action::RunTask);
            }
        });
        if reload {
            self.reload();
        }
        // "Last BIOS time" line
        let r = ui.available_rect_before_wrap();
        let info = Rect::from_min_size(r.min, vec2(r.width(), 26.0));
        ui.allocate_rect(info, Sense::hover());
        if let Some(b) = self.bios {
            ui.painter().text(pos2(info.max.x - 24.0, info.center().y), Align2::RIGHT_CENTER, format!("Last BIOS time:  {b:.1} seconds"), font(13.0), p.text2);
        }
        if self.items.is_none() {
            ui.painter().text(pos2(info.min.x + 24.0, info.center().y), Align2::LEFT_CENTER, "Loading startup apps…", font(13.0), p.text2);
        }

        let mut list: Vec<&StartupItem> = items.iter().filter(|i| cx.matches(&i.name) || cx.matches(&i.publisher) || cx.matches(&i.command)).collect();
        let col = cx.s.startup_table.sort_col().unwrap_or("name").to_string();
        let asc = cx.s.startup_table.ascending();
        let impact_rank = |s: &str| match s {
            "High" => 4,
            "Medium" => 3,
            "Low" => 2,
            "Not measured" => 1,
            _ => 0,
        };
        list.sort_by(|a, b| {
            let o = match col.as_str() {
                "publisher" => a.publisher.to_lowercase().cmp(&b.publisher.to_lowercase()),
                "status" => a.enabled.cmp(&b.enabled),
                "impact" => impact_rank(&a.impact).cmp(&impact_rank(&b.impact)),
                "kind" => a.kind.cmp(b.kind),
                "running" => a.running.cmp(&b.running),
                "cmdline" => a.command.cmp(&b.command),
                _ => std::cmp::Ordering::Equal,
            }
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
            if asc { o } else { o.reverse() }
        });
        let cols: Vec<Col> = cx.s.startup_cols.iter().filter_map(|id| ALL_COLS.iter().find(|c| c.0 == id)).map(|(id, l, w)| Col::new(id, *l, *w)).collect();
        let rows: Vec<(u64, f32)> = list.iter().enumerate().map(|(i, _)| (i as u64, 28.0)).collect();
        let mut new_sel = self.selected.clone();
        let mut actions = Vec::new();
        let mut col_toggle = None;
        let visible = cx.s.startup_cols.clone();
        table::table(
            ui,
            &p,
            Id::new("startup_table"),
            &cols,
            &mut cx.s.startup_table,
            34.0,
            &rows,
            |ui, ri: &RowInfo| {
                let it = list[ri.index];
                let painter = ui.painter().clone();
                let selected = self.selected.as_deref() == Some(it.key.as_str());
                row_bg(&painter, ri.rect, &p, selected, ri.resp.hovered());
                for (ci, c) in cols.iter().enumerate() {
                    let cell = ri.cells[ci];
                    let f = font(12.5);
                    match c.id {
                        "name" => {
                            super::processes::paint_icon(ui, &painter, it.icon.as_deref(), false, Rect::from_center_size(pos2(cell.min.x + 22.0, cell.center().y), Vec2::splat(16.0)), &p);
                            cell_text(ui, &painter, Rect::from_min_max(pos2(cell.min.x + 30.0, cell.min.y), cell.max), &it.name, f, p.text, false);
                        }
                        "publisher" => cell_text(ui, &painter, cell, &it.publisher, f, p.text, false),
                        "status" => cell_text(ui, &painter, cell, if it.enabled { "Enabled" } else { "Disabled" }, f, p.text, false),
                        "impact" => cell_text(ui, &painter, cell, &it.impact, f, p.text, false),
                        "kind" => cell_text(ui, &painter, cell, it.kind, f, p.text, false),
                        "running" => cell_text(ui, &painter, cell, if it.running { "Running" } else { "" }, f, p.text, false),
                        "cmdline" => cell_text(ui, &painter, cell, &it.command, f, p.text, false),
                        _ => {}
                    }
                }
                if ri.resp.clicked() || ri.resp.secondary_clicked() {
                    new_sel = Some(it.key.clone());
                }
                ri.resp.context_menu(|ui| {
                    ui.set_min_width(200.0);
                    if it.enabled {
                        if menu_item(ui, &p, Some(Icon::Block), "Disable", true, None) {
                            actions.push(Action::StartupToggle(it.clone(), false));
                        }
                    } else if menu_item(ui, &p, Some(Icon::Check), "Enable", true, None) {
                        actions.push(Action::StartupToggle(it.clone(), true));
                    }
                    menu_separator(ui, &p);
                    if menu_item(ui, &p, Some(Icon::Folder), "Open file location", true, None) {
                        let path = it.location.rsplit_once(':').filter(|(_, l)| l.chars().all(|c| c.is_ascii_digit())).map(|(a, _)| a.to_string()).unwrap_or(it.location.clone());
                        actions.push(Action::OpenLocation(path));
                    }
                    if menu_item(ui, &p, Some(Icon::Globe), "Search online", true, None) {
                        actions.push(Action::SearchOnline(it.name.clone()));
                    }
                    if menu_item(ui, &p, Some(Icon::Info), "Properties", true, None) {
                        actions.push(Action::StartupProperties(it.clone()));
                    }
                });
            },
            |ui| {
                ui.set_min_width(200.0);
                for (cid, label, _) in ALL_COLS {
                    if *cid == "name" {
                        continue;
                    }
                    let on = visible.iter().any(|c| c == cid);
                    if menu_item(ui, &p, None, label, true, Some(on)) {
                        col_toggle = Some(*cid);
                    }
                }
            },
        );
        self.selected = new_sel;
        if let Some(c) = col_toggle {
            if let Some(i) = cx.s.startup_cols.iter().position(|x| x == c) {
                cx.s.startup_cols.remove(i);
            } else {
                let order: Vec<&str> = ALL_COLS.iter().map(|c| c.0).collect();
                cx.s.startup_cols.push(c.to_string());
                cx.s.startup_cols.sort_by_key(|x| order.iter().position(|o| o == x).unwrap_or(99));
            }
        }
        cx.actions.extend(actions);
    }
}
