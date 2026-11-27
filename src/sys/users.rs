//! User accounts (/etc/passwd) and signed-in users (logind).

use std::collections::HashMap;

#[derive(Clone, Debug, Default)]
pub struct Account {
    pub uid: u32,
    pub name: String,
    pub full_name: String,
    pub home: String,
}

pub fn accounts() -> HashMap<u32, Account> {
    let mut map = HashMap::new();
    if let Ok(s) = std::fs::read_to_string("/etc/passwd") {
        for l in s.lines() {
            let f: Vec<&str> = l.split(':').collect();
            if f.len() < 6 {
                continue;
            }
            let Ok(uid) = f[2].parse::<u32>() else { continue };
            map.insert(
                uid,
                Account {
                    uid,
                    name: f[0].to_string(),
                    full_name: f[4].split(',').next().unwrap_or("").to_string(),
                    home: f[5].to_string(),
                },
            );
        }
    }
    map
}

#[derive(Clone, Debug)]
pub struct Session {
    pub uid: u32,
    pub user: String,
    pub state: String,
}

/// Signed-in users according to logind.
pub fn signed_in() -> Vec<Session> {
    let mut v = Vec::new();
    if let Some(out) = super::util::run("loginctl", &["list-users", "--no-legend", "--no-pager"]) {
        for l in out.lines() {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() >= 2 {
                if let Ok(uid) = f[0].parse() {
                    v.push(Session { uid, user: f[1].to_string(), state: f.last().map(|s| s.to_string()).unwrap_or_default() });
                }
            }
        }
    }
    v
}
