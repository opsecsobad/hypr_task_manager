//! Physical memory, commit charge and DIMM information.

use super::util::*;
use super::{Series, push};
use std::collections::HashMap;

#[derive(Clone, Default)]
pub struct MemState {
    pub total: u64,
    pub available: u64,
    pub used: u64,
    pub free: u64,
    pub modified: u64,
    pub standby: u64,
    pub cached: u64,
    pub committed: u64,
    pub commit_limit: u64,
    pub paged_pool: u64,
    pub nonpaged_pool: u64,
    pub compressed: u64,
    pub swap_total: u64,
    pub swap_used: u64,
    pub installed: u64,
    pub hardware_reserved: u64,
    pub speed_mts: Option<u32>,
    pub slots: Option<(u32, u32)>,
    pub form_factor: Option<String>,
    pub mem_type: Option<String>,
    pub hist: Series,
}

impl MemState {
    pub fn used_pct(&self) -> f32 {
        if self.total == 0 { 0.0 } else { self.used as f32 / self.total as f32 * 100.0 }
    }
}

struct Dimm {
    installed: Option<u64>,
    speed: Option<u32>,
    slots: Option<(u32, u32)>,
    form: Option<String>,
    ty: Option<String>,
}

fn read_dimms() -> Dimm {
    // udev exposes SMBIOS memory device info world-readable.
    let mut props = HashMap::new();
    for path in ["/run/udev/data/+dmi:id"] {
        if let Some(s) = read_string(path) {
            for l in s.lines() {
                if let Some(kv) = l.strip_prefix("E:") {
                    if let Some((k, v)) = kv.split_once('=') {
                        props.insert(k.to_string(), v.to_string());
                    }
                }
            }
        }
    }
    let n: u32 = props.get("MEMORY_ARRAY_NUM_DEVICES").and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut installed = 0u64;
    let mut used = 0u32;
    let mut speed = None;
    let mut form = None;
    let mut ty = None;
    let max_idx = if n > 0 { n } else { 16 };
    let mut seen = 0;
    for i in 0..max_idx {
        let key = |f: &str| format!("MEMORY_DEVICE_{i}_{f}");
        let present = props.get(&key("PRESENT")).map(|v| v != "0").unwrap_or(true);
        let size: u64 = props.get(&key("SIZE")).and_then(|v| v.parse().ok()).unwrap_or(0);
        if props.keys().any(|k| k.starts_with(&format!("MEMORY_DEVICE_{i}_"))) {
            seen += 1;
        }
        if !present || size == 0 {
            continue;
        }
        used += 1;
        installed += size;
        if speed.is_none() {
            speed = props
                .get(&key("CONFIGURED_SPEED_MTS"))
                .or_else(|| props.get(&key("SPEED_MTS")))
                .and_then(|v| v.parse().ok());
        }
        if form.is_none() {
            form = props.get(&key("FORM_FACTOR")).cloned();
        }
        if ty.is_none() {
            ty = props.get(&key("TYPE")).cloned();
        }
    }
    let total_slots = if n > 0 { n } else { seen };
    Dimm {
        installed: (installed > 0).then_some(installed),
        speed,
        slots: (total_slots > 0).then_some((used, total_slots)),
        form,
        ty,
    }
}

fn zram_compressed() -> u64 {
    let mut total = 0;
    if let Ok(rd) = std::fs::read_dir("/sys/block") {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("zram") {
                if let Some(s) = read_string(e.path().join("mm_stat")) {
                    // orig_data_size compr_data_size mem_used_total ...
                    if let Some(v) = s.split_whitespace().nth(2).and_then(|v| v.parse::<u64>().ok()) {
                        total += v;
                    }
                }
            }
        }
    }
    total
}

pub struct MemSampler {
    state: MemState,
    tick: u64,
}

impl MemSampler {
    pub fn new() -> Self {
        let d = read_dimms();
        let state = MemState {
            speed_mts: d.speed,
            slots: d.slots,
            form_factor: d.form,
            mem_type: d.ty,
            installed: d.installed.unwrap_or(0),
            hist: Series::new(),
            ..Default::default()
        };
        Self { state, tick: 0 }
    }

    pub fn sample(&mut self, record: bool) -> &MemState {
        let s = read_string("/proc/meminfo").unwrap_or_default();
        let mut m: HashMap<&str, u64> = HashMap::new();
        for l in s.lines() {
            let mut it = l.split_whitespace();
            if let (Some(k), Some(v)) = (it.next(), it.next()) {
                m.insert(k.trim_end_matches(':'), v.parse::<u64>().unwrap_or(0) * 1024);
            }
        }
        let g = |k: &str| m.get(k).copied().unwrap_or(0);
        let st = &mut self.state;
        st.total = g("MemTotal");
        st.free = g("MemFree");
        st.available = if m.contains_key("MemAvailable") { g("MemAvailable") } else { g("MemFree") + g("Cached") + g("Buffers") };
        st.used = st.total.saturating_sub(st.available);
        st.modified = g("Dirty") + g("Writeback");
        st.standby = st.available.saturating_sub(st.free).saturating_sub(st.modified);
        st.cached = g("Cached") + g("Buffers") + g("SReclaimable");
        st.committed = g("Committed_AS");
        st.commit_limit = g("CommitLimit").max(st.total + g("SwapTotal"));
        st.paged_pool = g("SReclaimable");
        st.nonpaged_pool = g("SUnreclaim") + g("KernelStack") + g("PageTables");
        st.swap_total = g("SwapTotal");
        st.swap_used = g("SwapTotal").saturating_sub(g("SwapFree"));
        if self.tick % 5 == 0 {
            st.compressed = zram_compressed() + g("Zswap");
        }
        if st.installed == 0 || st.installed < st.total {
            // Round up to the next 256 MiB boundary as a best effort.
            let q = 256 * 1024 * 1024;
            st.installed = st.total.div_ceil(q) * q;
        }
        st.hardware_reserved = st.installed.saturating_sub(st.total);
        if record {
            let pct = st.used_pct();
            push(&mut st.hist, pct);
        }
        self.tick += 1;
        &self.state
    }
}
