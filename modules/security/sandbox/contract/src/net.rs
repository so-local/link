//! Addresses and names on the network, as every way out of a machine's
//! programs checks them: what no proxy, exit or fetch ever reaches
//! ([`forbidden`], [`this_machine`]), the shapes a host, an endpoint and a
//! machine of a network are written in, and where a proxy's connections
//! leave from ([`Upstream`]).

use link_format::WithinExt;
use std::{
    net::{IpAddr, SocketAddr},
    path::{Component, Path, PathBuf},
};

use anyhow::Context;
pub(crate) use link_types::written_v4;

/// Addresses a sandbox never reaches through its proxy, by their range:
/// loopback, its networks, and a cloud's metadata service. (This machine's
/// other addresses are [`this_machine`].) Link's web tool, outside every
/// sandbox, never fetches them either.
pub fn forbidden(ip: IpAddr) -> bool {
    // Under this network's own NAT64 prefixes, refused for any IPv4
    // address it may reach, or for its own range as any other.
    let translated = match ip {
        IpAddr::V6(v6) if written_v4(v6).is_none() => crate::nat64::translated(v6),
        _ => Vec::new(),
    };
    link_types::reserved(ip)
        || translated
            .into_iter()
            .any(|v4| link_types::reserved(IpAddr::V4(v4)))
}

/// `ip` as the address it is on any network: an IPv6 one with an IPv4
/// address written inside it ([`written_v4`]) as that one. What this
/// network alone makes of it is [`reached`]'s.
pub fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => written_v4(v6).map_or(ip, IpAddr::V4),
        IpAddr::V4(_) => ip,
    }
}

/// Every address `ip` may reach: itself ([`canonical`]) first, then each
/// IPv4 one under a NAT64 prefix learned ([`crate::nat64`]). A check that
/// refuses, refuses `ip` for any of them; one that allows asks it of all.
pub fn reached(ip: IpAddr) -> Vec<IpAddr> {
    let own = canonical(ip);
    let translated = match own {
        IpAddr::V6(v6) => crate::nat64::translated(v6),
        IpAddr::V4(_) => Vec::new(),
    };
    std::iter::once(own)
        .chain(translated.into_iter().map(IpAddr::V4))
        .collect()
}

/// Whether `ip` is one of this machine's own addresses, whatever its
/// range: a server's public address on its network interface reaches its
/// own servers, written plainly or inside IPv6. Binding to an address
/// works only where it's this machine's; nothing is sent. One the system
/// can't be asked about, out of descriptors say, is taken as its own.
pub fn this_machine(ip: IpAddr) -> bool {
    let here = |ip| is_ours(std::net::UdpSocket::bind(SocketAddr::new(ip, 0)).map(drop));
    reached(ip).into_iter().any(here)
}

/// Whether an address is this machine's, by what binding to it came to:
/// not one, where the system says it isn't here (`EADDRNOTAVAIL`) or that
/// it has no addresses of its kind (`EAFNOSUPPORT`, no IPv6). Any other
/// failure says nothing of the address, so it's said, and taken as one.
fn is_ours(bound: std::io::Result<()>) -> bool {
    match bound {
        Ok(()) => true,
        Err(err)
            if matches!(
                err.raw_os_error(),
                Some(libc::EADDRNOTAVAIL | libc::EAFNOSUPPORT)
            ) =>
        {
            false
        }
        Err(err) => {
            link_format::aside_failed(
                "ask whether an address is this machine's, so it's taken as one",
                &err,
            );
            true
        }
    }
}

/// An error unless `pattern` names hosts: a name (`api.anthropic.com`),
/// `*.` and a name for every name under it, or an IP address.
pub fn check_host(pattern: &str) -> anyhow::Result<()> {
    if pattern.parse::<std::net::IpAddr>().is_ok() {
        return Ok(());
    }
    // Several written as one: each is an item of its own.
    anyhow::ensure!(
        !pattern.contains([',', ' ']),
        "{pattern:?} isn't one host: each host is an item of its own, its flag given once for each \
         (--internet.hosts a.com --internet.hosts b.com) or a list in the file (hosts = [\"a.com\", \"b.com\"])"
    );
    let name = pattern.strip_prefix("*.").unwrap_or(pattern);
    let plain = name.contains('.')
        && name.len() <= 253
        && name.split('.').all(|label| {
            !label.is_empty()
                && !label.starts_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        });
    anyhow::ensure!(
        plain,
        "{pattern:?} isn't a host: a name (example.com), *.example.com, or an IP address"
    );
    Ok(())
}

/// `text`, one host reached over HTTPS, as it's kept: a name in lower case,
/// and its port where that isn't HTTPS's own (`models.example:8443`). An
/// error for anything else: `*`, an IP address, a user or a path.
pub fn https_host(text: &str) -> anyhow::Result<String> {
    let (name, port) = match text.split_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (text, None),
    };
    check_host(name)?;
    anyhow::ensure!(
        !name.contains('*') && name.parse::<std::net::IpAddr>().is_err(),
        "{name} isn't one host's name"
    );
    let port = port
        .map(|port| {
            let plain = port.bytes().all(|b| b.is_ascii_digit());
            let read = port.parse::<u16>().ok().filter(|port| plain && *port != 0);
            read.ok_or_else(|| anyhow::anyhow!("{port:?} in {text:?} isn't a port: 1 to 65535"))
        })
        .transpose()?;
    let name = name.to_ascii_lowercase();
    Ok(match port {
        None | Some(HTTPS) => name,
        Some(port) => format!("{name}:{port}"),
    })
}

/// HTTPS's own port.
pub const HTTPS: u16 = 443;

/// The name and the port of `host`, as [`https_host`] keeps one.
pub fn name_and_port(host: &str) -> anyhow::Result<(&str, u16)> {
    match host.split_once(':') {
        None => Ok((host, HTTPS)),
        Some((name, port)) => {
            let port = port.parse();
            let port = port.map_err(|err| anyhow::anyhow!("{host:?}'s port: {err}"))?;
            Ok((name, port))
        }
    }
}

/// An error unless `entry` names machines of a network: `*`, an address,
/// a range (`192.168.1.0/24`, `fd00::/8`) or a name (`nas.local`).
pub fn check_lan(entry: &str) -> anyhow::Result<()> {
    if entry == "*" || entry.parse::<std::net::IpAddr>().is_ok() {
        return Ok(());
    }
    if let Some((ip, bits)) = entry.split_once('/') {
        let max = match ip.parse::<std::net::IpAddr>() {
            Ok(std::net::IpAddr::V4(_)) => 32,
            Ok(std::net::IpAddr::V6(_)) => 128,
            Err(_) => anyhow::bail!("{entry:?} isn't a range: an address, /, and its bits"),
        };
        let bits: u8 = bits
            .parse()
            .map_err(|_| anyhow::anyhow!("{entry:?} isn't a range: an address, /, and its bits"))?;
        anyhow::ensure!(bits <= max, "{entry:?} has more bits than its address");
        return Ok(());
    }
    let plain = entry.len() <= 253
        && entry.split('.').all(|label| {
            !label.is_empty()
                && !label.starts_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        });
    anyhow::ensure!(
        plain,
        "{entry:?} isn't a machine of a network: a name (nas.local), an address, a range \
         (192.168.1.0/24), or *"
    );
    Ok(())
}

/// An endpoint a proxy reaches raw: `host:port`, the host a name, the
/// names under one (`*.abc.mongodb.net`) or an IPv4 address, the port not
/// 0. Its host (lowercase, without a final dot) and port.
pub fn check_endpoint(text: &str) -> anyhow::Result<(String, u16)> {
    let parsed = text.rsplit_once(':').and_then(|(host, port)| {
        let port: u16 = port.parse().ok().filter(|p| *p != 0)?;
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        let ok = !host.contains(':') && check_host(&host).is_ok();
        ok.then_some((host, port))
    });
    parsed.ok_or_else(|| {
        anyhow::anyhow!(
            "{text:?} isn't an endpoint: host:port, such as github.com:22, db.example.com:5432 \
             or *.abc.mongodb.net:27017"
        )
    })
}

/// Whether `host:port` is one of `endpoints`, a `*.` one holding the
/// names under it (names compared without case or a final dot).
pub fn endpoint_named(host: &str, port: u16, endpoints: &[String]) -> bool {
    endpoints.iter().any(|e| {
        e.rsplit_once(':').is_some_and(|(h, p)| {
            p.parse() == Ok(port) && host_allowed(host, std::slice::from_ref(&h.to_string()))
        })
    })
}

/// Whether `host` is one `patterns` allow (names compared without case or
/// a final dot).
pub fn host_allowed(host: &str, patterns: &[String]) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    patterns.iter().any(|pattern| {
        let pattern = pattern.trim_end_matches('.').to_ascii_lowercase();
        match pattern.strip_prefix("*.") {
            Some(parent) => host
                .strip_suffix(parent)
                .is_some_and(|sub| sub.len() > 1 && sub.ends_with('.')),
            None => host == pattern,
        }
    })
}

/// Where a proxy's connections leave from.
#[derive(Clone, Debug, PartialEq)]
pub enum Upstream {
    /// This machine's own network.
    Direct,
    /// A SOCKS5 proxy on this machine's loopback.
    Socks5(SocketAddr),
    /// A SOCKS5 proxy on a Unix socket of this machine, one only its user
    /// reaches.
    Socks5Unix(PathBuf),
    /// An HTTP proxy, on this machine's loopback or your network, asked
    /// `CONNECT <name>:<port>`: it resolves each name itself, and refuses what this
    /// proxy would (private, loopback and metadata addresses), so no name
    /// a sandbox asks for is looked up on this machine. A machine whose
    /// traffic leaves only through a filtering proxy of its network.
    Http(SocketAddr),
    /// The same HTTP proxy on a Unix socket of this machine, one only its
    /// user reaches: an exit of one sandbox's own, which resolves and
    /// refuses as [`Upstream::Http`] does.
    HttpUnix(PathBuf),
}

impl Upstream {
    /// Whether it resolves each name itself, so no name a sandbox asks for
    /// is looked up on this machine: an HTTP proxy, at an address or on a
    /// socket. Any other is handed addresses resolved here.
    pub fn resolves_names(&self) -> bool {
        match self {
            Self::Http(_) | Self::HttpUnix(_) => true,
            Self::Direct | Self::Socks5(_) | Self::Socks5Unix(_) => false,
        }
    }

    /// It as [`Upstream::parse`] reads it.
    pub fn text(&self) -> String {
        match self {
            Self::Direct => "direct".into(),
            Self::Socks5(addr) => format!("socks5://{addr}"),
            Self::Socks5Unix(path) => format!("socks5://{}", path.display()),
            Self::Http(addr) => format!("http://{addr}"),
            Self::HttpUnix(path) => format!("http://{}", path.display()),
        }
    }

    /// `direct`, `socks5://127.0.0.1:<port>`, `socks5://<socket>` with
    /// the socket's absolute path (`socks5:///home/me/...`),
    /// `http://<address>:<port>`, or `http://<socket>` the same way.
    pub fn parse(text: &str) -> anyhow::Result<Self> {
        if text == "direct" {
            return Ok(Self::Direct);
        }
        if let Some(rest) = text.strip_prefix("http://")
            && rest.starts_with('/')
        {
            return Ok(Self::HttpUnix(socket_path(text, rest)?));
        }
        if let Some(rest) = text.strip_prefix("http://") {
            let addr: SocketAddr = rest
                .trim_end_matches('/')
                .parse()
                .within(format!("{text:?} isn't an address and port"))?;
            anyhow::ensure!(
                !addr.ip().is_unspecified() && !addr.ip().is_multicast() && addr.port() != 0,
                "{addr} isn't where an HTTP upstream is"
            );
            return Ok(Self::Http(addr));
        }
        let rest = text.strip_prefix("socks5://").with_context(|| {
            format!(
                "{text:?}: an upstream is direct, socks5://127.0.0.1:<port>, \
                 socks5://<a socket's absolute path>, http://<address>:<port> or \
                 http://<a socket's absolute path>"
            )
        })?;
        if rest.starts_with('/') {
            return Ok(Self::Socks5Unix(socket_path(text, rest)?));
        }
        let addr: SocketAddr = rest
            .parse()
            .within(format!("{text:?} isn't an address and port"))?;
        anyhow::ensure!(
            addr.ip().is_loopback(),
            "the SOCKS upstream must be on this machine's loopback, not {addr}"
        );
        Ok(Self::Socks5(addr))
    }
}

/// `rest`, the part of upstream `text` naming a socket, as its absolute
/// path: no `.` or `..` in it.
fn socket_path(text: &str, rest: &str) -> anyhow::Result<PathBuf> {
    let path = Path::new(rest);
    anyhow::ensure!(
        !rest.contains('\0')
            && path
                .components()
                .all(|c| matches!(c, Component::RootDir | Component::Normal(_))),
        "{text:?} isn't a socket's absolute path"
    );
    Ok(path.to_path_buf())
}

/// Where this machine's own network leaves from, which is the proxy its
/// owner set (`HTTPS_PROXY`, as `proxy` reads it) on a machine that
/// reaches the internet only through one: [`Upstream::Http`], handed each
/// name to resolve itself, as a machine with no DNS of its own needs.
/// [`Upstream::Direct`] where none is set, or where it isn't one a
/// proxy can use: `http://<address or name>:<port>` with no login, whose
/// name resolves here, is. A login in its address is never carried on a
/// command line, so a proxy that wants one isn't used.
pub fn owner_upstream(proxy: Option<&str>) -> Upstream {
    use std::net::ToSocketAddrs;
    let Some(proxy) = proxy.map(str::trim).filter(|p| !p.is_empty()) else {
        return Upstream::Direct;
    };
    let rest = match proxy.strip_prefix("http://") {
        Some(rest) => rest,
        None if proxy.contains("://") => return Upstream::Direct,
        None => proxy,
    };
    let rest = rest.trim_end_matches('/');
    if rest.contains(['@', '/']) {
        return Upstream::Direct;
    }
    let found = rest
        .parse::<SocketAddr>()
        .ok()
        .or_else(|| rest.to_socket_addrs().ok()?.next());
    match found {
        Some(addr) if Upstream::parse(&format!("http://{addr}")).is_ok() => Upstream::Http(addr),
        _ => Upstream::Direct,
    }
}

/// `upstream`, as a command line says it, but where it says `direct` on
/// a machine whose owner set a proxy, that proxy
/// ([`crate::owner_network::OwnerNetwork::upstream`]): `direct` is this
/// machine's own network, and that network's way out is the proxy.
pub fn owner_if_direct(upstream: &str) -> String {
    match upstream {
        "direct" => crate::owner_network::OwnerNetwork::here().upstream().text(),
        upstream => upstream.to_string(),
    }
}

/// Whether `no_proxy` (the `NO_PROXY` variable's words) says `host` is
/// reached without the proxy: `*`, a name, or a name's domain
/// (`example.com`, `.example.com` and `*.example.com` each cover the
/// name and every name under it), or an address or a network
/// (`10.0.0.0/8`) that `host` is.
pub fn proxy_bypassed(host: &str, no_proxy: &str) -> bool {
    let host = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let ip = host.parse::<IpAddr>().ok();
    no_proxy
        .split([',', ' '])
        .map(|e| e.trim().trim_end_matches('.').to_ascii_lowercase())
        .filter(|e| !e.is_empty())
        .any(|entry| {
            if entry == "*" {
                return true;
            }
            if let Some((net, bits)) = entry.split_once('/') {
                return match (ip, net.parse::<IpAddr>(), bits.parse::<u32>()) {
                    (Some(IpAddr::V4(ip)), Ok(IpAddr::V4(net)), Ok(bits)) if bits <= 32 => {
                        let mask = u32::MAX.checked_shl(32 - bits).unwrap_or(0);
                        u32::from(ip) & mask == u32::from(net) & mask
                    }
                    (Some(IpAddr::V6(ip)), Ok(IpAddr::V6(net)), Ok(bits)) if bits <= 128 => {
                        let mask = u128::MAX.checked_shl(128 - bits).unwrap_or(0);
                        u128::from(ip) & mask == u128::from(net) & mask
                    }
                    _ => false,
                };
            }
            let domain = entry.trim_start_matches("*.").trim_start_matches('.');
            host == domain || (ip.is_none() && host.ends_with(&format!(".{domain}")))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This machine's address written inside IPv6 (mapped, compatible,
    /// NAT64, 6to4) is this machine's as written plainly.
    /// Retired, tunnelled and documentation ranges are never reached;
    /// public addresses beside them are.
    #[test]
    fn an_https_host_keeps_only_a_port_of_its_own() {
        for (given, kept, reached) in [
            ("Models.Example", "models.example", ("models.example", 443)),
            (
                "models.example:443",
                "models.example",
                ("models.example", 443),
            ),
            (
                "Models.Example:8443",
                "models.example:8443",
                ("models.example", 8443),
            ),
            (
                "models.example:08443",
                "models.example:8443",
                ("models.example", 8443),
            ),
        ] {
            assert_eq!(https_host(given).unwrap(), kept);
            assert_eq!(name_and_port(kept).unwrap(), reached);
        }
        for bad in [
            "models.example:",
            "models.example:0",
            "models.example:+1",
            "models.example:65536",
            "models.example:1:2",
            "192.0.2.1:8443",
            "[::1]:8443",
            "*.example:8443",
            "localhost:8443",
            "me@models.example:8443",
            "models.example:8443/v1",
        ] {
            assert!(https_host(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn retired_tunnelled_and_documentation_ranges_are_forbidden() {
        for refused in [
            "fec0::1",
            "feff::1",
            "2001::1",
            "2001:0:4136:e378:8000:63bf:3fff:fdd2",
            "2001:db8::1",
            "3fff::1",
            "3fff:fff::1",
            "192.0.2.1",
            "198.51.100.1",
            "203.0.113.1",
            // Translated (SIIT), ISATAP under any prefix, 6to4's relays,
            // discard-only, benchmarking and segment routing.
            "::ffff:0:127.0.0.1",
            "::ffff:0:a9fe:a9fe",
            "2606:4700::5efe:a00:1",
            "2606:4700::200:5efe:808:808",
            "192.88.99.1",
            "100::1",
            "2001:2::1",
            "5f00::1",
        ] {
            assert!(forbidden(refused.parse().unwrap()), "{refused}");
        }
        for allowed in [
            "2001:4860::8888",
            "2001:1::1",
            "4000::1",
            "203.0.114.1",
            "198.51.101.1",
            "::ffff:0:808:808",
            "2606:4700:0:5efe::1",
            "192.88.98.1",
            "100:0:1::1",
            "2001:2:1::1",
            "5f01::1",
        ] {
            assert!(!forbidden(allowed.parse().unwrap()), "{allowed}");
        }
    }

    /// Only the system's word that an address isn't here, or that it has no
    /// such addresses, makes it another machine's: a bind that failed for
    /// want of a descriptor or a permission told nothing of the address.
    #[test]
    fn an_address_that_cant_be_asked_about_is_this_machines() {
        let failed = |code| is_ours(Err(std::io::Error::from_raw_os_error(code)));
        for elsewhere in [libc::EADDRNOTAVAIL, libc::EAFNOSUPPORT] {
            assert!(!failed(elsewhere), "error {elsewhere}");
        }
        for untold in [libc::EMFILE, libc::ENFILE, libc::ENOBUFS, libc::EPERM] {
            assert!(failed(untold), "error {untold}");
        }
    }

    #[test]
    fn this_machine_is_judged_through_ipv6s_forms() {
        for v6 in ["::ffff:127.0.0.1", "64:ff9b::7f00:1", "2002:7f00:1::"] {
            let ip: IpAddr = v6.parse().unwrap();
            assert!(this_machine(ip), "{v6}");
        }
    }

    #[test]
    fn hosts_match_exactly_or_below_a_wildcard() {
        let list = ["api.anthropic.com".to_string(), "*.example.org".into()];
        assert!(host_allowed("api.anthropic.com", &list));
        assert!(host_allowed("API.Anthropic.com.", &list));
        assert!(host_allowed("api.example.org", &list));
        assert!(host_allowed("a.b.example.org", &list));
        assert!(!host_allowed("example.org", &list));
        assert!(!host_allowed("evilexample.org", &list));
        assert!(!host_allowed("anthropic.com", &list));
        assert!(!host_allowed("api.anthropic.com.evil.net", &list));
        for good in ["example.com", "*.example.com", "1.1.1.1", "2606:4700::1111"] {
            check_host(good).unwrap();
        }
        for bad in [
            "",
            "*",
            "*.com.",
            "localhost",
            "a..b",
            "-a.com",
            "a b.com",
            "*x.com",
            "a/b.com",
        ] {
            assert!(check_host(bad).is_err(), "{bad:?}");
        }
        // Several written as one are said to be several, each its own item.
        let said = format!("{:#}", check_host("a.com,b.com").unwrap_err());
        assert!(said.contains("each host is an item of its own"), "{said}");
    }

    #[test]
    fn endpoints_are_a_host_and_a_port() {
        assert_eq!(
            check_endpoint("GitHub.com.:22").unwrap(),
            ("github.com".into(), 22)
        );
        assert_eq!(
            check_endpoint("10.0.0.5:5432").unwrap(),
            ("10.0.0.5".into(), 5432)
        );
        for bad in [
            "github.com",
            "github.com:0",
            "github.com:99999",
            "*.com:22",
            "*:22",
            ":22",
            "a b.com:22",
            "localhost:22",
            "2606:4700::1111:22",
        ] {
            assert!(check_endpoint(bad).is_err(), "{bad:?}");
        }
        let named = ["github.com:22".to_string(), "db.example.com:5432".into()];
        assert!(endpoint_named("GITHUB.com.", 22, &named));
        assert!(!endpoint_named("github.com", 443, &named));
        assert!(!endpoint_named("gitlab.com", 22, &named));
        // The names under one, never the one itself or another port.
        assert_eq!(
            check_endpoint("*.ABC.mongodb.net:27017").unwrap(),
            ("*.abc.mongodb.net".into(), 27017)
        );
        let wild = ["*.abc.mongodb.net:27017".to_string()];
        assert!(endpoint_named("shard-00.abc.mongodb.net", 27017, &wild));
        assert!(!endpoint_named("abc.mongodb.net", 27017, &wild));
        assert!(!endpoint_named("x.other.mongodb.net", 27017, &wild));
        assert!(!endpoint_named("shard-00.abc.mongodb.net", 27018, &wild));
    }

    #[test]
    fn upstreams_are_direct_or_on_loopback() {
        assert_eq!(Upstream::parse("direct").unwrap(), Upstream::Direct);
        assert_eq!(
            Upstream::parse("socks5://127.0.0.1:1080").unwrap(),
            Upstream::Socks5("127.0.0.1:1080".parse().unwrap())
        );
        assert_eq!(
            Upstream::parse("socks5:///run/user/1000/lnk/upstream.sock").unwrap(),
            Upstream::Socks5Unix("/run/user/1000/lnk/upstream.sock".into())
        );
        assert!(Upstream::parse("socks5://10.0.0.1:1080").is_err());
        assert!(Upstream::parse("socks5:///home/me/../other/upstream.sock").is_err());
        let http = Upstream::parse("http:///run/upstream/slot-0.sock").unwrap();
        assert_eq!(http, Upstream::HttpUnix("/run/upstream/slot-0.sock".into()));
        assert_eq!(Upstream::parse(&http.text()).unwrap(), http);
        assert!(Upstream::parse("http:///run/upstream/../egress.sock").is_err());
        assert!(Upstream::parse("socks5://upstream.sock").is_err());
        assert!(Upstream::parse("http://x").is_err());
        assert_eq!(
            Upstream::parse("http://127.0.0.1:3128").unwrap(),
            Upstream::Http("127.0.0.1:3128".parse().unwrap())
        );
        assert_eq!(
            Upstream::parse("http://10.0.0.1:3128").unwrap(),
            Upstream::Http("10.0.0.1:3128".parse().unwrap())
        );
        assert!(Upstream::parse("http://0.0.0.0:3128").is_err());
        assert!(Upstream::parse("https://127.0.0.1:3128").is_err());
    }

    /// The owner's proxy is where a machine with none of its own DNS
    /// leaves from: an address or a name with a port, never a login or
    /// another scheme.
    #[test]
    fn the_owners_proxy_is_the_upstream_where_it_can_be() {
        let at = |text| Upstream::Http(text);
        assert_eq!(owner_upstream(None), Upstream::Direct);
        assert_eq!(owner_upstream(Some("")), Upstream::Direct);
        assert_eq!(
            owner_upstream(Some("http://127.0.0.1:3128")),
            at("127.0.0.1:3128".parse().unwrap())
        );
        assert_eq!(
            owner_upstream(Some("http://10.1.2.3:8080/")),
            at("10.1.2.3:8080".parse().unwrap())
        );
        assert_eq!(
            owner_upstream(Some("127.0.0.1:3128")),
            at("127.0.0.1:3128".parse().unwrap())
        );
        for unusable in [
            "http://me:pass@127.0.0.1:3128",
            "https://127.0.0.1:3128",
            "socks5://127.0.0.1:1080",
            "http://127.0.0.1",
        ] {
            assert_eq!(
                owner_upstream(Some(unusable)),
                Upstream::Direct,
                "{unusable}"
            );
        }
    }

    /// `NO_PROXY` as curl reads it: a name covers its domain, a network
    /// its addresses, `*` everything, and nothing else.
    #[test]
    fn no_proxy_words_cover_names_domains_and_networks() {
        let list = "localhost, .corp.example,intranet.test 10.0.0.0/8,::1";
        for bypassed in [
            "localhost",
            "corp.example",
            "wiki.corp.example",
            "INTRANET.test.",
            "10.20.30.40",
            "[::1]",
        ] {
            assert!(proxy_bypassed(bypassed, list), "{bypassed}");
        }
        for proxied in [
            "www.sec.gov",
            "notcorp.example",
            "11.0.0.1",
            "intranet.test.evil.com",
            "1.2.3.4",
        ] {
            assert!(!proxy_bypassed(proxied, list), "{proxied}");
        }
        assert!(proxy_bypassed("www.sec.gov", "*"));
        assert!(!proxy_bypassed("www.sec.gov", ""));
    }
}
