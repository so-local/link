//! This network's own NAT64 prefixes: on a network that carries only
//! IPv6, an address under one reaches the IPv4 address written in it, so
//! [`crate::net`] judges it as that one too, beside its own form: a prefix
//! is a resolver's word, so it only ever refuses. The well-known prefix
//! (`64:ff9b::/96`) needs no learning; a network's own is asked of its
//! resolver ([`learn`], RFC 7050), before an address that may be under one
//! is judged ([`may_be`]).
//!
//! A network where it can't be learned still works: one with no NAT64 has
//! none to learn, and a resolver that fails or is silent leaves every
//! address judged as it's written. An IPv4 address under a prefix nothing
//! here says is one then reads as any internet address, since refusing
//! every IPv6 address instead would close IPv6 on ordinary networks.

use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    sync::{Mutex, PoisonError, RwLock, mpsc},
    time::{Duration, Instant},
};

/// The name only a network translating IPv4 gives IPv6 addresses.
pub const NAME: &str = "ipv4only.arpa";

/// Its IPv4 addresses, one of which each of its IPv6 ones holds.
const KNOWN: [Ipv4Addr; 2] = [Ipv4Addr::new(192, 0, 0, 170), Ipv4Addr::new(192, 0, 0, 171)];

/// How long an address waits to be judged for the resolver's answer. One
/// that comes later is still learned.
const LOOKUP: Duration = Duration::from_secs(2);

/// How long what was learned, or that nothing was, holds before the
/// resolver is asked again: this machine may have joined another network,
/// or had none when it was asked. As long as the proxy keeps a name's
/// addresses.
const HOLDS: Duration = Duration::from_secs(30);

/// The bits a prefix may have (RFC 6052), the longest first.
const LENGTHS: [u8; 6] = [96, 64, 56, 48, 40, 32];

/// A NAT64 prefix: its bits, the rest zero, and how many it has.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Prefix {
    bits: u128,
    length: u8,
}

impl Prefix {
    /// The first `length` bits of `ip`, as a prefix.
    fn of(ip: Ipv6Addr, length: u8) -> Self {
        Self {
            bits: u128::from(ip) & (u128::MAX << (128 - u32::from(length))),
            length,
        }
    }

    /// The one `ip`, one of [`NAME`]'s addresses, is under.
    fn shown_by(ip: Ipv6Addr) -> Option<Self> {
        LENGTHS
            .into_iter()
            .find(|length| KNOWN.contains(&embedded(ip, *length)))
            .map(|length| Self::of(ip, length))
    }

    /// The IPv4 address `ip` reaches, if it's under this prefix.
    fn translated(self, ip: Ipv6Addr) -> Option<Ipv4Addr> {
        (Self::of(ip, self.length) == self).then(|| embedded(ip, self.length))
    }
}

/// The IPv4 address written in `ip` after a prefix of `length` bits: the
/// next four bytes but the ninth, which RFC 6052 keeps zero.
fn embedded(ip: Ipv6Addr, length: u8) -> Ipv4Addr {
    let bytes = ip.octets();
    let mut v4 = [0; 4];
    let from = (usize::from(length / 8)..bytes.len()).filter(|at| *at != 8);
    for (byte, at) in v4.iter_mut().zip(from) {
        *byte = bytes[at];
    }
    v4.into()
}

/// The prefixes the resolver's last answer showed, and when it was asked
/// for that one. Each answer takes the last one's place, so another
/// network's prefixes go with it.
static LEARNED: RwLock<(Option<Instant>, Vec<Prefix>)> = RwLock::new((None, Vec::new()));

/// When the resolver was last asked; held while it's asked, so whoever
/// judges an address meanwhile waits for the same answer.
static ASKED: Mutex<Option<Instant>> = Mutex::new(None);

/// Each IPv4 address `ip` may reach under a prefix learned: more than one
/// where prefixes overlap, any of which may be the network's.
pub(crate) fn translated(ip: Ipv6Addr) -> Vec<Ipv4Addr> {
    let learned = LEARNED.read().unwrap_or_else(PoisonError::into_inner);
    let under = learned.1.iter();
    under.filter_map(|prefix| prefix.translated(ip)).collect()
}

/// Whether `ip` may be under a prefix not learned yet: an IPv6 address
/// that isn't an IPv4 one on every network. Only then is there anything
/// to [`learn`].
pub fn may_be(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V6(v6) => {
            crate::net::written_v4(v6).is_none()
                && !v6.is_loopback()
                && !v6.is_unspecified()
                && !v6.is_multicast()
        }
        IpAddr::V4(_) => false,
    }
}

/// This machine's resolver's addresses for [`NAME`].
pub fn ask() -> std::io::Result<Vec<IpAddr>> {
    let found = std::net::ToSocketAddrs::to_socket_addrs(&(NAME, 0))?;
    Ok(found.map(|addr| addr.ip()).collect())
}

/// Learns this network's own prefixes from [`NAME`]'s addresses, as
/// `asking` ([`ask`]) finds them, unless they were asked for lately.
/// Waits for the answer, [`LOOKUP`] at most: call it on a thread that may
/// block, before judging an address that [`may_be`] under one.
pub fn learn(asking: impl FnOnce() -> std::io::Result<Vec<IpAddr>> + Send + 'static) {
    let mut asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
    if asked.is_some_and(|at| at.elapsed() < HOLDS) {
        return;
    }
    let now = Instant::now();
    let (done, waited) = mpsc::channel::<()>();
    std::thread::spawn(move || {
        // Dropped once what was found is kept: what the wait below is for.
        let _done = done;
        answered(now, asking());
    });
    // Either end of the wait is the same here: nothing is ever sent.
    if waited.recv_timeout(LOOKUP) == Err(mpsc::RecvTimeoutError::Timeout) {
        link_format::aside_failed(
            "learn how this network translates IPv4",
            &"its resolver didn't answer in time",
        );
    }
    *asked = Some(Instant::now());
}

/// Takes `found` as the resolver's answer now, so it isn't asked for as
/// long as one holds.
pub fn remember(found: &[IpAddr]) {
    let mut asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
    let now = Instant::now();
    answered(now, Ok(found.to_vec()));
    *asked = Some(now);
}

/// Puts the prefixes `found` shows, the resolver's answer to a question
/// asked at `asked`, in place of the last answer's, unless that one was
/// asked later. An answer with no IPv6 address shows none: the network
/// translates none.
///
/// A resolver that fails says nothing of the network, so the last answer's
/// prefixes stay. They only ever refuse, so keeping them is the safe way:
/// else whoever can drop an answer would open what they refuse. On a
/// network whose resolver fails for the name, the last network's stay
/// until one answers.
fn answered(asked: Instant, found: std::io::Result<Vec<IpAddr>>) {
    // As on any network whose resolver doesn't know the name, which is no
    // fault to say.
    let Ok(found) = found else {
        return;
    };
    let mut learned = LEARNED.write().unwrap_or_else(PoisonError::into_inner);
    if learned.0.is_none_or(|last| last <= asked) {
        *learned = (Some(asked), shown(&found));
    }
}

/// The prefix each IPv6 address of `found` shows, once each.
fn shown(found: &[IpAddr]) -> Vec<Prefix> {
    let mut prefixes = Vec::new();
    for ip in found {
        if let IpAddr::V6(v6) = ip
            && let Some(prefix) = Prefix::shown_by(*v6)
            && !prefixes.contains(&prefix)
        {
            prefixes.push(prefix);
        }
    }
    prefixes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::{forbidden, reached, this_machine};

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    /// A network's prefix shows in the name's IPv6 addresses, each its
    /// IPv4 one under it; nothing else is one.
    #[test]
    fn a_networks_own_prefix_shows_in_the_names_addresses() {
        let found = [
            ip("2001:db8:64::c000:aa"),
            ip("2001:db8:64::c000:ab"),
            ip("192.0.0.170"),
            ip("2001:db8:1::1"),
        ];
        assert_eq!(
            shown(&found),
            [Prefix {
                bits: u128::from("2001:db8:64::".parse::<Ipv6Addr>().unwrap()),
                length: 96
            }]
        );
    }

    /// RFC 6052's own examples, 192.0.2.33 under a prefix of each length,
    /// and that prefix as the name's address under it shows it.
    #[test]
    fn a_prefix_of_every_length_is_read() {
        for (length, address, name) in [
            (32, "2001:db8:c000:221::", "2001:db8:c000:aa::"),
            (40, "2001:db8:1c0:2:21::", "2001:db8:1c0:0:aa::"),
            (
                48,
                "2001:db8:122:c000:2:2100::",
                "2001:db8:122:c000:0:aa00::",
            ),
            (56, "2001:db8:122:3c0:0:221::", "2001:db8:122:3c0:0:aa::"),
            (
                64,
                "2001:db8:122:344:c0:2:2100::",
                "2001:db8:122:344:c0:0:aa00::",
            ),
            (
                96,
                "2001:db8:122:344::192.0.2.33",
                "2001:db8:122:344::c000:aa",
            ),
        ] {
            let address: Ipv6Addr = address.parse().unwrap();
            let prefix = Prefix::shown_by(name.parse().unwrap()).unwrap();
            assert_eq!(prefix, Prefix::of(address, length), "/{length}");
            assert_eq!(
                prefix.translated(address),
                Some(Ipv4Addr::new(192, 0, 2, 33)),
                "/{length}"
            );
        }
    }

    /// Once learned, an address under the prefix is judged as the IPv4
    /// one it reaches, and one beside it as itself.
    #[test]
    fn an_address_under_a_learned_prefix_is_its_ipv4_one() {
        remember(&[ip("2a00:77::c000:aa")]);
        assert_eq!(
            reached(ip("2a00:77::a9fe:a9fe")),
            [ip("2a00:77::a9fe:a9fe"), ip("169.254.169.254")]
        );
        for refused in ["2a00:77::a9fe:a9fe", "2a00:77::a00:5", "2a00:77::7f00:1"] {
            assert!(forbidden(ip(refused)), "{refused}");
        }
        assert!(this_machine(ip("2a00:77::7f00:1")));
        for allowed in ["2a00:77::808:808", "2a00:78::7f00:1"] {
            assert!(!forbidden(ip(allowed)), "{allowed}");
            assert!(!this_machine(ip(allowed)), "{allowed}");
        }
        // A private prefix opens nothing the range itself refuses.
        remember(&[ip("fd77::c000:aa")]);
        assert!(forbidden(ip("fd77::808:808")));
        // Another network's answer took the first one's place.
        assert!(!forbidden(ip("2a00:77::a00:5")), "an earlier network's");
        // Under two prefixes at once, refused for either: the shorter one
        // alone reads this as 8.8.8.8.
        remember(&[ip("2a00:55:c000:aa::"), ip("2a00:55:808:808::c000:aa")]);
        assert!(forbidden(ip("2a00:55:808:808::a9fe:a9fe")));
        // A resolver that fails said nothing of the network: what the last
        // answer taught still refuses.
        answered(Instant::now(), Err(std::io::Error::other("no answer")));
        assert!(forbidden(ip("2a00:55:808:808::a9fe:a9fe")));
        // An answer to an earlier question, come late, changes nothing.
        let earlier = Instant::now();
        remember(&[ip("2a00:66::c000:aa")]);
        answered(earlier, Ok(vec![ip("192.0.0.170")]));
        assert!(forbidden(ip("2a00:66::a00:5")));
        // An answer with no IPv6 address: a network that translates none.
        remember(&[ip("192.0.0.170")]);
        assert!(!forbidden(ip("2a00:66::a00:5")));
    }

    /// Only an IPv6 address that isn't IPv4 everywhere needs the network
    /// asked.
    #[test]
    fn only_an_address_that_may_be_translated_asks() {
        for asks in ["2a00::1", "fd00::1"] {
            assert!(may_be(ip(asks)), "{asks}");
        }
        for never in ["1.1.1.1", "::ffff:1.1.1.1", "64:ff9b::1.1.1.1", "::1"] {
            assert!(!may_be(ip(never)), "{never}");
        }
    }
}
