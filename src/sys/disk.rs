//! Physical disks: active time, transfer rates, capacity and mount points.

use super::util::*;
use super::{Series, push};
use std::collections::HashMap;
use std::ffi::CString;
use std::path::Path;
use std::time::Instant;

#[derive(Clone, Default)]
pub struct DiskState {
    pub index: usize,
    pub dev: String,
    pub model: String,
    pub mounts: Vec<String>,
    pub kind: String,
    pub capacity: u64,
    pub formatted: u64,
    pub system_disk: bool,
    pub page_file: bool,
    pub active: f32,
    pub read_bps: f64,
    pub write_bps: f64,
    pub avg_response_ms: f32,
    pub hist_active: Series,
    pub hist_read: Series,
    pub hist_write: Series,
}

impl DiskState {
    pub fn title(&self) -> String {
        if self.mounts.is_empty() {
            format!("Disk {}", self.index)
        } else {
            format!("Disk {} ({})", self.index, self.mounts.join(" "))
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Stat {
    reads: u64,
    rsect: u64,
    rms: u64,
    writes: u64,
    wsect: u64,
    wms: u64,
    io_ticks: u64,
}

fn read_diskstats() -> HashMap<String, Stat> {
    let mut map = HashMap::new();
    if let Some(s) = read_string("/proc/diskstats") {
        for l in s.lines() {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() < 14 {
                continue;
            }
            let p = |i: usize| f[i].parse::<u64>().unwrap_or(0);
            map.insert(
                f[2].to_string(),
                Stat { reads: p(3), rsect: p(5), rms: p(6), writes: p(7), wsect: p(9), wms: p(10), io_ticks: p(12) },
            );
        }
    }
    map
}

fn is_physical(name: &str) -> bool {
    !(name.starts_with("loop")
        || name.starts_with("ram")
        || name.starts_with("zram")
        || name.starts_with("dm-")
        || name.starts_with("md")
        || name.starts_with("nbd")
        || name.starts_with("sr")
        || name.starts_with("fd"))
        && Path::new(&format!("/sys/block/{name}/device")).exists()
}

/// All block device names that "belong" to a disk (partitions + holders, recursively).
fn descendants(disk: &str) -> Vec<String> {
    let mut out = vec![disk.to_string()];
    let base = format!("/sys/block/{disk}");
    if let Ok(rd) = std::fs::read_dir(&base) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with(disk) && e.path().join("partition").exists() {
                out.push(n);
            }
        }
    }
    let mut i = 0;
    while i < out.len() {
        let dev = out[i].clone();
        let holders = if dev == disk { format!("{base}/holders") } else if Path::new(&format!("{base}/{dev}/holders")).exists() { format!("{base}/{dev}/holders") } else { format!("/sys/block/{dev}/holders") };
        if let Ok(rd) = std::fs::read_dir(&holders) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if !out.contains(&n) {
                    out.push(n);
                }
            }
        }
        i += 1;
    }
    out
}

struct Mount {
    dev: String, // kernel name, e.g. "dm-0" or "sda1"
    target: String,
    fstype: String,
}

fn unescape_mount(s: &str) -> String {
    s.replace("\\040", " ").replace("\\011", "\t").replace("\\134", "\\")
}

fn read_mounts() -> Vec<Mount> {
    let mut out = Vec::new();
    if let Some(s) = read_string("/proc/mounts") {
        for l in s.lines() {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() < 3 || !f[0].starts_with("/dev/") {
                continue;
            }
            let src = std::fs::canonicalize(f[0]).ok();
            let dev = src
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| f[0].trim_start_matches("/dev/").to_string());
            out.push(Mount { dev, target: unescape_mount(f[1]), fstype: f[2].to_string() });
        }
    }
    out
}

fn statvfs_size(path: &str) -> u64 {
    let Ok(c) = CString::new(path) else { return 0 };
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } == 0 {
        st.f_blocks as u64 * st.f_frsize as u64
    } else {
        0
    }
}

fn mount_rank(t: &str) -> u32 {
    match t {
        "/" => 0,
        "/boot" => 1,
        "/boot/efi" | "/efi" => 2,
        "/home" => 3,
        _ if t.starts_with("/run/media") || t.starts_with("/media") || t.starts_with("/mnt") => 4,
        _ => 100,
    }
}

pub struct DiskSampler {
    prev: Option<(Instant, HashMap<String, Stat>)>,
    disks: Vec<DiskState>,
    tick: u64,
}

impl DiskSampler {
    pub fn new() -> Self {
        let mut s = Self { prev: None, disks: Vec::new(), tick: 0 };
        s.refresh_layout();
        s
    }

    fn refresh_layout(&mut self) {
        let mut names: Vec<String> = std::fs::read_dir("/sys/block")
            .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect())
            .unwrap_or_default();
        names.retain(|n| is_physical(n) && read_u64(format!("/sys/block/{n}/size")).unwrap_or(0) > 0);
        names.sort_by(|a, b| {
            // nvme first then sdX, natural order
            let ka = (if a.starts_with("nvme") { 0 } else { 1 }, a.len(), a.clone());
            let kb = (if b.starts_with("nvme") { 0 } else { 1 }, b.len(), b.clone());
            ka.cmp(&kb)
        });
        let mounts = read_mounts();
        let swaps: Vec<String> = read_string("/proc/swaps")
            .map(|s| s.lines().skip(1).filter_map(|l| l.split_whitespace().next().map(|x| x.to_string())).collect())
            .unwrap_or_default();
        let mut disks = Vec::new();
        for (i, name) in names.iter().enumerate() {
            let devs = descendants(name);
            let mut mps: Vec<&Mount> = mounts.iter().filter(|m| devs.contains(&m.dev)).collect();
            mps.sort_by_key(|m| (mount_rank(&m.target), m.target.len()));
            let mut labels: Vec<String> = Vec::new();
            for m in &mps {
                if mount_rank(&m.target) < 100 && !labels.contains(&m.target) && labels.len() < 3 {
                    labels.push(m.target.clone());
                }
            }
            if labels.is_empty() {
                if let Some(m) = mps.first() {
                    labels.push(m.target.clone());
                }
            }
            // Formatted: one statvfs per distinct filesystem device.
            let mut seen = Vec::new();
            let mut formatted = 0;
            for m in &mps {
                if !seen.contains(&m.dev) && !m.fstype.starts_with("fuse") {
                    seen.push(m.dev.clone());
                    formatted += statvfs_size(&m.target);
                }
            }
            let system_disk = mps.iter().any(|m| m.target == "/");
            let page_file = swaps.iter().any(|sw| {
                if sw.starts_with("/dev/") {
                    let d = std::fs::canonicalize(sw).ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()));
                    d.map(|d| devs.contains(&d)).unwrap_or(false)
                } else {
                    // swap file: find the mount containing it
                    mounts
                        .iter()
                        .filter(|m| sw.starts_with(&m.target))
                        .max_by_key(|m| m.target.len())
                        .map(|m| devs.contains(&m.dev))
                        .unwrap_or(false)
                }
            });
            let base = format!("/sys/block/{name}");
            let rotational = read_u64(format!("{base}/queue/rotational")).unwrap_or(0) == 1;
            let removable = read_u64(format!("{base}/removable")).unwrap_or(0) == 1
                || std::fs::canonicalize(&base).map(|p| p.to_string_lossy().contains("/usb")).unwrap_or(false);
            let kind = if removable {
                "Removable".to_string()
            } else if name.starts_with("nvme") {
                "SSD (NVMe)".to_string()
            } else if name.starts_with("mmcblk") {
                "Removable".to_string()
            } else if rotational {
                "HDD".to_string()
            } else {
                "SSD".to_string()
            };
            let model = read_trim(format!("{base}/device/model"))
                .or_else(|| read_trim(format!("{base}/device/name")))
                .map(|m| m.split_whitespace().collect::<Vec<_>>().join(" "))
                .unwrap_or_else(|| name.clone());
            let prev = self.disks.iter().find(|d| &d.dev == name);
            disks.push(DiskState {
                index: i,
                dev: name.clone(),
                model,
                mounts: labels,
                kind,
                capacity: read_u64(format!("{base}/size")).unwrap_or(0) * 512,
                formatted,
                system_disk,
                page_file,
                hist_active: prev.map(|p| p.hist_active.clone()).unwrap_or_default(),
                hist_read: prev.map(|p| p.hist_read.clone()).unwrap_or_default(),
                hist_write: prev.map(|p| p.hist_write.clone()).unwrap_or_default(),
                ..Default::default()
            });
        }
        self.disks = disks;
    }

    pub fn sample(&mut self, record: bool) -> &Vec<DiskState> {
        self.tick += 1;
        if self.tick % 15 == 0 {
            self.refresh_layout();
        }
        let now = Instant::now();
        let stats = read_diskstats();
        if let Some((t0, prev)) = &self.prev {
            let dt = now.duration_since(*t0).as_secs_f64().max(0.001);
            for d in &mut self.disks {
                let (Some(a), Some(b)) = (prev.get(&d.dev), stats.get(&d.dev)) else { continue };
                let ticks = b.io_ticks.saturating_sub(a.io_ticks) as f64;
                d.active = ((ticks / (dt * 1000.0)) * 100.0).clamp(0.0, 100.0) as f32;
                d.read_bps = b.rsect.saturating_sub(a.rsect) as f64 * 512.0 / dt;
                d.write_bps = b.wsect.saturating_sub(a.wsect) as f64 * 512.0 / dt;
                let ios = (b.reads + b.writes).saturating_sub(a.reads + a.writes);
                let ms = (b.rms + b.wms).saturating_sub(a.rms + a.wms);
                d.avg_response_ms = if ios > 0 { ms as f32 / ios as f32 } else { 0.0 };
                if record {
                    push(&mut d.hist_active, d.active);
                    push(&mut d.hist_read, d.read_bps as f32);
                    push(&mut d.hist_write, d.write_bps as f32);
                }
            }
        }
        self.prev = Some((now, stats));
        &self.disks
    }
}
