//! systemd services (system and user managers) for the Services page and
//! for friendly process names.

use super::util::run;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Scope {
    System,
    User,
}

#[derive(Clone, Debug)]
pub struct Unit {
    pub name: String,
    pub description: String,
    pub load: String,
    pub active: String,
    pub sub: String,
    pub file_state: String,
    pub scope: Scope,
    pub main_pid: Option<u32>,
}

impl Unit {
    pub fn short_name(&self) -> &str {
        self.name.strip_suffix(".service").unwrap_or(&self.name)
    }
    pub fn status(&self) -> &'static str {
        match self.active.as_str() {
            "active" | "reloading" => "Running",
            "activating" => "Starting",
            "deactivating" => "Stopping",
            "failed" => "Failed",
            _ => "Stopped",
        }
    }
    pub fn running(&self) -> bool {
        matches!(self.active.as_str(), "active" | "reloading" | "activating")
    }
}

fn unit_dirs(scope: Scope) -> Vec<String> {
    let home = std::env::var("HOME").unwrap_or_default();
    match scope {
        Scope::System => vec!["/etc/systemd/system".into(), "/run/systemd/system".into(), "/usr/local/lib/systemd/system".into(), "/usr/lib/systemd/system".into()],
        Scope::User => vec![
            format!("{home}/.config/systemd/user"),
            "/etc/systemd/user".into(),
            format!("{home}/.local/share/systemd/user"),
            "/usr/local/lib/systemd/user".into(),
            "/usr/lib/systemd/user".into(),
        ],
    }
}

fn file_description(scope: Scope, name: &str) -> Option<String> {
    for d in unit_dirs(scope) {
        if let Ok(s) = std::fs::read_to_string(format!("{d}/{name}")) {
            for l in s.lines() {
                if let Some(v) = l.trim().strip_prefix("Description=") {
                    return Some(v.trim().to_string());
                }
            }
            return None;
        }
    }
    None
}

fn list_scope(scope: Scope) -> Vec<Unit> {
    let user = scope == Scope::User;
    let mut args = vec![];
    if user {
        args.push("--user");
    }
    let mut lu = args.clone();
    lu.extend(["list-units", "--type=service", "--all", "--no-legend", "--plain", "--no-pager", "--full"]);
    let mut lf = args.clone();
    lf.extend(["list-unit-files", "--type=service", "--no-legend", "--no-pager", "--full"]);

    let mut map: HashMap<String, Unit> = HashMap::new();
    if let Some(out) = run("systemctl", &lu) {
        for l in out.lines() {
            let l = l.trim_start_matches(['●', '*', ' ']);
            let mut it = l.split_whitespace();
            let (Some(name), Some(load), Some(active), Some(sub)) = (it.next(), it.next(), it.next(), it.next()) else { continue };
            if load == "not-found" {
                continue;
            }
            let desc: Vec<&str> = it.collect();
            map.insert(
                name.to_string(),
                Unit {
                    name: name.to_string(),
                    description: desc.join(" "),
                    load: load.into(),
                    active: active.into(),
                    sub: sub.into(),
                    file_state: String::new(),
                    scope,
                    main_pid: None,
                },
            );
        }
    }
    if let Some(out) = run("systemctl", &lf) {
        for l in out.lines() {
            let mut it = l.split_whitespace();
            let (Some(name), Some(state)) = (it.next(), it.next()) else { continue };
            if name.ends_with("@.service") {
                continue;
            }
            match map.get_mut(name) {
                Some(u) => u.file_state = state.into(),
                None => {
                    map.insert(
                        name.to_string(),
                        Unit {
                            name: name.to_string(),
                            description: file_description(scope, name).unwrap_or_default(),
                            load: "loaded".into(),
                            active: "inactive".into(),
                            sub: "dead".into(),
                            file_state: state.into(),
                            scope,
                            main_pid: None,
                        },
                    );
                }
            }
        }
    }
    map.into_values().collect()
}

pub fn list_all() -> Vec<Unit> {
    let mut v = list_scope(Scope::System);
    v.extend(list_scope(Scope::User));
    v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    v
}

/// Run `systemctl [--user] <verb> <unit>` (polkit will prompt for system units).
pub fn control(scope: Scope, verb: &str, unit: &str) -> Result<(), String> {
    let mut cmd = std::process::Command::new("systemctl");
    if scope == Scope::User {
        cmd.arg("--user");
    }
    let out = cmd
        .arg(verb)
        .arg(unit)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() { format!("systemctl {verb} {unit} failed") } else { err })
    }
}
