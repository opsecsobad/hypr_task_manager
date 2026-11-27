//! Details page: flat list of every process, Windows "Details" tab style.

use crate::app::{Action, Ctx, command_bar};
use crate::sys::procs::Proc;
use crate::ui::controls::{self, menu_item, menu_separator, submenu};
use crate::ui::format;
use crate::ui::icons::Icon;
use crate::ui::table::{self, Col, RowInfo, cell_text, row_bg};
use crate::ui::theme::font;
use eframe::egui::{self, Id, Rect, Ui, Vec2, pos2};
use std::cmp::Ordering;

#[derive(Default)]
pub struct State {
    selected: Option<u32>,
    scroll_to: Option<u32>,
}

pub const ALL_COLS: &[(&str, &str, f32, bool)] = &[
    ("name", "Name", 190.0, false),
    ("pid", "PID", 70.0, true),
    ("status", "Status", 100.0, false),
    ("user", "User name", 110.0, false),
    ("session", "Session ID", 84.0, true),
    ("cpu", "CPU", 56.0, true),
    ("cpu_time", "CPU time", 90.0, true),
    ("mem", "Memory (active private working set)", 150.0, true),
    ("ws", "Working set (memory)", 140.0, true),
    ("peak", "Peak working set (memory)", 160.0, true),
    ("shared", "Memory (shared working set)", 160.0, true),
    ("swap", "Swap usage", 100.0, true),
    ("threads", "Threads", 70.0, true),
    ("handles", "Handles", 76.0, true),
    ("priority", "Base priority", 104.0, false),
    ("pf", "Page faults", 100.0, true),
    ("io_r", "I/O read bytes", 120.0, true),
    ("io_w", "I/O write bytes", 120.0, true),
    ("gpu", "GPU", 56.0, true),
    ("gpu_engine", "GPU engine", 120.0, false),
    ("gpu_mem", "GPU memory", 100.0, true),
    ("arch", "Architecture", 96.0, false),
    ("elevated", "Elevated", 76.0, false),
    ("path", "Image path name", 260.0, false),
    ("cmdline", "Command line", 360.0, false),
    ("unit", "Service / scope", 220.0, false),
    ("description", "Description", 260.0, false),
];

fn arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "x86" => "x86",
        "aarch64" => "ARM64",
        "arm" => "ARM",
        other => other,
    }
}

fn status(p: &Proc) -> &'static str {
    match p.state {
        'T' | 't' => "Suspended",
        'Z' => "Terminated",
        'D' => "Waiting",
        _ => "Running",
    }
}

fn text_of(p: &Proc, col: &str, idle: Option<f32>) -> String {
    match col {
        "name" => p.name.clone(),
        "pid" => p.pid.to_string(),
        "status" => status(p).into(),
        "user" => p.user.clone(),
        "session" => p.session.max(0).to_string(),
        "cpu" => format!("{:02.0}", idle.unwrap_or(p.cpu).min(99.0)),
        "cpu_time" => format::cpu_time(p.cpu_time),
        "mem" => format::kilobytes(p.private_mem),
        "ws" => format::kilobytes(p.rss),
        "peak" => format::kilobytes(p.peak_rss),
        "shared" => format::kilobytes(p.shared_mem),
        "swap" => format::kilobytes(p.swap),
        "threads" => p.threads.to_string(),
        "handles" => p.fds.map(|f| format::thousands(f as u64)).unwrap_or_default(),
        "priority" => {
            if p.policy == 1 || p.policy == 2 {
                "Realtime".into()
            } else {
                format::priority_label(p.nice).into()
            }
        }
        "pf" => format::thousands(p.page_faults),
        "io_r" => format::thousands(p.io_read_total),
        "io_w" => format::thousands(p.io_write_total),
        "gpu" => format!("{:02.0}", p.gpu.min(99.0)),
        "gpu_engine" => p.gpu_engine.clone().unwrap_or_default(),
        "gpu_mem" => format::kilobytes(p.gpu_mem),
        "arch" => {
            if p.kthread {
                String::new()
            } else {
                arch().into()
            }
        }
        "elevated" => if p.uid == 0 { "Yes" } else { "No" }.into(),
        "path" => p.exe.clone().unwrap_or_default(),
        "cmdline" => p.cmdline.clone(),
        "unit" => p.unit.clone().unwrap_or_default(),
        "description" => p.description.clone(),
        _ => String::new(),
    }
}

fn cmp(a: &Proc, b: &Proc, col: &str) -> Ordering {
    let f = |x: f64, y: f64| x.partial_cmp(&y).unwrap_or(Ordering::Equal);
    match col {
        "pid" => a.pid.cmp(&b.pid),
        "session" => a.session.cmp(&b.session),
        "cpu" => f(a.cpu as f64, b.cpu as f64),
        "cpu_time" => f(a.cpu_time, b.cpu_time),
        "mem" => a.private_mem.cmp(&b.private_mem),
        "ws" => a.rss.cmp(&b.rss),
        "peak" => a.peak_rss.cmp(&b.peak_rss),
        "shared" => a.shared_mem.cmp(&b.shared_mem),
        "swap" => a.swap.cmp(&b.swap),
        "threads" => a.threads.cmp(&b.threads),
        "handles" => a.fds.cmp(&b.fds),
        "priority" => b.nice.cmp(&a.nice),
        "pf" => a.page_faults.cmp(&b.page_faults),
        "io_r" => a.io_read_total.cmp(&b.io_read_total),
        "io_w" => a.io_write_total.cmp(&b.io_write_total),
        "gpu" => f(a.gpu as f64, b.gpu as f64),
        "gpu_mem" => a.gpu_mem.cmp(&b.gpu_mem),
        _ => text_of(a, col, None).to_lowercase().cmp(&text_of(b, col, None).to_lowercase()),
    }
    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    .then_with(|| a.pid.cmp(&b.pid))
}

const PRIORITIES: &[(&str, i32)] = &[("Realtime", -20), ("High", -10), ("Above normal", -5), ("Normal", 0), ("Below normal", 10), ("Low", 19)];

impl State {
    pub fn select(&mut self, pid: u32) {
        self.selected = Some(pid);
        self.scroll_to = Some(pid);
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Ctx) {
        let p = cx.p.clone();
        let snap = cx.snap;
        let sel = self.selected.filter(|pid| *pid != 0).and_then(|pid| snap.proc_by_pid(pid));
        let can_end = sel.map(|p| !p.kthread).unwrap_or(false);
        command_bar(ui, &p, "Details", |ui, labels| {
            if controls::command_button(ui, &p, Icon::Info, "Properties", sel.is_some(), labels).clicked() {
                cx.actions.push(Action::ProcProperties(sel.unwrap().pid));
            }
            let eff = sel.map(|p| p.efficiency()).unwrap_or(false);
            if controls::command_button(ui, &p, Icon::Efficiency, "Efficiency mode", can_end, labels).clicked() {
                let s = sel.unwrap();
                cx.actions.push(Action::Efficiency { pids: vec![s.pid], name: s.name.clone(), on: !eff });
            }
            if controls::command_button(ui, &p, Icon::EndTask, "End task", can_end, labels).clicked() {
                let s = sel.unwrap();
                cx.actions.push(Action::End { pids: vec![s.pid], name: s.name.clone(), system: false, details: true });
            }
            if controls::command_button(ui, &p, Icon::RunTask, "Run new task", true, labels).clicked() {
                cx.actions.push(Action::RunTask);
            }
        });

        // rows: System Idle Process + every process
        let idle = Proc { pid: 0, name: "System Idle Process".into(), user: "root".into(), description: "Percentage of time the processor is idle".into(), kthread: true, state: 'R', threads: snap.cpu.info.logical as u32, ..Default::default() };
        let mut list: Vec<&Proc> = snap.procs.iter().filter(|pr| cx.matches(&pr.name) || cx.matches(&pr.pid.to_string()) || cx.matches(&pr.description) || cx.matches(&pr.cmdline)).collect();
        if cx.matches(&idle.name) {
            list.push(&idle);
        }
        let col = cx.s.details_table.sort_col().unwrap_or("name").to_string();
        let asc = cx.s.details_table.ascending();
        let idle_cpu = snap.cpu.idle;
        list.sort_by(|a, b| {
            let o = if col == "cpu" {
                let av = if a.pid == 0 && a.kthread { idle_cpu } else { a.cpu };
                let bv = if b.pid == 0 && b.kthread { idle_cpu } else { b.cpu };
                av.partial_cmp(&bv).unwrap_or(Ordering::Equal).then_with(|| a.pid.cmp(&b.pid))
            } else {
                cmp(a, b, &col)
            };
            if asc { o } else { o.reverse() }
        });
        let rows: Vec<(u64, f32)> = list.iter().map(|pr| (pr.pid as u64 + 1, 26.0)).collect();
        if let Some(target) = self.scroll_to.take() {
            if let Some(idx) = list.iter().position(|pr| pr.pid == target) {
                cx.s.details_table.scroll_to = Some((idx as f32 * 26.0 - 120.0).max(0.0));
            }
        }
        let cols: Vec<Col> = cx
            .s
            .details_cols
            .iter()
            .filter_map(|id| ALL_COLS.iter().find(|c| c.0 == id))
            .map(|(id, label, w, right)| {
                let c = Col::new(id, *label, *w);
                if *right { c.right() } else { c }
            })
            .collect();
        let mut new_sel = self.selected;
        let mut actions = Vec::new();
        let mut col_toggle: Option<&'static str> = None;
        let visible: Vec<String> = cx.s.details_cols.clone();
        let hypr = snap.hypr;
        let _ = hypr;
        let out = table::table(
            ui,
            &p,
            Id::new("details_table"),
            &cols,
            &mut cx.s.details_table,
            34.0,
            &rows,
            |ui, ri: &RowInfo| {
                let pr = list[ri.index];
                let is_idle = pr.pid == 0 && pr.kthread;
                let painter = ui.painter().clone();
                let selected = self.selected == Some(pr.pid);
                row_bg(&painter, ri.rect, &p, selected, ri.resp.hovered());
                for (ci, c) in cols.iter().enumerate() {
                    let cell = ri.cells[ci];
                    if c.id == "name" {
                        let icon_rect = Rect::from_center_size(pos2(cell.min.x + 18.0, cell.center().y), Vec2::splat(16.0));
                        let icon = if pr.kthread { None } else { snap.db.icon_for(snap.db.by_binary(&pr.name), &pr.name) };
                        super::processes::paint_icon(ui, &painter, icon.as_deref(), pr.kthread, icon_rect, &p);
                        cell_text(ui, &painter, Rect::from_min_max(pos2(cell.min.x + 26.0, cell.min.y), cell.max), &pr.name, font(12.5), p.text, false);
                    } else {
                        let t = text_of(pr, c.id, if is_idle { Some(idle_cpu) } else { None });
                        cell_text(ui, &painter, cell, &t, font(12.5), p.text, c.right);
                    }
                }
                if ri.resp.clicked() || ri.resp.secondary_clicked() {
                    new_sel = Some(pr.pid);
                }
                if is_idle {
                    return;
                }
                ri.resp.context_menu(|ui| {
                    ui.set_min_width(230.0);
                    let k = pr.kthread;
                    if menu_item(ui, &p, Some(Icon::EndTask), "End task", !k, None) {
                        actions.push(Action::End { pids: vec![pr.pid], name: pr.name.clone(), system: false, details: true });
                    }
                    if menu_item(ui, &p, None, "End process tree", !k, None) {
                        actions.push(Action::EndTree { pid: pr.pid, name: pr.name.clone() });
                    }
                    menu_separator(ui, &p);
                    if menu_item(ui, &p, Some(Icon::Efficiency), "Efficiency mode", !k, Some(pr.efficiency())) {
                        actions.push(Action::Efficiency { pids: vec![pr.pid], name: pr.name.clone(), on: !pr.efficiency() });
                    }
                    submenu(ui, "Set priority", |ui| {
                        let cur = format::priority_label(pr.nice);
                        for (label, nice) in PRIORITIES {
                            if menu_item(ui, &p, None, label, !k, Some(cur == *label)) {
                                actions.push(Action::Priority { pids: vec![pr.pid], nice: *nice });
                            }
                        }
                    });
                    if menu_item(ui, &p, None, "Set affinity", !k, None) {
                        actions.push(Action::Affinity { pid: pr.pid, name: pr.name.clone() });
                    }
                    menu_separator(ui, &p);
                    if menu_item(ui, &p, Some(Icon::Folder), "Open file location", pr.exe.is_some(), None) {
                        actions.push(Action::OpenLocation(pr.exe.clone().unwrap()));
                    }
                    if menu_item(ui, &p, Some(Icon::Globe), "Search online", true, None) {
                        actions.push(Action::SearchOnline(pr.name.clone()));
                    }
                    if menu_item(ui, &p, Some(Icon::Info), "Properties", true, None) {
                        actions.push(Action::ProcProperties(pr.pid));
                    }
                    let svc = pr.unit.clone().filter(|u| u.ends_with(".service"));
                    if menu_item(ui, &p, Some(Icon::Services), "Go to service(s)", svc.is_some(), None) {
                        actions.push(Action::GoToServices(svc.unwrap()));
                    }
                });
            },
            |ui| {
                ui.set_min_width(240.0);
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    for (cid, label, _, _) in ALL_COLS {
                        if *cid == "name" {
                            continue;
                        }
                        let on = visible.iter().any(|c| c == cid);
                        if menu_item(ui, &p, None, label, true, Some(on)) {
                            col_toggle = Some(cid);
                        }
                    }
                });
            },
        );
        if out.empty_clicked {
            new_sel = None;
        }
        self.selected = new_sel;
        if let Some(c) = col_toggle {
            if let Some(i) = cx.s.details_cols.iter().position(|x| x == c) {
                cx.s.details_cols.remove(i);
            } else {
                let order: Vec<&str> = ALL_COLS.iter().map(|c| c.0).collect();
                cx.s.details_cols.push(c.to_string());
                cx.s.details_cols.sort_by_key(|x| order.iter().position(|o| o == x).unwrap_or(99));
            }
        }
        if can_end && ui.input(|i| i.key_pressed(egui::Key::Delete)) && !ui.memory(|m| m.focused().is_some()) {
            let s = sel.unwrap();
            actions.push(Action::End { pids: vec![s.pid], name: s.name.clone(), system: false, details: true });
        }
        cx.actions.extend(actions);
    }
}
