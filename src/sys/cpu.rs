//! CPU utilization, speed and static processor information.

use super::util::*;
use super::{Series, push};
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
pub struct CpuInfo {
    pub model: String,
    pub base_mhz: Option<f64>,
    pub sockets: usize,
    pub cores: usize,
    pub logical: usize,
    pub virtualization: String,
    pub l1: u64,
    pub l2: u64,
    pub l3: u64,
}

#[derive(Clone, Default)]
pub struct CpuState {
    pub info: Arc<CpuInfo>,
    /// Total utilization 0..100
    pub usage: f32,
    /// Kernel share of utilization 0..100
    pub kernel: f32,
    pub per_core: Vec<f32>,
    pub speed_ghz: f32,
    pub idle: f32,
    pub interrupts: f32,
    pub processes: usize,
    pub threads: usize,
    pub handles: usize,
    pub uptime: f64,
    pub hist: Series,
    pub hist_kernel: Series,
    pub core_hist: Vec<Series>,
    pub core_hist_kernel: Vec<Series>,
}

#[derive(Clone, Copy, Default)]
struct Times {
    user: u64,
    nice: u64,
    system: u64,
    idle: u64,
    iowait: u64,
    irq: u64,
    softirq: u64,
    steal: u64,
}

impl Times {
    fn total(&self) -> u64 {
        self.user + self.nice + self.system + self.idle + self.iowait + self.irq + self.softirq + self.steal
    }
    fn idle_all(&self) -> u64 {
        self.idle + self.iowait
    }
    fn kernel(&self) -> u64 {
        self.system + self.irq + self.softirq
    }
    fn irq(&self) -> u64 {
        self.irq + self.softirq
    }
}

fn parse_times(line: &str) -> Times {
    let v: Vec<u64> = line.split_whitespace().skip(1).map(|x| x.parse().unwrap_or(0)).collect();
    let g = |i: usize| v.get(i).copied().unwrap_or(0);
    Times { user: g(0), nice: g(1), system: g(2), idle: g(3), iowait: g(4), irq: g(5), softirq: g(6), steal: g(7) }
}

pub struct CpuSampler {
    info: Arc<CpuInfo>,
    prev: Option<(Times, Vec<Times>)>,
    state: CpuState,
}

impl CpuSampler {
    pub fn new() -> Self {
        let info = Arc::new(read_info());
        let n = info.logical.max(1);
        let state = CpuState {
            info: info.clone(),
            hist: Series::new(),
            hist_kernel: Series::new(),
            core_hist: vec![Series::new(); n],
            core_hist_kernel: vec![Series::new(); n],
            per_core: vec![0.0; n],
            ..Default::default()
        };
        Self { info, prev: None, state }
    }

    pub fn logical(&self) -> usize {
        self.info.logical.max(1)
    }

    pub fn sample(&mut self, record: bool) -> &CpuState {
        let stat = read_string("/proc/stat").unwrap_or_default();
        let mut total = Times::default();
        let mut cores = Vec::new();
        for line in stat.lines() {
            if line.starts_with("cpu ") {
                total = parse_times(line);
            } else if line.starts_with("cpu") {
                cores.push(parse_times(line));
            }
        }
        let pct = |a: &Times, b: &Times| -> (f32, f32, f32, f32) {
            let dt = b.total().saturating_sub(a.total()) as f32;
            if dt <= 0.0 {
                return (0.0, 0.0, 100.0, 0.0);
            }
            let idle = b.idle_all().saturating_sub(a.idle_all()) as f32;
            let kern = b.kernel().saturating_sub(a.kernel()) as f32;
            let irq = b.irq().saturating_sub(a.irq()) as f32;
            let usage = ((dt - idle) / dt * 100.0).clamp(0.0, 100.0);
            (usage, (kern / dt * 100.0).clamp(0.0, usage), (idle / dt * 100.0).clamp(0.0, 100.0), (irq / dt * 100.0).clamp(0.0, 100.0))
        };
        if let Some((pt, pc)) = &self.prev {
            let (u, k, idle, irq) = pct(pt, &total);
            self.state.usage = u;
            self.state.kernel = k;
            self.state.idle = idle;
            self.state.interrupts = irq;
            let n = cores.len().min(pc.len());
            self.state.per_core.resize(cores.len(), 0.0);
            if self.state.core_hist.len() < cores.len() {
                self.state.core_hist.resize(cores.len(), Series::new());
                self.state.core_hist_kernel.resize(cores.len(), Series::new());
            }
            for i in 0..n {
                let (u, k, _, _) = pct(&pc[i], &cores[i]);
                self.state.per_core[i] = u;
                if record {
                    push(&mut self.state.core_hist[i], u);
                    push(&mut self.state.core_hist_kernel[i], k);
                }
            }
            if record {
                push(&mut self.state.hist, self.state.usage);
                push(&mut self.state.hist_kernel, self.state.kernel);
            }
        }
        self.prev = Some((total, cores));

        // Speed: average of current frequencies.
        let mut sum = 0.0;
        let mut cnt = 0.0;
        for i in 0..self.logical() {
            if let Some(khz) = read_u64(format!("/sys/devices/system/cpu/cpu{i}/cpufreq/scaling_cur_freq")) {
                sum += khz as f64;
                cnt += 1.0;
            }
        }
        if cnt > 0.0 {
            self.state.speed_ghz = (sum / cnt / 1_000_000.0) as f32;
        } else if let Some(info) = read_string("/proc/cpuinfo") {
            let mhz: Vec<f64> = info
                .lines()
                .filter(|l| l.starts_with("cpu MHz"))
                .filter_map(|l| l.split(':').nth(1)?.trim().parse().ok())
                .collect();
            if !mhz.is_empty() {
                self.state.speed_ghz = (mhz.iter().sum::<f64>() / mhz.len() as f64 / 1000.0) as f32;
            }
        }

        // Threads (scheduling entities) from loadavg, handles from file-nr.
        if let Some(l) = read_string("/proc/loadavg") {
            if let Some(t) = l.split_whitespace().nth(3).and_then(|x| x.split('/').nth(1)).and_then(|x| x.parse().ok()) {
                self.state.threads = t;
            }
        }
        if let Some(f) = read_string("/proc/sys/fs/file-nr") {
            if let Some(h) = f.split_whitespace().next().and_then(|x| x.parse().ok()) {
                self.state.handles = h;
            }
        }
        self.state.uptime = uptime_secs();
        &self.state
    }

    pub fn state(&self) -> &CpuState {
        &self.state
    }

    pub fn set_processes(&mut self, n: usize) {
        self.state.processes = n;
    }
}

fn parse_cache_size(s: &str) -> u64 {
    let s = s.trim();
    let (num, mul) = if let Some(n) = s.strip_suffix('K') {
        (n, 1024)
    } else if let Some(n) = s.strip_suffix('M') {
        (n, 1024 * 1024)
    } else if let Some(n) = s.strip_suffix('G') {
        (n, 1024 * 1024 * 1024)
    } else {
        (s, 1)
    };
    num.trim().parse::<u64>().unwrap_or(0) * mul
}

fn read_info() -> CpuInfo {
    let cpuinfo = read_string("/proc/cpuinfo").unwrap_or_default();
    let field = |name: &str| -> Option<String> {
        cpuinfo
            .lines()
            .find(|l| l.split(':').next().map(|k| k.trim() == name).unwrap_or(false))
            .and_then(|l| l.splitn(2, ':').nth(1))
            .map(|v| v.trim().to_string())
    };
    let model = field("model name")
        .or_else(|| field("Model"))
        .or_else(|| field("Hardware"))
        .or_else(|| field("cpu model"))
        .unwrap_or_else(|| "Processor".into());
    let flags = field("flags").unwrap_or_default();

    let mut logical = 0usize;
    let mut packages = BTreeSet::new();
    let mut cores = BTreeSet::new();
    let mut caches: HashSet<(u32, String, String)> = HashSet::new();
    let (mut l1, mut l2, mut l3) = (0u64, 0u64, 0u64);
    if let Ok(rd) = std::fs::read_dir("/sys/devices/system/cpu") {
        let mut dirs: Vec<_> = rd
            .flatten()
            .filter(|e| {
                let n = e.file_name().to_string_lossy().to_string();
                n.starts_with("cpu") && n[3..].chars().all(|c| c.is_ascii_digit()) && n.len() > 3
            })
            .collect();
        dirs.sort_by_key(|e| e.file_name());
        for d in dirs {
            let p = d.path();
            if read_u64(p.join("online")) == Some(0) {
                continue;
            }
            logical += 1;
            let pkg = read_i64(p.join("topology/physical_package_id")).unwrap_or(0);
            let core = read_i64(p.join("topology/core_id")).unwrap_or(logical as i64);
            packages.insert(pkg);
            cores.insert((pkg, core));
            if let Ok(cd) = std::fs::read_dir(p.join("cache")) {
                for idx in cd.flatten() {
                    let ip = idx.path();
                    if !idx.file_name().to_string_lossy().starts_with("index") {
                        continue;
                    }
                    let level = read_u64(ip.join("level")).unwrap_or(0) as u32;
                    let ty = read_trim(ip.join("type")).unwrap_or_default();
                    let shared = read_trim(ip.join("shared_cpu_list")).unwrap_or_default();
                    let size = parse_cache_size(&read_trim(ip.join("size")).unwrap_or_default());
                    if caches.insert((level, ty.clone(), shared)) {
                        match level {
                            1 => l1 += size,
                            2 => l2 += size,
                            3 => l3 += size,
                            _ => {}
                        }
                    }
                }
            }
        }
    }
    if logical == 0 {
        logical = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    }

    let base_mhz = read_u64("/sys/devices/system/cpu/cpu0/cpufreq/base_frequency")
        .map(|k| k as f64 / 1000.0)
        .or_else(|| read_u64("/sys/devices/system/cpu/cpu0/acpi_cppc/nominal_freq").map(|m| m as f64))
        .or_else(|| {
            // "Intel(R) Core(TM) i5-6300U CPU @ 2.40GHz"
            let at = model.rfind('@')?;
            let s = model[at + 1..].trim().trim_end_matches("GHz").trim();
            s.parse::<f64>().ok().map(|g| g * 1000.0)
        })
        .or_else(|| read_u64("/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq").map(|k| k as f64 / 1000.0));

    let virtualization = if flags.contains(" vmx") || flags.contains(" svm") || flags.starts_with("vmx") || flags.starts_with("svm") {
        if std::path::Path::new("/dev/kvm").exists() { "Enabled" } else { "Disabled" }
    } else if flags.contains("hypervisor") {
        "Virtual machine"
    } else {
        "Not capable"
    }
    .to_string();

    CpuInfo {
        model,
        base_mhz,
        sockets: packages.len().max(1),
        cores: cores.len().max(1),
        logical,
        virtualization,
        l1,
        l2,
        l3,
    }
}
