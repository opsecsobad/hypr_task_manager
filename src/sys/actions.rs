//! Side-effecting operations: ending processes, priorities, affinity, launching.

use std::process::{Command, Stdio};

fn errno_message(e: i32) -> String {
    match e {
        libc::EPERM | libc::EACCES => "Access is denied.".into(),
        libc::ESRCH => "The process has already exited.".into(),
        _ => std::io::Error::from_raw_os_error(e).to_string(),
    }
}

fn last_errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

/// Send a signal to every pid. Returns the first failure message.
pub fn signal(pids: &[u32], sig: i32) -> Result<(), String> {
    let mut err = None;
    for &p in pids {
        if p <= 1 {
            continue;
        }
        let r = unsafe { libc::kill(p as i32, sig) };
        if r != 0 {
            let e = last_errno();
            if e != libc::ESRCH && err.is_none() {
                err = Some(errno_message(e));
            }
        }
    }
    match err {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

pub fn alive(pid: u32) -> bool {
    unsafe { libc::kill(pid as i32, 0) == 0 || last_errno() == libc::EPERM }
}

pub fn set_nice(pids: &[u32], nice: i32) -> Result<(), String> {
    let mut denied = Vec::new();
    let mut other = None;
    for &p in pids {
        let r = unsafe { libc::setpriority(libc::PRIO_PROCESS, p as libc::id_t, nice) };
        if r != 0 {
            let e = last_errno();
            if e == libc::EACCES || e == libc::EPERM {
                denied.push(p);
            } else if e != libc::ESRCH {
                other = Some(errno_message(e));
            }
        }
    }
    if !denied.is_empty() {
        // Raising priority needs privileges: ask polkit via pkexec.
        let mut cmd = Command::new("pkexec");
        cmd.arg("renice").arg("-n").arg(nice.to_string()).arg("-p");
        for p in &denied {
            cmd.arg(p.to_string());
        }
        let ok = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false);
        if !ok {
            return Err("Access is denied.".into());
        }
    }
    match other {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// Efficiency mode: lowest CPU priority plus idle I/O class.
pub fn set_efficiency(pids: &[u32], on: bool) -> Result<(), String> {
    let r = set_nice(pids, if on { 19 } else { 0 });
    for &p in pids {
        // ioprio_set(IOPRIO_WHO_PROCESS, pid, class<<13 | data)
        let class: i64 = if on { 3 } else { 0 }; // IDLE or NONE
        unsafe {
            libc::syscall(libc::SYS_ioprio_set, 1, p as i64, class << 13);
        }
    }
    r
}

pub fn get_affinity(pid: u32) -> Option<Vec<bool>> {
    unsafe {
        let mut set: libc::cpu_set_t = std::mem::zeroed();
        if libc::sched_getaffinity(pid as i32, std::mem::size_of::<libc::cpu_set_t>(), &mut set) != 0 {
            return None;
        }
        let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).max(super::util::read_string("/sys/devices/system/cpu/possible").and_then(|s| s.trim().rsplit('-').next().and_then(|x| x.parse::<usize>().ok())).map(|m| m + 1).unwrap_or(1));
        Some((0..n).map(|i| libc::CPU_ISSET(i, &set)).collect())
    }
}

pub fn set_affinity(pid: u32, cpus: &[bool]) -> Result<(), String> {
    unsafe {
        let mut set: libc::cpu_set_t = std::mem::zeroed();
        libc::CPU_ZERO(&mut set);
        for (i, on) in cpus.iter().enumerate() {
            if *on {
                libc::CPU_SET(i, &mut set);
            }
        }
        // apply to every thread of the process
        let tasks: Vec<i32> = std::fs::read_dir(format!("/proc/{pid}/task"))
            .map(|rd| rd.flatten().filter_map(|e| e.file_name().to_string_lossy().parse().ok()).collect())
            .unwrap_or_else(|_| vec![pid as i32]);
        for t in tasks {
            if libc::sched_setaffinity(t, std::mem::size_of::<libc::cpu_set_t>(), &set) != 0 {
                return Err(errno_message(last_errno()));
            }
        }
    }
    Ok(())
}

/// Launch a command line like the Windows "Run" box does.
pub fn run_task(cmdline: &str, admin: bool) -> Result<(), String> {
    let line = cmdline.trim();
    if line.is_empty() {
        return Ok(());
    }
    let looks_like_target = line.contains("://") || (line.starts_with('/') || line.starts_with('~')) && !line.contains(' ');
    let mut cmd = if looks_like_target {
        let target = if let Some(r) = line.strip_prefix("~/") { format!("{}/{}", std::env::var("HOME").unwrap_or_default(), r) } else { line.to_string() };
        let is_exec = std::fs::metadata(&target).map(|m| {
            use std::os::unix::fs::PermissionsExt;
            m.is_file() && m.permissions().mode() & 0o111 != 0
        });
        if is_exec.unwrap_or(false) {
            let mut c = Command::new(if admin { "pkexec" } else { "sh" });
            if admin {
                c.arg(&target);
            } else {
                c.arg("-c").arg(format!("exec '{}'", target.replace('\'', "'\\''")));
            }
            c
        } else {
            let mut c = Command::new("xdg-open");
            c.arg(target);
            c
        }
    } else if admin {
        let mut c = Command::new("pkexec");
        c.arg("sh").arg("-c").arg(line);
        c
    } else {
        let mut c = Command::new("sh");
        c.arg("-c").arg(line);
        c
    };
    use std::os::unix::process::CommandExt;
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    match cmd.spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            Ok(())
        }
        Err(e) => Err(format!("Cannot find '{line}'. Make sure you typed the name correctly, and then try again.\n\n{e}")),
    }
}

pub fn open(target: &str) {
    let _ = run_task(&format!("xdg-open '{}'", target.replace('\'', "'\\''")), false);
}

pub fn search_online(term: &str) {
    let q: String = term
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            b' ' => "+".to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    open(&format!("https://www.bing.com/search?q={q}"));
}

/// Open the folder containing a file and (when supported) select it.
pub fn open_file_location(path: &str) {
    let p = std::path::Path::new(path);
    // Try the freedesktop FileManager1 interface first so the file is highlighted.
    let uri = format!("file://{path}");
    let ok = Command::new("dbus-send")
        .args([
            "--session",
            "--print-reply",
            "--dest=org.freedesktop.FileManager1",
            "/org/freedesktop/FileManager1",
            "org.freedesktop.FileManager1.ShowItems",
            &format!("array:string:{uri}"),
            "string:",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        if let Some(dir) = p.parent() {
            open(&dir.to_string_lossy());
        }
    }
}

pub fn terminate_user(uid: u32) -> Result<(), String> {
    let out = Command::new("loginctl").arg("terminate-user").arg(uid.to_string()).output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}
