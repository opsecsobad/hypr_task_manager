//! System data collection. A background thread samples everything at the
//! configured "real time update speed" and publishes immutable snapshots.

pub mod actions;
pub mod cpu;
pub mod desktop;
pub mod disk;
pub mod gpu;
pub mod hypr;
pub mod mem;
pub mod net;
pub mod netdiag;
pub mod procs;
pub mod startup;
pub mod units;
pub mod users;
pub mod util;

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const HISTORY: usize = 60;

/// Oldest first, at most HISTORY samples.
pub type Series = Vec<f32>;

pub fn push(s: &mut Series, v: f32) {
    if s.len() >= HISTORY {
        s.remove(0);
    }
    s.push(v);
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AppHistEntry {
    pub name: String,
    pub icon: Option<String>,
    pub cpu_time: f64,
    pub net_bytes: u64,
    pub disk_bytes: u64,
    pub is_app: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AppHistory {
    pub since: i64,
    pub entries: HashMap<String, AppHistEntry>,
}

#[derive(Clone, Default)]
pub struct Totals {
    pub cpu: f32,
    pub mem: f32,
    pub disk: f32,
    pub net: f32,
    pub gpu: f32,
}

#[derive(Clone)]
pub struct Snapshot {
    pub seq: u64,
    pub cpu: cpu::CpuState,
    pub mem: mem::MemState,
    pub disks: Vec<disk::DiskState>,
    pub nets: Vec<net::NetState>,
    pub gpus: Vec<gpu::GpuState>,
    pub procs: Vec<procs::Proc>,
    pub groups: Vec<procs::Group>,
    pub totals: Totals,
    pub units: Arc<Vec<units::Unit>>,
    pub app_history: Arc<AppHistory>,
    pub sessions: Arc<Vec<users::Session>>,
    pub accounts: Arc<HashMap<u32, users::Account>>,
    pub db: Arc<desktop::DesktopDb>,
    pub hypr: bool,
    pub my_uid: u32,
    pub ready: bool,
}

impl Snapshot {
    fn empty() -> Self {
        Self {
            seq: 0,
            cpu: Default::default(),
            mem: Default::default(),
            disks: vec![],
            nets: vec![],
            gpus: vec![],
            procs: vec![],
            groups: vec![],
            totals: Default::default(),
            units: Arc::new(vec![]),
            app_history: Arc::new(AppHistory::default()),
            sessions: Arc::new(vec![]),
            accounts: Arc::new(HashMap::new()),
            db: Arc::new(desktop::DesktopDb::default()),
            hypr: false,
            my_uid: util::my_uid(),
            ready: false,
        }
    }

    pub fn proc_by_pid(&self, pid: u32) -> Option<&procs::Proc> {
        self.procs.binary_search_by_key(&pid, |p| p.pid).ok().map(|i| &self.procs[i])
    }
}

pub enum Cmd {
    SetInterval(Option<Duration>),
    RefreshNow,
    RefreshUnits,
    ClearAppHistory,
}

pub struct Collector {
    tx: Sender<Cmd>,
    latest: Arc<Mutex<Arc<Snapshot>>>,
}

impl Collector {
    pub fn start(repaint: Option<eframe::egui::Context>, interval: Option<Duration>, history: AppHistory) -> Self {
        let (tx, rx) = mpsc::channel();
        let latest = Arc::new(Mutex::new(Arc::new(Snapshot::empty())));
        let out = latest.clone();
        std::thread::Builder::new()
            .name("collector".into())
            .spawn(move || run(rx, out, repaint, interval, history))
            .expect("spawn collector");
        Self { tx, latest }
    }

    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.latest.lock().unwrap().clone()
    }

    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }
}

struct Sampler {
    cpu: cpu::CpuSampler,
    mem: mem::MemSampler,
    disk: disk::DiskSampler,
    net: net::NetSampler,
    gpu: gpu::GpuSampler,
    procs: procs::ProcScanner,
    db: Arc<desktop::DesktopDb>,
    units: Arc<Vec<units::Unit>>,
    unit_desc: HashMap<String, String>,
    sessions: Arc<Vec<users::Session>>,
    accounts: Arc<HashMap<u32, users::Account>>,
    history: AppHistory,
    seq: u64,
    hypr: bool,
    last_units: Option<Instant>,
    force_units: bool,
}

impl Sampler {
    fn new(history: AppHistory) -> Self {
        let cpu = cpu::CpuSampler::new();
        let mut mem = mem::MemSampler::new();
        let total = mem.sample(false).total;
        let procs = procs::ProcScanner::new(cpu.logical());
        let accounts = Arc::new(procs.accounts().clone());
        let mut history = history;
        if history.since == 0 {
            history.since = chrono::Local::now().timestamp();
        }
        Self {
            cpu,
            mem,
            disk: disk::DiskSampler::new(),
            net: net::NetSampler::new(),
            gpu: gpu::GpuSampler::new(total),
            procs,
            db: Arc::new(desktop::DesktopDb::load()),
            units: Arc::new(vec![]),
            unit_desc: HashMap::new(),
            sessions: Arc::new(vec![]),
            accounts,
            history,
            seq: 0,
            hypr: hypr::available(),
            last_units: None,
            force_units: true,
        }
    }

    fn sample(&mut self, record: bool) -> Snapshot {
        if self.force_units || self.last_units.map(|t| t.elapsed() > Duration::from_secs(10)).unwrap_or(true) {
            let list = units::list_all();
            self.unit_desc = list.iter().map(|u| (u.name.clone(), u.description.clone())).collect();
            self.units = Arc::new(list);
            self.sessions = Arc::new(users::signed_in());
            self.last_units = Some(Instant::now());
            self.force_units = false;
        }
        let cpu = self.cpu.sample(record).clone();
        let mem = self.mem.sample(record).clone();
        let disks = self.disk.sample(record).clone();
        let nets = self.net.sample(record).clone();
        let scan = self.procs.scan(&self.gpu);
        let gpus = self.gpu.sample(&scan.engine_util, &scan.gpu_mem, record).clone();
        let mut procs = scan.procs;
        let windows = if self.hypr { hypr::clients() } else { None };
        let groups = procs::build_groups(
            &mut procs,
            &procs::GroupInput {
                windows: windows.as_deref(),
                db: &self.db,
                unit_desc: &self.unit_desc,
                my_uid: util::my_uid(),
                interrupts: cpu.interrupts,
            },
        );
        self.cpu.set_processes(procs.len());
        let mut cpu = cpu;
        cpu.processes = procs.len();

        // Services: attach main pids.
        let mut main: HashMap<&str, u32> = HashMap::new();
        for p in &procs {
            if let Some(u) = &p.unit {
                let e = main.entry(u.as_str()).or_insert(p.pid);
                if p.pid < *e {
                    *e = p.pid;
                }
            }
        }
        let units: Vec<units::Unit> = self
            .units
            .iter()
            .map(|u| {
                let mut u = u.clone();
                u.main_pid = if u.running() { main.get(u.name.as_str()).copied() } else { None };
                u
            })
            .collect();

        // App history accumulation.
        if self.seq > 0 {
            for g in &groups {
                if g.pseudo || g.uid != util::my_uid() {
                    continue;
                }
                if g.delta_cpu <= 0.0 && g.delta_net == 0 && g.delta_disk == 0 {
                    continue;
                }
                let e = self.history.entries.entry(g.app_key.clone()).or_default();
                e.name = g.name.clone();
                if g.icon.is_some() {
                    e.icon = g.icon.clone();
                }
                e.is_app |= g.category() == procs::Category::App;
                e.cpu_time += g.delta_cpu;
                e.net_bytes += g.delta_net;
                e.disk_bytes += g.delta_disk;
            }
        }

        let net_total: f64 = nets.iter().map(|n| n.send_bps + n.recv_bps).sum();
        let link: f64 = nets.iter().filter(|n| n.connected).map(|n| n.link_mbps.unwrap_or(1000.0) * 1_000_000.0).sum::<f64>().max(1.0);
        let totals = Totals {
            cpu: cpu.usage,
            mem: mem.used_pct(),
            disk: disks.iter().map(|d| d.active).fold(0.0, f32::max),
            net: ((net_total / link) * 100.0).min(100.0) as f32,
            gpu: gpus.iter().map(|g| g.util).fold(0.0, f32::max),
        };
        self.seq += 1;
        Snapshot {
            seq: self.seq,
            cpu,
            mem,
            disks,
            nets,
            gpus,
            procs,
            groups,
            totals,
            units: Arc::new(units),
            app_history: Arc::new(self.history.clone()),
            sessions: self.sessions.clone(),
            accounts: self.accounts.clone(),
            db: self.db.clone(),
            hypr: self.hypr,
            my_uid: util::my_uid(),
            ready: self.seq > 1,
        }
    }
}

fn run(rx: Receiver<Cmd>, out: Arc<Mutex<Arc<Snapshot>>>, repaint: Option<eframe::egui::Context>, mut interval: Option<Duration>, history: AppHistory) {
    let mut s = Sampler::new(history);
    let publish = |snap: Snapshot| {
        *out.lock().unwrap() = Arc::new(snap);
        if let Some(c) = &repaint {
            c.request_repaint();
        }
    };
    // Prime deltas, then produce a real sample quickly.
    publish(s.sample(false));
    std::thread::sleep(Duration::from_millis(400));
    publish(s.sample(true));
    let mut next = Instant::now() + interval.unwrap_or(Duration::from_secs(1));
    loop {
        let wait = match interval {
            Some(_) => next.saturating_duration_since(Instant::now()),
            None => Duration::from_secs(3600),
        };
        match rx.recv_timeout(wait) {
            Ok(Cmd::SetInterval(i)) => {
                interval = i;
                next = Instant::now() + interval.unwrap_or(Duration::from_secs(1));
            }
            Ok(Cmd::RefreshNow) => {
                publish(s.sample(true));
                next = Instant::now() + interval.unwrap_or(Duration::from_secs(1));
            }
            Ok(Cmd::RefreshUnits) => {
                s.force_units = true;
                publish(s.sample(false));
            }
            Ok(Cmd::ClearAppHistory) => {
                s.history = AppHistory { since: chrono::Local::now().timestamp(), entries: HashMap::new() };
                publish(s.sample(false));
            }
            Err(RecvTimeoutError::Timeout) => {
                if interval.is_some() {
                    publish(s.sample(true));
                    next += interval.unwrap();
                    if next < Instant::now() {
                        next = Instant::now() + interval.unwrap();
                    }
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}
