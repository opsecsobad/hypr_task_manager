//! Application shell: title bar, navigation, dialogs, settings and actions.

use crate::pages;
use crate::sys::startup::StartupItem;
use crate::sys::units::Scope;
use crate::sys::{self, AppHistory, Cmd, Collector, Snapshot, actions};
use crate::ui::controls;
use crate::ui::icons::{self, Icon};
use crate::ui::table::TableState;
use crate::ui::theme::{self, Palette, font, over, semibold};
use eframe::egui::{self, Align2, CornerRadius, CursorIcon, Id, Key, Rect, ResizeDirection, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, ViewportCommand, pos2, vec2};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Hash)]
pub enum Page {
    Processes,
    Performance,
    AppHistory,
    Startup,
    Users,
    Details,
    Services,
    Settings,
}

impl Page {
    pub const MAIN: [Page; 7] = [Page::Processes, Page::Performance, Page::AppHistory, Page::Startup, Page::Users, Page::Details, Page::Services];
    pub fn title(&self) -> &'static str {
        match self {
            Page::Processes => "Processes",
            Page::Performance => "Performance",
            Page::AppHistory => "App history",
            Page::Startup => "Startup apps",
            Page::Users => "Users",
            Page::Details => "Details",
            Page::Services => "Services",
            Page::Settings => "Settings",
        }
    }
    pub fn icon(&self) -> Icon {
        match self {
            Page::Processes => Icon::Processes,
            Page::Performance => Icon::Performance,
            Page::AppHistory => Icon::AppHistory,
            Page::Startup => Icon::Startup,
            Page::Users => Icon::Users,
            Page::Details => Icon::Details,
            Page::Services => Icon::Services,
            Page::Settings => Icon::Settings,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum ThemeChoice {
    Light,
    Dark,
    System,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum Speed {
    High,
    Normal,
    Low,
    Paused,
}

impl Speed {
    pub fn interval(self) -> Option<Duration> {
        match self {
            Speed::High => Some(Duration::from_millis(500)),
            Speed::Normal => Some(Duration::from_secs(1)),
            Speed::Low => Some(Duration::from_secs(4)),
            Speed::Paused => None,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeChoice,
    pub start_page: Page,
    pub speed: Speed,
    pub always_on_top: bool,
    pub minimize_on_use: bool,
    pub hide_when_minimized: bool,
    pub full_account_name: bool,
    pub history_all: bool,
    pub confirm_efficiency: bool,
    pub nav_expanded: bool,
    pub proc_cols: Vec<String>,
    pub proc_table: TableState,
    pub group_by_type: bool,
    pub mem_pct: bool,
    pub disk_pct: bool,
    pub net_pct: bool,
    pub details_cols: Vec<String>,
    pub details_table: TableState,
    pub services_table: TableState,
    pub users_table: TableState,
    pub startup_cols: Vec<String>,
    pub startup_table: TableState,
    pub history_table: TableState,
    pub cpu_logical: bool,
    pub kernel_times: bool,
    pub summary_view: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::System,
            start_page: Page::Processes,
            speed: Speed::Normal,
            always_on_top: false,
            minimize_on_use: true,
            hide_when_minimized: false,
            full_account_name: false,
            history_all: false,
            confirm_efficiency: true,
            nav_expanded: true,
            proc_cols: ["name", "status", "cpu", "mem", "disk", "net", "gpu", "gpu_engine", "power", "power_trend"].map(String::from).to_vec(),
            proc_table: TableState::with_sort("name", true),
            group_by_type: true,
            mem_pct: false,
            disk_pct: false,
            net_pct: false,
            details_cols: ["name", "pid", "status", "user", "cpu", "mem", "arch", "description"].map(String::from).to_vec(),
            details_table: TableState::with_sort("name", true),
            services_table: TableState::with_sort("name", true),
            users_table: TableState::with_sort("user", true),
            startup_cols: ["name", "publisher", "status", "impact"].map(String::from).to_vec(),
            startup_table: TableState::with_sort("name", true),
            history_table: TableState::with_sort("name", true),
            cpu_logical: false,
            kernel_times: false,
            summary_view: false,
        }
    }
}

/// Something a page asks the shell to do.
pub enum Action {
    RunTask,
    End { pids: Vec<u32>, name: String, system: bool, details: bool },
    EndTree { pid: u32, name: String },
    Efficiency { pids: Vec<u32>, name: String, on: bool },
    Priority { pids: Vec<u32>, nice: i32 },
    Affinity { pid: u32, name: String },
    SwitchTo { pid: u32, address: String },
    GoToDetails(u32),
    GoToServices(String),
    OpenLocation(String),
    SearchOnline(String),
    ProcProperties(u32),
    Service { scope: Scope, verb: &'static str, unit: String },
    StartupToggle(StartupItem, bool),
    StartupProperties(StartupItem),
    SignOut { uid: u32, name: String },
    ClearHistory,
    RefreshNow,
    Copy(String),
    Error(String, String),
    Navigate(Page),
}

pub struct Ctx<'a> {
    pub p: &'a Palette,
    pub snap: &'a Snapshot,
    pub s: &'a mut Settings,
    pub search: &'a str,
    pub actions: &'a mut Vec<Action>,
    pub page_visible: bool,
}

impl Ctx<'_> {
    pub fn matches(&self, hay: &str) -> bool {
        self.search.is_empty() || hay.to_lowercase().contains(&self.search.to_lowercase())
    }
}

/// Command bar at the top of every page: title on the left, buttons on the right.
pub fn command_bar(ui: &mut Ui, p: &Palette, title: &str, add: impl FnOnce(&mut Ui, bool)) {
    let full = ui.available_rect_before_wrap();
    let rect = Rect::from_min_size(full.min, vec2(full.width(), 56.0));
    ui.allocate_rect(rect, Sense::hover());
    let tg = ui.painter().layout_no_wrap(title.to_string(), semibold(15.0), p.text);
    ui.painter().galley(pos2(rect.min.x + 24.0, rect.center().y - tg.size().y / 2.0), tg.clone(), p.text);
    let show_labels = rect.width() > 640.0;
    let btn_rect = Rect::from_min_max(pos2(rect.min.x + 40.0 + tg.size().x, rect.min.y + 12.0), pos2(rect.max.x - 16.0, rect.max.y - 12.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(btn_rect).layout(egui::Layout::right_to_left(egui::Align::Center)));
    child.spacing_mut().item_spacing.x = 4.0;
    add(&mut child, show_labels);
}

enum Dialog {
    Run { text: String, admin: bool, first: bool },
    Confirm { title: String, body: String, ok: String, action: Pending },
    Message { title: String, body: String },
    Affinity { pid: u32, name: String, cpus: Vec<bool> },
    Properties { title: String, rows: Vec<(String, String)> },
}

enum Pending {
    End(Vec<u32>),
    EndTree(u32),
    Efficiency(Vec<u32>, bool),
    SignOut(u32),
}

pub struct TaskManager {
    collector: Collector,
    snap: Arc<Snapshot>,
    s: Settings,
    page: Page,
    search: String,
    palette: Palette,
    applied_dark: Option<bool>,
    system_dark: Option<bool>,
    processes: pages::processes::State,
    performance: pages::performance::State,
    details: pages::details::State,
    services: pages::services::State,
    startup: pages::startup::State,
    users: pages::users::State,
    history: pages::history::State,
    dialog: Option<Dialog>,
    pending_kill: Vec<(u32, Instant)>,
    speed_sent: Speed,
    focus_search: bool,
    last_on_top: Option<bool>,
    maximized: bool,
}

fn detect_system_dark() -> Option<bool> {
    if let Some(out) = sys::util::run("gsettings", &["get", "org.gnome.desktop.interface", "color-scheme"]) {
        let v = out.trim().trim_matches('\'');
        if v == "prefer-dark" {
            return Some(true);
        }
        if v == "prefer-light" || v == "default" {
            return Some(false);
        }
    }
    None
}

impl TaskManager {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let s: Settings = cc.storage.and_then(|st| eframe::get_value(st, "settings")).unwrap_or_default();
        let hist: AppHistory = cc.storage.and_then(|st| eframe::get_value(st, "app_history")).unwrap_or_default();
        Self::with(cc.egui_ctx.clone(), s, hist)
    }

    pub fn with(ctx: egui::Context, s: Settings, hist: AppHistory) -> Self {
        theme::install_fonts(&ctx);
        egui_extras::install_image_loaders(&ctx);
        let collector = Collector::start(Some(ctx.clone()), s.speed.interval(), hist);
        let page = s.start_page;
        let system_dark = detect_system_dark();
        Self {
            snap: collector.snapshot(),
            collector,
            speed_sent: s.speed,
            page,
            search: String::new(),
            palette: Palette::light(),
            applied_dark: None,
            system_dark,
            processes: Default::default(),
            performance: Default::default(),
            details: Default::default(),
            services: Default::default(),
            startup: Default::default(),
            users: Default::default(),
            history: Default::default(),
            dialog: None,
            pending_kill: Vec::new(),
            focus_search: false,
            last_on_top: None,
            maximized: false,
            s,
        }
    }

    /// For screenshots/tests: jump to a page.
    pub fn set_page(&mut self, p: Page) {
        self.page = p;
    }

    pub fn settings_mut(&mut self) -> &mut Settings {
        &mut self.s
    }

    pub fn snapshot_ready(&self) -> bool {
        self.collector.snapshot().ready
    }

    fn dark(&self, ctx: &egui::Context) -> bool {
        match self.s.theme {
            ThemeChoice::Light => false,
            ThemeChoice::Dark => true,
            ThemeChoice::System => self.system_dark.or_else(|| ctx.system_theme().map(|t| t == egui::Theme::Dark)).unwrap_or(false),
        }
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let dark = self.dark(&ctx);
        if self.applied_dark != Some(dark) {
            self.palette = if dark { Palette::dark() } else { Palette::light() };
            theme::apply_style(&ctx, &self.palette);
            self.applied_dark = Some(dark);
        }
        if self.s.speed != self.speed_sent {
            self.collector.send(Cmd::SetInterval(self.s.speed.interval()));
            self.speed_sent = self.s.speed;
        }
        if self.last_on_top != Some(self.s.always_on_top) {
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if self.s.always_on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal }));
            self.last_on_top = Some(self.s.always_on_top);
        }
        self.snap = self.collector.snapshot();
        self.maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        self.escalate_kills();

        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0, self.palette.base);
        let title_h = 48.0;
        let title_rect = Rect::from_min_size(full.min, vec2(full.width(), title_h));
        self.title_bar(ui, title_rect);

        let auto_collapse = full.width() < 820.0;
        let expanded = self.s.nav_expanded && !auto_collapse;
        let nav_w = if expanded { 216.0 } else { 52.0 };
        let nav_rect = Rect::from_min_max(pos2(full.min.x, title_rect.max.y), pos2(full.min.x + nav_w, full.max.y));
        self.nav(ui, nav_rect, expanded);

        let content = Rect::from_min_max(pos2(nav_rect.max.x, title_rect.max.y), full.max);
        let cr = CornerRadius { nw: 8, ne: 0, sw: 0, se: 0 };
        ui.painter().rect_filled(content, cr, self.palette.layer);
        ui.painter().rect_stroke(content.expand(1.0), cr, Stroke::new(1.0, self.palette.layer_stroke), StrokeKind::Inside);

        let mut actions = Vec::new();
        let mut child = ui.new_child(UiBuilder::new().max_rect(content.shrink2(vec2(1.0, 1.0))).id_salt(("page", self.page)).layout(egui::Layout::top_down(egui::Align::Min)));
        child.set_clip_rect(content);
        {
            let mut cx = Ctx { p: &self.palette, snap: &self.snap, s: &mut self.s, search: &self.search, actions: &mut actions, page_visible: true };
            match self.page {
                Page::Processes => self.processes.ui(&mut child, &mut cx),
                Page::Performance => self.performance.ui(&mut child, &mut cx),
                Page::AppHistory => self.history.ui(&mut child, &mut cx),
                Page::Startup => self.startup.ui(&mut child, &mut cx),
                Page::Users => self.users.ui(&mut child, &mut cx),
                Page::Details => self.details.ui(&mut child, &mut cx),
                Page::Services => self.services.ui(&mut child, &mut cx),
                Page::Settings => pages::settings::ui(&mut child, &mut cx),
            }
        }
        self.shortcuts(&ctx, &mut actions);
        for a in actions {
            self.perform(&ctx, a);
        }
        self.dialogs(&ctx);
        self.resize_handles(ui, full);
    }

    fn title_bar(&mut self, ui: &mut Ui, rect: Rect) {
        let p = self.palette.clone();
        let drag = ui.interact(rect, Id::new("titlebar"), Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if drag.double_clicked() {
            ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!self.maximized));
        }
        let painter = ui.painter().clone();
        icons::paint(&painter, Icon::AppLogo, Rect::from_center_size(pos2(rect.min.x + 24.0, rect.center().y), Vec2::splat(16.0)), p.text);
        painter.text(pos2(rect.min.x + 44.0, rect.center().y), Align2::LEFT_CENTER, "Task Manager", font(12.0), p.text);

        // caption buttons
        let bw = 46.0;
        let bh = 32.0;
        let buttons = [(Icon::Minimize, 0), (if self.maximized { Icon::Restore } else { Icon::Maximize }, 1), (Icon::Close, 2)];
        for (i, (icon, kind)) in buttons.iter().enumerate() {
            let r = Rect::from_min_size(pos2(rect.max.x - bw * (3 - i) as f32, rect.min.y), vec2(bw, bh));
            let resp = ui.interact(r, Id::new(("caption", i)), Sense::click());
            let hovered = resp.hovered();
            if hovered {
                let fill = if *kind == 2 { p.close_hover } else { p.hover };
                painter.rect_filled(r, if *kind == 2 { CornerRadius { nw: 0, ne: 8, sw: 0, se: 0 } } else { CornerRadius::ZERO }, fill);
            }
            let color = if *kind == 2 && hovered { egui::Color32::WHITE } else { p.text };
            icons::paint(&painter, *icon, Rect::from_center_size(r.center(), Vec2::splat(10.0)), color);
            if resp.clicked() {
                match kind {
                    0 => ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true)),
                    1 => ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!self.maximized)),
                    _ => ui.ctx().send_viewport_cmd(ViewportCommand::Close),
                }
            }
        }

        // search box, centered
        let w = (rect.width() * 0.38).clamp(220.0, 480.0);
        let left_limit = rect.min.x + 150.0;
        let right_limit = rect.max.x - bw * 3.0 - 16.0;
        let mut x0 = rect.center().x - w / 2.0;
        if x0 < left_limit {
            x0 = left_limit;
        }
        let x1 = (x0 + w).min(right_limit);
        if x1 - x0 > 120.0 {
            let sr = Rect::from_min_max(pos2(x0, rect.center().y - 16.0), pos2(x1, rect.center().y + 16.0));
            let id = Id::new("search");
            let resp = controls::search_box(ui, &p, &mut self.search, sr, id);
            if self.focus_search {
                resp.request_focus();
                self.focus_search = false;
            }
            if resp.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                self.search.clear();
            }
            if !self.search.is_empty() && matches!(self.page, Page::Performance | Page::Settings) {
                self.page = Page::Processes;
            }
        }
    }

    fn nav(&mut self, ui: &mut Ui, rect: Rect, expanded: bool) {
        let p = self.palette.clone();
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        child.spacing_mut().item_spacing = Vec2::ZERO;
        let w = rect.width();
        // hamburger
        let (hr, hresp) = child.allocate_exact_size(vec2(w, 40.0), Sense::click());
        let hb = Rect::from_min_size(pos2(hr.min.x + 4.0, hr.min.y + 2.0), vec2(44.0, 36.0));
        let hh = child.interact(hb, Id::new("hamburger"), Sense::click());
        let _ = hresp;
        if hh.hovered() {
            child.painter().rect_filled(hb, 4, p.hover);
        }
        icons::paint(child.painter(), Icon::Menu, Rect::from_center_size(pos2(hb.min.x + 20.0, hb.center().y), Vec2::splat(16.0)), p.text);
        if hh.clicked() {
            self.s.nav_expanded = !self.s.nav_expanded;
        }
        child.add_space(4.0);
        for page in Page::MAIN {
            if controls::nav_item(&mut child, &p, page.icon(), page.title(), self.page == page, expanded, w).clicked() {
                self.page = page;
            }
        }
        // settings pinned to the bottom
        let bottom = Rect::from_min_size(pos2(rect.min.x, rect.max.y - 48.0), vec2(w, 40.0));
        let mut b = ui.new_child(UiBuilder::new().max_rect(bottom));
        if controls::nav_item(&mut b, &p, Icon::Settings, "Settings", self.page == Page::Settings, expanded, w).clicked() {
            self.page = Page::Settings;
        }
    }

    fn resize_handles(&self, ui: &mut Ui, full: Rect) {
        if self.maximized {
            return;
        }
        let m = 5.0;
        let zones = [
            (Rect::from_min_max(full.min, pos2(full.min.x + m, full.max.y)), ResizeDirection::West, CursorIcon::ResizeWest),
            (Rect::from_min_max(pos2(full.max.x - m, full.min.y), full.max), ResizeDirection::East, CursorIcon::ResizeEast),
            (Rect::from_min_max(pos2(full.min.x, full.max.y - m), full.max), ResizeDirection::South, CursorIcon::ResizeSouth),
            (Rect::from_min_max(pos2(full.max.x - 12.0, full.max.y - 12.0), full.max), ResizeDirection::SouthEast, CursorIcon::ResizeSouthEast),
            (Rect::from_min_max(pos2(full.min.x, full.max.y - 12.0), pos2(full.min.x + 12.0, full.max.y)), ResizeDirection::SouthWest, CursorIcon::ResizeSouthWest),
        ];
        for (i, (r, dir, cursor)) in zones.into_iter().enumerate() {
            let resp = ui.interact(r, Id::new(("resize", i)), Sense::drag());
            if resp.hovered() {
                ui.ctx().set_cursor_icon(cursor);
            }
            if resp.drag_started() {
                ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(dir));
            }
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let (ctrl_tab, ctrl_shift_tab, find, f5) = ctx.input_mut(|i| {
            let shift_tab = i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::Tab);
            let tab = i.consume_key(egui::Modifiers::COMMAND, Key::Tab);
            let find = i.consume_key(egui::Modifiers::COMMAND, Key::F) || i.consume_key(egui::Modifiers::COMMAND, Key::E);
            let f5 = i.consume_key(egui::Modifiers::NONE, Key::F5);
            (tab, shift_tab, find, f5)
        });
        let order: Vec<Page> = Page::MAIN.iter().copied().chain([Page::Settings]).collect();
        let idx = order.iter().position(|p| *p == self.page).unwrap_or(0);
        if ctrl_tab {
            self.page = order[(idx + 1) % order.len()];
        }
        if ctrl_shift_tab {
            self.page = order[(idx + order.len() - 1) % order.len()];
        }
        if find {
            self.focus_search = true;
        }
        if f5 {
            actions.push(Action::RefreshNow);
        }
    }

    fn escalate_kills(&mut self) {
        if self.pending_kill.is_empty() {
            return;
        }
        let now = Instant::now();
        let mut keep = Vec::new();
        for (pid, t) in self.pending_kill.drain(..) {
            if !actions::alive(pid) {
                continue;
            }
            if now.duration_since(t) > Duration::from_secs(4) {
                let _ = actions::signal(&[pid], libc::SIGKILL);
            } else {
                keep.push((pid, t));
            }
        }
        self.pending_kill = keep;
    }

    fn end_pids(&mut self, pids: &[u32]) {
        match actions::signal(pids, libc::SIGTERM) {
            Ok(()) => {
                let now = Instant::now();
                self.pending_kill.extend(pids.iter().map(|p| (*p, now)));
                self.collector.send(Cmd::RefreshNow);
            }
            Err(e) => self.error("Unable to terminate process", &format!("The operation could not be completed.\n\n{e}")),
        }
    }

    fn error(&mut self, title: &str, body: &str) {
        self.dialog = Some(Dialog::Message { title: title.into(), body: body.into() });
    }

    fn perform(&mut self, ctx: &egui::Context, a: Action) {
        match a {
            Action::RunTask => self.dialog = Some(Dialog::Run { text: String::new(), admin: false, first: true }),
            Action::End { pids, name, system, details } => {
                if details || system {
                    let body = if system {
                        format!("Do you want to end the system process \"{name}\"?\n\nEnding this process may make the system unstable or cause data loss. Are you sure you want to continue?")
                    } else {
                        format!("Do you want to end \"{name}\"?\n\nIf an open program is associated with this process, it will close and you will lose any unsaved data. If you end a system process, it might result in system instability. Are you sure you want to continue?")
                    };
                    self.dialog = Some(Dialog::Confirm { title: "Task Manager".into(), body, ok: "End process".into(), action: Pending::End(pids) });
                } else {
                    self.end_pids(&pids);
                }
            }
            Action::EndTree { pid, name } => {
                self.dialog = Some(Dialog::Confirm {
                    title: "Task Manager".into(),
                    body: format!("Do you want to end the process tree of \"{name}\"?\n\nIf open programs or processes are associated with this process tree, they will close and you will lose any unsaved data. If you end a system process, it might result in system instability. Are you sure you want to continue?"),
                    ok: "End process tree".into(),
                    action: Pending::EndTree(pid),
                });
            }
            Action::Efficiency { pids, name, on } => {
                if on && self.s.confirm_efficiency {
                    self.dialog = Some(Dialog::Confirm {
                        title: "Turn on Efficiency mode?".into(),
                        body: format!("Efficiency mode lowers the CPU and I/O priority of \"{name}\" to improve power efficiency.\n\nIt might cause instability for some processes. Restoring normal priority later may require administrator approval."),
                        ok: "Turn on Efficiency mode".into(),
                        action: Pending::Efficiency(pids, on),
                    });
                } else if let Err(e) = actions::set_efficiency(&pids, on) {
                    self.error("Unable to change Efficiency mode", &e);
                } else {
                    self.collector.send(Cmd::RefreshNow);
                }
            }
            Action::Priority { pids, nice } => {
                if let Err(e) = actions::set_nice(&pids, nice) {
                    self.error("Unable to change priority", &format!("The operation could not be completed.\n\n{e}"));
                }
                self.collector.send(Cmd::RefreshNow);
            }
            Action::Affinity { pid, name } => match actions::get_affinity(pid) {
                Some(cpus) => self.dialog = Some(Dialog::Affinity { pid, name, cpus }),
                None => self.error("Unable to access or set process affinity", "Access is denied."),
            },
            Action::SwitchTo { pid, address } => {
                let ok = if !address.is_empty() { sys::hypr::focus_address(&address) } else { sys::hypr::focus_pid(pid) };
                if ok && self.s.minimize_on_use {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                }
            }
            Action::GoToDetails(pid) => {
                self.page = Page::Details;
                self.details.select(pid);
            }
            Action::GoToServices(unit) => {
                self.page = Page::Services;
                self.services.select(&unit);
            }
            Action::OpenLocation(path) => actions::open_file_location(&path),
            Action::SearchOnline(term) => actions::search_online(&term),
            Action::ProcProperties(pid) => {
                if let Some(d) = self.proc_properties(pid) {
                    self.dialog = Some(d);
                }
            }
            Action::Service { scope, verb, unit } => {
                let tx_err: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
                let unit2 = unit.clone();
                // systemctl may block on a polkit prompt: run it off the UI thread.
                let err2 = tx_err.clone();
                let ctx2 = ctx.clone();
                std::thread::spawn(move || {
                    if let Err(e) = sys::units::control(scope, verb, &unit2) {
                        *err2.lock().unwrap() = Some(e);
                    }
                    ctx2.request_repaint();
                });
                self.services.pending_error = Some(tx_err);
                self.collector.send(Cmd::RefreshUnits);
            }
            Action::StartupToggle(item, on) => {
                match sys::startup::set_enabled(&item, on) {
                    Ok(()) => self.startup.reload(),
                    Err(e) => self.error("Unable to change startup state", &e),
                }
            }
            Action::StartupProperties(item) => {
                self.dialog = Some(Dialog::Properties {
                    title: format!("{} Properties", item.name),
                    rows: vec![
                        ("Name".into(), item.name.clone()),
                        ("Startup type".into(), item.kind.into()),
                        ("Status".into(), if item.enabled { "Enabled" } else { "Disabled" }.into()),
                        ("Package".into(), if item.publisher.is_empty() { "—".into() } else { item.publisher.clone() }),
                        ("Command".into(), item.command.clone()),
                        ("Location".into(), item.location.clone()),
                        ("Running now".into(), if item.running { "Yes" } else { "No" }.into()),
                    ],
                });
            }
            Action::SignOut { uid, name } => {
                self.dialog = Some(Dialog::Confirm {
                    title: "Sign off user?".into(),
                    body: format!("\"{name}\" will be signed off. Any unsaved data in their open programs will be lost."),
                    ok: "Sign off user".into(),
                    action: Pending::SignOut(uid),
                });
            }
            Action::ClearHistory => self.collector.send(Cmd::ClearAppHistory),
            Action::RefreshNow => self.collector.send(Cmd::RefreshNow),
            Action::Copy(t) => ctx.copy_text(t),
            Action::Error(t, b) => self.error(&t, &b),
            Action::Navigate(p) => self.page = p,
        }
    }

    fn proc_properties(&self, pid: u32) -> Option<Dialog> {
        let p = self.snap.proc_by_pid(pid)?;
        let path = p.exe.clone().unwrap_or_default();
        let meta = std::fs::metadata(&path).ok();
        let ts = |t: Option<std::time::SystemTime>| t.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| crate::ui::format::datetime(d.as_secs() as i64)).unwrap_or_else(|| "—".into());
        let started = sys::util::boot_time() + p.start_secs as i64;
        let mut rows = vec![
            ("Name".to_string(), p.name.clone()),
            ("Description".into(), p.description.clone()),
            ("Type".into(), if p.kthread { "Kernel thread".into() } else { "Application".into() }),
            ("Location".into(), if path.is_empty() { "Access is denied".into() } else { path.clone() }),
            ("Command line".into(), if p.cmdline.is_empty() { "—".into() } else { p.cmdline.clone() }),
            ("PID".into(), p.pid.to_string()),
            ("Parent PID".into(), p.ppid.to_string()),
            ("User".into(), p.user.clone()),
            ("Started".into(), crate::ui::format::datetime(started)),
        ];
        if let Some(m) = meta {
            rows.push(("Size".into(), format!("{} ({} bytes)", crate::ui::format::bytes(m.len()), crate::ui::format::thousands(m.len()))));
            rows.push(("Modified".into(), ts(m.modified().ok())));
            rows.push(("Accessed".into(), ts(m.accessed().ok())));
        }
        if let Some(u) = &p.unit {
            rows.push(("Service / scope".into(), u.clone()));
        }
        Some(Dialog::Properties { title: format!("{} Properties", p.name), rows })
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else { return };
        let p = self.palette.clone();
        let mut close = false;
        let mut follow: Option<Dialog> = None;
        let frame = egui::Frame::NONE.fill(p.layer).corner_radius(8).stroke(Stroke::new(1.0, p.menu_stroke)).shadow(ctx.global_style().visuals.window_shadow);
        let modal = egui::Modal::new(Id::new("dialog")).frame(frame).backdrop_color(p.smoke).show(ctx, |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            let width = 460.0;
            ui.set_width(width);
            let body_margin = egui::Margin { left: 24, right: 24, top: 24, bottom: 20 };
            let mut ok_clicked = false;
            let mut cancel_clicked = false;
            let mut buttons: Vec<(String, bool)> = Vec::new();
            egui::Frame::NONE.inner_margin(body_margin).show(ui, |ui| {
                ui.set_width(width - 48.0);
                match &mut dialog {
                    Dialog::Run { text, admin, first } => {
                        controls::heading(ui, &p, "Create new task", 20.0);
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new("Type the name of a program, folder, document, or Internet resource, and Linux will open it for you.").font(font(13.0)).color(p.text));
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Open:").font(font(13.0)));
                            let r = ui.add(egui::TextEdit::singleline(text).desired_width(ui.available_width()).font(font(13.0)).margin(vec2(8.0, 7.0)));
                            if *first {
                                r.request_focus();
                                *first = false;
                            }
                            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                ok_clicked = true;
                            }
                        });
                        controls::checkbox(ui, &p, admin, "Create this task with administrative privileges.");
                        buttons = vec![("OK".into(), true), ("Cancel".into(), false)];
                    }
                    Dialog::Confirm { title, body, ok, .. } => {
                        controls::heading(ui, &p, title, 20.0);
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new(body.as_str()).font(font(13.0)).color(p.text));
                        buttons = vec![(ok.clone(), true), ("Cancel".into(), false)];
                    }
                    Dialog::Message { title, body } => {
                        controls::heading(ui, &p, title, 20.0);
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new(body.as_str()).font(font(13.0)).color(p.text));
                        buttons = vec![("OK".into(), true)];
                    }
                    Dialog::Affinity { name, cpus, .. } => {
                        controls::heading(ui, &p, "Processor affinity", 20.0);
                        ui.label(egui::RichText::new(format!("Which processors are allowed to run \"{name}\"?")).font(font(13.0)).color(p.text));
                        let mut all = cpus.iter().all(|c| *c);
                        if controls::checkbox(ui, &p, &mut all, "<All Processors>").changed() {
                            cpus.iter_mut().for_each(|c| *c = all);
                        }
                        egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                            for (i, c) in cpus.iter_mut().enumerate() {
                                controls::checkbox(ui, &p, c, &format!("CPU {i}"));
                            }
                        });
                        buttons = vec![("OK".into(), cpus.iter().any(|c| *c)), ("Cancel".into(), false)];
                    }
                    Dialog::Properties { title, rows } => {
                        controls::heading(ui, &p, title, 20.0);
                        ui.add_space(6.0);
                        egui::Grid::new("props").num_columns(2).spacing(vec2(16.0, 8.0)).show(ui, |ui| {
                            for (k, v) in rows.iter() {
                                ui.label(egui::RichText::new(k.as_str()).font(font(13.0)).color(p.text2));
                                ui.add(egui::Label::new(egui::RichText::new(v.as_str()).font(font(13.0)).color(p.text)).wrap());
                                ui.end_row();
                            }
                        });
                        buttons = vec![("OK".into(), true)];
                    }
                }
            });
            // footer
            let footer = ui.available_rect_before_wrap();
            let fr = Rect::from_min_size(footer.min, vec2(width, 80.0));
            ui.painter().rect_filled(fr, CornerRadius { nw: 0, ne: 0, sw: 8, se: 8 }, p.base);
            ui.painter().hline(fr.x_range(), fr.min.y, Stroke::new(1.0, p.divider));
            let mut fchild = ui.new_child(UiBuilder::new().max_rect(fr.shrink(24.0)).layout(egui::Layout::left_to_right(egui::Align::Center)));
            let n = buttons.len().max(1) as f32;
            let bw = (width - 48.0 - 8.0 * (n - 1.0)) / n;
            fchild.spacing_mut().item_spacing.x = 8.0;
            for (i, (label, accent)) in buttons.iter().enumerate() {
                let enabled = !(matches!(dialog, Dialog::Affinity { .. }) && i == 0 && !*accent);
                let r = controls::button(&mut fchild, &p, label, *accent || (buttons.len() == 1), enabled, bw);
                if r.clicked() {
                    if i == 0 {
                        ok_clicked = true;
                    } else {
                        cancel_clicked = true;
                    }
                }
            }
            ui.allocate_rect(fr, Sense::hover());
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                cancel_clicked = true;
            }
            (ok_clicked, cancel_clicked)
        });
        let (ok, cancel) = modal.inner;
        if cancel {
            close = true;
        }
        if ok {
            close = true;
            match &dialog {
                Dialog::Run { text, admin, .. } => {
                    if let Err(e) = actions::run_task(text, *admin) {
                        follow = Some(Dialog::Message { title: text.clone(), body: e });
                    }
                }
                Dialog::Confirm { action, .. } => match action {
                    Pending::End(pids) => {
                        let pids = pids.clone();
                        self.end_pids(&pids);
                        follow = self.dialog.take();
                    }
                    Pending::EndTree(pid) => {
                        let mut tree = vec![*pid];
                        let mut i = 0;
                        while i < tree.len() {
                            let parent = tree[i];
                            tree.extend(self.snap.procs.iter().filter(|p| p.ppid == parent).map(|p| p.pid));
                            i += 1;
                        }
                        if let Err(e) = actions::signal(&tree, libc::SIGKILL) {
                            follow = Some(Dialog::Message { title: "Unable to terminate process".into(), body: format!("The operation could not be completed.\n\n{e}") });
                        }
                        self.collector.send(Cmd::RefreshNow);
                    }
                    Pending::Efficiency(pids, on) => {
                        if let Err(e) = actions::set_efficiency(pids, *on) {
                            follow = Some(Dialog::Message { title: "Unable to change Efficiency mode".into(), body: e });
                        }
                        self.collector.send(Cmd::RefreshNow);
                    }
                    Pending::SignOut(uid) => {
                        if let Err(e) = actions::terminate_user(*uid) {
                            follow = Some(Dialog::Message { title: "Unable to sign off user".into(), body: e });
                        }
                    }
                },
                Dialog::Affinity { pid, cpus, .. } => {
                    if let Err(e) = actions::set_affinity(*pid, cpus) {
                        follow = Some(Dialog::Message { title: "Unable to access or set process affinity".into(), body: e });
                    }
                }
                _ => {}
            }
        }
        if !close {
            self.dialog = Some(dialog);
        } else {
            self.dialog = follow;
        }
    }

    pub fn save_state(&self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, "settings", &self.s);
        eframe::set_value(storage, "app_history", &*self.collector.snapshot().app_history);
    }
}

impl eframe::App for TaskManager {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        TaskManager::ui(self, ui);
        if let Some(e) = self.services.pending_error.as_ref().and_then(|m| m.lock().unwrap().take()) {
            self.error("Unable to control service", &e);
        }
        if !self.pending_kill.is_empty() {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.save_state(storage);
    }

    fn auto_save_interval(&self) -> Duration {
        Duration::from_secs(60)
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let c = self.palette.base;
        [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, 1.0]
    }
}

#[allow(dead_code)]
pub fn hover_fill(p: &Palette) -> egui::Color32 {
    over(p.layer, p.hover)
}
