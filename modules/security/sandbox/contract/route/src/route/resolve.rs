//! Names to addresses, as the proxy finds them: kept a while, each
//! asked once at a time.

use std::net::{IpAddr, SocketAddr};

use anyhow::Context;
use link_sandbox_contract::nat64;

/// How long a name's addresses are kept, and how many names.
const RESOLVED_FOR: std::time::Duration = std::time::Duration::from_secs(30);

const MAX_RESOLVED: usize = 256;

/// Names resolved lately, and when: what [`resolve`] found, before any
/// filter, which [`dial`] still applies each time.
type Resolved = std::collections::HashMap<String, (std::time::Instant, Vec<IpAddr>)>;

static RESOLVED: std::sync::Mutex<Option<Resolved>> = std::sync::Mutex::new(None);

/// `host`'s addresses, from the system's resolver, kept [`RESOLVED_FOR`]:
/// a package manager's hundreds of connections to a few hosts ask once.
pub async fn resolve(host: &str, port: u16) -> anyhow::Result<Vec<SocketAddr>> {
    resolve_held(host, port, None).await
}

/// How long a name that has no address is kept as such: a program that
/// asks again at once, as resolvers retry, asks no one.
const FAILED_FOR: std::time::Duration = std::time::Duration::from_secs(5);

/// Whether a lookup kept since `when` still holds: `ips` none, it failed.
fn fresh(when: std::time::Instant, ips: &[IpAddr], now: std::time::Instant) -> bool {
    let kept = match ips.is_empty() {
        true => FAILED_FOR,
        false => RESOLVED_FOR,
    };
    now.duration_since(when) < kept
}

/// What's kept of `name` (lowercase), on `port`: its addresses, or that
/// it has none; none when nothing is.
fn kept(name: &str, port: u16) -> Option<anyhow::Result<Vec<SocketAddr>>> {
    let now = std::time::Instant::now();
    let resolved = RESOLVED.lock().ok()?;
    let (when, ips) = resolved.as_ref()?.get(name)?;
    if !fresh(*when, ips, now) {
        return None;
    }
    Some(match ips.is_empty() {
        true => Err(anyhow::anyhow!(
            "resolving {name}: no address (asked lately)"
        )),
        false => Ok(ips.iter().map(|ip| SocketAddr::new(*ip, port)).collect()),
    })
}

/// The names being looked up now, each with the lock its lookup holds: a
/// second asker (an AAAA beside an A, connections at once to one host)
/// waits for the first's answer, rather than asking again.
type LookingUp = std::collections::HashMap<String, std::sync::Arc<tokio::sync::Mutex<()>>>;

static LOOKING_UP: std::sync::Mutex<Option<LookingUp>> = std::sync::Mutex::new(None);

/// Takes `name` out of [`LOOKING_UP`] when dropped, if its lock is still
/// `lock`: once its lookup is done, or given up.
struct Looked<'a>(&'a str, std::sync::Arc<tokio::sync::Mutex<()>>);

impl Drop for Looked<'_> {
    fn drop(&mut self) {
        if let Ok(mut looking) = LOOKING_UP.lock()
            && let Some(looking) = looking.as_mut()
            && looking
                .get(self.0)
                .is_some_and(|lock| std::sync::Arc::ptr_eq(lock, &self.1))
        {
            looking.remove(self.0);
        }
    }
}

/// The same, the lookup (if the answer isn't kept), and what's learned
/// after it, holding `permit` for as long as its thread runs, even past a
/// caller that stopped waiting: the sandbox's DNS ([`crate::dns`]) bounds its threads by it. A name
/// already being looked up waits for that answer; one with no address is
/// kept as such [`FAILED_FOR`]. Every way out judges what this returns, so
/// this network's own NAT64 prefix is learned first where an address may
/// be under one ([`link_sandbox_contract::nat64`]).
pub async fn resolve_held(
    host: &str,
    port: u16,
    permit: Option<tokio::sync::SemaphorePermit<'static>>,
) -> anyhow::Result<Vec<SocketAddr>> {
    judged_after(host, port, permit, || nat64::learn(nat64_addresses)).await
}

/// [`resolve_held`], with `learn` learning this network's prefix, on a
/// thread that holds the permit as the lookup's did.
async fn judged_after(
    host: &str,
    port: u16,
    mut permit: Option<tokio::sync::SemaphorePermit<'static>>,
    learn: impl FnOnce() + Send + 'static,
) -> anyhow::Result<Vec<SocketAddr>> {
    let found = looked_up(host, port, &mut permit).await?;
    if found.iter().any(|addr| nat64::may_be(addr.ip())) {
        let learning = move || {
            let _held = permit;
            learn()
        };
        tokio::task::spawn_blocking(learning)
            .await
            .context("learning how this network translates IPv4")?;
    }
    Ok(found)
}

/// The NAT64 name's addresses, as [`TEST_RESOLVE`] gives them or the
/// system's resolver does.
fn nat64_addresses() -> std::io::Result<Vec<IpAddr>> {
    faked(nat64::NAME).map_or_else(nat64::ask, Ok)
}

/// [`resolve_held`]'s addresses, not to be judged yet. `permit` is taken
/// while a lookup's thread runs, and given back after.
async fn looked_up(
    host: &str,
    port: u16,
    permit: &mut Option<tokio::sync::SemaphorePermit<'static>>,
) -> anyhow::Result<Vec<SocketAddr>> {
    let name = host.to_ascii_lowercase();
    if let Some(ips) = faked(&name) {
        return Ok(ips
            .into_iter()
            .map(|ip| SocketAddr::new(ip, port))
            .collect());
    }
    if let Some(kept) = kept(&name, port) {
        return kept;
    }
    let lock = match LOOKING_UP.lock() {
        Ok(mut looking) => looking
            .get_or_insert_default()
            .entry(name.clone())
            .or_default()
            .clone(),
        Err(_) => Default::default(),
    };
    let _looked = Looked(&name, lock.clone());
    let _turn = lock.lock().await;
    // Another's lookup, done while this one waited.
    if let Some(kept) = kept(&name, port) {
        return kept;
    }
    let found: anyhow::Result<Vec<SocketAddr>> = match permit.take() {
        None => tokio::net::lookup_host((host, port))
            .await
            .map(|addrs| addrs.collect())
            .with_context(|| format!("resolving {host}")),
        Some(turn) => {
            let asked = host.to_string();
            let (found, held) = tokio::task::spawn_blocking(move || {
                let found = std::net::ToSocketAddrs::to_socket_addrs(&(asked.as_str(), port))
                    .map(|addrs| addrs.collect::<Vec<_>>());
                (found, turn)
            })
            .await?;
            *permit = Some(held);
            found.with_context(|| format!("resolving {host}"))
        }
    };
    let now = std::time::Instant::now();
    if let Ok(mut resolved) = RESOLVED.lock() {
        let resolved = resolved.get_or_insert_default();
        resolved.retain(|_, (when, ips)| fresh(*when, ips, now));
        if resolved.len() < MAX_RESOLVED {
            let ips = found.iter().flatten().map(SocketAddr::ip).collect();
            resolved.insert(name.clone(), (now, ips));
        }
    }
    found
}

/// Names given their addresses without asking anyone, for tests on a
/// machine without DNS: `name=address`, comma separated, a name once
/// for each of its addresses. Read by a debug build only.
pub const TEST_RESOLVE: &str = "LNK_TEST_RESOLVE";

/// [`TEST_RESOLVE`]'s value, in a debug build where it's set.
pub fn test_resolve() -> Option<String> {
    link_secretive::test_var(TEST_RESOLVE).and_then(|v| v.into_string().ok())
}

/// `name`'s addresses as [`TEST_RESOLVE`] gives them, if it does.
fn faked(name: &str) -> Option<Vec<IpAddr>> {
    faked_in(&test_resolve()?, name)
}

/// `name`'s addresses in `names`, [`TEST_RESOLVE`]'s value, if it has any.
pub fn faked_in(names: &str, name: &str) -> Option<Vec<IpAddr>> {
    let ips: Vec<IpAddr> = names
        .split(',')
        .filter_map(|pair| {
            let (listed, ip) = pair.split_once('=')?;
            listed.trim().eq_ignore_ascii_case(name).then_some(())?;
            ip.trim().parse().ok()
        })
        .collect();
    (!ips.is_empty()).then_some(ips)
}

/// Whether `host` has an address here, as [`resolve`] finds them: an
/// address itself, or a name this machine's resolver answers.
pub fn resolves(host: &str) -> bool {
    faked(&host.to_ascii_lowercase()).is_some()
        || std::net::ToSocketAddrs::to_socket_addrs(&(host, 0))
            .is_ok_and(|mut addrs| addrs.next().is_some())
}

/// Whether `host`'s addresses are kept, or that it has none, or they're
/// being looked up: a lookup of it asks no one more.
pub fn is_resolved(host: &str) -> bool {
    let name = host.to_ascii_lowercase();
    if faked(&name).is_some() {
        return true;
    }
    let now = std::time::Instant::now();
    let kept = RESOLVED.lock().is_ok_and(|resolved| {
        resolved
            .as_ref()
            .and_then(|resolved| resolved.get(&name))
            .is_some_and(|(when, ips)| fresh(*when, ips, now))
    });
    kept || LOOKING_UP
        .lock()
        .is_ok_and(|looking| looking.as_ref().is_some_and(|l| l.contains_key(&name)))
}

/// Puts `ip` first among `host`'s addresses: the next connection tries
/// the one that answered before the others.
pub fn prefer(host: &str, ip: IpAddr) {
    if let Ok(mut resolved) = RESOLVED.lock()
        && let Some(resolved) = resolved.as_mut()
        && let Some((_, ips)) = resolved.get_mut(&host.to_ascii_lowercase())
        && let Some(at) = ips.iter().position(|known| *known == ip)
    {
        ips[..=at].rotate_right(1);
    }
}

/// Forgets `host`'s addresses, none of which answered.
pub fn forget(host: &str) {
    if let Ok(mut resolved) = RESOLVED.lock()
        && let Some(resolved) = resolved.as_mut()
    {
        resolved.remove(&host.to_ascii_lowercase());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The permit a lookup is given bounds the threads that wait on the
    /// resolver, the one learning how this network translates IPv4 among
    /// them, whether or not the lookup itself took one.
    #[tokio::test]
    async fn a_lookups_turn_is_held_while_the_prefix_is_learned() {
        static TURNS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        // An address, so nothing is asked: looked up, then kept.
        for _ in 0..2 {
            let permit = TURNS.acquire().await.unwrap();
            let (say, left) = std::sync::mpsc::channel();
            let learn = move || say.send(TURNS.available_permits()).unwrap();
            judged_after("2a00:5::1", 0, Some(permit), learn)
                .await
                .unwrap();
            assert_eq!(left.recv().unwrap(), 0);
            assert_eq!(TURNS.available_permits(), 1);
        }
    }
}
