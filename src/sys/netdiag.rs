//! Per-process TCP throughput using NETLINK_SOCK_DIAG (tcp_info byte counters),
//! mapped to processes through socket inodes in /proc/<pid>/fd.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

const SOCK_DIAG_BY_FAMILY: u16 = 20;
const NLM_F_REQUEST: u16 = 0x1;
const NLM_F_DUMP: u16 = 0x300;
const NLMSG_DONE: u16 = 3;
const NLMSG_ERROR: u16 = 2;
const INET_DIAG_INFO: u16 = 2;

#[derive(Clone, Copy)]
struct SockBytes {
    sent: u64,
    recv: u64,
}

fn dump(family: u8) -> Vec<(u32 /*uid*/, u64 /*inode*/, SockBytes)> {
    let mut out = Vec::new();
    unsafe {
        let fd = libc::socket(libc::AF_NETLINK, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, libc::NETLINK_SOCK_DIAG);
        if fd < 0 {
            return out;
        }
        let tv = libc::timeval { tv_sec: 0, tv_usec: 500_000 };
        libc::setsockopt(fd, libc::SOL_SOCKET, libc::SO_RCVTIMEO, &tv as *const libc::timeval as *const libc::c_void, std::mem::size_of::<libc::timeval>() as u32);
        // nlmsghdr (16) + inet_diag_req_v2 (56)
        let mut req = [0u8; 72];
        let len = req.len() as u32;
        req[0..4].copy_from_slice(&len.to_ne_bytes());
        req[4..6].copy_from_slice(&SOCK_DIAG_BY_FAMILY.to_ne_bytes());
        req[6..8].copy_from_slice(&(NLM_F_REQUEST | NLM_F_DUMP).to_ne_bytes());
        req[8..12].copy_from_slice(&1u32.to_ne_bytes());
        req[16] = family; // sdiag_family
        req[17] = libc::IPPROTO_TCP as u8; // sdiag_protocol
        req[18] = 1 << (INET_DIAG_INFO - 1); // idiag_ext
        req[20..24].copy_from_slice(&0xffff_ffffu32.to_ne_bytes()); // idiag_states
        let mut sa: libc::sockaddr_nl = std::mem::zeroed();
        sa.nl_family = libc::AF_NETLINK as u16;
        let r = libc::sendto(
            fd,
            req.as_ptr() as *const libc::c_void,
            req.len(),
            0,
            &sa as *const libc::sockaddr_nl as *const libc::sockaddr,
            std::mem::size_of::<libc::sockaddr_nl>() as u32,
        );
        if r < 0 {
            libc::close(fd);
            return out;
        }
        let mut buf = vec![0u8; 64 * 1024];
        'outer: loop {
            let n = libc::recv(fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len(), 0);
            if n <= 0 {
                break;
            }
            let n = n as usize;
            let mut off = 0usize;
            while off + 16 <= n {
                let mlen = u32::from_ne_bytes(buf[off..off + 4].try_into().unwrap()) as usize;
                let mtype = u16::from_ne_bytes(buf[off + 4..off + 6].try_into().unwrap());
                if mlen < 16 || off + mlen > n {
                    break 'outer;
                }
                if mtype == NLMSG_DONE || mtype == NLMSG_ERROR {
                    break 'outer;
                }
                if mtype == SOCK_DIAG_BY_FAMILY {
                    let msg = &buf[off + 16..off + mlen];
                    // inet_diag_msg: 4 + sockid 48 + expires 4 + rqueue 4 + wqueue 4 + uid 4 + inode 4 = 72
                    if msg.len() >= 72 {
                        let uid = u32::from_ne_bytes(msg[64..68].try_into().unwrap());
                        let inode = u32::from_ne_bytes(msg[68..72].try_into().unwrap()) as u64;
                        let mut aoff = 72usize;
                        while aoff + 4 <= msg.len() {
                            let alen = u16::from_ne_bytes(msg[aoff..aoff + 2].try_into().unwrap()) as usize;
                            let atype = u16::from_ne_bytes(msg[aoff + 2..aoff + 4].try_into().unwrap());
                            if alen < 4 || aoff + alen > msg.len() {
                                break;
                            }
                            if atype == INET_DIAG_INFO {
                                let info = &msg[aoff + 4..aoff + alen];
                                if info.len() >= 136 && inode != 0 {
                                    let acked = u64::from_ne_bytes(info[120..128].try_into().unwrap());
                                    let recv = u64::from_ne_bytes(info[128..136].try_into().unwrap());
                                    out.push((uid, inode, SockBytes { sent: acked, recv }));
                                }
                            }
                            aoff += (alen + 3) & !3;
                        }
                    }
                }
                off += (mlen + 3) & !3;
            }
        }
        libc::close(fd);
    }
    out
}

pub struct NetDiag {
    prev: HashMap<u64, SockBytes>,
    inode_pid: HashMap<u64, u32>,
    last_scan: Option<Instant>,
    initialized: bool,
    my_uid: u32,
}

impl NetDiag {
    pub fn new() -> Self {
        Self { prev: HashMap::new(), inode_pid: HashMap::new(), last_scan: None, initialized: false, my_uid: super::util::my_uid() }
    }

    fn rescan(&mut self, pids: &[u32]) {
        self.inode_pid.clear();
        for &pid in pids {
            let Ok(rd) = std::fs::read_dir(format!("/proc/{pid}/fd")) else { continue };
            for e in rd.flatten() {
                if let Ok(target) = std::fs::read_link(e.path()) {
                    let t = target.to_string_lossy();
                    if let Some(rest) = t.strip_prefix("socket:[") {
                        if let Ok(ino) = rest.trim_end_matches(']').parse::<u64>() {
                            self.inode_pid.entry(ino).or_insert(pid);
                        }
                    }
                }
            }
        }
        self.last_scan = Some(Instant::now());
    }

    /// Returns bytes (sent, received) per pid since last call.
    pub fn sample(&mut self, user_pids: &[u32]) -> HashMap<u32, (u64, u64)> {
        let mut socks = dump(libc::AF_INET as u8);
        socks.extend(dump(libc::AF_INET6 as u8));
        let mut deltas: Vec<(u64, u64, u64)> = Vec::new();
        let mut next = HashMap::with_capacity(socks.len());
        for (uid, inode, b) in socks {
            let (ds, dr) = match self.prev.get(&inode) {
                Some(p) => (b.sent.saturating_sub(p.sent), b.recv.saturating_sub(p.recv)),
                None if self.initialized => (b.sent, b.recv),
                None => (0, 0),
            };
            next.insert(inode, b);
            if (ds > 0 || dr > 0) && (uid == self.my_uid || self.my_uid == 0) {
                deltas.push((inode, ds, dr));
            }
        }
        self.prev = next;
        self.initialized = true;
        let unknown = deltas.iter().any(|(i, _, _)| !self.inode_pid.contains_key(i));
        let stale = self.last_scan.map(|t| t.elapsed().as_secs_f32() > 2.0).unwrap_or(true);
        if unknown && stale {
            self.rescan(user_pids);
        }
        let live: HashSet<u32> = user_pids.iter().copied().collect();
        let mut out: HashMap<u32, (u64, u64)> = HashMap::new();
        for (inode, s, r) in deltas {
            if let Some(pid) = self.inode_pid.get(&inode) {
                if live.contains(pid) {
                    let e = out.entry(*pid).or_default();
                    e.0 += s;
                    e.1 += r;
                }
            }
        }
        out
    }
}
