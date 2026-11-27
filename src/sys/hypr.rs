//! Window information from the Hyprland IPC socket (used to decide which
//! processes are "Apps", and for "Switch to").

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct Window {
    pub pid: u32,
    pub class: String,
    pub title: String,
    pub address: String,
}

fn socket_path() -> Option<PathBuf> {
    let sig = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    let rt = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| format!("/run/user/{}", super::util::my_uid()));
    let p = PathBuf::from(format!("{rt}/hypr/{sig}/.socket.sock"));
    if p.exists() {
        return Some(p);
    }
    let p = PathBuf::from(format!("/tmp/hypr/{sig}/.socket.sock"));
    p.exists().then_some(p)
}

pub fn available() -> bool {
    socket_path().is_some()
}

fn request(cmd: &str) -> Option<String> {
    let path = socket_path()?;
    let mut s = UnixStream::connect(path).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(500))).ok();
    s.set_write_timeout(Some(Duration::from_millis(500))).ok();
    s.write_all(cmd.as_bytes()).ok()?;
    let mut out = String::new();
    s.read_to_string(&mut out).ok()?;
    Some(out)
}

pub fn clients() -> Option<Vec<Window>> {
    let out = request("j/clients")?;
    let v: serde_json::Value = serde_json::from_str(&out).ok()?;
    let arr = v.as_array()?;
    Some(
        arr.iter()
            .filter_map(|c| {
                let pid = c.get("pid")?.as_i64()?;
                if pid <= 0 {
                    return None;
                }
                if c.get("mapped").and_then(|m| m.as_bool()) == Some(false) {
                    return None;
                }
                Some(Window {
                    pid: pid as u32,
                    class: c.get("class").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                    title: c.get("title").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                    address: c.get("address").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                })
            })
            .collect(),
    )
}

pub fn focus_pid(pid: u32) -> bool {
    request(&format!("dispatch focuswindow pid:{pid}")).map(|r| r.trim() == "ok").unwrap_or(false)
}

pub fn focus_address(addr: &str) -> bool {
    request(&format!("dispatch focuswindow address:{addr}")).map(|r| r.trim() == "ok").unwrap_or(false)
}
