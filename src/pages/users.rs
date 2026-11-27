//! Users page: signed-in users with aggregated resource usage.

use crate::app::{Action, Ctx, command_bar};
use crate::sys::procs::Group;
use crate::ui::controls::{self, menu_item};
use crate::ui::format;
use crate::ui::icons::{self, Icon};
use crate::ui::table::{self, Col, RowInfo, cell_text, row_bg};
use crate::ui::theme::{font, over};
use eframe::egui::{Id, Rect, Ui, Vec2, pos2};
use std::collections::HashSet;

#[derive(Default)]
pub struct State {
    expanded: HashSet<u32>,
    selected: Option<(u32, Option<u64>)>,
}

struct UserRow<'a> {
    uid: u32,
    name: String,
    status: String,
    groups: Vec<&'a Group>,
    cpu: f32,
    mem: u64,
    disk: f64,
    net: f64,
    gpu: f32,
}

impl State {
    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Ctx) {
        let p = cx.p.clone();
        let snap = cx.snap;
        let mut users: Vec<UserRow> = Vec::new();
        let mut uids: Vec<u32> = snap.sessions.iter().map(|s| s.uid).collect();
        if !uids.contains(&snap.my_uid) {
            uids.push(snap.my_uid);
        }
        for uid in uids {
            let acc = snap.accounts.get(&uid);
            let name = match acc {
                Some(a) if cx.s.full_account_name && !a.full_name.is_empty() => format!("{} ({})", a.full_name, a.name),
                Some(a) => a.name.clone(),
                None => uid.to_string(),
            };
            let status = snap.sessions.iter().find(|s| s.uid == uid).map(|s| if s.state == "active" { String::new() } else { capitalize(&s.state) }).unwrap_or_default();
            let groups: Vec<&Group> = snap.groups.iter().filter(|g| g.uid == uid && !g.pseudo && g.key != 2).collect();
            let mut u = UserRow { uid, name, status, groups, cpu: 0.0, mem: 0, disk: 0.0, net: 0.0, gpu: 0.0 };
            for g in &u.groups {
                u.cpu += g.cpu;
                u.mem += g.mem;
                u.disk += g.disk;
                u.net += g.net;
                u.gpu = u.gpu.max(g.gpu);
            }
            if cx.matches(&u.name) || u.groups.iter().any(|g| cx.matches(&g.name)) {
                users.push(u);
            }
        }
        let sel_uid = self.selected.map(|s| s.0);
        command_bar(ui, &p, "Users", |ui, labels| {
            if controls::command_button(ui, &p, Icon::SignOut, "Sign off", sel_uid.is_some(), labels).clicked() {
                let uid = sel_uid.unwrap();
                let name = snap.accounts.get(&uid).map(|a| a.name.clone()).unwrap_or_default();
                cx.actions.push(Action::SignOut { uid, name });
            }
            if controls::command_button(ui, &p, Icon::RunTask, "Run new task", true, labels).clicked() {
                cx.actions.push(Action::RunTask);
            }
        });

        let t = &snap.totals;
        let cols = vec![
            Col::new("user", "User", 300.0),
            Col::new("status", "Status", 110.0),
            Col::new("cpu", "CPU", 80.0).right().top(Some(format!("{:.0}%", t.cpu))),
            Col::new("mem", "Memory", 100.0).right().top(Some(format!("{:.0}%", t.mem))),
            Col::new("disk", "Disk", 90.0).right().top(Some(format!("{:.0}%", t.disk))),
            Col::new("net", "Network", 92.0).right().top(Some(format!("{:.0}%", t.net))),
            Col::new("gpu", "GPU", 72.0).right().top(Some(format!("{:.0}%", t.gpu))),
        ];
        let col = cx.s.users_table.sort_col().unwrap_or("user").to_string();
        let asc = cx.s.users_table.ascending();
        let key_g = |g: &Group| -> f64 {
            match col.as_str() {
                "cpu" => g.cpu as f64,
                "mem" => g.mem as f64,
                "disk" => g.disk,
                "net" => g.net,
                "gpu" => g.gpu as f64,
                _ => 0.0,
            }
        };
        // rows: (uid, Option<group index in user's list>)
        let mut rows: Vec<(u32, Option<&Group>)> = Vec::new();
        for u in &users {
            rows.push((u.uid, None));
            if self.expanded.contains(&u.uid) {
                let mut gs = u.groups.clone();
                gs.sort_by(|a, b| {
                    let o = if col == "user" || col == "status" {
                        a.name.to_lowercase().cmp(&b.name.to_lowercase())
                    } else {
                        key_g(a).partial_cmp(&key_g(b)).unwrap_or(std::cmp::Ordering::Equal)
                    };
                    if asc { o } else { o.reverse() }
                });
                for g in gs {
                    rows.push((u.uid, Some(g)));
                }
            }
        }
        let keys: Vec<(u64, f32)> = rows.iter().map(|(uid, g)| (((*uid as u64) << 32) | g.map(|g| g.key & 0xffff_ffff).unwrap_or(0xffff_ffff), 28.0)).collect();
        let mut new_sel = self.selected;
        let mut toggle = None;
        let mut actions = Vec::new();
        let id = Id::new("users_table");
        table::table(
            ui,
            &p,
            id,
            &cols,
            &mut cx.s.users_table,
            62.0,
            &keys,
            |ui, ri: &RowInfo| {
                let (uid, g) = rows[ri.index];
                let u = users.iter().find(|u| u.uid == uid).unwrap();
                let painter = ui.painter().clone();
                let key = (uid, g.map(|g| g.key));
                let selected = self.selected == Some(key);
                let hovered = ri.resp.hovered();
                let vals = match g {
                    Some(g) => (g.cpu, g.mem, g.disk, g.net, g.gpu),
                    None => (u.cpu.min(100.0), u.mem, u.disk, u.net, u.gpu),
                };
                let heats = [
                    (vals.0 / 100.0).powf(0.45),
                    ((vals.1 as f64 / 1_048_576.0 + 1.0).log10() / 4.0) as f32,
                    ((vals.2 / 1_048_576.0 * 10.0 + 1.0).log10() / 3.0) as f32,
                    ((vals.3 * 8.0 / 1e6 * 10.0 + 1.0).log10() / 3.0) as f32,
                    (vals.4 / 100.0).powf(0.45),
                ];
                for (ci, c) in cols.iter().enumerate() {
                    let cell = ri.cells[ci];
                    if ci >= 2 {
                        let h = p.heat(heats[ci - 2]);
                        let h = if selected { over(h, p.row_selected) } else if hovered { over(h, p.row_hover) } else { h };
                        painter.rect_filled(cell, 0, h);
                    } else {
                        row_bg(&painter, cell, &p, selected, hovered);
                    }
                    let f = font(12.5);
                    match c.id {
                        "user" => {
                            if g.is_none() {
                                let exp = self.expanded.contains(&uid);
                                if table::expander(ui, &painter, pos2(cell.min.x + 18.0, cell.center().y), id.with(("exp", uid)), exp, &p) {
                                    toggle = Some(uid);
                                }
                                icons::paint(&painter, Icon::User, Rect::from_center_size(pos2(cell.min.x + 42.0, cell.center().y), Vec2::splat(16.0)), p.text2);
                                cell_text(ui, &painter, Rect::from_min_max(pos2(cell.min.x + 50.0, cell.min.y), cell.max), &format!("{} ({})", u.name, u.groups.len()), f, p.text, false);
                            } else if let Some(g) = g {
                                super::processes::paint_icon(ui, &painter, g.icon.as_deref(), false, Rect::from_center_size(pos2(cell.min.x + 62.0, cell.center().y), Vec2::splat(16.0)), &p);
                                let label = if g.members.len() > 1 { format!("{} ({})", g.name, g.members.len()) } else { g.name.clone() };
                                cell_text(ui, &painter, Rect::from_min_max(pos2(cell.min.x + 70.0, cell.min.y), cell.max), &label, f, p.text, false);
                            }
                        }
                        "status" => {
                            if g.is_none() {
                                cell_text(ui, &painter, cell, &u.status, f, p.text, false);
                            }
                        }
                        "cpu" => cell_text(ui, &painter, cell, &format::pct_cell(vals.0), f, p.text, true),
                        "mem" => cell_text(ui, &painter, cell, &format::mem_cell(vals.1), f, p.text, true),
                        "disk" => cell_text(ui, &painter, cell, &format::disk_cell(vals.2), f, p.text, true),
                        "net" => cell_text(ui, &painter, cell, &format::net_cell(vals.3), f, p.text, true),
                        "gpu" => cell_text(ui, &painter, cell, &format::pct_cell(vals.4), f, p.text, true),
                        _ => {}
                    }
                }
                if ri.resp.clicked() || ri.resp.secondary_clicked() {
                    new_sel = Some(key);
                }
                if ri.resp.double_clicked() && g.is_none() {
                    toggle = Some(uid);
                }
                ri.resp.context_menu(|ui| {
                    ui.set_min_width(200.0);
                    if let Some(g) = g {
                        let pids: Vec<u32> = g.members.iter().map(|&i| snap.procs[i].pid).collect();
                        if menu_item(ui, &p, Some(Icon::EndTask), "End task", true, None) {
                            actions.push(Action::End { pids, name: g.name.clone(), system: false, details: false });
                        }
                        if menu_item(ui, &p, Some(Icon::Details), "Go to details", true, None) {
                            actions.push(Action::GoToDetails(g.key as u32));
                        }
                    } else {
                        let exp = self.expanded.contains(&uid);
                        if menu_item(ui, &p, None, if exp { "Collapse" } else { "Expand" }, true, None) {
                            toggle = Some(uid);
                        }
                        if menu_item(ui, &p, Some(Icon::SignOut), "Sign off", true, None) {
                            actions.push(Action::SignOut { uid, name: snap.accounts.get(&uid).map(|a| a.name.clone()).unwrap_or_default() });
                        }
                    }
                });
            },
            |_ui| {},
        );
        self.selected = new_sel;
        if let Some(u) = toggle {
            if !self.expanded.remove(&u) {
                self.expanded.insert(u);
            }
        }
        cx.actions.extend(actions);
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}
