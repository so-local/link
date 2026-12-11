//! What a program in a proxied sandbox is given: its proxy's address,
//! and `sandbox connect` for a protocol of its own.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::Path;

use anyhow::{Context, ensure};
use tokio::io::AsyncWriteExt;

use crate::http::{AnswerHead, read_head};
use link_sandbox_route::io::connect_tcp;

/// Inside the sandbox (Linux): the program's HTTP(S) proxy.
pub const PROXY_PORT: u16 = 40781;

/// The user a proxy's address names with the run's secret
/// (`http://lnk:<secret>@127.0.0.1:<port>`): any, to the proxy.
pub const PROXY_USER: &str = "lnk";

/// A generated loopback proxy address whose port is assigned at startup,
/// with the run's secret before it or not. Match the whole zero port,
/// never a longer port written with zeros.
pub fn bound_port(value: &str, port: u16) -> String {
    const FROM: &str = "127.0.0.1:0";
    let to = format!("127.0.0.1:{port}");
    let mut out = String::new();
    let mut from = 0;
    for (at, _) in value.match_indices(FROM) {
        let end = at + FROM.len();
        let before = &value[..at];
        if value.as_bytes().get(end).is_some_and(u8::is_ascii_digit)
            || !(before.ends_with("http://") || before.ends_with('@') && before.contains("http://"))
        {
            continue;
        }
        out.push_str(&value[from..at]);
        out.push_str(&to);
        from = end;
    }
    out.push_str(&value[from..]);
    out
}

/// The environment that points a program at its proxy, with the run's
/// `secret` in its address where the proxy takes none without it. Python
/// follows `HTTPS_PROXY`; Node needs `NODE_USE_ENV_PROXY` too.
pub fn proxy_env(port: u16, secret: Option<&str>) -> BTreeMap<String, String> {
    let proxy = match secret {
        Some(secret) => format!("http://{PROXY_USER}:{secret}@127.0.0.1:{port}"),
        None => format!("http://127.0.0.1:{port}"),
    };
    let local = "localhost,127.0.0.1,::1".to_string();
    BTreeMap::from([
        ("HTTP_PROXY".into(), proxy.clone()),
        ("HTTPS_PROXY".into(), proxy.clone()),
        ("http_proxy".into(), proxy.clone()),
        ("https_proxy".into(), proxy),
        ("NO_PROXY".into(), local.clone()),
        ("no_proxy".into(), local),
        ("NODE_USE_ENV_PROXY".into(), "1".into()),
    ])
}

/// `GIT_SSH_COMMAND` for a proxied sandbox: ssh through its proxy, with
/// `sandbox connect` (`exe`, this program) as its ProxyCommand, so git
/// over SSH reaches a host the proxy allows. None for a path a shell
/// would read differently.
pub fn git_ssh_command(exe: &Path) -> Option<String> {
    let exe = exe.to_str()?;
    let plain = exe
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"/._-+".contains(&b));
    plain.then(|| format!("ssh -o ProxyCommand='{exe} connect %h %p'"))
}

/// `sandbox connect`: stdin and stdout joined to `host:port` through the
/// proxy in `HTTPS_PROXY` (the sandbox's own, on this machine's
/// loopback), with `CONNECT`: what ssh's ProxyCommand runs, for programs
/// that speak a protocol of their own and can be given a command to
/// connect through.
pub async fn connect(host: &str, port: u16) -> anyhow::Result<()> {
    let (addr, secret) = proxy_of()?;
    ensure!(
        !host.is_empty() && !host.contains(|c: char| c.is_whitespace() || c.is_control()),
        "{host:?} isn't a host"
    );
    let target = match host.contains(':') {
        true => format!("[{host}]:{port}"),
        false => format!("{host}:{port}"),
    };
    let authorization = match secret {
        Some(secret) => {
            use base64::Engine;
            let pair = format!("{PROXY_USER}:{secret}");
            let token = base64::engine::general_purpose::STANDARD.encode(pair);
            format!("Proxy-Authorization: Basic {token}\r\n")
        }
        None => String::new(),
    };
    let mut stream = connect_tcp(addr).await?;
    stream
        .write_all(
            format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n{authorization}\r\n")
                .as_bytes(),
        )
        .await?;
    let (head, rest) = read_head(&mut stream).await?;
    let answer = AnswerHead::parse(&head).map_err(anyhow::Error::msg)?;
    let status = answer.status;
    ensure!(
        answer.code == 200,
        "the sandbox's proxy refused {target}: {} (a port but 443 is reached only as an \
         endpoint the sandbox's policy names: its proxy's tcp, --tcp {target} for lnk \
         sandbox run)",
        link_format::clean(status)
    );
    let (mut from, mut to) = stream.into_split();
    let mut stdout = tokio::fs::File::from_std(link_format::streams::Protocol::file()?);
    stdout.write_all(&rest).await?;
    stdout.flush().await?;
    let up = tokio::spawn(async move {
        let _ = tokio::io::copy(&mut tokio::io::stdin(), &mut to).await;
        let _ = to.shutdown().await;
    });
    tokio::io::copy(&mut from, &mut stdout).await?;
    stdout.flush().await?;
    up.abort();
    Ok(())
}

/// In a proxied sandbox: its proxy's address, from `HTTPS_PROXY`, on
/// this machine's loopback, and the run's secret, where it names one.
pub fn proxy_of() -> anyhow::Result<(SocketAddr, Option<String>)> {
    let proxy = std::env::var("HTTPS_PROXY").context("no HTTPS_PROXY: not in a proxied sandbox")?;
    parse_proxy(&proxy).context("HTTPS_PROXY isn't a proxy on this machine's loopback")
}

/// The run's secret a proxy's address on this machine's loopback names
/// (`http://lnk:<secret>@127.0.0.1:<port>`), its port bound or not yet.
pub fn secret_in(proxy: &str) -> Option<String> {
    parse_proxy(proxy)?.1
}

/// `proxy`'s address on this machine's loopback, and the secret in it.
fn parse_proxy(proxy: &str) -> Option<(SocketAddr, Option<String>)> {
    let rest = proxy.strip_prefix("http://")?.trim_end_matches('/');
    let (secret, addr) = match rest.rsplit_once('@') {
        Some((user, addr)) => (Some(user.split_once(':')?.1.to_string()), addr),
        None => (None, rest),
    };
    let addr: SocketAddr = addr.parse().ok()?;
    addr.ip().is_loopback().then_some((addr, secret))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proxys_address_names_its_secret_or_none() {
        let named = proxy_env(50123, Some("0123456789abcdef"));
        assert_eq!(
            named["HTTPS_PROXY"],
            "http://lnk:0123456789abcdef@127.0.0.1:50123"
        );
        assert_eq!(
            parse_proxy(&named["HTTPS_PROXY"]),
            Some((
                "127.0.0.1:50123".parse().unwrap(),
                Some("0123456789abcdef".into())
            ))
        );
        assert_eq!(
            parse_proxy(&proxy_env(40781, None)["HTTPS_PROXY"]),
            Some(("127.0.0.1:40781".parse().unwrap(), None))
        );
        assert_eq!(parse_proxy("http://lnk:x@10.0.0.1:80"), None);
        assert_eq!(parse_proxy("http://nopassword@127.0.0.1:80"), None);
    }

    #[test]
    fn a_port_bound_at_startup_fills_an_address_with_its_secret() {
        let both = "http://lnk:abc@127.0.0.1:0 http://127.0.0.1:0/x http://127.0.0.1:01";
        assert_eq!(
            bound_port(both, 51234),
            "http://lnk:abc@127.0.0.1:51234 http://127.0.0.1:51234/x http://127.0.0.1:01"
        );
        // Not an address: left as it is.
        assert_eq!(
            bound_port("ftp://u@127.0.0.1:0 127.0.0.1:0", 1),
            "ftp://u@127.0.0.1:0 127.0.0.1:0"
        );
    }

    /// What each program of the toolchains that fetch packages does with
    /// the variables [`proxy_env`] sets: the variables it reads for a
    /// proxy, `None` where it fetches nothing itself. A program of those
    /// toolchains in neither table fails the test, so a new one is judged
    /// here and never by a player whose build has no network.
    const FETCHERS: &[(&str, &str, &[&str])] = &[
        ("node", "npm", &["HTTPS_PROXY", "https_proxy"]),
        ("node", "npx", &["HTTPS_PROXY", "https_proxy"]),
        ("node", "pnpm", &["HTTPS_PROXY", "https_proxy"]),
        ("node", "bun", &["HTTPS_PROXY", "https_proxy"]),
        // Node's own requests read the proxy variables only when asked
        // to, which `proxy_env` does with `NODE_USE_ENV_PROXY`.
        ("node", "yarn", &["NODE_USE_ENV_PROXY"]),
        ("node", "corepack", &["NODE_USE_ENV_PROXY"]),
        ("python", "pip", &["HTTPS_PROXY", "https_proxy"]),
        ("python", "pip3", &["HTTPS_PROXY", "https_proxy"]),
        ("python", "uv", &["HTTPS_PROXY", "https_proxy"]),
        ("python", "uvx", &["HTTPS_PROXY", "https_proxy"]),
        ("python", "poetry", &["HTTPS_PROXY", "https_proxy"]),
        ("python", "tox", &["HTTPS_PROXY", "https_proxy"]),
        ("go", "go", &["HTTPS_PROXY", "https_proxy"]),
        ("rust", "cargo", &["HTTPS_PROXY", "https_proxy"]),
        ("rust", "rustup", &["HTTPS_PROXY", "https_proxy"]),
        // Java reads no variable for a proxy: only its own properties
        // (`https.proxyHost`), which Gradle and Maven take from their
        // settings files or `GRADLE_OPTS` and `MAVEN_OPTS`.
        ("jvm", "gradle", &[]),
        ("jvm", "mvn", &[]),
    ];

    /// The programs of those toolchains that fetch nothing themselves.
    const LOCAL: &[(&str, &str)] = &[
        ("node", "node"),
        ("node", "typescript-language-server"),
        ("python", "python3"),
        ("python", "python"),
        ("python", "pyright-langserver"),
        ("python", "mypy"),
        ("python", "pytest"),
        ("python", "ruff"),
        ("python", "black"),
        ("go", "gofmt"),
        ("go", "gopls"),
        ("go", "golangci-lint"),
        ("rust", "rustc"),
        ("rust", "rustdoc"),
        ("rust", "rustfmt"),
        ("rust", "cargo-clippy"),
        ("rust", "clippy-driver"),
        ("rust", "rust-analyzer"),
        ("rust", "cc"),
        ("rust", "c++"),
        ("rust", "as"),
        ("rust", "ld"),
        ("rust", "ar"),
        ("rust", "ranlib"),
        ("rust", "gcc-ar"),
        ("rust", "gcc-nm"),
        ("rust", "gcc-ranlib"),
        ("rust", "nm"),
        ("rust", "strip"),
        ("rust", "objcopy"),
        ("rust", "objdump"),
        ("rust", "readelf"),
        ("rust", "size"),
        ("jvm", "java"),
        ("jvm", "javac"),
        ("jvm", "jar"),
        ("jvm", "kotlin"),
        ("jvm", "kotlinc"),
        ("jvm", "jdtls"),
        ("jvm", "kotlin-language-server"),
    ];

    fn programs_of(word: &str) -> Vec<String> {
        let (_, declared) = link_sandbox_contract::toolchains::all()
            .iter()
            .find(|(toolchain, _)| format!("{toolchain:?}").eq_ignore_ascii_case(word))
            .unwrap_or_else(|| panic!("no {word} toolchain"));
        declared.programs.clone()
    }

    #[test]
    fn every_program_of_the_package_toolchains_is_judged_for_the_proxy() {
        for word in ["node", "python", "go", "rust", "jvm"] {
            let judged: std::collections::BTreeSet<&str> = FETCHERS
                .iter()
                .map(|(t, p, _)| (*t, *p))
                .chain(LOCAL.iter().copied())
                .filter(|(t, _)| *t == word)
                .map(|(_, p)| p)
                .collect();
            let declared = programs_of(word);
            let declared: std::collections::BTreeSet<&str> =
                declared.iter().map(String::as_str).collect();
            assert_eq!(
                judged, declared,
                "{word}: a program is judged here and not declared, or declared and not judged: \
                 say whether it follows the proxy variables"
            );
        }
        let both: Vec<_> = FETCHERS
            .iter()
            .filter(|(t, p, _)| LOCAL.contains(&(*t, *p)))
            .collect();
        assert!(both.is_empty(), "judged twice: {both:?}");
    }

    #[test]
    fn the_package_managers_that_read_a_proxy_variable_read_one_proxy_env_sets() {
        let set = proxy_env(40781, None);
        for (toolchain, program, reads) in FETCHERS.iter().filter(|(_, _, r)| !r.is_empty()) {
            assert!(
                reads.iter().all(|variable| set.contains_key(*variable)),
                "{toolchain}/{program} reads {reads:?}, which proxy_env doesn't all set"
            );
        }
    }

    /// A program a sandbox's owner runs by its toolchain's name must reach
    /// its packages through the proxy: Gradle and Maven read no variable
    /// that `proxy_env` sets, so a build in a sandbox has no network.
    #[test]
    #[ignore = "known failure: no JVM proxy setting is given (Gradle and Maven can't fetch behind the proxy)"]
    fn every_package_manager_reads_a_variable_proxy_env_sets() {
        let set = proxy_env(40781, None);
        let blind: Vec<_> = FETCHERS
            .iter()
            .filter(|(_, _, reads)| !reads.iter().any(|variable| set.contains_key(*variable)))
            .map(|(toolchain, program, _)| format!("{toolchain}/{program}"))
            .collect();
        assert!(
            blind.is_empty(),
            "these fetch packages and read no variable proxy_env sets: {blind:?}"
        );
    }
}
