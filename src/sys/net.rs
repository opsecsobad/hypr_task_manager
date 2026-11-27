//! Network adapters: throughput, addresses, Wi-Fi details.

use super::util::*;
use super::{Series, push};
use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

#[derive(Clone, Default)]
pub struct NetState {
    pub iface: String,
    pub wifi: bool,
    pub label: String,
    pub adapter: String,
    pub connected: bool,
    pub ssid: Option<String>,
    pub conn_type: String,
    pub signal_bars: Option<u8>,
    pub signal_dbm: Option<i32>,
    pub link_mbps: Option<f64>,
    pub ipv4: Vec<String>,
    pub ipv6: Vec<String>,
    pub mac: String,
    /// bits per second
    pub send_bps: f64,
    pub recv_bps: f64,
    pub hist_send: Series,
    pub hist_recv: Series,
}

fn adapter_name(dev: &Path, iface: &str) -> String {
    if let Some((v, d, sv, sd)) = pci_ids(dev) {
        let (vn, dn, sn) = pci_names(v, d, sv, sd);
        let short = vendor_short(v);
        let base = sn.or(dn.clone());
        if let Some(b) = base {
            let b = if b.contains('[') { marketing_name(v, vn.as_deref(), &b) } else { b };
            if !short.is_empty() && !b.to_lowercase().starts_with(&short.to_lowercase().replace("(r)", "")) {
                return format!("{short} {b}");
            }
            return b;
        }
    }
    // USB adapters: try product string
    let usb = std::fs::canonicalize(dev).ok().and_then(|p| {
        let mut cur = p.as_path();
        for _ in 0..4 {
            if let Some(prod) = read_trim(cur.join("product")) {
                let manu = read_trim(cur.join("manufacturer")).unwrap_or_default();
                return Some(format!("{manu} {prod}").trim().to_string());
            }
            cur = cur.parent()?;
        }
        None
    });
    if let Some(u) = usb {
        return u;
    }
    std::fs::read_link(dev.join("driver"))
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
        .unwrap_or_else(|| iface.to_string())
}

fn addresses() -> HashMap<String, (Vec<String>, Vec<String>)> {
    let mut map: HashMap<String, (Vec<String>, Vec<String>)> = HashMap::new();
    unsafe {
        let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut ifap) != 0 {
            return map;
        }
        let mut cur = ifap;
        while !cur.is_null() {
            let ifa = &*cur;
            cur = ifa.ifa_next;
            if ifa.ifa_addr.is_null() || ifa.ifa_name.is_null() {
                continue;
            }
            let name = std::ffi::CStr::from_ptr(ifa.ifa_name).to_string_lossy().to_string();
            let fam = (*ifa.ifa_addr).sa_family as i32;
            let entry = map.entry(name).or_default();
            if fam == libc::AF_INET {
                let sa = &*(ifa.ifa_addr as *const libc::sockaddr_in);
                let ip = std::net::Ipv4Addr::from(u32::from_be(sa.sin_addr.s_addr));
                entry.0.push(ip.to_string());
            } else if fam == libc::AF_INET6 {
                let sa = &*(ifa.ifa_addr as *const libc::sockaddr_in6);
                let ip = std::net::Ipv6Addr::from(sa.sin6_addr.s6_addr);
                let mut s = ip.to_string();
                if sa.sin6_scope_id != 0 && (ip.segments()[0] & 0xffc0) == 0xfe80 {
                    s = format!("{s}%{}", sa.sin6_scope_id);
                }
                entry.1.push(s);
            }
        }
        libc::freeifaddrs(ifap);
    }
    map
}

struct WifiInfo {
    ssid: Option<String>,
    dbm: Option<i32>,
    std: Option<String>,
    rate_mbps: Option<f64>,
}

fn wifi_info(iface: &str) -> WifiInfo {
    let mut w = WifiInfo { ssid: None, dbm: None, std: None, rate_mbps: None };
    if let Some(out) = run("iw", &["dev", iface, "link"]) {
        for l in out.lines() {
            let l = l.trim();
            if let Some(s) = l.strip_prefix("SSID:") {
                w.ssid = Some(s.trim().to_string());
            } else if let Some(s) = l.strip_prefix("signal:") {
                w.dbm = s.split_whitespace().next().and_then(|v| v.parse().ok());
            } else if let Some(s) = l.strip_prefix("tx bitrate:").or_else(|| l.strip_prefix("rx bitrate:")) {
                if w.rate_mbps.is_none() {
                    w.rate_mbps = s.split_whitespace().next().and_then(|v| v.parse().ok());
                }
                let std = if s.contains("EHT-") {
                    "802.11be"
                } else if s.contains("HE-") {
                    "802.11ax"
                } else if s.contains("VHT-") {
                    "802.11ac"
                } else if s.contains("MCS") {
                    "802.11n"
                } else {
                    "802.11g"
                };
                if w.std.is_none() {
                    w.std = Some(std.to_string());
                }
            }
        }
    }
    if w.dbm.is_none() {
        if let Some(s) = read_string("/proc/net/wireless") {
            for l in s.lines().skip(2) {
                let l = l.trim();
                if l.starts_with(&format!("{iface}:")) {
                    let f: Vec<&str> = l.split_whitespace().collect();
                    w.dbm = f.get(3).and_then(|v| v.trim_end_matches('.').parse().ok());
                }
            }
        }
    }
    w
}

fn bars(dbm: i32) -> u8 {
    match dbm {
        d if d >= -55 => 4,
        d if d >= -67 => 3,
        d if d >= -75 => 2,
        d if d >= -85 => 1,
        _ => 0,
    }
}

pub struct NetSampler {
    prev: Option<(Instant, HashMap<String, (u64, u64)>)>,
    nets: Vec<NetState>,
    tick: u64,
}

impl NetSampler {
    pub fn new() -> Self {
        let mut s = Self { prev: None, nets: Vec::new(), tick: 0 };
        s.refresh_layout();
        s
    }

    fn refresh_layout(&mut self) {
        let mut names: Vec<String> = std::fs::read_dir("/sys/class/net")
            .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect())
            .unwrap_or_default();
        names.retain(|n| n != "lo" && Path::new(&format!("/sys/class/net/{n}/device")).exists());
        names.sort_by_key(|n| {
            let wifi = Path::new(&format!("/sys/class/net/{n}/wireless")).exists();
            (wifi, n.clone())
        });
        let addrs = addresses();
        let mut nets = Vec::new();
        let (mut n_eth, mut n_wifi) = (0, 0);
        for n in names {
            let base = format!("/sys/class/net/{n}");
            let wifi = Path::new(&format!("{base}/wireless")).exists() || Path::new(&format!("{base}/phy80211")).exists();
            let label = if wifi {
                n_wifi += 1;
                if n_wifi == 1 { "Wi-Fi".to_string() } else { format!("Wi-Fi {n_wifi}") }
            } else {
                n_eth += 1;
                if n_eth == 1 { "Ethernet".to_string() } else { format!("Ethernet {n_eth}") }
            };
            let connected = read_trim(format!("{base}/operstate")).map(|s| s == "up").unwrap_or(false)
                || read_u64(format!("{base}/carrier")) == Some(1) && wifi;
            let prev = self.nets.iter().find(|x| x.iface == n);
            let mut st = NetState {
                iface: n.clone(),
                wifi,
                label,
                adapter: prev.map(|p| p.adapter.clone()).unwrap_or_else(|| adapter_name(Path::new(&format!("{base}/device")), &n)),
                connected,
                mac: read_trim(format!("{base}/address")).unwrap_or_default(),
                hist_send: prev.map(|p| p.hist_send.clone()).unwrap_or_default(),
                hist_recv: prev.map(|p| p.hist_recv.clone()).unwrap_or_default(),
                send_bps: prev.map(|p| p.send_bps).unwrap_or(0.0),
                recv_bps: prev.map(|p| p.recv_bps).unwrap_or(0.0),
                ..Default::default()
            };
            if let Some((v4, v6)) = addrs.get(&n) {
                st.ipv4 = v4.clone();
                st.ipv6 = v6.clone();
            }
            if wifi && connected {
                let w = wifi_info(&n);
                st.ssid = w.ssid;
                st.signal_dbm = w.dbm;
                st.signal_bars = w.dbm.map(bars);
                st.conn_type = w.std.unwrap_or_else(|| "802.11".into());
                st.link_mbps = w.rate_mbps;
            } else if !wifi {
                st.conn_type = "Ethernet".into();
                st.link_mbps = read_i64(format!("{base}/speed")).filter(|v| *v > 0).map(|v| v as f64);
            }
            nets.push(st);
        }
        self.nets = nets;
    }

    pub fn sample(&mut self, record: bool) -> &Vec<NetState> {
        if self.tick % 10 == 0 && self.tick > 0 {
            self.refresh_layout();
        }
        self.tick += 1;
        let now = Instant::now();
        let mut cur = HashMap::new();
        for n in &self.nets {
            let base = format!("/sys/class/net/{}/statistics", n.iface);
            let rx = read_u64(format!("{base}/rx_bytes")).unwrap_or(0);
            let tx = read_u64(format!("{base}/tx_bytes")).unwrap_or(0);
            cur.insert(n.iface.clone(), (rx, tx));
        }
        if let Some((t0, prev)) = &self.prev {
            let dt = now.duration_since(*t0).as_secs_f64().max(0.001);
            for n in &mut self.nets {
                if let (Some(a), Some(b)) = (prev.get(&n.iface), cur.get(&n.iface)) {
                    n.recv_bps = b.0.saturating_sub(a.0) as f64 * 8.0 / dt;
                    n.send_bps = b.1.saturating_sub(a.1) as f64 * 8.0 / dt;
                }
                if record {
                    push(&mut n.hist_send, n.send_bps as f32);
                    push(&mut n.hist_recv, n.recv_bps as f32);
                }
            }
        }
        self.prev = Some((now, cur));
        &self.nets
    }
}
