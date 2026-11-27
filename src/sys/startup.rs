//! Startup apps: XDG autostart entries and Hyprland `exec-once` lines.

use super::desktop::{DesktopDb, exec_binary, parse_desktop};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const MARKER: &str = "#[task-manager disabled] ";

#[derive(Clone, Debug)]
pub enum Source {
    Xdg { file_name: String, user_path: PathBuf, system_path: Option<PathBuf> },
    Hypr { file: PathBuf, line: usize, editable: bool },
}

#[derive(Clone, Debug)]
pub struct StartupItem {
    pub key: String,
    pub name: String,
    pub publisher: String,
    pub command: String,
    pub enabled: bool,
    pub impact: String,
    pub icon: Option<String>,
    pub kind: &'static str,
    pub location: String,
    pub running: bool,
    pub source: Source,
}

fn home() -> String {
    std::env::var("HOME").unwrap_or_default()
}

fn config_home() -> PathBuf {
    std::env::var("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(format!("{}/.config", home())))
}

fn expand(p: &str, base: &Path) -> PathBuf {
    let p = p.trim();
    let p = if let Some(r) = p.strip_prefix("~/") { format!("{}/{}", home(), r) } else { p.replace("$HOME", &home()) };
    let pb = PathBuf::from(&p);
    if pb.is_absolute() { pb } else { base.parent().unwrap_or(Path::new("/")).join(pb) }
}

fn current_desktops() -> Vec<String> {
    std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().split(':').map(|s| s.to_lowercase()).filter(|s| !s.is_empty()).collect()
}

fn package_of(bin: &str) -> String {
    if bin.is_empty() {
        return String::new();
    }
    let path = if bin.starts_with('/') {
        Some(PathBuf::from(bin))
    } else {
        std::env::var("PATH").ok().and_then(|p| p.split(':').map(|d| Path::new(d).join(bin)).find(|c| c.exists()))
    };
    let Some(path) = path else { return String::new() };
    let path = std::fs::canonicalize(&path).unwrap_or(path);
    super::util::run("pacman", &["-Qqo", &path.to_string_lossy()])
        .map(|s| s.lines().next().unwrap_or("").trim().to_string())
        .unwrap_or_default()
}

fn blame() -> HashMap<String, f64> {
    let mut m = HashMap::new();
    if let Some(out) = super::util::run("systemd-analyze", &["--user", "blame", "--no-pager"]) {
        for l in out.lines() {
            let mut it = l.split_whitespace();
            let (Some(t), Some(unit)) = (it.next(), it.next()) else { continue };
            let secs = parse_span(t);
            m.insert(unit.replace("\\x2d", "-"), secs);
        }
    }
    m
}

fn parse_span(t: &str) -> f64 {
    if let Some(v) = t.strip_suffix("ms") {
        v.parse::<f64>().unwrap_or(0.0) / 1000.0
    } else if let Some(v) = t.strip_suffix("us") {
        v.parse::<f64>().unwrap_or(0.0) / 1_000_000.0
    } else if let Some(v) = t.strip_suffix("min") {
        v.parse::<f64>().unwrap_or(0.0) * 60.0
    } else if let Some(v) = t.strip_suffix('s') {
        v.parse::<f64>().unwrap_or(0.0)
    } else {
        0.0
    }
}

/// "Last BIOS time" from systemd-analyze (firmware portion of the boot).
pub fn bios_time() -> Option<f64> {
    let out = super::util::run("systemd-analyze", &["--no-pager"])?;
    let first = out.lines().next()?;
    let idx = first.find("(firmware)")?;
    let before = first[..idx].trim();
    let tok = before.rsplit(|c: char| c == ' ' || c == '+').find(|s| !s.is_empty())?;
    // tokens like "7.110s" or "1min 2.3s" (rare)
    Some(parse_span(tok))
}

fn impact(secs: Option<f64>, enabled: bool) -> String {
    if !enabled {
        return "None".into();
    }
    match secs {
        Some(s) if s >= 1.0 => "High".into(),
        Some(s) if s >= 0.3 => "Medium".into(),
        Some(_) => "Low".into(),
        None => "Not measured".into(),
    }
}

pub fn load(db: &DesktopDb, running_bins: &[String]) -> Vec<StartupItem> {
    let mut items = Vec::new();
    let times = blame();
    let desktops = current_desktops();

    // ---- XDG autostart
    let user_dir = config_home().join("autostart");
    let mut sys_dirs: Vec<PathBuf> = std::env::var("XDG_CONFIG_DIRS")
        .unwrap_or_else(|_| "/etc/xdg".into())
        .split(':')
        .filter(|s| !s.is_empty())
        .map(|d| PathBuf::from(d).join("autostart"))
        .collect();
    if sys_dirs.is_empty() {
        sys_dirs.push(PathBuf::from("/etc/xdg/autostart"));
    }
    let mut files: HashMap<String, (Option<PathBuf>, Option<PathBuf>)> = HashMap::new();
    for d in &sys_dirs {
        if let Ok(rd) = std::fs::read_dir(d) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if n.ends_with(".desktop") {
                    files.entry(n).or_default().1.get_or_insert(e.path());
                }
            }
        }
    }
    if let Ok(rd) = std::fs::read_dir(&user_dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.ends_with(".desktop") {
                files.entry(n).or_default().0 = Some(e.path());
            }
        }
    }
    for (fname, (user, system)) in files {
        let effective = user.clone().or(system.clone()).unwrap();
        let Ok(text) = std::fs::read_to_string(&effective) else { continue };
        let kv = parse_desktop(&text);
        let shown = |k: &str| kv.get(k).map(|v| v.split(';').map(|s| s.to_lowercase()).filter(|s| !s.is_empty()).collect::<Vec<_>>());
        if let Some(only) = shown("OnlyShowIn") {
            if !only.iter().any(|d| desktops.contains(d)) {
                continue;
            }
        }
        if let Some(not) = shown("NotShowIn") {
            if not.iter().any(|d| desktops.contains(d)) {
                continue;
            }
        }
        let enabled = kv.get("Hidden").map(|v| v != "true").unwrap_or(true) && kv.get("X-GNOME-Autostart-enabled").map(|v| v != "false").unwrap_or(true);
        let exec = kv.get("Exec").cloned().unwrap_or_default();
        let bin = exec_binary(&exec);
        let stem = fname.trim_end_matches(".desktop");
        let t = times.get(&format!("app-{stem}@autostart.service")).copied();
        let name = kv.get("Name").cloned().unwrap_or_else(|| stem.to_string());
        let icon = kv.get("Icon").and_then(|i| db.icon_path(i)).or_else(|| db.icon_for(None, &bin));
        items.push(StartupItem {
            key: format!("xdg:{fname}"),
            name,
            publisher: package_of(&bin),
            command: exec,
            enabled,
            impact: impact(t, enabled),
            icon,
            kind: "XDG autostart",
            location: effective.to_string_lossy().to_string(),
            running: running_bins.iter().any(|b| b == &bin),
            source: Source::Xdg { file_name: fname.clone(), user_path: user_dir.join(&fname), system_path: system },
        });
    }

    // ---- Hyprland exec-once
    let root = config_home().join("hypr/hyprland.conf");
    let mut stack = vec![root];
    let mut visited = Vec::new();
    let cfg = config_home();
    while let Some(file) = stack.pop() {
        if visited.contains(&file) || visited.len() > 64 {
            continue;
        }
        visited.push(file.clone());
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        let editable = file.starts_with(&cfg);
        for (ln, line) in text.lines().enumerate() {
            let t = line.trim();
            let (disabled, body) = match t.strip_prefix(MARKER.trim_end()) {
                Some(rest) => (true, rest.trim()),
                None => (false, t),
            };
            if !disabled && body.starts_with('#') {
                continue;
            }
            if let Some(rest) = body.strip_prefix("source") {
                if let Some(path) = rest.trim().strip_prefix('=') {
                    stack.push(expand(path, &file));
                }
                continue;
            }
            let Some(rest) = body.strip_prefix("exec-once") else { continue };
            let Some(cmd) = rest.trim().strip_prefix('=') else { continue };
            let cmd = cmd.trim().to_string();
            let bin = exec_binary(&cmd);
            let entry = db.by_binary(&bin);
            let name = entry.map(|e| e.name.clone()).unwrap_or_else(|| if bin.is_empty() { cmd.clone() } else { bin.clone() });
            let enabled = !disabled;
            items.push(StartupItem {
                key: format!("hypr:{}:{ln}", file.display()),
                name,
                publisher: package_of(&bin),
                command: cmd,
                enabled,
                impact: impact(None, enabled),
                icon: db.icon_for(entry, &bin),
                kind: "Hyprland exec-once",
                location: format!("{}:{}", file.display(), ln + 1),
                running: running_bins.iter().any(|b| b == &bin),
                source: Source::Hypr { file: file.clone(), line: ln, editable },
            });
        }
    }
    items.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    items
}

fn set_desktop_key(text: &str, key: &str, value: Option<&str>) -> String {
    let mut out = Vec::new();
    let mut in_main = false;
    let mut done = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            if in_main && !done {
                if let Some(v) = value {
                    out.push(format!("{key}={v}"));
                }
                done = true;
            }
            in_main = t == "[Desktop Entry]";
        } else if in_main && t.split('=').next().map(|k| k.trim() == key).unwrap_or(false) {
            if let Some(v) = value {
                if !done {
                    out.push(format!("{key}={v}"));
                }
            }
            done = true;
            continue;
        }
        out.push(line.to_string());
    }
    if in_main && !done {
        if let Some(v) = value {
            out.push(format!("{key}={v}"));
        }
    }
    let mut s = out.join("\n");
    s.push('\n');
    s
}

pub fn set_enabled(item: &StartupItem, enable: bool) -> Result<(), String> {
    match &item.source {
        Source::Xdg { user_path, system_path, .. } => {
            let base = if user_path.exists() {
                std::fs::read_to_string(user_path).map_err(|e| e.to_string())?
            } else if let Some(sp) = system_path {
                std::fs::read_to_string(sp).map_err(|e| e.to_string())?
            } else {
                return Err("Startup entry not found".into());
            };
            let mut text = set_desktop_key(&base, "X-GNOME-Autostart-enabled", None);
            text = set_desktop_key(&text, "Hidden", if enable { None } else { Some("true") });
            if let Some(dir) = user_path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            std::fs::write(user_path, text).map_err(|e| e.to_string())
        }
        Source::Hypr { file, line, editable } => {
            if !editable {
                return Err(format!(
                    "This startup entry is defined in {} which is managed by your distribution.\n\nOverride it in ~/.config/hypr instead.",
                    file.display()
                ));
            }
            let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
            let mut lines: Vec<String> = text.lines().map(|s| s.to_string()).collect();
            let Some(l) = lines.get_mut(*line) else { return Err("The configuration file changed. Refresh and try again.".into()) };
            let indent: String = l.chars().take_while(|c| c.is_whitespace()).collect();
            let body = l.trim().to_string();
            if enable {
                if let Some(rest) = body.strip_prefix(MARKER.trim_end()) {
                    *l = format!("{indent}{}", rest.trim_start());
                }
            } else if body.starts_with("exec-once") {
                *l = format!("{indent}{MARKER}{body}");
            } else {
                return Err("The configuration file changed. Refresh and try again.".into());
            }
            let mut out = lines.join("\n");
            if text.ends_with('\n') {
                out.push('\n');
            }
            std::fs::write(file, out).map_err(|e| e.to_string())
        }
    }
}
