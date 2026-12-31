//! Whose program listens at a port of this machine: a runtime found at
//! its usual port is sent what a person's agents ask it, so it's used only
//! when it's theirs, root's, or its own service's.

use anyhow::Context as _;

/// The accounts a runtime's own installer makes for its service, which
/// only root adds: Ollama's on Linux runs as this one.
const SERVICE_ACCOUNTS: &[&str] = &["ollama"];

/// Whether every program listening at `port` is this user's, root's or a
/// runtime's own service, as Linux says; false when none it knows of
/// listens there. Always on another OS, which says so of no other user's
/// program.
pub(crate) fn ours(port: u16) -> anyhow::Result<bool> {
    if !cfg!(target_os = "linux") {
        return Ok(true);
    }
    use std::os::unix::fs::MetadataExt as _;
    let me = std::fs::metadata("/proc/self")
        .context("reading whose this process is")?
        .uid();
    let mut listening = Vec::new();
    for table in ["/proc/net/tcp", "/proc/net/tcp6"] {
        match std::fs::read_to_string(table) {
            Ok(table) => listening.extend(listeners(&table, port)),
            // A machine with IPv6 off has no table of it.
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err).with_context(|| format!("reading {table}")),
        }
    }
    if listening.is_empty() || listening.iter().all(|uid| [0, me].contains(uid)) {
        return Ok(!listening.is_empty());
    }
    let accounts = std::fs::read_to_string("/etc/passwd").context("reading /etc/passwd")?;
    let services = services(&accounts);
    Ok(listening
        .iter()
        .all(|uid| [0, me].contains(uid) || services.contains(uid)))
}

/// The users whose sockets listen at `port`, as `table`, a
/// `/proc/net/tcp`, lists them.
fn listeners(table: &str, port: u16) -> Vec<u32> {
    // Each socket's local address, state (`0A`: listening) and user.
    let rows = table.lines().skip(1).filter_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let (_, at) = fields.get(1)?.rsplit_once(':')?;
        let here = u16::from_str_radix(at, 16).ok()? == port;
        (here && fields.get(3) == Some(&"0A")).then(|| fields.get(7)?.parse().ok())?
    });
    rows.collect()
}

/// The users of [`SERVICE_ACCOUNTS`] in `accounts`, an `/etc/passwd`.
fn services(accounts: &str) -> Vec<u32> {
    let rows = accounts.lines().filter_map(|line| {
        let mut fields = line.split(':');
        let named = SERVICE_ACCOUNTS.contains(&fields.next()?);
        named.then(|| fields.nth(1)?.parse().ok())?
    });
    rows.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &str = "\
  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 0100007F:2CAA 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1001        0 100 1
   1: 0100007F:2CAA 0100007F:D431 01 00000000:00000000 00:00000000 00000000  1002        0 101 1
   2: 00000000:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000   998        0 102 1
";

    /// The listening sockets of a port are read with their users, and not
    /// a connection to it.
    #[test]
    fn a_ports_listeners_are_read_with_their_users() {
        assert_eq!(listeners(TABLE, 11434), [1001]);
        assert_eq!(listeners(TABLE, 8080), [998]);
        assert!(listeners(TABLE, 8000).is_empty());
        let accounts = "root:x:0:0::/root:/bin/sh\nollama:x:998:998::/usr/share/ollama:/bin/false\nolla:x:7:7::/:/bin/sh\n";
        assert_eq!(services(accounts), [998]);
    }

    /// A listener of this user's is theirs, and a port nothing listens on
    /// is no one's.
    #[test]
    fn this_users_listener_is_theirs() {
        let held = link_test_kit::net::Held::loopback();
        let port = held.address().port();
        let listener = held.listener();
        assert!(ours(port).unwrap());
        drop(listener);
        if cfg!(target_os = "linux") {
            assert!(!ours(port).unwrap());
        }
    }
}
