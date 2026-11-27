//! Process enumeration (/proc), per-process rates, and Windows-style grouping
//! into Apps / Background processes / System processes.

use super::desktop::DesktopDb;
use super::gpu::{GpuSampler, engine_label, parse_fdinfo};
use super::hypr::Window;
use super::netdiag::NetDiag;
use super::util::*;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
pub enum Category {
    App,
    Background,
    System,
}

impl Category {
    pub fn title(&self) -> &'static str {
        match self {
            Category::App => "Apps",
            Category::Background => "Background processes",
            Category::System => "System processes",
        }
    }
    pub fn type_label(&self) -> &'static str {
        match self {
            Category::App => "App",
            Category::Background => "Background process",
            Category::System => "System process",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub enum Power {
    #[default]
    VeryLow,
    Low,
    Moderate,
    High,
    VeryHigh,
}

impl Power {
    pub fn from_score(s: f32) -> Self {
        match s {
            s if s < 0.5 => Power::VeryLow,
            s if s < 3.0 => Power::Low,
            s if s < 10.0 => Power::Moderate,
            s if s < 30.0 => Power::High,
            _ => Power::VeryHigh,
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            Power::VeryLow => "Very low",
            Power::Low => "Low",
            Power::Moderate => "Moderate",
            Power::High => "High",
            Power::VeryHigh => "Very high",
        }
    }
    pub fn heat(&self) -> f32 {
        match self {
            Power::VeryLow => 0.0,
            Power::Low => 0.3,
            Power::Moderate => 0.55,
            Power::High => 0.8,
            Power::VeryHigh => 1.0,
        }
    }
}

pub fn power_score(cpu: f32, gpu: f32, disk_bps: f64, net_bps: f64) -> f32 {
    cpu + gpu * 0.7 + (disk_bps / 1_048_576.0) as f32 * 0.5 + (net_bps * 8.0 / 1_000_000.0) as f32 * 0.05
}

#[derive(Clone, Debug, Default)]
pub struct Proc {
    pub pid: u32,
    pub ppid: u32,
    pub uid: u32,
    pub user: String,
    pub name: String,
    pub comm: String,
    pub exe: Option<String>,
    pub cmdline: String,
    pub description: String,
    pub state: char,
    pub threads: u32,
    pub nice: i32,
    pub policy: u32,
    pub session: i32,
    pub cpu: f32,
    pub cpu_time: f64,
    pub start_secs: f64,
    pub private_mem: u64,
    pub rss: u64,
    pub peak_rss: u64,
    pub vm_size: u64,
    pub swap: u64,
    pub shared_mem: u64,
    pub disk_read: f64,
    pub disk_write: f64,
    pub io_read_total: u64,
    pub io_write_total: u64,
    pub net_send: f64,
    pub net_recv: f64,
    pub gpu: f32,
    pub gpu_engine: Option<String>,
    pub gpu_mem: u64,
    pub page_faults: u64,
    pub fds: Option<u32>,
    pub kthread: bool,
    pub cgroup: String,
    pub unit: Option<String>,
    pub power_trend: f32,
    pub delta_cpu: f64,
    pub delta_net: u64,
    pub delta_disk: u64,
}

impl Proc {
    pub fn disk(&self) -> f64 {
        self.disk_read + self.disk_write
    }
    pub fn net(&self) -> f64 {
        self.net_send + self.net_recv
    }
    pub fn suspended(&self) -> bool {
        self.state == 'T' || self.state == 't'
    }
    pub fn efficiency(&self) -> bool {
        !self.kthread && self.nice >= 19
    }
    pub fn power(&self) -> Power {
        Power::from_score(power_score(self.cpu, self.gpu, self.disk(), self.net()))
    }
}

#[derive(Clone, Debug, Default)]
pub struct Group {
    pub key: u64,
    pub category: Option<Category>,
    pub name: String,
    pub icon: Option<String>,
    pub members: Vec<usize>,
    pub cpu: f32,
    pub mem: u64,
    pub disk: f64,
    pub net: f64,
    pub gpu: f32,
    pub gpu_engine: Option<String>,
    pub power: Power,
    pub power_trend: Power,
    pub efficiency: bool,
    pub suspended: bool,
    pub window: Option<(u32, String)>,
    pub app_key: String,
    pub pseudo: bool,
    pub uid: u32,
    pub delta_cpu: f64,
    pub delta_net: u64,
    pub delta_disk: u64,
}

impl Group {
    pub fn category(&self) -> Category {
        self.category.unwrap_or(Category::Background)
    }
}

struct Cached {
    start: u64,
    comm: String,
    name: String,
    exe: Option<String>,
    cmdline: String,
    kthread: bool,
    cgroup: String,
    unit: Option<String>,
    cgroup_tick: u64,
    prev_ticks: u64,
    prev_io: Option<(u64, u64)>,
    drm_fds: Vec<u32>,
    drm_scan_tick: u64,
    prev_engines: HashMap<(u64, String), (u64, Option<u64>)>,
    power_ema: f32,
    fds: Option<u32>,
}

pub struct ScanResult {
    pub procs: Vec<Proc>,
    pub engine_util: HashMap<(usize, String), f32>,
    pub gpu_mem: HashMap<usize, u64>,
}

pub struct ProcScanner {
    cache: HashMap<u32, Cached>,
    last: Option<Instant>,
    hz: f64,
    ncpu: f64,
    page: u64,
    tick: u64,
    my_uid: u32,
    netdiag: NetDiag,
    accounts: HashMap<u32, super::users::Account>,
}

fn read_cmdline(pid: u32) -> String {
    std::fs::read(format!("/proc/{pid}/cmdline"))
        .map(|b| {
            let s: Vec<String> = b.split(|c| *c == 0).filter(|x| !x.is_empty()).map(|x| String::from_utf8_lossy(x).into_owned()).collect();
            s.join(" ")
        })
        .unwrap_or_default()
}

fn read_cgroup(pid: u32) -> (String, Option<String>) {
    let s = read_string(format!("/proc/{pid}/cgroup")).unwrap_or_default();
    let path = s
        .lines()
        .find_map(|l| l.strip_prefix("0::"))
        .or_else(|| s.lines().find_map(|l| l.split(":name=systemd:").nth(1)))
        .unwrap_or("/")
        .to_string();
    let unit = path
        .rsplit('/')
        .find(|c| c.ends_with(".service") || c.ends_with(".scope"))
        .map(|s| s.to_string());
    (path, unit)
}

fn display_name(comm: &str, exe: Option<&str>, cmdline: &str) -> String {
    let base = |p: &str| p.rsplit('/').next().unwrap_or(p).to_string();
    if let Some(e) = exe {
        let b = base(e);
        if b.starts_with(comm) || comm.len() < 15 && b == comm {
            return b;
        }
    }
    // Interpreted scripts: "bash /usr/bin/omarchy-launch-foo" -> "omarchy-launch-foo"
    for tok in cmdline.split_whitespace().take(3) {
        let b = base(tok);
        if comm.len() >= 15 && b.starts_with(comm) {
            return b;
        }
    }
    comm.to_string()
}

impl ProcScanner {
    pub fn new(ncpu: usize) -> Self {
        Self {
            cache: HashMap::new(),
            last: None,
            hz: clk_tck(),
            ncpu: ncpu.max(1) as f64,
            page: page_size(),
            tick: 0,
            my_uid: my_uid(),
            netdiag: NetDiag::new(),
            accounts: super::users::accounts(),
        }
    }

    pub fn user_name(&self, uid: u32) -> String {
        self.accounts.get(&uid).map(|a| a.name.clone()).unwrap_or_else(|| uid.to_string())
    }

    pub fn accounts(&self) -> &HashMap<u32, super::users::Account> {
        &self.accounts
    }

    pub fn scan(&mut self, gpus: &GpuSampler) -> ScanResult {
        self.tick += 1;
        let now = Instant::now();
        let dt = self.last.map(|t| now.duration_since(t).as_secs_f64()).unwrap_or(0.0);
        let first = self.last.is_none();
        self.last = Some(now);

        let mut pids: Vec<u32> = std::fs::read_dir("/proc")
            .map(|rd| rd.flatten().filter_map(|e| e.file_name().to_str().and_then(|s| s.parse().ok())).collect())
            .unwrap_or_default();
        pids.sort_unstable();

        let mut procs = Vec::with_capacity(pids.len());
        let mut live = HashSet::with_capacity(pids.len());
        let mut seen_clients: HashSet<(String, u64)> = HashSet::new();
        let mut engine_util: HashMap<(usize, String), f32> = HashMap::new();
        let mut gpu_mem: HashMap<usize, u64> = HashMap::new();
        let refresh_fds = self.tick % 5 == 1;

        for pid in pids {
            let Some(stat) = read_string(format!("/proc/{pid}/stat")) else { continue };
            let (Some(lp), Some(rp)) = (stat.find('('), stat.rfind(')')) else { continue };
            let comm = stat[lp + 1..rp].to_string();
            let f: Vec<&str> = stat[rp + 2..].split_whitespace().collect();
            if f.len() < 39 {
                continue;
            }
            let g = |i: usize| f[i].parse::<i64>().unwrap_or(0);
            let state = f[0].chars().next().unwrap_or('?');
            let ppid = g(1) as u32;
            let session = g(3) as i32;
            let flags = g(6) as u64;
            let minflt = g(7) as u64;
            let majflt = g(9) as u64;
            let ticks = (g(11) + g(12)) as u64;
            let nice = g(16) as i32;
            let threads = g(17) as u32;
            let start = g(19) as u64;
            let vsize = g(20) as u64;
            let policy = g(38) as u32;
            let kthread = flags & 0x0020_0000 != 0 || pid == 2 || ppid == 2;
            live.insert(pid);

            let fresh = match self.cache.get(&pid) {
                Some(c) => c.start != start,
                None => true,
            };
            if fresh {
                let exe = if kthread {
                    None
                } else {
                    std::fs::read_link(format!("/proc/{pid}/exe")).ok().map(|p| p.to_string_lossy().trim_end_matches(" (deleted)").to_string())
                };
                let cmdline = if kthread { String::new() } else { read_cmdline(pid) };
                let (cgroup, unit) = read_cgroup(pid);
                let name = if kthread { comm.clone() } else { display_name(&comm, exe.as_deref(), &cmdline) };
                self.cache.insert(
                    pid,
                    Cached {
                        start,
                        comm: comm.clone(),
                        name,
                        exe,
                        cmdline,
                        kthread,
                        cgroup,
                        unit,
                        cgroup_tick: self.tick,
                        prev_ticks: ticks,
                        prev_io: None,
                        drm_fds: Vec::new(),
                        drm_scan_tick: 0,
                        prev_engines: HashMap::new(),
                        power_ema: 0.0,
                        fds: None,
                    },
                );
            }
            let c = self.cache.get_mut(&pid).unwrap();
            if c.comm != comm && !kthread {
                // exec() happened
                c.comm = comm.clone();
                c.exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok().map(|p| p.to_string_lossy().trim_end_matches(" (deleted)").to_string());
                c.cmdline = read_cmdline(pid);
                c.name = display_name(&comm, c.exe.as_deref(), &c.cmdline);
            }
            if self.tick.saturating_sub(c.cgroup_tick) >= 10 {
                let (cg, unit) = read_cgroup(pid);
                c.cgroup = cg;
                c.unit = unit;
                c.cgroup_tick = self.tick;
            }

            let mut p = Proc {
                pid,
                ppid,
                name: c.name.clone(),
                comm: c.comm.clone(),
                exe: c.exe.clone(),
                cmdline: c.cmdline.clone(),
                state,
                threads,
                nice,
                policy,
                session,
                kthread,
                cgroup: c.cgroup.clone(),
                unit: c.unit.clone(),
                page_faults: minflt + majflt,
                vm_size: vsize,
                cpu_time: ticks as f64 / self.hz,
                start_secs: start as f64 / self.hz,
                ..Default::default()
            };

            // CPU
            if dt > 0.0 && !fresh {
                let d = ticks.saturating_sub(c.prev_ticks) as f64;
                p.cpu = ((d / (dt * self.hz * self.ncpu)) * 100.0).clamp(0.0, 100.0) as f32;
                p.delta_cpu = d / self.hz;
            } else if fresh && !first && dt > 0.0 {
                // started during the interval
                p.delta_cpu = ticks as f64 / self.hz;
            }
            c.prev_ticks = ticks;

            // Memory & uid
            if let Some(st) = read_string(format!("/proc/{pid}/status")) {
                for l in st.lines() {
                    let mut it = l.split_whitespace();
                    let key = it.next().unwrap_or("");
                    let val = || it.clone().next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
                    match key {
                        "Uid:" => p.uid = val() as u32,
                        "VmRSS:" => p.rss = val() * 1024,
                        "RssAnon:" => p.private_mem = val() * 1024,
                        "RssShmem:" => p.shared_mem = val() * 1024,
                        "VmSwap:" => p.swap = val() * 1024,
                        "VmHWM:" => p.peak_rss = val() * 1024,
                        _ => {}
                    }
                }
            } else {
                continue;
            }
            p.user = self.accounts.get(&p.uid).map(|a| a.name.clone()).unwrap_or_else(|| p.uid.to_string());
            let readable = p.uid == self.my_uid || self.my_uid == 0;

            // Disk I/O
            if readable && !kthread {
                if let Some(io) = read_string(format!("/proc/{pid}/io")) {
                    let mut rb = 0;
                    let mut wb = 0;
                    for l in io.lines() {
                        if let Some(v) = l.strip_prefix("read_bytes: ") {
                            rb = v.trim().parse().unwrap_or(0);
                        } else if let Some(v) = l.strip_prefix("write_bytes: ") {
                            wb = v.trim().parse().unwrap_or(0);
                        }
                    }
                    p.io_read_total = rb;
                    p.io_write_total = wb;
                    if let (Some((pr, pw)), true) = (c.prev_io, dt > 0.0) {
                        let dr = rb.saturating_sub(pr);
                        let dw = wb.saturating_sub(pw);
                        p.disk_read = dr as f64 / dt;
                        p.disk_write = dw as f64 / dt;
                        p.delta_disk = dr + dw;
                    }
                    c.prev_io = Some((rb, wb));
                }
            }

            // GPU via DRM fdinfo (only readable for our own processes).
            if readable && !kthread {
                if refresh_fds || c.drm_scan_tick == 0 {
                    c.drm_scan_tick = self.tick;
                    c.drm_fds.clear();
                    let mut count = 0u32;
                    if let Ok(rd) = std::fs::read_dir(format!("/proc/{pid}/fd")) {
                        for e in rd.flatten() {
                            count += 1;
                            if let Ok(t) = std::fs::read_link(e.path()) {
                                if t.as_os_str().as_encoded_bytes().starts_with(b"/dev/dri/") {
                                    if let Ok(n) = e.file_name().to_string_lossy().parse() {
                                        c.drm_fds.push(n);
                                    }
                                }
                            }
                        }
                        c.fds = Some(count);
                    }
                }
                let mut engines_now: HashMap<(u64, String), (u64, Option<u64>)> = HashMap::new();
                let mut best: Option<(f32, String)> = None;
                let mut per_engine: HashMap<(usize, String), f32> = HashMap::new();
                for fd in c.drm_fds.clone() {
                    let Some(text) = read_string(format!("/proc/{pid}/fdinfo/{fd}")) else { continue };
                    let Some(client) = parse_fdinfo(&text) else { continue };
                    if !seen_clients.insert((client.pdev.clone(), client.client_id)) {
                        continue;
                    }
                    let Some(gi) = gpus.pdev_index(&client.pdev) else { continue };
                    p.gpu_mem += client.resident;
                    *gpu_mem.entry(gi).or_default() += client.resident;
                    for (raw, val, cap, total) in &client.engines {
                        let key = (client.client_id, raw.clone());
                        engines_now.insert(key.clone(), (*val, *total));
                        let Some((pv, ptotal)) = c.prev_engines.get(&key) else { continue };
                        if dt <= 0.0 {
                            continue;
                        }
                        let dv = val.saturating_sub(*pv) as f64;
                        let util = match (total, ptotal) {
                            (Some(t), Some(pt)) if t > pt => dv / (t - pt) as f64 * 100.0 / *cap as f64,
                            (Some(_), _) => 0.0,
                            (None, _) => dv / (dt * 1e9 * *cap as f64) * 100.0,
                        } as f32;
                        let label = engine_label(gpus.driver_of(gi), raw);
                        *per_engine.entry((gi, label)).or_default() += util;
                    }
                }
                for ((gi, label), u) in per_engine {
                    let u = u.min(100.0);
                    *engine_util.entry((gi, label.clone())).or_default() += u;
                    if u > p.gpu {
                        p.gpu = u;
                        best = Some((u, format!("GPU {gi} - {label}")));
                    }
                }
                if let Some((_, e)) = best {
                    p.gpu_engine = Some(e);
                }
                c.prev_engines = engines_now;
            }
            p.fds = c.fds;
            procs.push(p);
        }
        self.cache.retain(|pid, _| live.contains(pid));

        // Per-process TCP traffic.
        let user_pids: Vec<u32> = procs.iter().filter(|p| !p.kthread && (p.uid == self.my_uid || self.my_uid == 0)).map(|p| p.pid).collect();
        let net = self.netdiag.sample(&user_pids);
        let alpha = if dt > 0.0 { (dt / 120.0).min(1.0) as f32 } else { 1.0 };
        for p in &mut procs {
            if let Some((s, r)) = net.get(&p.pid) {
                if dt > 0.0 {
                    p.net_send = *s as f64 / dt;
                    p.net_recv = *r as f64 / dt;
                }
                p.delta_net = s + r;
            }
            if let Some(c) = self.cache.get_mut(&p.pid) {
                let score = power_score(p.cpu, p.gpu, p.disk(), p.net());
                c.power_ema = c.power_ema * (1.0 - alpha) + score * alpha;
                p.power_trend = c.power_ema;
            }
        }
        ScanResult { procs, engine_util, gpu_mem }
    }
}

const BOUNDARIES: &[&str] = &[
    "systemd",
    "Hyprland",
    "hyprland",
    "sway",
    "niri",
    "river",
    "labwc",
    "wayfire",
    "kwin_wayland",
    "kwin_x11",
    "gnome-shell",
    "plasmashell",
    "Xorg",
    "Xwayland",
    "sddm",
    "sddm-helper",
    "gdm",
    "gdm-session-worker",
    "lightdm",
    "greetd",
    "login",
    "sshd",
    "uwsm",
    "walker",
    "elephant",
    "wofi",
    "rofi",
    "fuzzel",
    "tofi",
    "bemenu",
    "krunner",
    "kded6",
    "kded5",
    "xdg-desktop-portal",
    "dbus-daemon",
    "dbus-broker",
    "dbus-broker-launch",
    "systemd-run",
];

pub struct GroupInput<'a> {
    pub windows: Option<&'a [Window]>,
    pub db: &'a DesktopDb,
    pub unit_desc: &'a HashMap<String, String>,
    pub my_uid: u32,
    pub interrupts: f32,
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn find(parent: &mut [usize], mut x: usize) -> usize {
    while parent[x] != x {
        parent[x] = parent[parent[x]];
        x = parent[x];
    }
    x
}

fn union(parent: &mut [usize], a: usize, b: usize) {
    let (ra, rb) = (find(parent, a), find(parent, b));
    if ra != rb {
        parent[ra.max(rb)] = ra.min(rb);
    }
}

fn usable_desc(d: &str, unit: &str) -> bool {
    !d.is_empty() && d != unit && d.len() <= 52 && !d.starts_with('[')
}

pub fn build_groups(procs: &mut [Proc], input: &GroupInput) -> Vec<Group> {
    let n = procs.len();
    let idx: HashMap<u32, usize> = procs.iter().enumerate().map(|(i, p)| (p.pid, i)).collect();
    let mut window_of: HashMap<u32, &Window> = HashMap::new();
    if let Some(ws) = input.windows {
        for w in ws {
            window_of.entry(w.pid).or_insert(w);
        }
    }
    let boundary = |p: &Proc| p.pid <= 2 || BOUNDARIES.contains(&p.name.as_str()) || BOUNDARIES.contains(&p.comm.as_str());

    // Main pid of each unit (lowest pid in its cgroup).
    let mut unit_main: HashMap<&str, u32> = HashMap::new();
    for p in procs.iter() {
        if let Some(u) = &p.unit {
            let e = unit_main.entry(u.as_str()).or_insert(p.pid);
            if p.pid < *e {
                *e = p.pid;
            }
        }
    }

    // Descriptions for the Details page / group names.
    let descs: Vec<String> = procs
        .iter()
        .map(|p| {
            if p.kthread {
                return "Kernel thread".to_string();
            }
            if let Some(e) = input.db.by_binary(&p.name) {
                return e.name.clone();
            }
            if let Some(u) = &p.unit {
                if u.ends_with(".service") && unit_main.get(u.as_str()) == Some(&p.pid) {
                    if let Some(d) = input.unit_desc.get(u) {
                        if usable_desc(d, u) {
                            return d.clone();
                        }
                    }
                }
            }
            p.name.clone()
        })
        .collect();
    for (p, d) in procs.iter_mut().zip(descs) {
        p.description = d;
    }

    // 1) Process-tree grouping below "boundary" processes (init, compositor, launchers...).
    let kernel_root = idx.get(&2).copied();
    let mut uf: Vec<usize> = (0..n).collect();
    for i in 0..n {
        let p = &procs[i];
        if p.kthread {
            if let Some(k) = kernel_root {
                union(&mut uf, i, k);
            }
            continue;
        }
        if let Some(&pi) = idx.get(&p.ppid) {
            let parent = &procs[pi];
            if !boundary(parent) && !parent.kthread && parent.uid == p.uid {
                union(&mut uf, i, pi);
            }
        }
    }
    // 2) Everything inside one launched-app scope belongs together (Chromium/Electron
    //    move their main process into a new scope while helpers stay behind).
    let mut by_scope: HashMap<&str, usize> = HashMap::new();
    for i in 0..n {
        let p = &procs[i];
        if p.kthread || p.uid < 1000 {
            continue;
        }
        let leaf = p.cgroup.rsplit('/').next().unwrap_or("");
        if leaf.starts_with("app-") && leaf.ends_with(".scope") {
            match by_scope.get(p.cgroup.as_str()) {
                Some(&j) => union(&mut uf, i, j),
                None => {
                    by_scope.insert(p.cgroup.as_str(), i);
                }
            }
        }
    }
    // Chromium-style self-named scopes ("app-org.chromium.Chromium-<pid>.scope") hold only the
    // main process; its children were already joined through the process tree.

    let mut sets: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..n {
        let r = find(&mut uf, i);
        sets.entry(r).or_default().push(i);
    }

    struct Pre {
        mem: Vec<usize>,
        root: usize,
        window: Option<(u32, String, String)>,
        category: Category,
        name: String,
        icon: Option<String>,
        app_key: String,
    }
    let mut pres: Vec<Pre> = Vec::with_capacity(sets.len());
    for (_, mut mem) in sets {
        let in_set: HashSet<u32> = mem.iter().map(|&i| procs[i].pid).collect();
        mem.sort_by_key(|&i| procs[i].pid);
        let window = mem.iter().find_map(|&i| window_of.get(&procs[i].pid).map(|w| (procs[i].pid, w.address.clone(), w.class.clone())));
        let root = if let Some(k) = kernel_root.filter(|k| mem.contains(k)) {
            k
        } else if let Some((wpid, _, _)) = &window {
            idx[wpid]
        } else {
            *mem.iter().find(|&&i| !in_set.contains(&procs[i].ppid)).unwrap_or(&mem[0])
        };
        let rp = &procs[root];
        let is_kernel = rp.pid == 2 || rp.kthread;
        let category = if is_kernel || (rp.uid < 1000 || rp.uid == 65534) && window.is_none() {
            Category::System
        } else if window.is_some() {
            Category::App
        } else if input.windows.is_none()
            && rp.uid == input.my_uid
            && input.db.by_binary(&rp.name).map(|e| !e.no_display).unwrap_or(false)
            && idx.get(&rp.ppid).map(|&pi| boundary(&procs[pi])).unwrap_or(true)
        {
            Category::App
        } else {
            Category::Background
        };
        let (name, entry) = if is_kernel {
            ("System".to_string(), None)
        } else if let Some((_, _, class)) = &window {
            let e = input.db.by_class(class).or_else(|| input.db.by_binary(&rp.name));
            let nm = e.map(|e| e.name.clone()).unwrap_or_else(|| if class.is_empty() { rp.name.clone() } else { capitalize(class.rsplit('.').next().unwrap_or(class)) });
            (nm, e)
        } else {
            // Name background groups after their busiest member (wrappers/launch scripts
            // such as "start-hyprland" or "sh -c" shouldn't name the group).
            let src = mem.iter().copied().max_by(|&a, &b| procs[a].cpu_time.partial_cmp(&procs[b].cpu_time).unwrap_or(std::cmp::Ordering::Equal).then(b.cmp(&a))).unwrap_or(root);
            let sp = &procs[src];
            let e = input.db.by_binary(&sp.name).or_else(|| input.db.by_binary(&rp.name));
            (e.map(|e| e.name.clone()).unwrap_or_else(|| sp.description.clone()), e)
        };
        let icon_bin = if window.is_some() || is_kernel { rp.name.clone() } else { mem.iter().copied().max_by(|&a, &b| procs[a].cpu_time.partial_cmp(&procs[b].cpu_time).unwrap_or(std::cmp::Ordering::Equal)).map(|i| procs[i].name.clone()).unwrap_or_default() };
        let icon = if is_kernel { None } else { input.db.icon_for(entry, &icon_bin) };
        let app_key = entry.map(|e| e.id.clone()).unwrap_or_else(|| rp.name.clone());
        // root first
        mem.sort_by_key(|&i| (i != root, procs[i].pid));
        pres.push(Pre { mem, root, window, category, name, icon, app_key });
    }

    // 3) Like Windows, multiple instances of the same app collapse into one entry.
    let mut merged: Vec<Pre> = Vec::with_capacity(pres.len());
    let mut app_index: HashMap<String, usize> = HashMap::new();
    pres.sort_by_key(|p| procs[p.root].pid);
    for pre in pres {
        if pre.category == Category::App {
            if let Some(&j) = app_index.get(&pre.app_key) {
                let tgt = &mut merged[j];
                tgt.mem.extend(pre.mem);
                continue;
            }
            app_index.insert(pre.app_key.clone(), merged.len());
        }
        merged.push(pre);
    }

    let mut groups = Vec::with_capacity(merged.len() + 1);
    for pre in merged {
        let rp = &procs[pre.root];
        let is_kernel = rp.pid == 2 || rp.kthread;
        let mut g = Group {
            key: rp.pid as u64,
            category: Some(pre.category),
            name: pre.name,
            icon: pre.icon,
            app_key: pre.app_key,
            uid: rp.uid,
            window: pre.window.map(|(pid, addr, _)| (pid, addr)),
            efficiency: rp.efficiency(),
            suspended: pre.mem.iter().all(|&i| procs[i].suspended()) && !is_kernel,
            ..Default::default()
        };
        let mut best_gpu = 0.0f32;
        let mut trend = 0.0f32;
        for &i in &pre.mem {
            let p = &procs[i];
            g.cpu += p.cpu;
            g.mem += p.private_mem;
            g.disk += p.disk();
            g.net += p.net();
            g.delta_cpu += p.delta_cpu;
            g.delta_net += p.delta_net;
            g.delta_disk += p.delta_disk;
            trend += p.power_trend;
            if p.gpu > best_gpu {
                best_gpu = p.gpu;
                g.gpu_engine = p.gpu_engine.clone();
            }
            g.gpu = g.gpu.max(p.gpu);
        }
        g.cpu = g.cpu.min(100.0);
        g.power = Power::from_score(power_score(g.cpu, g.gpu, g.disk, g.net));
        g.power_trend = Power::from_score(trend);
        g.members = pre.mem;
        groups.push(g);
    }

    groups.push(Group {
        key: u64::MAX - 1,
        category: Some(Category::System),
        name: "System interrupts".into(),
        cpu: input.interrupts,
        power: Power::from_score(input.interrupts),
        power_trend: Power::from_score(input.interrupts),
        pseudo: true,
        app_key: "System interrupts".into(),
        ..Default::default()
    });
    groups
}
