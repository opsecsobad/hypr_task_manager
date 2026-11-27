//! Number formatting the way Task Manager does it.

pub const KB: f64 = 1024.0;
pub const MB: f64 = 1024.0 * 1024.0;
pub const GB: f64 = 1024.0 * 1024.0 * 1024.0;

pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn one_decimal_thousands(v: f64) -> String {
    let whole = v.trunc() as u64;
    let frac = ((v - v.trunc()) * 10.0).round() as u64;
    if frac >= 10 {
        format!("{}.0", thousands(whole + 1))
    } else {
        format!("{}.{}", thousands(whole), frac)
    }
}

/// Process tab CPU cell: "0%", "0.4%", "12.5%"
pub fn pct_cell(v: f32) -> String {
    if v < 0.05 {
        "0%".into()
    } else {
        format!("{v:.1}%")
    }
}

/// Process tab memory cell: "39.9 MB", "1,234.5 MB"
pub fn mem_cell(bytes: u64) -> String {
    format!("{} MB", one_decimal_thousands(bytes as f64 / MB))
}

/// Process tab disk cell: "0 MB/s", "0.1 MB/s"
pub fn disk_cell(bps: f64) -> String {
    let v = bps / MB;
    if v < 0.05 { "0 MB/s".into() } else { format!("{} MB/s", one_decimal_thousands(v)) }
}

/// Process tab network cell (bits/s): "0 Mbps", "0.1 Mbps"
pub fn net_cell(bytes_per_sec: f64) -> String {
    let v = bytes_per_sec * 8.0 / 1_000_000.0;
    if v < 0.05 { "0 Mbps".into() } else { format!("{} Mbps", one_decimal_thousands(v)) }
}

/// "8.2 GB", "512 MB", "120 KB"
pub fn bytes(b: u64) -> String {
    let v = b as f64;
    if v >= GB {
        format!("{:.1} GB", v / GB)
    } else if v >= MB {
        format!("{:.0} MB", v / MB)
    } else if v >= KB {
        format!("{:.0} KB", v / KB)
    } else {
        format!("{b} B")
    }
}

pub fn gb(b: u64) -> String {
    format!("{:.1}", b as f64 / GB)
}

/// Disk transfer rate: "0 KB/s", "24.0 KB/s", "1.2 MB/s"
pub fn rate(bps: f64) -> String {
    if bps < 1.0 {
        "0 KB/s".into()
    } else if bps < MB {
        format!("{:.1} KB/s", bps / KB)
    } else if bps < GB {
        format!("{:.1} MB/s", bps / MB)
    } else {
        format!("{:.1} GB/s", bps / GB)
    }
}

/// Network throughput in bits: "0 Kbps", "8.0 Kbps", "1.2 Mbps"
pub fn bits(bps: f64) -> String {
    if bps < 1.0 {
        "0 Kbps".into()
    } else if bps < 1_000_000.0 {
        format!("{:.1} Kbps", bps / 1000.0)
    } else if bps < 1_000_000_000.0 {
        format!("{:.1} Mbps", bps / 1_000_000.0)
    } else {
        format!("{:.1} Gbps", bps / 1_000_000_000.0)
    }
}

/// Scale label for auto-ranged graphs.
pub fn bits_label(bps: f64) -> String {
    if bps >= 1_000_000_000.0 {
        format!("{:.0} Gbps", bps / 1e9)
    } else if bps >= 1_000_000.0 {
        format!("{:.0} Mbps", bps / 1e6)
    } else {
        format!("{:.0} Kbps", bps / 1e3)
    }
}

pub fn rate_label(bps: f64) -> String {
    if bps >= GB {
        format!("{:.0} GB/s", bps / GB)
    } else if bps >= MB {
        format!("{:.0} MB/s", bps / MB)
    } else {
        format!("{:.0} KB/s", bps / KB)
    }
}

/// Pick the next "nice" ceiling for a graph from a 1-2-5 ladder.
pub fn nice_ceiling(max: f64, min: f64) -> f64 {
    let mut c = min;
    let steps = [1.0, 2.0, 5.0];
    let mut i = 0;
    while c < max * 1.05 && i < 40 {
        i += 1;
        c = min * steps[i % 3] * 10f64.powi((i / 3) as i32);
    }
    c
}

/// "0:05:49:12"
pub fn uptime(secs: f64) -> String {
    let s = secs as u64;
    format!("{}:{:02}:{:02}:{:02}", s / 86400, (s % 86400) / 3600, (s % 3600) / 60, s % 60)
}

/// CPU time "1:23:45"
pub fn cpu_time(secs: f64) -> String {
    let s = secs as u64;
    format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
}

pub fn ghz(g: f32) -> String {
    format!("{g:.2} GHz")
}

pub fn cache(b: u64) -> String {
    if b == 0 {
        "—".into()
    } else if b >= 1024 * 1024 {
        format!("{:.1} MB", b as f64 / MB)
    } else {
        format!("{} KB", b / 1024)
    }
}

/// Details tab memory: "12,345 K"
pub fn kilobytes(b: u64) -> String {
    format!("{} K", thousands(b / 1024))
}

pub fn date(ts: i64) -> String {
    use chrono::TimeZone;
    chrono::Local.timestamp_opt(ts, 0).single().map(|d| d.format("%-m/%-d/%Y").to_string()).unwrap_or_default()
}

pub fn datetime(ts: i64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|d| d.format("%A, %B %-d, %Y, %-I:%M:%S %p").to_string())
        .unwrap_or_default()
}

pub fn priority_label(nice: i32) -> &'static str {
    match nice {
        n if n <= -15 => "Realtime",
        n if n <= -8 => "High",
        n if n < 0 => "Above normal",
        0 => "Normal",
        n if n < 15 => "Below normal",
        _ => "Low",
    }
}
