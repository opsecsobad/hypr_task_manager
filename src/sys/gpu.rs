//! GPUs: static info from sysfs/pci.ids, engine utilization from DRM fdinfo.

use super::util::*;
use super::{Series, push};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Default)]
pub struct EngineState {
    pub name: String,
    pub util: f32,
    pub hist: Series,
}

#[derive(Clone, Default)]
pub struct GpuState {
    pub index: usize,
    pub pdev: String,
    pub name: String,
    pub driver: String,
    pub driver_version: String,
    pub driver_date: Option<String>,
    pub location: Option<String>,
    pub integrated: bool,
    pub util: f32,
    pub hist: Series,
    pub engines: Vec<EngineState>,
    pub dedicated_used: Option<u64>,
    pub dedicated_total: Option<u64>,
    pub shared_used: u64,
    pub shared_total: u64,
    pub temp_c: Option<f32>,
    pub hist_dedicated: Series,
    pub hist_shared: Series,
}

impl GpuState {
    pub fn title(&self) -> String {
        format!("GPU {}", self.index)
    }
}

/// Map a raw fdinfo engine key to a Windows-style engine name.
pub fn engine_label(driver: &str, raw: &str) -> String {
    let r = raw;
    let name = match driver {
        "i915" => match r {
            "render" => "3D",
            "copy" => "Copy",
            "video" => "Video Decode",
            "video-enhance" => "Video Processing",
            "compute" => "Compute",
            _ => r,
        },
        "xe" => match r {
            "rcs" => "3D",
            "bcs" => "Copy",
            "vcs" => "Video Decode",
            "vecs" => "Video Processing",
            "ccs" => "Compute",
            _ => r,
        },
        _ => match r {
            "gfx" | "render" | "3d" => "3D",
            "compute" => "Compute",
            "dma" | "sdma" | "copy" => "Copy",
            "dec" | "vcn_dec" | "video" => "Video Decode",
            "enc" | "vcn_enc" => "Video Encode",
            "enc_1" => "Video Encode 1",
            "jpeg" | "vcn_jpeg" => "JPEG",
            _ => r,
        },
    };
    name.to_string()
}

fn default_engines(driver: &str) -> Vec<&'static str> {
    match driver {
        "i915" | "xe" => vec!["3D", "Copy", "Video Decode", "Video Processing"],
        "amdgpu" | "radeon" => vec!["3D", "Copy", "Video Encode", "Video Decode"],
        _ => vec!["3D", "Copy", "Video Encode", "Video Decode"],
    }
}

struct Device {
    card: PathBuf,
    pdev: String,
    driver: String,
}

pub struct GpuSampler {
    devices: Vec<Device>,
    states: Vec<GpuState>,
}

fn driver_date(driver: &str, release: &str) -> Option<String> {
    let dir = format!("/usr/lib/modules/{release}/kernel/drivers/gpu/drm/{driver}");
    let rd = std::fs::read_dir(&dir).ok()?;
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if n.starts_with(&format!("{driver}.ko")) {
            let m = e.metadata().ok()?.modified().ok()?;
            let dt: chrono::DateTime<chrono::Local> = m.into();
            return Some(dt.format("%-m/%-d/%Y").to_string());
        }
    }
    None
}

impl GpuSampler {
    pub fn new(mem_total: u64) -> Self {
        let mut devices = Vec::new();
        let mut states = Vec::new();
        let mut cards: Vec<String> = std::fs::read_dir("/sys/class/drm")
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .filter(|n| n.starts_with("card") && n[4..].chars().all(|c| c.is_ascii_digit()) && n.len() > 4)
                    .collect()
            })
            .unwrap_or_default();
        cards.sort_by_key(|c| c[4..].parse::<u32>().unwrap_or(0));
        let release = kernel_release();
        for card in cards {
            let base = PathBuf::from(format!("/sys/class/drm/{card}"));
            let dev = base.join("device");
            let Some((v, d, sv, sd)) = pci_ids(&dev) else { continue };
            let pdev = std::fs::canonicalize(&dev)
                .ok()
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
                .unwrap_or_default();
            let driver = std::fs::read_link(dev.join("driver"))
                .ok()
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
                .unwrap_or_default();
            let (vn, dn, _sn) = pci_names(v, d, sv, sd);
            let name = read_trim(dev.join("product_name"))
                .or_else(|| dn.map(|dn| marketing_name(v, vn.as_deref(), &dn)))
                .unwrap_or_else(|| format!("{} GPU", vendor_short(v)));
            let vram_total = read_u64(dev.join("mem_info_vram_total")).filter(|v| *v > 256 * 1024 * 1024);
            let integrated = vram_total.is_none() || pdev.starts_with("0000:00:");
            let driver_version = read_trim(format!("/sys/module/{driver}/version"))
                .or_else(|| {
                    if driver == "nvidia" {
                        read_string("/proc/driver/nvidia/version").and_then(|s| {
                            s.lines().next().and_then(|l| l.split_whitespace().find(|w| w.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false)).map(|w| w.to_string()))
                        })
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| release.clone());
            let index = states.len();
            let engines = default_engines(&driver)
                .into_iter()
                .map(|n| EngineState { name: n.to_string(), util: 0.0, hist: Series::new() })
                .collect();
            states.push(GpuState {
                index,
                pdev: pdev.clone(),
                name,
                driver: driver.clone(),
                driver_version,
                driver_date: driver_date(&driver, &release),
                location: pci_location(&dev),
                integrated,
                engines,
                dedicated_total: if integrated { None } else { vram_total },
                shared_total: read_u64(dev.join("mem_info_gtt_total")).unwrap_or(mem_total / 2),
                ..Default::default()
            });
            devices.push(Device { card: base, pdev, driver });
        }
        Self { devices, states }
    }

    pub fn pdev_index(&self, pdev: &str) -> Option<usize> {
        self.devices.iter().position(|d| d.pdev == pdev)
    }

    pub fn driver_of(&self, idx: usize) -> &str {
        &self.devices[idx].driver
    }

    /// `engine_util`: per (gpu index, engine label) utilization 0..100 summed over clients.
    /// `proc_mem`: per gpu index, sum of client-resident memory.
    pub fn sample(&mut self, engine_util: &HashMap<(usize, String), f32>, proc_mem: &HashMap<usize, u64>, record: bool) -> &Vec<GpuState> {
        for (i, st) in self.states.iter_mut().enumerate() {
            let dev = &self.devices[i];
            for ((gi, name), u) in engine_util {
                if *gi == i && !st.engines.iter().any(|e| &e.name == name) && *u > 0.0 {
                    st.engines.push(EngineState { name: name.clone(), util: 0.0, hist: vec![0.0; st.hist.len()] });
                }
            }
            let mut max = 0.0f32;
            for e in &mut st.engines {
                e.util = engine_util.get(&(i, e.name.clone())).copied().unwrap_or(0.0).clamp(0.0, 100.0);
                max = max.max(e.util);
                if record {
                    push(&mut e.hist, e.util);
                }
            }
            let devdir = dev.card.join("device");
            if let Some(b) = read_u64(devdir.join("gpu_busy_percent")) {
                max = max.max(b as f32);
            }
            st.util = max;
            st.dedicated_used = if st.dedicated_total.is_some() { read_u64(devdir.join("mem_info_vram_used")) } else { None };
            st.shared_used = read_u64(devdir.join("mem_info_gtt_used")).unwrap_or_else(|| proc_mem.get(&i).copied().unwrap_or(0));
            st.temp_c = hwmon_temp(&devdir);
            if record {
                push(&mut st.hist, st.util);
                let ded = match (st.dedicated_used, st.dedicated_total) {
                    (Some(u), Some(t)) if t > 0 => u as f32 / t as f32 * 100.0,
                    _ => 0.0,
                };
                push(&mut st.hist_dedicated, ded);
                let sh = if st.shared_total > 0 { st.shared_used as f32 / st.shared_total as f32 * 100.0 } else { 0.0 };
                push(&mut st.hist_shared, sh);
            }
        }
        &self.states
    }
}

fn hwmon_temp(dev: &Path) -> Option<f32> {
    let rd = std::fs::read_dir(dev.join("hwmon")).ok()?;
    for e in rd.flatten() {
        if let Some(t) = read_u64(e.path().join("temp1_input")) {
            return Some(t as f32 / 1000.0);
        }
    }
    None
}

/// One DRM client as seen through /proc/<pid>/fdinfo/<fd>.
#[derive(Clone, Debug, Default)]
pub struct DrmClient {
    pub pdev: String,
    pub driver: String,
    pub client_id: u64,
    /// engine raw name -> (busy ns or cycles, capacity, total cycles if cycle-based)
    pub engines: Vec<(String, u64, u32, Option<u64>)>,
    pub resident: u64,
}

pub fn parse_fdinfo(text: &str) -> Option<DrmClient> {
    let mut c = DrmClient::default();
    let mut has_driver = false;
    let mut caps: HashMap<String, u32> = HashMap::new();
    let mut cycles: HashMap<String, u64> = HashMap::new();
    let mut total_cycles: HashMap<String, u64> = HashMap::new();
    for line in text.lines() {
        let Some((k, v)) = line.split_once(':') else { continue };
        let v = v.trim();
        match k {
            "drm-driver" => {
                c.driver = v.to_string();
                has_driver = true;
            }
            "drm-client-id" => c.client_id = v.parse().unwrap_or(0),
            "drm-pdev" => c.pdev = v.to_string(),
            _ => {
                if let Some(e) = k.strip_prefix("drm-engine-capacity-") {
                    caps.insert(e.to_string(), v.parse().unwrap_or(1));
                } else if let Some(e) = k.strip_prefix("drm-engine-") {
                    let ns = v.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(0);
                    c.engines.push((e.to_string(), ns, 1, None));
                } else if let Some(e) = k.strip_prefix("drm-total-cycles-") {
                    total_cycles.insert(e.to_string(), v.parse().unwrap_or(0));
                } else if let Some(e) = k.strip_prefix("drm-cycles-") {
                    cycles.insert(e.to_string(), v.parse().unwrap_or(0));
                } else if let Some(region) = k.strip_prefix("drm-resident-") {
                    let _ = region;
                    c.resident += parse_size(v);
                } else if k.starts_with("drm-memory-") {
                    c.resident += parse_size(v);
                }
            }
        }
    }
    if !has_driver {
        return None;
    }
    for e in &mut c.engines {
        if let Some(cap) = caps.get(&e.0) {
            e.2 = (*cap).max(1);
        }
    }
    for (e, cyc) in cycles {
        let cap = caps.get(&e).copied().unwrap_or(1).max(1);
        c.engines.push((e.clone(), cyc, cap, total_cycles.get(&e).copied()));
    }
    Some(c)
}

fn parse_size(v: &str) -> u64 {
    let mut it = v.split_whitespace();
    let n: u64 = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    match it.next() {
        Some("KiB") => n * 1024,
        Some("MiB") => n * 1024 * 1024,
        Some("GiB") => n * 1024 * 1024 * 1024,
        _ => n,
    }
}
