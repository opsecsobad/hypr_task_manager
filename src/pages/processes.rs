//! Processes page: grouped Apps / Background / System processes with heat map.

use crate::app::{Action, Ctx, command_bar};
use crate::sys::procs::{Category, Group, Power, Proc};
use crate::ui::controls::{self, menu_item, menu_separator, submenu};
use crate::ui::format;
use crate::ui::icons::{self, Icon};
use crate::ui::table::{self, Col, PAD, RowInfo, cell_text, row_bg};
use crate::ui::theme::{Palette, font, over, semibold};
use eframe::egui::{self, Id, Rect, Ui, Vec2, pos2, vec2};
use std::cmp::Ordering;
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Key {
    Header(Category),
    Group(u64),
    Proc(u32),
}

#[derive(Default)]
pub struct State {
    expanded: HashSet<u64>,
    selected: Option<Key>,
}

pub const ALL_COLS: &[(&str, &str, f32, bool)] = &[
    ("name", "Name", 280.0, false),
    ("type", "Type", 140.0, false),
    ("status", "Status", 110.0, false),
    ("pid", "PID", 70.0, true),
    ("process", "Process name", 150.0, false),
    ("cmdline", "Command line", 320.0, false),
    ("cpu", "CPU", 78.0, true),
    ("mem", "Memory", 96.0, true),
    ("disk", "Disk", 88.0, true),
    ("net", "Network", 92.0, true),
    ("gpu", "GPU", 70.0, true),
    ("gpu_engine", "GPU engine", 118.0, false),
    ("power", "Power usage", 112.0, false),
    ("power_trend", "Power usage trend", 136.0, false),
];

enum Row<'a> {
    Header(Category, usize),
    Group(&'a Group),
    Member(&'a Group, &'a Proc),
}

fn heat_cpu(v: f32) -> f32 {
    (v / 100.0).clamp(0.0, 1.0).powf(0.45)
}
fn heat_mem(b: u64) -> f32 {
    ((b as f64 / 1_048_576.0 + 1.0).log10() / 4.0).clamp(0.0, 1.0) as f32
}
fn heat_disk(bps: f64) -> f32 {
    ((bps / 1_048_576.0 * 10.0 + 1.0).log10() / 3.0).clamp(0.0, 1.0) as f32
}
fn heat_net(bps: f64) -> f32 {
    ((bps * 8.0 / 1e6 * 10.0 + 1.0).log10() / 3.0).clamp(0.0, 1.0) as f32
}

struct Vals {
    cpu: f32,
    mem: u64,
    disk: f64,
    net: f64,
    gpu: f32,
    gpu_engine: Option<String>,
    power: Power,
    trend: Power,
}

fn group_vals(g: &Group) -> Vals {
    Vals { cpu: g.cpu, mem: g.mem, disk: g.disk, net: g.net, gpu: g.gpu, gpu_engine: g.gpu_engine.clone(), power: g.power, trend: g.power_trend }
}

fn proc_vals(p: &Proc) -> Vals {
    Vals {
        cpu: p.cpu,
        mem: p.private_mem,
        disk: p.disk(),
        net: p.net(),
        gpu: p.gpu,
        gpu_engine: p.gpu_engine.clone(),
        power: p.power(),
        trend: Power::from_score(p.power_trend),
    }
}

impl State {
    fn key_pids<'s>(&self, snap: &'s crate::sys::Snapshot, key: Key) -> (Vec<u32>, String, Option<&'s Group>) {
        match key {
            Key::Group(k) => {
                if let Some(g) = snap.groups.iter().find(|g| g.key == k) {
                    let pids = g.members.iter().map(|&i| snap.procs[i].pid).collect();
                    (pids, g.name.clone(), Some(g))
                } else {
                    (vec![], String::new(), None)
                }
            }
            Key::Proc(pid) => {
                let p = snap.proc_by_pid(pid);
                (vec![pid], p.map(|p| p.name.clone()).unwrap_or_default(), None)
            }
            Key::Header(_) => (vec![], String::new(), None),
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Ctx) {
        let p = cx.p.clone();
        let snap = cx.snap;

        // ---------- selection info for the command bar
        let sel = self.selected;
        let (sel_pids, sel_name, sel_group) = sel.map(|k| self.key_pids(snap, k)).unwrap_or_default();
        let sel_kernel = sel_group.map(|g| g.pseudo || g.key == 2).unwrap_or(false)
            || sel_pids.iter().any(|pid| snap.proc_by_pid(*pid).map(|p| p.kthread).unwrap_or(false));
        let can_end = !sel_pids.is_empty() && !sel_kernel;
        let sel_eff = sel_pids.first().and_then(|pid| snap.proc_by_pid(*pid)).map(|p| p.efficiency()).unwrap_or(false);
        let sel_system = sel_group.map(|g| g.category() == Category::System).unwrap_or_else(|| sel_pids.first().and_then(|pid| snap.proc_by_pid(*pid)).map(|p| p.uid < 1000).unwrap_or(false));

        let mut view_open = false;
        command_bar(ui, &p, "Processes", |ui, labels| {
            let r = controls::command_button(ui, &p, Icon::View, "View", true, labels);
            if r.clicked() {
                view_open = true;
            }
            egui::Popup::menu(&r).show(|ui| {
                ui.set_min_width(200.0);
                if menu_item(ui, &p, None, "Group by type", true, Some(cx.s.group_by_type)) {
                    cx.s.group_by_type = !cx.s.group_by_type;
                }
                menu_separator(ui, &p);
                if menu_item(ui, &p, None, "Expand all", true, None) {
                    self.expanded = snap.groups.iter().filter(|g| g.members.len() > 1).map(|g| g.key).collect();
                }
                if menu_item(ui, &p, None, "Collapse all", true, None) {
                    self.expanded.clear();
                }
                menu_separator(ui, &p);
                if menu_item(ui, &p, Some(Icon::Restart), "Refresh now", true, None) {
                    cx.actions.push(Action::RefreshNow);
                }
            });
            if controls::command_button(ui, &p, Icon::Efficiency, "Efficiency mode", can_end, labels).clicked() {
                cx.actions.push(Action::Efficiency { pids: sel_pids.clone(), name: sel_name.clone(), on: !sel_eff });
            }
            if controls::command_button(ui, &p, Icon::EndTask, "End task", can_end, labels).clicked() {
                cx.actions.push(Action::End { pids: sel_pids.clone(), name: sel_name.clone(), system: sel_system, details: false });
            }
            if controls::command_button(ui, &p, Icon::RunTask, "Run new task", true, labels).clicked() {
                cx.actions.push(Action::RunTask);
            }
        });

        // ---------- build rows
        let sort_col = cx.s.proc_table.sort_col().unwrap_or("name").to_string();
        let asc = cx.s.proc_table.ascending();
        let cmp_vals = |a: &Vals, b: &Vals, an: &str, bn: &str| -> Ordering {
            let o = match sort_col.as_str() {
                "cpu" => a.cpu.partial_cmp(&b.cpu).unwrap_or(Ordering::Equal),
                "mem" => a.mem.cmp(&b.mem),
                "disk" => a.disk.partial_cmp(&b.disk).unwrap_or(Ordering::Equal),
                "net" => a.net.partial_cmp(&b.net).unwrap_or(Ordering::Equal),
                "gpu" => a.gpu.partial_cmp(&b.gpu).unwrap_or(Ordering::Equal),
                "gpu_engine" => a.gpu_engine.cmp(&b.gpu_engine),
                "power" => a.power.cmp(&b.power),
                "power_trend" => a.trend.cmp(&b.trend),
                _ => Ordering::Equal,
            };
            let o = if o == Ordering::Equal { an.to_lowercase().cmp(&bn.to_lowercase()) } else { o };
            if asc { o } else { o.reverse() }
        };
        let search = cx.search.to_lowercase();
        let matches_proc = |pr: &Proc| {
            search.is_empty() || pr.name.to_lowercase().contains(&search) || pr.pid.to_string() == search || pr.cmdline.to_lowercase().contains(&search) || pr.description.to_lowercase().contains(&search)
        };
        let mut groups: Vec<&Group> = snap
            .groups
            .iter()
            .filter(|g| search.is_empty() || g.name.to_lowercase().contains(&search) || g.members.iter().any(|&i| matches_proc(&snap.procs[i])))
            .collect();
        let other_key = |g: &Group| -> (String, i64) {
            match sort_col.as_str() {
                "type" => (format!("{:?}", g.category()), 0),
                "status" => (if g.suspended { "b" } else if g.efficiency { "a" } else { "c" }.into(), 0),
                "pid" => (String::new(), if g.members.len() == 1 { g.key as i64 } else { -1 }),
                "process" => (g.members.first().map(|&i| snap.procs[i].name.to_lowercase()).unwrap_or_default(), 0),
                _ => (String::new(), 0),
            }
        };
        groups.sort_by(|a, b| {
            if matches!(sort_col.as_str(), "type" | "status" | "pid" | "process") {
                let o = other_key(a).cmp(&other_key(b)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
                if asc { o } else { o.reverse() }
            } else {
                cmp_vals(&group_vals(a), &group_vals(b), &a.name, &b.name)
            }
        });
        let mut rows: Vec<Row> = Vec::new();
        let cats: Vec<Option<Category>> = if cx.s.group_by_type { vec![Some(Category::App), Some(Category::Background), Some(Category::System)] } else { vec![None] };
        for cat in cats {
            let gs: Vec<&&Group> = groups.iter().filter(|g| cat.map(|c| g.category() == c).unwrap_or(true)).collect();
            if gs.is_empty() {
                continue;
            }
            if let Some(c) = cat {
                rows.push(Row::Header(c, gs.len()));
            }
            for g in gs {
                rows.push(Row::Group(g));
                if g.members.len() > 1 && self.expanded.contains(&g.key) {
                    let mut ms: Vec<&Proc> = g.members.iter().map(|&i| &snap.procs[i]).collect();
                    ms.sort_by(|a, b| cmp_vals(&proc_vals(a), &proc_vals(b), &a.name, &b.name));
                    for m in ms {
                        rows.push(Row::Member(g, m));
                    }
                }
            }
        }
        let row_keys: Vec<(u64, f32)> = rows
            .iter()
            .map(|r| match r {
                Row::Header(c, _) => (u64::MAX - 10 - *c as u64, 40.0),
                Row::Group(g) => (g.key, 28.0),
                Row::Member(_, m) => ((1u64 << 40) | m.pid as u64, 28.0),
            })
            .collect();

        // ---------- columns
        let t = &snap.totals;
        let hot = |v: f32| if v >= 85.0 { 0.9 } else { 0.0 };
        let cols: Vec<Col> = cx
            .s
            .proc_cols
            .iter()
            .filter_map(|id| ALL_COLS.iter().find(|c| c.0 == id))
            .map(|(id, label, w, right)| {
                let mut c = Col::new(id, *label, *w);
                if *right {
                    c = c.right();
                }
                match *id {
                    "cpu" => c.top(Some(format!("{:.0}%", t.cpu))).heat(hot(t.cpu)),
                    "mem" => c.top(Some(format!("{:.0}%", t.mem))).heat(hot(t.mem)),
                    "disk" => c.top(Some(format!("{:.0}%", t.disk))).heat(hot(t.disk)),
                    "net" => c.top(Some(format!("{:.0}%", t.net))).heat(hot(t.net)),
                    "gpu" => c.top(Some(format!("{:.0}%", t.gpu))).heat(hot(t.gpu)),
                    _ => c,
                }
            })
            .collect();

        let mem_total = snap.mem.total.max(1);
        let id = Id::new("proc_table");
        let mut new_sel = self.selected;
        let mut toggle: Option<u64> = None;
        let mut actions: Vec<Action> = Vec::new();
        let s_mem_pct = cx.s.mem_pct;
        let s_disk_pct = cx.s.disk_pct;
        let s_net_pct = cx.s.net_pct;
        let res_change: std::cell::Cell<Option<(u8, bool)>> = std::cell::Cell::new(None);
        let mut col_toggle: Option<&'static str> = None;
        let visible_cols: Vec<String> = cx.s.proc_cols.clone();
        let hypr = snap.hypr;
        let disk_cap: f64 = snap.disks.iter().map(|d| d.read_bps + d.write_bps).sum::<f64>().max(1.0);
        let net_cap: f64 = snap.nets.iter().filter(|n| n.connected).map(|n| n.link_mbps.unwrap_or(1000.0) * 125_000.0).sum::<f64>().max(1.0);

        let out = table::table(
            ui,
            &p,
            id,
            &cols,
            &mut cx.s.proc_table,
            62.0,
            &row_keys,
            |ui, ri: &RowInfo| {
                let row = &rows[ri.index];
                let painter = ui.painter().clone();
                let key = match row {
                    Row::Header(c, _) => Key::Header(*c),
                    Row::Group(g) => Key::Group(g.key),
                    Row::Member(_, m) => Key::Proc(m.pid),
                };
                let selected = self.selected == Some(key);
                let hovered = ri.resp.hovered();
                // heat backgrounds first (whole column tint), then row overlay
                let tint = |c: egui::Color32| {
                    let c = if selected { over(c, p.row_selected) } else if hovered { over(c, p.row_hover) } else { c };
                    c
                };
                let vals = match row {
                    Row::Group(g) => Some(group_vals(g)),
                    Row::Member(_, m) => Some(proc_vals(m)),
                    _ => None,
                };
                for (ci, c) in cols.iter().enumerate() {
                    let h = match (c.id, &vals) {
                        ("cpu", Some(v)) => Some(heat_cpu(v.cpu)),
                        ("mem", Some(v)) => Some(heat_mem(v.mem)),
                        ("disk", Some(v)) => Some(heat_disk(v.disk)),
                        ("net", Some(v)) => Some(heat_net(v.net)),
                        ("gpu", Some(v)) => Some(heat_cpu(v.gpu)),
                        ("power", Some(v)) => Some(v.power.heat()),
                        ("power_trend", Some(v)) => Some(v.trend.heat()),
                        ("cpu" | "mem" | "disk" | "net" | "gpu" | "power" | "power_trend", None) => Some(0.0),
                        _ => None,
                    };
                    if let Some(h) = h {
                        painter.rect_filled(ri.cells[ci], 0, tint(p.heat(h)));
                    }
                }
                if !matches!(row, Row::Header(..)) {
                    // row overlay only over non-heat cells
                    for (ci, c) in cols.iter().enumerate() {
                        if !matches!(c.id, "cpu" | "mem" | "disk" | "net" | "gpu" | "power" | "power_trend") {
                            row_bg(&painter, ri.cells[ci], &p, selected, hovered);
                        }
                    }
                }
                let text_color = p.text;
                let f = font(12.5);
                for (ci, c) in cols.iter().enumerate() {
                    let cell = ri.cells[ci];
                    match row {
                        Row::Header(cat, n) => {
                            if c.id == "name" {
                                let g = table::galley(ui, &format!("{} ({})", cat.title(), n), semibold(14.0), p.text, cell.width() - 16.0);
                                painter.galley(pos2(cell.min.x + 12.0, cell.max.y - 8.0 - g.size().y), g, p.text);
                            }
                        }
                        Row::Group(g) => {
                            let multi = g.members.len() > 1;
                            match c.id {
                                "name" => {
                                    if multi && table::expander(ui, &painter, pos2(cell.min.x + 18.0, cell.center().y), id.with(("exp", g.key)), self.expanded.contains(&g.key), &p) {
                                        toggle = Some(g.key);
                                    }
                                    paint_icon(ui, &painter, g.icon.as_deref(), g.key == 2 || g.pseudo, Rect::from_center_size(pos2(cell.min.x + 42.0, cell.center().y), Vec2::splat(16.0)), &p);
                                    let label = if multi { format!("{} ({})", g.name, g.members.len()) } else { g.name.clone() };
                                    cell_text(ui, &painter, Rect::from_min_max(pos2(cell.min.x + 50.0, cell.min.y), cell.max), &label, f.clone(), text_color, false);
                                }
                                "status" => status_cell(ui, &painter, cell, g.efficiency, g.suspended, &p),
                                "type" => cell_text(ui, &painter, cell, g.category().type_label(), f.clone(), text_color, false),
                                "pid" if !multi => cell_text(ui, &painter, cell, &g.key.to_string(), f.clone(), text_color, true),
                                "process" if !g.pseudo => cell_text(ui, &painter, cell, &g.members.first().map(|&i| snap.procs[i].name.clone()).unwrap_or_default(), f.clone(), text_color, false),
                                "cmdline" if !multi && !g.pseudo => cell_text(ui, &painter, cell, &g.members.first().map(|&i| snap.procs[i].cmdline.clone()).unwrap_or_default(), f.clone(), text_color, false),
                                _ => value_cell(ui, &painter, cell, c.id, &group_vals(g), mem_total, s_mem_pct, s_disk_pct, s_net_pct, disk_cap, net_cap, &p),
                            }
                        }
                        Row::Member(_, m) => match c.id {
                            "name" => {
                                paint_icon(ui, &painter, None, m.kthread, Rect::from_center_size(pos2(cell.min.x + 62.0, cell.center().y), Vec2::splat(16.0)), &p);
                                cell_text(ui, &painter, Rect::from_min_max(pos2(cell.min.x + 70.0, cell.min.y), cell.max), &m.description, f.clone(), text_color, false);
                            }
                            "status" => status_cell(ui, &painter, cell, m.efficiency(), m.suspended(), &p),
                            "type" => {}
                            "pid" => cell_text(ui, &painter, cell, &m.pid.to_string(), f.clone(), text_color, true),
                            "process" => cell_text(ui, &painter, cell, &m.name, f.clone(), text_color, false),
                            "cmdline" => cell_text(ui, &painter, cell, &m.cmdline, f.clone(), text_color, false),
                            _ => value_cell(ui, &painter, cell, c.id, &proc_vals(m), mem_total, s_mem_pct, s_disk_pct, s_net_pct, disk_cap, net_cap, &p),
                        },
                    }
                }

                // interaction
                if ri.resp.clicked() || ri.resp.secondary_clicked() {
                    new_sel = Some(key);
                }
                if ri.resp.double_clicked() {
                    if let Row::Group(g) = row {
                        if g.members.len() > 1 {
                            toggle = Some(g.key);
                        }
                    }
                }
                if matches!(row, Row::Header(..)) {
                    return;
                }
                ri.resp.context_menu(|ui| {
                    ui.set_min_width(230.0);
                    let (pids, name, group, proc_): (Vec<u32>, String, Option<&Group>, Option<&Proc>) = match row {
                        Row::Group(g) => (g.members.iter().map(|&i| snap.procs[i].pid).collect(), g.name.clone(), Some(*g), g.members.first().map(|&i| &snap.procs[i])),
                        Row::Member(_, m) => (vec![m.pid], m.name.clone(), None, Some(*m)),
                        _ => unreachable!(),
                    };
                    let pseudo = group.map(|g| g.pseudo).unwrap_or(false);
                    let kernel = pseudo || group.map(|g| g.key == 2).unwrap_or(false) || proc_.map(|p| p.kthread).unwrap_or(false);
                    if let Some(g) = group {
                        if g.members.len() > 1 {
                            let exp = self.expanded.contains(&g.key);
                            if menu_item(ui, &p, None, if exp { "Collapse" } else { "Expand" }, true, None) {
                                toggle = Some(g.key);
                            }
                        }
                        if let Some((wpid, addr)) = &g.window {
                            if menu_item(ui, &p, None, "Switch to", hypr, None) {
                                actions.push(Action::SwitchTo { pid: *wpid, address: addr.clone() });
                            }
                        }
                    }
                    if menu_item(ui, &p, Some(Icon::EndTask), "End task", !kernel, None) {
                        let system = group.map(|g| g.category() == Category::System).unwrap_or(proc_.map(|p| p.uid < 1000).unwrap_or(false));
                        actions.push(Action::End { pids: pids.clone(), name: name.clone(), system, details: false });
                    }
                    let eff = proc_.map(|p| p.efficiency()).unwrap_or(false);
                    if menu_item(ui, &p, Some(Icon::Efficiency), "Efficiency mode", !kernel, Some(eff)) {
                        actions.push(Action::Efficiency { pids: pids.clone(), name: name.clone(), on: !eff });
                    }
                    menu_separator(ui, &p);
                    submenu(ui, "Resource values", |ui| {
                        resource_values_menu(ui, &p, s_mem_pct, s_disk_pct, s_net_pct, &res_change);
                    });
                    menu_separator(ui, &p);
                    if let Some(pr) = proc_ {
                        if menu_item(ui, &p, Some(Icon::Details), "Go to details", !pseudo, None) {
                            actions.push(Action::GoToDetails(pr.pid));
                        }
                        if let Some(u) = &pr.unit {
                            if u.ends_with(".service") && menu_item(ui, &p, Some(Icon::Services), "Go to service(s)", true, None) {
                                actions.push(Action::GoToServices(u.clone()));
                            }
                        }
                        let exe = pr.exe.clone();
                        if menu_item(ui, &p, Some(Icon::Folder), "Open file location", exe.is_some(), None) {
                            actions.push(Action::OpenLocation(exe.unwrap()));
                        }
                    }
                    if menu_item(ui, &p, Some(Icon::Globe), "Search online", true, None) {
                        actions.push(Action::SearchOnline(proc_.map(|p| p.name.clone()).unwrap_or(name.clone())));
                    }
                    if let Some(pr) = proc_ {
                        if menu_item(ui, &p, Some(Icon::Info), "Properties", !pseudo, None) {
                            actions.push(Action::ProcProperties(pr.pid));
                        }
                    }
                });
            },
            |ui| {
                ui.set_min_width(200.0);
                for (cid, label, _, _) in ALL_COLS {
                    if *cid == "name" {
                        continue;
                    }
                    let on = visible_cols.iter().any(|c| c == cid);
                    if menu_item(ui, &p, None, label, true, Some(on)) {
                        col_toggle = Some(cid);
                    }
                }
                menu_separator(ui, &p);
                submenu(ui, "Resource values", |ui| resource_values_menu(ui, &p, s_mem_pct, s_disk_pct, s_net_pct, &res_change));
            },
        );
        if out.empty_clicked {
            new_sel = None;
        }
        self.selected = new_sel;
        if let Some(k) = toggle {
            if !self.expanded.remove(&k) {
                self.expanded.insert(k);
            }
        }
        if let Some((which, pct)) = res_change.get() {
            match which {
                0 => cx.s.mem_pct = pct,
                1 => cx.s.disk_pct = pct,
                _ => cx.s.net_pct = pct,
            }
        }
        if let Some(c) = col_toggle {
            if let Some(i) = cx.s.proc_cols.iter().position(|x| x == c) {
                cx.s.proc_cols.remove(i);
            } else {
                let order: Vec<&str> = ALL_COLS.iter().map(|c| c.0).collect();
                cx.s.proc_cols.push(c.to_string());
                cx.s.proc_cols.sort_by_key(|x| order.iter().position(|o| o == x).unwrap_or(99));
            }
        }
        // keyboard: Delete ends the selected task
        if can_end && ui.input(|i| i.key_pressed(egui::Key::Delete)) && !ui.memory(|m| m.focused().is_some()) {
            actions.push(Action::End { pids: sel_pids.clone(), name: sel_name.clone(), system: sel_system, details: false });
        }
        cx.actions.extend(actions);
    }
}

fn resource_values_menu(ui: &mut Ui, p: &Palette, mem: bool, disk: bool, net: bool, out: &std::cell::Cell<Option<(u8, bool)>>) {
    for (i, (label, cur)) in [("Memory", mem), ("Disk", disk), ("Network", net)].into_iter().enumerate() {
        submenu(ui, label, |ui| {
            if menu_item(ui, p, None, "Values", true, Some(!cur)) {
                out.set(Some((i as u8, false)));
            }
            if menu_item(ui, p, None, "Percents", true, Some(cur)) {
                out.set(Some((i as u8, true)));
            }
        });
    }
}

pub fn paint_icon(ui: &Ui, painter: &egui::Painter, icon: Option<&str>, system: bool, rect: Rect, p: &Palette) {
    if let Some(path) = icon {
        let img = egui::Image::new(format!("file://{path}")).fit_to_exact_size(rect.size());
        img.paint_at(ui, rect);
    } else if system {
        icons::paint(painter, Icon::Gear, rect.shrink(0.5), p.text2);
    } else {
        icons::paint(painter, Icon::AppGeneric, rect, p.text2);
    }
}

fn status_cell(ui: &Ui, painter: &egui::Painter, cell: Rect, eff: bool, suspended: bool, p: &Palette) {
    if suspended {
        cell_text(ui, painter, cell, "Suspended", font(12.5), p.text, false);
        icons::suspended(painter, Rect::from_center_size(pos2(cell.max.x - 18.0, cell.center().y), vec2(14.0, 14.0)));
    } else if eff {
        icons::leaf(painter, Rect::from_center_size(pos2(cell.min.x + PAD + 7.0, cell.center().y), vec2(14.0, 14.0)), p.dark);
    }
}

#[allow(clippy::too_many_arguments)]
fn value_cell(ui: &Ui, painter: &egui::Painter, cell: Rect, col: &str, v: &Vals, mem_total: u64, mem_pct: bool, disk_pct: bool, net_pct: bool, disk_cap: f64, net_cap: f64, p: &Palette) {
    let f = font(12.5);
    let text = match col {
        "cpu" => format::pct_cell(v.cpu),
        "mem" => {
            if mem_pct {
                format::pct_cell(v.mem as f32 / mem_total as f32 * 100.0)
            } else {
                format::mem_cell(v.mem)
            }
        }
        "disk" => {
            if disk_pct {
                format::pct_cell((v.disk / disk_cap * 100.0).min(100.0) as f32)
            } else {
                format::disk_cell(v.disk)
            }
        }
        "net" => {
            if net_pct {
                format::pct_cell((v.net / net_cap * 100.0).min(100.0) as f32)
            } else {
                format::net_cell(v.net)
            }
        }
        "gpu" => format::pct_cell(v.gpu),
        "gpu_engine" => v.gpu_engine.clone().unwrap_or_default(),
        "power" => v.power.label().to_string(),
        "power_trend" => v.trend.label().to_string(),
        _ => String::new(),
    };
    let right = matches!(col, "cpu" | "mem" | "disk" | "net" | "gpu");
    cell_text(ui, painter, cell, &text, f, p.text, right);
}
