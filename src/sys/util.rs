//! Small helpers for reading procfs / sysfs.

use std::fs;
use std::path::Path;

pub fn read_string(path: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(path).ok()
}

pub fn read_trim(path: impl AsRef<Path>) -> Option<String> {
    read_string(path).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

pub fn read_u64(path: impl AsRef<Path>) -> Option<u64> {
    read_trim(path)?.parse().ok()
}

pub fn read_i64(path: impl AsRef<Path>) -> Option<i64> {
    read_trim(path)?.parse().ok()
}

/// Parse a hex value like `0x8086`.
pub fn read_hex(path: impl AsRef<Path>) -> Option<u32> {
    let s = read_trim(path)?;
    u32::from_str_radix(s.trim_start_matches("0x"), 16).ok()
}

/// Run a command and return stdout if it succeeded.
pub fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(cmd)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn clk_tck() -> f64 {
    let v = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if v > 0 { v as f64 } else { 100.0 }
}

pub fn page_size() -> u64 {
    let v = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if v > 0 { v as u64 } else { 4096 }
}

pub fn my_uid() -> u32 {
    unsafe { libc::getuid() }
}

pub fn uptime_secs() -> f64 {
    read_string("/proc/uptime")
        .and_then(|s| s.split_whitespace().next().and_then(|v| v.parse().ok()))
        .unwrap_or(0.0)
}

/// Boot time as a unix timestamp.
pub fn boot_time() -> i64 {
    read_string("/proc/stat")
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("btime "))
                .and_then(|l| l[6..].trim().parse().ok())
        })
        .unwrap_or(0)
}

pub fn kernel_release() -> String {
    read_trim("/proc/sys/kernel/osrelease").unwrap_or_default()
}

/// Lookup in the PCI ID database (hwdata). Returns (vendor, device, subsystem) names.
pub fn pci_names(vendor: u32, device: u32, sub_vendor: Option<u32>, sub_device: Option<u32>) -> (Option<String>, Option<String>, Option<String>) {
    let db = ["/usr/share/hwdata/pci.ids", "/usr/share/misc/pci.ids", "/usr/share/pci.ids"]
        .iter()
        .find_map(|p| fs::read_to_string(p).ok());
    let Some(db) = db else { return (None, None, None) };
    let vkey = format!("{vendor:04x}");
    let dkey = format!("{device:04x}");
    let skey = match (sub_vendor, sub_device) {
        (Some(a), Some(b)) => Some(format!("{a:04x} {b:04x}")),
        _ => None,
    };
    let mut vname = None;
    let mut dname = None;
    let mut sname = None;
    let mut in_vendor = false;
    let mut in_device = false;
    for line in db.lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if !line.starts_with('\t') {
            if in_vendor {
                break;
            }
            if line.starts_with(&vkey) && line.as_bytes().get(4) == Some(&b' ') {
                in_vendor = true;
                vname = Some(line[4..].trim().to_string());
            }
            continue;
        }
        if !in_vendor {
            continue;
        }
        if let Some(rest) = line.strip_prefix("\t\t") {
            if in_device {
                if let Some(sk) = &skey {
                    if rest.starts_with(sk.as_str()) {
                        sname = Some(rest[sk.len()..].trim().to_string());
                    }
                }
            }
        } else if let Some(rest) = line.strip_prefix('\t') {
            if in_device {
                break;
            }
            if rest.starts_with(&dkey) && rest.as_bytes().get(4) == Some(&b' ') {
                in_device = true;
                dname = Some(rest[4..].trim().to_string());
            }
        }
    }
    (vname, dname, sname)
}

/// Read the PCI ids of a sysfs device directory.
pub fn pci_ids(dev: &Path) -> Option<(u32, u32, Option<u32>, Option<u32>)> {
    let v = read_hex(dev.join("vendor"))?;
    let d = read_hex(dev.join("device"))?;
    Some((v, d, read_hex(dev.join("subsystem_vendor")), read_hex(dev.join("subsystem_device"))))
}

/// "0000:00:02.0" -> "PCI bus 0, device 2, function 0"
pub fn pci_location(dev: &Path) -> Option<String> {
    let target = fs::canonicalize(dev).ok()?;
    let name = target.file_name()?.to_string_lossy().to_string();
    let mut parts = name.split(':');
    let _domain = parts.next()?;
    let bus = u32::from_str_radix(parts.next()?, 16).ok()?;
    let rest = parts.next()?;
    let mut df = rest.split('.');
    let device = u32::from_str_radix(df.next()?, 16).ok()?;
    let function = u32::from_str_radix(df.next()?, 16).ok()?;
    Some(format!("PCI bus {bus}, device {device}, function {function}"))
}

pub fn vendor_short(vendor: u32) -> &'static str {
    match vendor {
        0x8086 => "Intel(R)",
        0x1002 | 0x1022 => "AMD",
        0x10de => "NVIDIA",
        0x14e4 => "Broadcom",
        0x10ec => "Realtek",
        0x168c | 0x17cb => "Qualcomm",
        0x1af4 => "Red Hat VirtIO",
        0x15ad => "VMware",
        _ => "",
    }
}

/// Turn "Skylake GT2 [HD Graphics 520]" into "Intel(R) HD Graphics 520".
pub fn marketing_name(vendor: u32, vendor_name: Option<&str>, device_name: &str) -> String {
    let inner = match (device_name.find('['), device_name.rfind(']')) {
        (Some(a), Some(b)) if b > a => &device_name[a + 1..b],
        _ => device_name,
    };
    let short = vendor_short(vendor);
    let prefix = if !short.is_empty() {
        short.to_string()
    } else {
        vendor_name.unwrap_or("").split_whitespace().next().unwrap_or("").to_string()
    };
    if prefix.is_empty() || inner.to_lowercase().starts_with(&prefix.to_lowercase().replace("(r)", "")) {
        inner.to_string()
    } else {
        format!("{prefix} {inner}")
    }
}
