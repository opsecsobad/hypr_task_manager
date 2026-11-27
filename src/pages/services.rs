//! Services page: systemd system and user services.

use crate::app::{Action, Ctx, command_bar};
use crate::sys::units::{Scope, Unit};
use crate::ui::controls::{self, menu_item, menu_separator};
use crate::ui::icons::Icon;
use crate::ui::table::{self, Col, RowInfo, cell_text, row_bg};
use crate::ui::theme::font;
use eframe::egui::{Id, Ui};
use std::cmp::Ordering;
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct State {
    selected: Option<(Scope, String)>,
    scroll_to: Option<String>,
    pub pending_error: Option<Arc<Mutex<Option<String>>>>,
}

impl State {
    pub fn select(&mut self, unit: &str) {
        self.selected = None;
        self.scroll_to = Some(unit.to_string());
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Ctx) {
        let p = cx.p.clone();
        let snap = cx.snap;
        let units: &[Unit] = &snap.units;
        let sel = self.selected.as_ref().and_then(|(s, n)| units.iter().find(|u| u.scope == *s && &u.name == n));
        command_bar(ui, &p, "Services", |ui, labels| {
            let running = sel.map(|u| u.running()).unwrap_or(false);
            if controls::command_button(ui, &p, Icon::Restart, "Restart", sel.is_some() && running, labels).clicked() {
                let u = sel.unwrap();
                cx.actions.push(Action::Service { scope: u.scope, verb: "restart", unit: u.name.clone() });
            }
            if controls::command_button(ui, &p, Icon::Stop, "Stop", sel.is_some() && running, labels).clicked() {
                let u = sel.unwrap();
                cx.actions.push(Action::Service { scope: u.scope, verb: "stop", unit: u.name.clone() });
            }
            if controls::command_button(ui, &p, Icon::Play, "Start", sel.is_some() && !running, labels).clicked() {
                let u = sel.unwrap();
                cx.actions.push(Action::Service { scope: u.scope, verb: "start", unit: u.name.clone() });
            }
            if controls::command_button(ui, &p, Icon::RunTask, "Run new task", true, labels).clicked() {
                cx.actions.push(Action::RunTask);
            }
        });

        let mut list: Vec<&Unit> = units
            .iter()
            .filter(|u| cx.matches(u.short_name()) || cx.matches(&u.description) || u.main_pid.map(|p| cx.matches(&p.to_string())).unwrap_or(false))
            .collect();
        let col = cx.s.services_table.sort_col().unwrap_or("name").to_string();
        let asc = cx.s.services_table.ascending();
        list.sort_by(|a, b| {
            let o = match col.as_str() {
                "pid" => a.main_pid.cmp(&b.main_pid),
                "desc" => a.description.to_lowercase().cmp(&b.description.to_lowercase()),
                "status" => a.status().cmp(b.status()),
                "group" => a.scope.cmp(&b.scope),
                "startup" => a.file_state.cmp(&b.file_state),
                _ => Ordering::Equal,
            }
            .then_with(|| a.short_name().to_lowercase().cmp(&b.short_name().to_lowercase()));
            if asc { o } else { o.reverse() }
        });
        if let Some(target) = self.scroll_to.take() {
            if let Some(idx) = list.iter().position(|u| u.name == target) {
                self.selected = Some((list[idx].scope, list[idx].name.clone()));
                cx.s.services_table.scroll_to = Some((idx as f32 * 26.0 - 120.0).max(0.0));
            }
        }
        let rows: Vec<(u64, f32)> = list.iter().enumerate().map(|(i, _)| (i as u64, 26.0)).collect();
        let cols = vec![
            Col::new("name", "Name", 230.0),
            Col::new("pid", "PID", 70.0).right(),
            Col::new("desc", "Description", 330.0),
            Col::new("status", "Status", 90.0),
            Col::new("group", "Group", 90.0),
            Col::new("startup", "Startup type", 110.0),
        ];
        let mut new_sel = self.selected.clone();
        let mut actions = Vec::new();
        let out = table::table(
            ui,
            &p,
            Id::new("services_table"),
            &cols,
            &mut cx.s.services_table,
            34.0,
            &rows,
            |ui, ri: &RowInfo| {
                let u = list[ri.index];
                let painter = ui.painter().clone();
                let selected = self.selected.as_ref().map(|(s, n)| *s == u.scope && n == &u.name).unwrap_or(false);
                row_bg(&painter, ri.rect, &p, selected, ri.resp.hovered());
                let startup = match u.file_state.as_str() {
                    "enabled" | "enabled-runtime" => "Automatic",
                    "disabled" => "Disabled",
                    "masked" => "Masked",
                    "static" | "indirect" | "generated" | "transient" | "alias" => "Manual",
                    "" => "",
                    _ => "Manual",
                };
                let texts = [
                    u.short_name().to_string(),
                    u.main_pid.map(|p| p.to_string()).unwrap_or_default(),
                    u.description.clone(),
                    u.status().to_string(),
                    match u.scope {
                        Scope::System => "System".into(),
                        Scope::User => "User".into(),
                    },
                    startup.to_string(),
                ];
                for (ci, c) in cols.iter().enumerate() {
                    cell_text(ui, &painter, ri.cells[ci], &texts[ci], font(12.5), p.text, c.right);
                }
                if ri.resp.clicked() || ri.resp.secondary_clicked() {
                    new_sel = Some((u.scope, u.name.clone()));
                }
                ri.resp.context_menu(|ui| {
                    ui.set_min_width(200.0);
                    let running = u.running();
                    if menu_item(ui, &p, Some(Icon::Play), "Start", !running, None) {
                        actions.push(Action::Service { scope: u.scope, verb: "start", unit: u.name.clone() });
                    }
                    if menu_item(ui, &p, Some(Icon::Stop), "Stop", running, None) {
                        actions.push(Action::Service { scope: u.scope, verb: "stop", unit: u.name.clone() });
                    }
                    if menu_item(ui, &p, Some(Icon::Restart), "Restart", running, None) {
                        actions.push(Action::Service { scope: u.scope, verb: "restart", unit: u.name.clone() });
                    }
                    menu_separator(ui, &p);
                    if menu_item(ui, &p, Some(Icon::Globe), "Search online", true, None) {
                        actions.push(Action::SearchOnline(u.short_name().to_string()));
                    }
                    if menu_item(ui, &p, Some(Icon::Details), "Go to details", u.main_pid.is_some(), None) {
                        actions.push(Action::GoToDetails(u.main_pid.unwrap()));
                    }
                });
            },
            |_ui| {},
        );
        if out.empty_clicked {
            new_sel = None;
        }
        self.selected = new_sel;
        cx.actions.extend(actions);
    }
}
