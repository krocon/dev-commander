//! Cross-platform enumeration of local network interfaces for explicit LAN mode selection.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::net::IpAddr;

/// Local network interface candidate shown in the LAN host selector.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct NetworkInterfaceInfo {
    pub name: String,
    pub ip: String,
    pub is_ipv6: bool,
    pub is_loopback: bool,
}

/// Enumerates active local network interfaces (non-loopback IPv4 first, then IPv6, then loopback).
pub fn list_network_interfaces() -> Vec<NetworkInterfaceInfo> {
    let mut results = collect_platform_interfaces();
    if !results.iter().any(|item| item.ip == "127.0.0.1") {
        results.push(NetworkInterfaceInfo {
            name: "loopback".to_string(),
            ip: "127.0.0.1".to_string(),
            is_ipv6: false,
            is_loopback: true,
        });
    }
    results.sort_by(|a, b| {
        a.is_loopback
            .cmp(&b.is_loopback)
            .then_with(|| a.is_ipv6.cmp(&b.is_ipv6))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.ip.cmp(&b.ip))
    });
    results
}

fn is_usable_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => !v4.is_unspecified() && !v4.is_link_local() && !v4.is_multicast(),
        IpAddr::V6(v6) => {
            let seg0 = v6.segments()[0];
            let is_link_local = (seg0 & 0xffc0) == 0xfe80;
            !v6.is_unspecified() && !v6.is_multicast() && !is_link_local
        }
    }
}

#[cfg(unix)]
fn collect_platform_interfaces() -> Vec<NetworkInterfaceInfo> {
    use std::ffi::CStr;
    use std::net::{Ipv4Addr, Ipv6Addr};

    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let mut addrs: *mut libc::ifaddrs = std::ptr::null_mut();

    // SAFETY: `getifaddrs` writes an OS-allocated linked list pointer into `addrs` and returns 0
    // on success; we always release it with `freeifaddrs` before returning.
    let rc = unsafe { libc::getifaddrs(&mut addrs) };
    if rc != 0 || addrs.is_null() {
        return out;
    }

    let mut cur = addrs;
    while !cur.is_null() {
        // SAFETY: `cur` is a non-null node from the list returned by `getifaddrs`.
        let ifa = unsafe { &*cur };
        cur = ifa.ifa_next;

        let is_up = (ifa.ifa_flags as i32 & libc::IFF_UP) != 0;
        if !is_up || ifa.ifa_addr.is_null() || ifa.ifa_name.is_null() {
            continue;
        }

        // SAFETY: `ifa_name` is a valid NUL-terminated C string while `addrs` is alive.
        let name = unsafe { CStr::from_ptr(ifa.ifa_name) }
            .to_string_lossy()
            .into_owned();

        // SAFETY: `ifa_addr` is non-null and its `sa_family` tells us the concrete sockaddr layout.
        let family = i32::from(unsafe { (*ifa.ifa_addr).sa_family });
        let ip_opt: Option<IpAddr> = if family == libc::AF_INET {
            // SAFETY: `sa_family == AF_INET` guarantees `ifa_addr` points to a `sockaddr_in`.
            let sin = unsafe { &*(ifa.ifa_addr as *const libc::sockaddr_in) };
            let octets = u32::from_be(sin.sin_addr.s_addr).to_be_bytes();
            Some(IpAddr::V4(Ipv4Addr::from(octets)))
        } else if family == libc::AF_INET6 {
            // SAFETY: `sa_family == AF_INET6` guarantees `ifa_addr` points to a `sockaddr_in6`.
            let sin6 = unsafe { &*(ifa.ifa_addr as *const libc::sockaddr_in6) };
            Some(IpAddr::V6(Ipv6Addr::from(sin6.sin6_addr.s6_addr)))
        } else {
            None
        };

        if let Some(ip) = ip_opt
            && is_usable_ip(ip)
        {
            let ip_str = ip.to_string();
            if seen.insert((name.clone(), ip_str.clone())) {
                out.push(NetworkInterfaceInfo {
                    name,
                    ip: ip_str,
                    is_ipv6: ip.is_ipv6(),
                    is_loopback: ip.is_loopback(),
                });
            }
        }
    }

    // SAFETY: `addrs` was allocated by `getifaddrs` above and is freed exactly once here.
    unsafe { libc::freeifaddrs(addrs) };
    out
}

#[cfg(not(unix))]
fn collect_platform_interfaces() -> Vec<NetworkInterfaceInfo> {
    use std::net::UdpSocket;

    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    // Query local OS routing table for primary LAN IPv4 without transmitting any packets.
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0")
        && sock.connect("192.0.2.1:80").is_ok()
        && let Ok(local) = sock.local_addr()
        && is_usable_ip(local.ip())
    {
        let ip = local.ip();
        let ip_str = ip.to_string();
        if seen.insert(ip_str.clone()) {
            out.push(NetworkInterfaceInfo {
                name: "lan0".to_string(),
                ip: ip_str,
                is_ipv6: ip.is_ipv6(),
                is_loopback: ip.is_loopback(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_at_least_loopback_and_orders_lan_before_loopback() {
        let ifaces = list_network_interfaces();
        assert!(ifaces.iter().any(|i| i.ip == "127.0.0.1" && i.is_loopback));
        let first_loopback = ifaces.iter().position(|i| i.is_loopback);
        let last_non_loopback = ifaces.iter().rposition(|i| !i.is_loopback);
        if let (Some(lb), Some(lan)) = (first_loopback, last_non_loopback) {
            assert!(lan < lb, "LAN interfaces must be sorted ahead of loopback");
        }
    }
}
