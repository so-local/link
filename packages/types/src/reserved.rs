//! Addresses no call from here has business reaching, by their range
//! alone: the one list a sandbox's proxy, an exit and a public-only fetch
//! refuse by.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Whether `ip` is off the public internet, or reaches this machine, its
/// networks or its cloud's own service, by its range, on any network:
/// written plainly or as an IPv4 address inside IPv6 ([`written_v4`]).
pub fn reserved(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_broadcast()
                || ip.is_multicast()
                || a == 0
                // Shared address space (carrier-grade NAT, Tailscale).
                || (a == 100 && (64..128).contains(&b))
                // IETF protocol assignments, benchmarking, and reserved.
                || (a == 192 && b == 0 && ip.octets()[2] == 0)
                || (a == 198 && (18..20).contains(&b))
                // Documentation (TEST-NET-1, -2 and -3), never a real host.
                || ip.is_documentation()
                // 6to4's retired relays, which pass a packet on.
                || (a == 192 && b == 88 && ip.octets()[2] == 99)
                || a >= 240
                // Azure's host for its machines (their metadata and
                // agent), at a public address.
                || ip.octets() == [168, 63, 129, 16]
        }
        IpAddr::V6(ip) => {
            if let Some(v4) = written_v4(ip) {
                return reserved(IpAddr::V4(v4));
            }
            let s = ip.segments();
            let first = s[0];
            ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast()
                // The local NAT64 prefix (64:ff9b:1::/48).
                || s[..3] == [0x64, 0xff9b, 1]
                // Unique local (fc00::/7), link-local (fe80::/10) and the
                // retired site-local (fec0::/10), which some networks route.
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80
                || (first & 0xffc0) == 0xfec0
                // Teredo (2001::/32), IPv6 tunnelled over IPv4 to an IPv4
                // address written inside it, inverted.
                || (first == 0x2001 && s[1] == 0)
                // ISATAP, the same under any prefix: its last 64 bits are
                // `0:5efe` or `200:5efe` and an IPv4 address.
                || ((s[4] & !0x0200) == 0 && s[5] == 0x5efe)
                // Discard-only (100::/64), benchmarking (2001:2::/48) and
                // segment routing's identifiers (5f00::/16).
                || s[..4] == [0x100, 0, 0, 0]
                || s[..3] == [0x2001, 2, 0]
                || first == 0x5f00
                // Documentation (2001:db8::/32 and 3fff::/20).
                || (first == 0x2001 && s[1] == 0x0db8)
                || (first & 0xfff0) == 0x3ff0
        }
    }
}

/// The IPv4 address an IPv6 one reaches on any network, written inside
/// it: mapped (`::ffff:a.b.c.d`), translated (`::ffff:0:a.b.c.d`),
/// compatible (`::a.b.c.d`), NAT64 (`64:ff9b::a.b.c.d`) or 6to4 (`2002:<v4>::`).
pub fn written_v4(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let s = ip.segments();
    let v4 = |hi: u16, lo: u16| Ipv4Addr::from((u32::from(hi) << 16) | u32::from(lo));
    if let Some(v4) = ip.to_ipv4_mapped() {
        return Some(v4);
    }
    if s[..6] == [0; 6] && !ip.is_loopback() && !ip.is_unspecified() {
        return Some(v4(s[6], s[7]));
    }
    if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] || s[..6] == [0, 0, 0, 0, 0xffff, 0] {
        return Some(v4(s[6], s[7]));
    }
    (s[0] == 0x2002).then(|| v4(s[1], s[2]))
}
