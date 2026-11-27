//! Performance page: resource list with thumbnails and detailed graphs.

use crate::app::{Action, Ctx, command_bar};
use crate::sys::{HISTORY, Snapshot};
use crate::ui::controls::{self, menu_item, menu_separator, submenu};
use crate::ui::format;
use crate::ui::graph::{self, Spec};
use crate::ui::icons::Icon;
use crate::ui::theme::{GraphColors, Palette, Res, font, over, semibold, with_alpha};
use eframe::egui::{self, Align2, Color32, Id, Rect, Response, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Sel {
    #[default]
    Cpu,
    Mem,
    Disk(usize),
    Net(usize),
    Gpu(usize),
}

#[derive(Default)]
pub struct State {
    sel: Sel,
}

fn max_of(s: &[f32]) -> f32 {
    s.iter().copied().fold(0.0, f32::max)
}

fn spec<'a>(series: &'a [f32], max: f32, colors: GraphColors, seq: u64, grid: bool, bg: Color32) -> Spec<'a> {
    Spec { series, dashed: None, kernel: None, max, colors, seq, grid, bg, fill: true }
}

impl State {
    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Ctx) {
        let p = cx.p.clone();
        let snap = cx.snap;
        // keep selection valid
        self.sel = match self.sel {
            Sel::Disk(i) if i >= snap.disks.len() => Sel::Cpu,
            Sel::Net(i) if i >= snap.nets.len() => Sel::Cpu,
            Sel::Gpu(i) if i >= snap.gpus.len() => Sel::Cpu,
            s => s,
        };
        let mut copy_req = false;
        command_bar(ui, &p, "Performance", |ui, labels| {
            let r = controls::command_button(ui, &p, Icon::More, "More options", true, false);
            egui::Popup::menu(&r).show(|ui| {
                ui.set_min_width(210.0);
                if menu_item(ui, &p, None, "Graph summary view", true, Some(cx.s.summary_view)) {
                    cx.s.summary_view = !cx.s.summary_view;
                }
                if menu_item(ui, &p, Some(Icon::Copy), "Copy", true, None) {
                    copy_req = true;
                }
                menu_separator(ui, &p);
                if menu_item(ui, &p, Some(Icon::Restart), "Refresh now", true, None) {
                    cx.actions.push(Action::RefreshNow);
                }
            });
            if controls::command_button(ui, &p, Icon::RunTask, "Run new task", true, labels).clicked() {
                cx.actions.push(Action::RunTask);
            }
        });

        let area = ui.available_rect_before_wrap();
        ui.allocate_rect(area, Sense::hover());
        let summary = cx.s.summary_view;
        let list_w = if summary { 0.0 } else { (area.width() * 0.26).clamp(170.0, 250.0) };
        let list_rect = Rect::from_min_max(pos2(area.min.x + 8.0, area.min.y), pos2(area.min.x + 8.0 + list_w, area.max.y));
        if !summary {
            self.resource_list(ui, cx, &p, list_rect);
        }
        let detail = Rect::from_min_max(pos2(list_rect.max.x + 16.0, area.min.y + 4.0), pos2(area.max.x - 24.0, area.max.y - 16.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(detail).id_salt("perf_detail"));
        child.set_clip_rect(detail.expand(4.0));
        let text = match self.sel {
            Sel::Cpu => cpu_detail(&mut child, cx, &p, detail),
            Sel::Mem => mem_detail(&mut child, cx, &p, detail),
            Sel::Disk(i) => disk_detail(&mut child, cx, &p, detail, i),
            Sel::Net(i) => net_detail(&mut child, cx, &p, detail, i),
            Sel::Gpu(i) => gpu_detail(&mut child, cx, &p, detail, i),
        };
        if copy_req {
            cx.actions.push(Action::Copy(text));
        }
        let _ = snap;
    }

    fn resource_list(&mut self, ui: &mut Ui, cx: &mut Ctx, p: &Palette, rect: Rect) {
        let snap = cx.snap;
        let mut items: Vec<(Sel, String, Vec<String>, Res, Vec<f32>, Option<Vec<f32>>, f32)> = Vec::new();
        items.push((Sel::Cpu, "CPU".into(), vec![format!("{:.0}%  {:.2} GHz", snap.cpu.usage, snap.cpu.speed_ghz)], Res::Cpu, snap.cpu.hist.clone(), None, 100.0));
        let m = &snap.mem;
        items.push((
            Sel::Mem,
            "Memory".into(),
            vec![format!("{}/{} GB ({:.0}%)", format::gb(m.used), format::gb(m.total), m.used_pct())],
            Res::Mem,
            m.hist.clone(),
            None,
            100.0,
        ));
        for (i, d) in snap.disks.iter().enumerate() {
            items.push((Sel::Disk(i), d.title(), vec![d.kind.clone(), format!("{:.0}%", d.active)], Res::Disk, d.hist_active.clone(), None, 100.0));
        }
        for (i, n) in snap.nets.iter().enumerate() {
            let max = format::nice_ceiling(max_of(&n.hist_recv).max(max_of(&n.hist_send)) as f64, 100_000.0) as f32;
            let sub = if n.connected {
                vec![n.ssid.clone().unwrap_or_else(|| n.label.clone()), format!("S: {} R: {}", short_bits(n.send_bps), format::bits(n.recv_bps))]
            } else {
                vec![n.label.clone(), "Not connected".into()]
            };
            items.push((Sel::Net(i), n.label.clone(), sub, Res::Net, n.hist_recv.clone(), Some(n.hist_send.clone()), max));
        }
        for (i, g) in snap.gpus.iter().enumerate() {
            let t = g.temp_c.map(|t| format!(" ({t:.0} °C)")).unwrap_or_default();
            items.push((Sel::Gpu(i), g.title(), vec![g.name.clone(), format!("{:.0}%{t}", g.util)], Res::Gpu, g.hist.clone(), None, 100.0));
        }
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt("perf_list"));
        egui::ScrollArea::vertical().id_salt("perf_list_scroll").auto_shrink([false, false]).show(&mut child, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (sel, title, sub, res, series, dashed, max) in items {
                let h = 30.0 + sub.len() as f32 * 17.0 + 4.0;
                let h = h.max(70.0);
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
                let selected = self.sel == sel;
                if selected {
                    ui.painter().rect_filled(r, 6, p.selected);
                } else if resp.hovered() {
                    ui.painter().rect_filled(r, 6, p.hover);
                }
                let colors = p.graph(res);
                let thumb = Rect::from_min_size(pos2(r.min.x + 8.0, r.center().y - 24.0), vec2(72.0, 48.0));
                let mut sp = spec(&series, max, colors, snap.seq, false, p.graph_bg);
                sp.dashed = dashed.as_deref();
                graph::draw(ui.painter(), thumb, &sp);
                let tx = thumb.max.x + 12.0;
                let mut y = r.min.y + 10.0;
                let tg = crate::ui::table::galley(ui, &title, font(14.0), p.text, r.max.x - tx - 6.0);
                ui.painter().galley(pos2(tx, y), tg, p.text);
                y += 22.0;
                for s in &sub {
                    let g = crate::ui::table::galley(ui, s, font(12.0), p.text2, r.max.x - tx - 6.0);
                    ui.painter().galley(pos2(tx, y), g, p.text2);
                    y += 17.0;
                }
                if resp.clicked() {
                    self.sel = sel;
                }
                if resp.double_clicked() {
                    cx.s.summary_view = !cx.s.summary_view;
                }
            }
        });
    }
}

fn short_bits(b: f64) -> String {
    let s = format::bits(b);
    if b < 1.0 { "0".into() } else { s }
}

/// Title row: big resource name on the left, device name on the right.
fn title_row(ui: &mut Ui, p: &Palette, rect: Rect, title: &str, right: &str) -> f32 {
    let g = ui.painter().layout_no_wrap(title.to_string(), semibold(26.0), p.text);
    let h = g.size().y;
    ui.painter().galley(rect.min, g.clone(), p.text);
    let rg = crate::ui::table::galley(ui, right, font(16.0), p.text, rect.width() - g.size().x - 24.0);
    ui.painter().galley(pos2(rect.max.x - rg.size().x, rect.min.y + h - rg.size().y - 3.0), rg, p.text);
    h + 14.0
}

/// A graph with Task Manager's caption labels around it.
#[allow(clippy::too_many_arguments)]
fn labeled_graph(ui: &mut Ui, p: &Palette, rect: Rect, top_left: &str, top_right: &str, bottom: bool, sp: &Spec, id: Id) -> Response {
    let small = font(12.0);
    let lh = 18.0;
    ui.painter().text(rect.min, Align2::LEFT_TOP, top_left, small.clone(), p.text2);
    ui.painter().text(pos2(rect.max.x, rect.min.y), Align2::RIGHT_TOP, top_right, small.clone(), p.text2);
    let gh = rect.height() - lh - if bottom { lh } else { 2.0 };
    let gr = Rect::from_min_size(pos2(rect.min.x, rect.min.y + lh), vec2(rect.width(), gh.max(10.0)));
    graph::draw(ui.painter(), gr, sp);
    if bottom {
        ui.painter().text(pos2(rect.min.x, gr.max.y + 3.0), Align2::LEFT_TOP, "60 seconds", small.clone(), p.text2);
        ui.painter().text(pos2(rect.max.x, gr.max.y + 3.0), Align2::RIGHT_TOP, "0", small, p.text2);
    }
    ui.interact(gr, id, Sense::click())
}

/// Big-number statistic blocks (label above value) laid out in rows.
fn stat_blocks(ui: &mut Ui, p: &Palette, origin: egui::Pos2, rows: &[Vec<(&str, String)>], col_w: f32) -> f32 {
    let mut y = origin.y;
    for row in rows {
        let mut x = origin.x;
        let mut max_w = 0.0f32;
        for (label, value) in row {
            ui.painter().text(pos2(x, y), Align2::LEFT_TOP, *label, font(12.0), p.text2);
            let vg = ui.painter().layout_no_wrap(value.clone(), font(20.0), p.text);
            max_w = max_w.max(vg.size().x);
            let vw = vg.size().x;
            ui.painter().galley(pos2(x, y + 17.0), vg, p.text);
            x += col_w.max(vw + 24.0);
        }
        let _ = max_w;
        y += 58.0;
    }
    y - origin.y
}

/// Key/value list on the right side.
fn kv_list(ui: &mut Ui, p: &Palette, origin: egui::Pos2, rows: &[(&str, String)], key_w: f32, max_w: f32) -> f32 {
    let mut y = origin.y;
    for (k, v) in rows {
        ui.painter().text(pos2(origin.x, y), Align2::LEFT_TOP, format!("{k}:"), font(12.0), p.text2);
        let g = crate::ui::table::galley(ui, v, font(12.0), p.text, max_w - key_w);
        ui.painter().galley(pos2(origin.x + key_w, y), g, p.text);
        y += 20.0;
    }
    y - origin.y
}

fn stats_area(rect: Rect) -> (egui::Pos2, egui::Pos2, f32) {
    // left blocks and right key/value list
    let split = (rect.width() * 0.52).max(300.0);
    (rect.min, pos2(rect.min.x + split, rect.min.y), rect.width() - split)
}

fn graph_menu(ui: &mut Ui, cx: &mut Ctx, p: &Palette, cpu: bool, text: &str) {
    if cpu {
        submenu(ui, "Change graph to", |ui| {
            if menu_item(ui, p, None, "Overall utilization", true, Some(!cx.s.cpu_logical)) {
                cx.s.cpu_logical = false;
            }
            if menu_item(ui, p, None, "Logical processors", true, Some(cx.s.cpu_logical)) {
                cx.s.cpu_logical = true;
            }
        });
        if menu_item(ui, p, None, "Show kernel times", true, Some(cx.s.kernel_times)) {
            cx.s.kernel_times = !cx.s.kernel_times;
        }
        menu_separator(ui, p);
    }
    if menu_item(ui, p, None, "Graph summary view", true, Some(cx.s.summary_view)) {
        cx.s.summary_view = !cx.s.summary_view;
    }
    if menu_item(ui, p, Some(Icon::Copy), "Copy", true, None) {
        cx.actions.push(Action::Copy(text.to_string()));
    }
}

fn cpu_detail(ui: &mut Ui, cx: &mut Ctx, p: &Palette, rect: Rect) -> String {
    let snap: &Snapshot = cx.snap;
    let c = &snap.cpu;
    let info = &c.info;
    let colors = p.graph(Res::Cpu);
    let text = format!(
        "CPU\n\t{}\n\n\tBase speed:\t{}\n\tSockets:\t{}\n\tCores:\t{}\n\tLogical processors:\t{}\n\tVirtualization:\t{}\n\tL1 cache:\t{}\n\tL2 cache:\t{}\n\tL3 cache:\t{}\n\n\tUtilization\t{:.0}%\n\tSpeed\t{}\n\tUp time\t{}\n\tProcesses\t{}\n\tThreads\t{}\n\tHandles\t{}\n",
        info.model,
        info.base_mhz.map(|m| format!("{:.2} GHz", m / 1000.0)).unwrap_or("—".into()),
        info.sockets,
        info.cores,
        info.logical,
        info.virtualization,
        format::cache(info.l1),
        format::cache(info.l2),
        format::cache(info.l3),
        c.usage,
        format::ghz(c.speed_ghz),
        format::uptime(c.uptime),
        c.processes,
        c.threads,
        c.handles
    );
    let summary = cx.s.summary_view;
    let mut y = rect.min.y;
    if !summary {
        y += title_row(ui, p, rect, "CPU", &info.model);
    }
    let stats_h = if summary { 0.0 } else { 200.0 };
    let gh = (rect.max.y - y - stats_h - 12.0).max(120.0);
    let grect = Rect::from_min_size(pos2(rect.min.x, y), vec2(rect.width(), gh));
    let resp = if cx.s.cpu_logical && c.core_hist.len() > 1 {
        let n = c.core_hist.len();
        ui.painter().text(grect.min, Align2::LEFT_TOP, "% Utilization over 60 seconds", font(12.0), p.text2);
        let inner = Rect::from_min_max(pos2(grect.min.x, grect.min.y + 18.0), grect.max);
        let aspect = inner.width() / inner.height().max(1.0);
        let cols = ((n as f32 * aspect).sqrt().ceil() as usize).clamp(1, n);
        let rows = n.div_ceil(cols);
        let gap = 4.0;
        let cw = (inner.width() - gap * (cols as f32 - 1.0)) / cols as f32;
        let ch = (inner.height() - gap * (rows as f32 - 1.0)) / rows as f32;
        for i in 0..n {
            let (r, col) = (i / cols, i % cols);
            let cell = Rect::from_min_size(pos2(inner.min.x + col as f32 * (cw + gap), inner.min.y + r as f32 * (ch + gap)), vec2(cw, ch));
            let mut sp = spec(&c.core_hist[i], 100.0, colors, snap.seq, true, p.graph_bg);
            if cx.s.kernel_times {
                sp.kernel = Some(&c.core_hist_kernel[i]);
            }
            graph::draw(ui.painter(), cell, &sp);
        }
        ui.interact(inner, Id::new("cpu_graph"), Sense::click())
    } else {
        let mut sp = spec(&c.hist, 100.0, colors, snap.seq, true, p.graph_bg);
        if cx.s.kernel_times {
            sp.kernel = Some(&c.hist_kernel);
        }
        labeled_graph(ui, p, grect, "% Utilization over 60 seconds", "100%", true, &sp, Id::new("cpu_graph"))
    };
    let t2 = text.clone();
    resp.context_menu(|ui| {
        ui.set_min_width(220.0);
        graph_menu(ui, cx, p, true, &t2);
    });
    if resp.double_clicked() {
        cx.s.summary_view = !cx.s.summary_view;
    }
    if summary {
        return text;
    }
    let srect = Rect::from_min_max(pos2(rect.min.x, grect.max.y + 16.0), rect.max);
    let (left, right, rw) = stats_area(srect);
    stat_blocks(
        ui,
        p,
        left,
        &[
            vec![("Utilization", format!("{:.0}%", c.usage)), ("Speed", format::ghz(c.speed_ghz))],
            vec![("Processes", c.processes.to_string()), ("Threads", format::thousands(c.threads as u64)), ("Handles", format::thousands(c.handles as u64))],
            vec![("Up time", format::uptime(c.uptime))],
        ],
        100.0,
    );
    kv_list(
        ui,
        p,
        right,
        &[
            ("Base speed", info.base_mhz.map(|m| format!("{:.2} GHz", m / 1000.0)).unwrap_or("—".into())),
            ("Sockets", info.sockets.to_string()),
            ("Cores", info.cores.to_string()),
            ("Logical processors", info.logical.to_string()),
            ("Virtualization", info.virtualization.clone()),
            ("L1 cache", format::cache(info.l1)),
            ("L2 cache", format::cache(info.l2)),
            ("L3 cache", format::cache(info.l3)),
        ],
        140.0,
        rw,
    );
    text
}

fn mem_detail(ui: &mut Ui, cx: &mut Ctx, p: &Palette, rect: Rect) -> String {
    let snap = cx.snap;
    let m = &snap.mem;
    let colors = p.graph(Res::Mem);
    let text = format!(
        "Memory\n\t{} GB\n\n\tIn use (Compressed)\t{} GB ({})\n\tAvailable\t{} GB\n\tCommitted\t{}/{} GB\n\tCached\t{} GB\n\tPaged pool\t{}\n\tNon-paged pool\t{}\n\tSpeed:\t{}\n\tSlots used:\t{}\n\tForm factor:\t{}\n\tHardware reserved:\t{}\n",
        format::gb(m.installed),
        format::gb(m.used),
        format::bytes(m.compressed),
        format::gb(m.available),
        format::gb(m.committed),
        format::gb(m.commit_limit),
        format::gb(m.cached),
        format::bytes(m.paged_pool),
        format::bytes(m.nonpaged_pool),
        m.speed_mts.map(|s| format!("{s} MT/s")).unwrap_or("—".into()),
        m.slots.map(|(a, b)| format!("{a} of {b}")).unwrap_or("—".into()),
        m.form_factor.clone().unwrap_or("—".into()),
        format::bytes(m.hardware_reserved)
    );
    let summary = cx.s.summary_view;
    let mut y = rect.min.y;
    if !summary {
        y += title_row(ui, p, rect, "Memory", &format!("{} GB{}", format::gb(m.installed), m.mem_type.as_ref().map(|t| format!(" {t}")).unwrap_or_default()));
    }
    let stats_h = if summary { 0.0 } else { 200.0 };
    let comp_h = if summary { 0.0 } else { 62.0 };
    let gh = (rect.max.y - y - stats_h - comp_h - 12.0).max(110.0);
    let grect = Rect::from_min_size(pos2(rect.min.x, y), vec2(rect.width(), gh));
    let sp = spec(&m.hist, 100.0, colors, snap.seq, true, p.graph_bg);
    let resp = labeled_graph(ui, p, grect, "Memory usage", &format!("{} GB", format::gb(m.total)), true, &sp, Id::new("mem_graph"));
    let t2 = text.clone();
    resp.context_menu(|ui| {
        ui.set_min_width(220.0);
        graph_menu(ui, cx, p, false, &t2);
    });
    if resp.double_clicked() {
        cx.s.summary_view = !cx.s.summary_view;
    }
    if summary {
        return text;
    }
    // composition bar
    let cy = grect.max.y + 12.0;
    ui.painter().text(pos2(rect.min.x, cy), Align2::LEFT_TOP, "Memory composition", font(12.0), p.text2);
    let bar = Rect::from_min_size(pos2(rect.min.x, cy + 18.0), vec2(rect.width(), 26.0));
    let in_use = with_alpha(colors.line, if p.dark { 0.55 } else { 0.35 });
    let modified = with_alpha(colors.line, if p.dark { 0.75 } else { 0.55 });
    let standby = with_alpha(colors.line, 0.12);
    let parts = [
        (m.used as f32, over(p.graph_bg, in_use)),
        (m.modified as f32, over(p.graph_bg, modified)),
        (m.standby as f32, over(p.graph_bg, standby)),
        (m.free as f32, p.graph_bg),
    ];
    graph::composition(ui.painter(), bar, &parts, colors.line);
    // hover tooltips per segment
    if let Some(pos) = ui.ctx().pointer_hover_pos() {
        if bar.contains(pos) {
            let total: f32 = parts.iter().map(|x| x.0).sum::<f32>().max(1.0);
            let mut x = bar.min.x;
            let labels = [
                ("In use", format!("{} GB", format::gb(m.used)), "Memory used by processes, drivers, or the operating system"),
                ("Modified", format::bytes(m.modified), "Memory whose contents must be written to disk before it can be used for another purpose"),
                ("Standby", format::bytes(m.standby), "Memory that contains cached data and code that is not actively in use"),
                ("Free", format::bytes(m.free), "Memory that is not currently in use, and that will be repurposed first"),
            ];
            for (i, (v, _)) in parts.iter().enumerate() {
                let w = bar.width() * v / total;
                if pos.x >= x && pos.x < x + w {
                    let (name, val, desc) = &labels[i];
                    egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), Id::new("memtip"), egui::PopupAnchor::Pointer).show(|ui| {
                        ui.label(egui::RichText::new(format!("{name} ({val})")).font(semibold(13.0)));
                        ui.label(egui::RichText::new(*desc).font(font(12.0)));
                    });
                }
                x += w;
            }
        }
    }
    let srect = Rect::from_min_max(pos2(rect.min.x, bar.max.y + 18.0), rect.max);
    let (left, right, rw) = stats_area(srect);
    stat_blocks(
        ui,
        p,
        left,
        &[
            vec![("In use (Compressed)", format!("{} GB ({})", format::gb(m.used), format::bytes(m.compressed))), ("Available", format!("{} GB", format::gb(m.available)))],
            vec![("Committed", format!("{}/{} GB", format::gb(m.committed), format::gb(m.commit_limit))), ("Cached", format!("{} GB", format::gb(m.cached)))],
            vec![("Paged pool", format::bytes(m.paged_pool)), ("Non-paged pool", format::bytes(m.nonpaged_pool))],
        ],
        160.0,
    );
    kv_list(
        ui,
        p,
        right,
        &[
            ("Speed", m.speed_mts.map(|s| format!("{s} MT/s")).unwrap_or("—".into())),
            ("Slots used", m.slots.map(|(a, b)| format!("{a} of {b}")).unwrap_or("—".into())),
            ("Form factor", m.form_factor.clone().unwrap_or("—".into())),
            ("Hardware reserved", format::bytes(m.hardware_reserved)),
        ],
        140.0,
        rw,
    );
    text
}

fn disk_detail(ui: &mut Ui, cx: &mut Ctx, p: &Palette, rect: Rect, i: usize) -> String {
    let snap = cx.snap;
    let d = &snap.disks[i];
    let colors = p.graph(Res::Disk);
    let text = format!(
        "{}\n\t{}\n\n\tCapacity:\t{}\n\tFormatted:\t{}\n\tSystem disk:\t{}\n\tPage file:\t{}\n\tType:\t{}\n\n\tActive time\t{:.0}%\n\tAverage response time\t{:.1} ms\n\tRead speed\t{}\n\tWrite speed\t{}\n",
        d.title(),
        d.model,
        format::bytes(d.capacity),
        format::bytes(d.formatted),
        if d.system_disk { "Yes" } else { "No" },
        if d.page_file { "Yes" } else { "No" },
        d.kind,
        d.active,
        d.avg_response_ms,
        format::rate(d.read_bps),
        format::rate(d.write_bps)
    );
    let summary = cx.s.summary_view;
    let mut y = rect.min.y;
    if !summary {
        y += title_row(ui, p, rect, &d.title(), &d.model);
    }
    let stats_h = if summary { 0.0 } else { 140.0 };
    let avail = (rect.max.y - y - stats_h - 12.0).max(180.0);
    let g1 = Rect::from_min_size(pos2(rect.min.x, y), vec2(rect.width(), avail * 0.62));
    let sp = spec(&d.hist_active, 100.0, colors, snap.seq, true, p.graph_bg);
    let resp = labeled_graph(ui, p, g1, "Active time", "100%", true, &sp, Id::new("disk_graph"));
    let max = format::nice_ceiling(max_of(&d.hist_read).max(max_of(&d.hist_write)) as f64, 100.0 * 1024.0) as f32;
    let g2 = Rect::from_min_size(pos2(rect.min.x, g1.max.y + 10.0), vec2(rect.width(), avail * 0.38 - 10.0));
    let mut sp2 = spec(&d.hist_read, max, colors, snap.seq, true, p.graph_bg);
    sp2.dashed = Some(&d.hist_write);
    let resp2 = labeled_graph(ui, p, g2, "Disk transfer rate", &format::rate_label(max as f64), true, &sp2, Id::new("disk_graph2"));
    let t2 = text.clone();
    resp.union(resp2).context_menu(|ui| {
        ui.set_min_width(220.0);
        graph_menu(ui, cx, p, false, &t2);
    });
    if summary {
        return text;
    }
    let srect = Rect::from_min_max(pos2(rect.min.x, g2.max.y + 16.0), rect.max);
    let (left, right, rw) = stats_area(srect);
    stat_blocks(
        ui,
        p,
        left,
        &[
            vec![("Active time", format!("{:.0}%", d.active)), ("Average response time", format!("{:.1} ms", d.avg_response_ms))],
            vec![("Read speed", format::rate(d.read_bps)), ("Write speed", format::rate(d.write_bps))],
        ],
        170.0,
    );
    kv_list(
        ui,
        p,
        right,
        &[
            ("Capacity", format::bytes(d.capacity)),
            ("Formatted", format::bytes(d.formatted)),
            ("System disk", if d.system_disk { "Yes" } else { "No" }.into()),
            ("Page file", if d.page_file { "Yes" } else { "No" }.into()),
            ("Type", d.kind.clone()),
        ],
        110.0,
        rw,
    );
    // legend for read (solid) / write (dashed)
    let lx = left.x + 0.0;
    let ly = srect.min.y + 58.0 + 6.0;
    let _ = (lx, ly);
    text
}

fn net_detail(ui: &mut Ui, cx: &mut Ctx, p: &Palette, rect: Rect, i: usize) -> String {
    let snap = cx.snap;
    let n = &snap.nets[i];
    let colors = p.graph(Res::Net);
    let text = format!(
        "{}\n\t{}\n\n\tAdapter name:\t{}\n\tSSID:\t{}\n\tConnection type:\t{}\n\tIPv4 address:\t{}\n\tIPv6 address:\t{}\n\n\tSend\t{}\n\tReceive\t{}\n",
        n.label,
        n.adapter,
        n.label,
        n.ssid.clone().unwrap_or("—".into()),
        n.conn_type,
        n.ipv4.first().cloned().unwrap_or("—".into()),
        n.ipv6.first().cloned().unwrap_or("—".into()),
        format::bits(n.send_bps),
        format::bits(n.recv_bps)
    );
    let summary = cx.s.summary_view;
    let mut y = rect.min.y;
    if !summary {
        y += title_row(ui, p, rect, &n.label, &n.adapter);
    }
    let stats_h = if summary { 0.0 } else { 160.0 };
    let gh = (rect.max.y - y - stats_h - 12.0).max(120.0);
    let grect = Rect::from_min_size(pos2(rect.min.x, y), vec2(rect.width(), gh));
    let max = format::nice_ceiling(max_of(&n.hist_recv).max(max_of(&n.hist_send)) as f64, 100_000.0) as f32;
    let mut sp = spec(&n.hist_recv, max, colors, snap.seq, true, p.graph_bg);
    sp.dashed = Some(&n.hist_send);
    let resp = labeled_graph(ui, p, grect, "Throughput", &format::bits_label(max as f64), true, &sp, Id::new("net_graph"));
    let t2 = text.clone();
    resp.context_menu(|ui| {
        ui.set_min_width(220.0);
        graph_menu(ui, cx, p, false, &t2);
    });
    if summary {
        return text;
    }
    let srect = Rect::from_min_max(pos2(rect.min.x, grect.max.y + 16.0), rect.max);
    let (left, right, rw) = stats_area(srect);
    // Send / Receive with line legends
    let painter = ui.painter();
    let lw = 140.0;
    for (k, (label, val, dashed)) in [("Send", format::bits(n.send_bps), true), ("Receive", format::bits(n.recv_bps), false)].into_iter().enumerate() {
        let x = left.x + k as f32 * lw;
        let ly = left.y + 8.0;
        if dashed {
            painter.extend(egui::Shape::dashed_line(&[pos2(x, ly), pos2(x + 4.0, ly)], Stroke::new(2.0, colors.line), 2.0, 2.0));
            painter.line_segment([pos2(x, ly), pos2(x + 2.0, ly)], Stroke::new(2.0, colors.line));
        } else {
            painter.line_segment([pos2(x, ly), pos2(x + 4.0, ly)], Stroke::new(2.0, colors.line));
        }
        painter.text(pos2(x + 8.0, left.y), Align2::LEFT_TOP, label, font(12.0), p.text2);
        painter.text(pos2(x, left.y + 17.0), Align2::LEFT_TOP, val, font(20.0), p.text);
    }
    let mut rows = vec![("Adapter name", n.adapter.clone())];
    if n.wifi {
        rows.push(("SSID", n.ssid.clone().unwrap_or("—".into())));
    }
    rows.push(("Connection type", if n.connected { n.conn_type.clone() } else { "Not connected".into() }));
    if let Some(l) = n.link_mbps {
        rows.push(("Link speed", if l >= 1000.0 { format!("{:.1} Gbps", l / 1000.0) } else { format!("{l:.0} Mbps") }));
    }
    rows.push(("IPv4 address", if n.ipv4.is_empty() { "—".into() } else { n.ipv4.join(", ") }));
    rows.push(("IPv6 address", n.ipv6.iter().find(|a| !a.starts_with("fe80")).or(n.ipv6.first()).cloned().unwrap_or("—".into())));
    let h = kv_list(ui, p, right, &rows, 130.0, rw);
    if n.wifi {
        let y = right.y + h;
        ui.painter().text(pos2(right.x, y), Align2::LEFT_TOP, "Signal strength:", font(12.0), p.text2);
        let bars = n.signal_bars.unwrap_or(0);
        for b in 0..4u8 {
            let bh = 4.0 + b as f32 * 3.0;
            let r = Rect::from_min_size(pos2(right.x + 130.0 + b as f32 * 6.0, y + 14.0 - bh), vec2(4.0, bh));
            ui.painter().rect_filled(r, 0, if b < bars { p.text } else { p.disabled });
        }
    }
    text
}

fn gpu_detail(ui: &mut Ui, cx: &mut Ctx, p: &Palette, rect: Rect, i: usize) -> String {
    let snap = cx.snap;
    let g = &snap.gpus[i];
    let colors = p.graph(Res::Gpu);
    let text = format!(
        "{}\n\t{}\n\n\tDriver version:\t{}\n\tDriver date:\t{}\n\tPhysical location:\t{}\n\n\tUtilization\t{:.0}%\n\tShared GPU memory\t{}/{} GB\n",
        g.title(),
        g.name,
        g.driver_version,
        g.driver_date.clone().unwrap_or("—".into()),
        g.location.clone().unwrap_or("—".into()),
        g.util,
        format::gb(g.shared_used),
        format::gb(g.shared_total)
    );
    let summary = cx.s.summary_view;
    let mut y = rect.min.y;
    if !summary {
        y += title_row(ui, p, rect, &g.title(), &g.name);
    }
    let stats_h = if summary { 0.0 } else { 150.0 };
    let mem_graphs = if g.dedicated_total.is_some() { 2 } else { 1 };
    let avail = (rect.max.y - y - stats_h - 12.0).max(220.0);
    let engines_h = avail * 0.62;
    let gap = 12.0;
    let half_w = (rect.width() - gap) / 2.0;
    let eh = (engines_h - gap) / 2.0;
    let mut union: Option<Response> = None;
    for (k, e) in g.engines.iter().take(4).enumerate() {
        let (r, c) = (k / 2, k % 2);
        let er = Rect::from_min_size(pos2(rect.min.x + c as f32 * (half_w + gap), y + r as f32 * (eh + gap)), vec2(half_w, eh));
        let sp = spec(&e.hist, 100.0, colors, snap.seq, true, p.graph_bg);
        let resp = labeled_graph(ui, p, er, &e.name, &format!("{:.0}%", e.util), false, &sp, Id::new(("gpu_eng", k)));
        union = Some(match union {
            Some(u) => u.union(resp),
            None => resp,
        });
    }
    let mut yy = y + engines_h + gap;
    let mh = (avail - engines_h - gap * mem_graphs as f32) / mem_graphs as f32;
    if let (Some(_used), Some(total)) = (g.dedicated_used, g.dedicated_total) {
        let r = Rect::from_min_size(pos2(rect.min.x, yy), vec2(rect.width(), mh));
        let sp = spec(&g.hist_dedicated, 100.0, colors, snap.seq, true, p.graph_bg);
        labeled_graph(ui, p, r, "Dedicated GPU memory usage", &format!("{} GB", format::gb(total)), false, &sp, Id::new("gpu_ded"));
        yy += mh + gap;
    }
    let r = Rect::from_min_size(pos2(rect.min.x, yy), vec2(rect.width(), mh));
    let sp = spec(&g.hist_shared, 100.0, colors, snap.seq, true, p.graph_bg);
    labeled_graph(ui, p, r, "Shared GPU memory usage", &format!("{} GB", format::gb(g.shared_total)), false, &sp, Id::new("gpu_shared"));
    if let Some(u) = union {
        let t2 = text.clone();
        u.context_menu(|ui| {
            ui.set_min_width(220.0);
            graph_menu(ui, cx, p, false, &t2);
        });
    }
    if summary {
        return text;
    }
    let srect = Rect::from_min_max(pos2(rect.min.x, r.max.y + 16.0), rect.max);
    let (left, right, rw) = stats_area(srect);
    let mut row1 = vec![("Utilization", format!("{:.0}%", g.util))];
    if let (Some(u), Some(t)) = (g.dedicated_used, g.dedicated_total) {
        row1.push(("Dedicated GPU memory", format!("{}/{} GB", format::gb(u), format::gb(t))));
    }
    let total_mem = g.shared_total + g.dedicated_total.unwrap_or(0);
    let used_mem = g.shared_used + g.dedicated_used.unwrap_or(0);
    let row2 = vec![
        ("GPU Memory", format!("{}/{} GB", format::gb(used_mem), format::gb(total_mem))),
        ("Shared GPU memory", format!("{}/{} GB", format::gb(g.shared_used), format::gb(g.shared_total))),
    ];
    stat_blocks(ui, p, left, &[row1, row2], 160.0);
    let mut kv = vec![
        ("Driver version", g.driver_version.clone()),
        ("Driver date", g.driver_date.clone().unwrap_or("—".into())),
        ("Driver", g.driver.clone()),
        ("Physical location", g.location.clone().unwrap_or("—".into())),
    ];
    if let Some(t) = g.temp_c {
        kv.push(("GPU Temperature", format!("{t:.0} °C")));
    }
    kv_list(ui, p, right, &kv, 130.0, rw);
    let _ = (StrokeKind::Inside, HISTORY);
    text
}
