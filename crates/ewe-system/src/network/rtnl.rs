//! The kernel's routing table over rtnetlink, unprivileged: what
//! `ip -j route show default` and `ip -j route get 1.1.1.1` print, and the
//! route events that say when to ask again. No `ip` process per change, no
//! crate: three message layouts and a socket.

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

const RTM_NEWROUTE: u16 = 24;
const RTM_DELROUTE: u16 = 25;
const RTM_GETROUTE: u16 = 26;
const RTM_NEWRULE: u16 = 32;
const RTM_DELRULE: u16 = 33;
const NLMSG_ERROR: u16 = 2;
const NLMSG_DONE: u16 = 3;
const NLM_F_REQUEST: u16 = 1;
const NLM_F_DUMP: u16 = 0x300;
const RTA_DST: u16 = 1;
const RTA_OIF: u16 = 4;
const RTA_PRIORITY: u16 = 6;
const RTA_TABLE: u16 = 15;
const RT_TABLE_MAIN: u32 = 254;
const RTN_UNICAST: u8 = 1;
/// Route and rule changes, IPv4 and IPv6.
const GROUPS: u32 = 0x40 /* IPV4_ROUTE */ | 0x80 /* IPV4_RULE */ | 0x400 /* IPV6_ROUTE */;
/// RTNLGRP_IPV6_RULE has no legacy bit: joined with setsockopt.
const RTNLGRP_IPV6_RULE: libc::c_int = 19;
const SOL_NETLINK: libc::c_int = 270;
const NETLINK_ADD_MEMBERSHIP: libc::c_int = 1;

const NLMSG_HDR: usize = 16;
const RTMSG: usize = 12;

fn socket(groups: u32) -> io::Result<OwnedFd> {
    // SAFETY: plain socket(2); the fd is owned right away.
    let fd = unsafe { libc::socket(libc::AF_NETLINK, libc::SOCK_RAW | libc::SOCK_CLOEXEC, libc::NETLINK_ROUTE) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a fresh descriptor.
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    // SAFETY: sockaddr_nl is plain data; zeroed is a valid value.
    let mut addr: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
    addr.nl_family = libc::AF_NETLINK as u16;
    addr.nl_groups = groups;
    // SAFETY: binding with a properly sized sockaddr_nl.
    let rc = unsafe {
        libc::bind(
            fd.as_raw_fd(),
            (&addr as *const libc::sockaddr_nl).cast(),
            std::mem::size_of::<libc::sockaddr_nl>() as u32,
        )
    };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(fd)
}

/// A socket that hears route and rule changes. Readable after a change;
/// [`drain`] it, then ask again.
pub(crate) fn events() -> io::Result<OwnedFd> {
    let fd = socket(GROUPS)?;
    let group = RTNLGRP_IPV6_RULE;
    // SAFETY: setsockopt with an int option value.
    unsafe {
        libc::setsockopt(
            fd.as_raw_fd(),
            SOL_NETLINK,
            NETLINK_ADD_MEMBERSHIP,
            (&group as *const libc::c_int).cast(),
            std::mem::size_of::<libc::c_int>() as u32,
        );
    }
    crate::rt::set_nonblocking(fd.as_raw_fd());
    Ok(fd)
}

/// Reads everything waiting on an events socket. True when something was a
/// route or rule change (anything else is noise).
pub(crate) fn drain(fd: &OwnedFd) -> bool {
    let mut changed = false;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        // SAFETY: reading into a buffer of the length passed.
        let n = unsafe { libc::recv(fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len(), libc::MSG_DONTWAIT) };
        if n <= 0 {
            break;
        }
        for (ty, _) in messages(&buf[..n as usize]) {
            changed |= matches!(ty, RTM_NEWROUTE | RTM_DELROUTE | RTM_NEWRULE | RTM_DELRULE);
        }
    }
    changed
}

/// `(type, payload)` of each netlink message in a datagram.
fn messages(buf: &[u8]) -> Vec<(u16, &[u8])> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + NLMSG_HDR <= buf.len() {
        let len = u32::from_ne_bytes(buf[at..at + 4].try_into().unwrap_or_default()) as usize;
        let ty = u16::from_ne_bytes(buf[at + 4..at + 6].try_into().unwrap_or_default());
        if len < NLMSG_HDR || at + len > buf.len() {
            break;
        }
        out.push((ty, &buf[at + NLMSG_HDR..at + len]));
        at += (len + 3) & !3;
    }
    out
}

/// The attributes after an rtmsg: `(type, data)`.
fn attrs(payload: &[u8]) -> Vec<(u16, &[u8])> {
    let mut out = Vec::new();
    let mut at = RTMSG;
    while at + 4 <= payload.len() {
        let len = u16::from_ne_bytes([payload[at], payload[at + 1]]) as usize;
        let ty = u16::from_ne_bytes([payload[at + 2], payload[at + 3]]) & 0x3fff;
        if len < 4 || at + len > payload.len() {
            break;
        }
        out.push((ty, &payload[at + 4..at + len]));
        at += (len + 3) & !3;
    }
    out
}

fn u32_of(data: &[u8]) -> Option<u32> {
    Some(u32::from_ne_bytes(data.get(..4)?.try_into().ok()?))
}

/// One request; the replies' messages until DONE (a dump) or the first
/// answer (a get).
fn request(family: u8, flags: u16, dst: Option<&[u8]>) -> io::Result<Vec<Vec<u8>>> {
    let fd = socket(0)?;
    let mut msg = Vec::with_capacity(64);
    let attr_len = dst.map(|d| 4 + d.len()).unwrap_or(0);
    let total = NLMSG_HDR + RTMSG + ((attr_len + 3) & !3);
    msg.extend_from_slice(&(total as u32).to_ne_bytes());
    msg.extend_from_slice(&RTM_GETROUTE.to_ne_bytes());
    msg.extend_from_slice(&(NLM_F_REQUEST | flags).to_ne_bytes());
    msg.extend_from_slice(&1u32.to_ne_bytes()); // seq
    msg.extend_from_slice(&0u32.to_ne_bytes()); // pid: the kernel
    // rtmsg: family, dst_len, src_len, tos, table, protocol, scope, type, flags
    let dst_len = dst.map(|d| (d.len() * 8) as u8).unwrap_or(0);
    msg.extend_from_slice(&[family, dst_len, 0, 0, 0, 0, 0, 0]);
    msg.extend_from_slice(&0u32.to_ne_bytes());
    if let Some(d) = dst {
        msg.extend_from_slice(&((4 + d.len()) as u16).to_ne_bytes());
        msg.extend_from_slice(&RTA_DST.to_ne_bytes());
        msg.extend_from_slice(d);
        while msg.len() % 4 != 0 {
            msg.push(0);
        }
    }
    // SAFETY: sending a buffer of the length passed to the kernel (pid 0).
    let sent = unsafe { libc::send(fd.as_raw_fd(), msg.as_ptr().cast(), msg.len(), 0) };
    if sent < 0 {
        return Err(io::Error::last_os_error());
    }
    let dump = flags & NLM_F_DUMP != 0;
    let mut out = Vec::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        // SAFETY: reading into a buffer of the length passed; blocking, the
        // kernel answers at once.
        let n = unsafe { libc::recv(fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len(), 0) };
        if n < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        if n == 0 {
            return Ok(out);
        }
        for (ty, payload) in messages(&buf[..n as usize]) {
            match ty {
                NLMSG_DONE => return Ok(out),
                NLMSG_ERROR => {
                    let code =
                        payload.get(..4).map(|b| i32::from_ne_bytes(b.try_into().unwrap_or_default())).unwrap_or(0);
                    if code == 0 && dump {
                        continue;
                    }
                    return if code == 0 { Ok(out) } else { Err(io::Error::from_raw_os_error(-code)) };
                }
                RTM_NEWROUTE => {
                    out.push(payload.to_vec());
                    if !dump {
                        return Ok(out);
                    }
                }
                _ => {}
            }
        }
    }
}

/// A default route: the interface index and its metric.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DefaultRoute {
    pub ifindex: u32,
    pub metric: u32,
}

/// The main table's default routes, IPv4 then IPv6 (`ip -j -4/-6 route show default`).
pub(crate) fn default_routes() -> Vec<DefaultRoute> {
    let mut out = Vec::new();
    for family in [libc::AF_INET as u8, libc::AF_INET6 as u8] {
        for payload in request(family, NLM_F_DUMP, None).unwrap_or_default() {
            if payload.len() < RTMSG || payload[1] != 0 || payload[7] != RTN_UNICAST {
                continue; // not a default route, or not unicast
            }
            let a = attrs(&payload);
            let table =
                a.iter().find(|(t, _)| *t == RTA_TABLE).and_then(|(_, d)| u32_of(d)).unwrap_or(payload[4] as u32);
            if table != RT_TABLE_MAIN {
                continue;
            }
            let Some(ifindex) = a.iter().find(|(t, _)| *t == RTA_OIF).and_then(|(_, d)| u32_of(d)) else { continue };
            let metric = a.iter().find(|(t, _)| *t == RTA_PRIORITY).and_then(|(_, d)| u32_of(d)).unwrap_or(0);
            out.push(DefaultRoute { ifindex, metric });
        }
    }
    out
}

/// The interface a packet to the internet leaves by (`ip route get
/// 1.1.1.1`, else the IPv6 one), policy routing included.
pub(crate) fn route_get() -> Option<u32> {
    let v4 = [1u8, 1, 1, 1];
    let v6 = [0x26u8, 0x06, 0x47, 0x00, 0x47, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0x11, 0x11];
    for (family, dst) in [(libc::AF_INET as u8, &v4[..]), (libc::AF_INET6 as u8, &v6[..])] {
        if let Ok(replies) = request(family, 0, Some(dst))
            && let Some(oif) = replies
                .first()
                .and_then(|p| attrs(p).into_iter().find(|(t, _)| *t == RTA_OIF))
                .and_then(|(_, d)| u32_of(d))
        {
            return Some(oif);
        }
    }
    None
}

/// An interface's name by index (for devices NetworkManager does not know).
pub(crate) fn ifname(index: u32) -> Option<String> {
    let mut buf = [0 as libc::c_char; libc::IF_NAMESIZE];
    // SAFETY: if_indextoname writes at most IF_NAMESIZE bytes, NUL included.
    let p = unsafe { libc::if_indextoname(index, buf.as_mut_ptr()) };
    if p.is_null() {
        return None;
    }
    // SAFETY: NUL-terminated by if_indextoname.
    Some(unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kernel_answers_without_privileges() {
        // Read-only: a dump of the routing table and one lookup, the same
        // calls `ip route` makes. A machine with no network still answers
        // (an empty list, no route).
        let routes = default_routes();
        let primary = route_get();
        if let Some(i) = primary {
            assert!(ifname(i).is_some(), "the interface traffic leaves by has a name");
        }
        for r in routes {
            assert!(r.ifindex > 0);
        }
    }

    #[test]
    fn attributes_parse() {
        // rtmsg (12 bytes) + RTA_OIF(4) = 3 + RTA_PRIORITY(6) = 600
        let mut p = vec![2u8, 0, 0, 0, 254, 3, 0, 1, 0, 0, 0, 0];
        p.extend_from_slice(&8u16.to_ne_bytes());
        p.extend_from_slice(&RTA_OIF.to_ne_bytes());
        p.extend_from_slice(&3u32.to_ne_bytes());
        p.extend_from_slice(&8u16.to_ne_bytes());
        p.extend_from_slice(&RTA_PRIORITY.to_ne_bytes());
        p.extend_from_slice(&600u32.to_ne_bytes());
        let a = attrs(&p);
        assert_eq!(a.len(), 2);
        assert_eq!(u32_of(a[0].1), Some(3));
        assert_eq!(u32_of(a[1].1), Some(600));
    }
}
