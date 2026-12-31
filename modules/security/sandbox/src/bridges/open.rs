//! The open route: a page opened in your browser, outside, for a program
//! in the sandbox, after asking you each time; served by the sandbox's
//! bridge ([`crate::bridges`]).
//!
//! A program asks its proxy with a `POST` to `$LNK_SANDBOX_OPEN`
//! (`/_link/url/<secret>/open`, behind the proxy's URL secret, since on macOS
//! any program of the machine reaches its port), the page's URL as its
//! body, which the proxy hands here;
//! in the sandbox, `$BROWSER` is `lnk-sandbox` itself, which does that
//! with the URL it's given ([`request`]), so Python's
//! `webbrowser`, `gh` and `xdg-open` all reach it. Only `https://` pages,
//! in plain ASCII and never this machine or its network by address. It
//! opens in *your* browser, with your cookies and logins, so every page
//! asks you and shows its whole URL: no host is ever allowed in advance.
//!
//! A login that answers on this machine's loopback (OAuth's
//! `redirect_uri=http://localhost:<port>/...`) gets that port for its
//! length. On macOS the sandbox shares this machine's loopback, and the
//! program listens there itself. On Linux its loopback is its own: the
//! bridge listens on that port here and passes the browser's connection
//! in, through the socket into the sandbox's network its proxy names
//! ([`link_sandbox_route::Call::inbound`]), until the first request
//! arrives or five minutes pass, one port for each page opened, logged
//! on the sandbox's wire as `callback`.

mod callback;
mod launch;
mod request;

use std::net::IpAddr;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{bail, ensure};
use link_format::WithinExt;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use link_sandbox_client::grants::Authority;
use link_sandbox_route::Hangup;
use link_sandbox_route::Inbound;
use link_sandbox_route::Verdict;
use link_sandbox_route::Verdicts;
use link_sandbox_route::http::RequestHead;

use super::reach::Reach;
pub use callback::CALLBACK_FOR;
use callback::{callback, listen};
pub use request::{is_page, request};

use link_sandbox_client::routes::OPEN as PREFIX;

/// The longest URL opened: each character of it is shown when it asks, in a
/// question that holds twice as much. Most web servers take no longer one.
pub const MAX_URL: usize = 8 << 10;
/// Why a page whose login's port is another program's isn't opened.
const PORT_TAKEN: &str = "another program listens on the port its login answers on";
/// How long a request's body may take to arrive.
const BODY_TIMEOUT: Duration = Duration::from_secs(30);

/// What opens pages for one sandbox: who asks, and how.
#[derive(Clone, Debug)]
pub struct Opener {
    /// The sandbox's name on its wire, which its pauses are by.
    pub sandbox: String,
    /// The name its questions are asked by.
    pub asks_as: String,
    /// Link's `sandbox/` folder, where a question waits ([`crate::asks`]).
    pub dir: PathBuf,
    /// The command that opens a page, given it last; None: nothing opens
    /// one here (a box, with no desktop).
    pub launcher: Option<Vec<String>>,
    /// Linux: the socket into the sandbox's own network, which a login's
    /// callback port is passed in through. None: the sandbox listens on
    /// this machine's loopback itself (macOS).
    pub inbound: Option<Inbound>,
    /// The only hosts a page may be on; `["*"]`, any.
    pub hosts: Vec<String>,
    /// This machine's ports the sandbox is granted: a page on one of them
    /// opens, asked for first like any.
    pub ports: std::collections::BTreeSet<u16>,
    /// Your desktop session's variables, which opening a page needs.
    pub desktop: Vec<(String, String)>,
    /// Whom its questions are asked for, and how long each waits.
    pub asking: Option<link_sandbox_client::routes::Asking>,
}

impl Opener {
    /// This machine's way of opening a page for `sandbox`, its name on its
    /// wire, called by `caller`, the ID its calls prove, by the open route's
    /// `given`: `open` on macOS, `xdg-open` on a Linux desktop, none
    /// without one.
    pub fn here(
        (sandbox, caller): (&str, &str),
        dir: PathBuf,
        inbound: Option<Inbound>,
        given: link_sandbox_client::routes::Open,
    ) -> Self {
        let desktop = link_sandbox_route::desktop::only_desktop(&given.desktop);
        let shown = desktop
            .iter()
            .any(|(k, v)| (k == "DISPLAY" || k == "WAYLAND_DISPLAY") && !v.is_empty());
        let launcher = if cfg!(target_os = "macos") {
            Some(vec!["/usr/bin/open".to_string()])
        } else {
            shown.then(|| vec!["xdg-open".to_string()])
        };
        Self {
            sandbox: sandbox.into(),
            asks_as: link_sandbox_route::asks_as(caller, sandbox).into(),
            dir,
            launcher,
            inbound,
            hosts: given.hosts,
            ports: given.ports,
            desktop,
            asking: given.asking,
        }
    }
}

/// A page to open: its host, and the port its login answers on here, if
/// it's one that does.
#[derive(Debug, PartialEq)]
pub struct Page {
    pub host: String,
    pub callback: Option<u16>,
}

/// What's said where nothing here can open a page.
pub(crate) const NO_DESKTOP: &str = "there's no desktop here to open a page on";

/// `url` as a page on this machine's own port, `http://` or `https://`,
/// when its address is this machine's by one of the three names a person
/// writes; none for any other URL, [`check_url`]'s to judge. An error
/// where the port isn't granted.
fn local_page(
    url: &str,
    granted: &std::collections::BTreeSet<u16>,
) -> Option<Result<Page, String>> {
    let (after, default) = match url.strip_prefix("http://") {
        Some(after) => (after, 80),
        None => (url.strip_prefix("https://")?, 443),
    };
    let authority = &after[..after.find(['/', '?', '#']).unwrap_or(after.len())];
    // A browser reads `\` as `/`, and `@` puts a name before the address.
    let plain = url.len() <= MAX_URL
        && url.bytes().all(|b| b.is_ascii_graphic())
        && !authority.contains(['@', '\\']);
    let (host, port) = link_sandbox_route::http::host_port(authority, Some(default))?;
    let host = host.to_ascii_lowercase();
    if !plain
        || !matches!(
            host.trim_matches(['[', ']']),
            "localhost" | "127.0.0.1" | "::1"
        )
    {
        return None;
    }
    Some(match granted.contains(&port) {
        true => Ok(Page {
            host,
            callback: None,
        }),
        false => Err(format!(
            "{host}:{port} is this machine: a page on it opens once its port is granted, \
             with --localhost.ports {port} (for an agent, lnk agent permission add \
             --localhost.ports {port})"
        )),
    })
}

/// `url` as a page to open, or why it isn't one: `https://`, at most
/// [`MAX_URL`] characters of plain ASCII with no spaces (so what's shown
/// is what opens), no user in its address (`https://bank.com@evil.com`),
/// and never this machine or its network by address.
pub fn check_url(url: &str) -> Result<Page, String> {
    if url.len() > MAX_URL {
        return Err(format!("a URL over {MAX_URL} characters"));
    }
    if !url.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(
            "a URL with a space, a control character or a character that isn't plain ASCII \
             (a name in another script is written in its xn-- form)"
                .into(),
        );
    }
    let Some(after) = url.strip_prefix("https://") else {
        return Err("only https:// pages open".into());
    };
    let end = after.find(['/', '?', '#']).unwrap_or(after.len());
    let authority = &after[..end];
    if authority.contains('@') {
        return Err("a URL with a user in its address".into());
    }
    let Some((host, _)) = link_sandbox_route::http::host_port(authority, Some(443)) else {
        return Err(format!("no host in {authority:?}"));
    };
    let host = host.to_ascii_lowercase();
    // The address a browser takes it for: IPv6 in brackets, IPv4 in any
    // form a URL may write it (`127.1`, `2130706433`, `0x7f000001`).
    let ip = if authority.starts_with('[') {
        let Ok(v6) = host.parse::<std::net::Ipv6Addr>() else {
            return Err(format!("{host} isn't an IPv6 address"));
        };
        Some(IpAddr::V6(v6))
    } else if link_sandbox_route::http::ends_in_number(&host) {
        let Some(v4) = link_sandbox_route::http::url_ipv4(&host) else {
            return Err(format!("{host} is neither a name nor an address"));
        };
        Some(IpAddr::V4(v4))
    } else {
        None
    };
    let name = host.trim_end_matches('.');
    let local = name == "localhost"
        || name.ends_with(".localhost")
        || ip.is_some_and(|ip| {
            link_sandbox_contract::net::forbidden(ip)
                || link_sandbox_contract::net::this_machine(ip)
        });
    if local {
        return Err(format!("{host} is this machine or its network"));
    }
    Ok(Page {
        host,
        callback: callback_port(url),
    })
}

/// Why `host`, a page's name, is refused: it resolves (within a few
/// seconds) to an address of this machine, its network or a metadata
/// service. None for an address, which [`check_url`] judged, but one this
/// network may translate to IPv4, judged again once resolving it learned
/// how; and none for a name that doesn't resolve.
async fn resolves_here(host: &str) -> Option<String> {
    let name = host.trim_start_matches('[').trim_end_matches(']');
    // Judged already, but for an IPv6 one this network may translate.
    let judged = name
        .parse::<IpAddr>()
        .is_ok_and(|ip| !link_sandbox_contract::nat64::may_be(ip));
    if judged || link_sandbox_route::http::ends_in_number(name) {
        return None;
    }
    let found = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        link_sandbox_route::resolve::resolve(name, 443),
    )
    .await;
    let Ok(Ok(addrs)) = found else {
        return None;
    };
    addrs
        .iter()
        .any(|a| {
            link_sandbox_contract::net::forbidden(a.ip())
                || link_sandbox_contract::net::this_machine(a.ip())
        })
        .then(|| format!("{host} resolves to this machine or its network"))
}

/// The port on this machine's loopback a login answers on: its
/// `redirect_uri`, if that's `http://localhost:<port>` (or `127.0.0.1`,
/// `[::1]`) with a port from 1024 (a sandbox can't listen below it).
fn callback_port(url: &str) -> Option<u16> {
    let query = url.split('#').next()?.split_once('?')?.1;
    let value = query
        .split('&')
        .find_map(|pair| pair.strip_prefix("redirect_uri="))?;
    let redirect = percent_decoded(value)?;
    let rest = ["http://localhost:", "http://127.0.0.1:", "http://[::1]:"]
        .iter()
        .find_map(|prefix| redirect.strip_prefix(prefix))?;
    let digits = rest.split(['/', '?', '#']).next()?;
    let port: u16 = digits.parse().ok()?;
    (port >= 1024).then_some(port)
}

/// `text` with its `%XX` decoded; None if one is broken or it isn't text.
fn percent_decoded(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// What a page asks you: the whole URL, and what opening it means.
pub fn question(
    sandbox: &str,
    url: &str,
    page: &Page,
    served: bool,
) -> crate::bridges::asks::Proposal {
    let mut details = vec![
        url.to_string(),
        "It opens with your logins and cookies: allow it only if you asked for this.".to_string(),
    ];
    if let (Some(port), true) = (page.callback, served) {
        details.push(format!(
            "Its login answers on localhost:{port}, which Link passes into the sandbox until \
             it does, for five minutes at most."
        ));
    }
    let mut proposal = crate::bridges::asks::Proposal::sandbox(
        sandbox,
        format!("open a page on {} in your browser", page.host),
        details,
    );
    proposal.payload = url.as_bytes().to_vec();
    proposal
}

/// Whether a caller of `authority` may open a page on `host`: `here`, one
/// on a granted port of this machine, needs only that it opens pages.
fn reaches(authority: &Authority, opener: &Opener, host: &str, here: bool) -> bool {
    authority
        .page_hosts(&opener.hosts)
        .is_some_and(|lists| here || link_sandbox_client::grants::page_allowed(host, &lists))
}

/// One call on the route (the head already read, and `rest` of what
/// came after it): one page, asked about, opened, answered, closed. Its
/// verdict says the page's host; a login's callback is logged on `wire`,
/// the sandbox's. The caller has `authority` as it comes; `reach` says it
/// again after the question.
pub async fn serve<S>(
    mut client: S,
    head: &[u8],
    rest: Vec<u8>,
    opener: &Opener,
    wire: Option<link_sandbox_proxy::wire::Wire>,
    authority: &Authority,
    reach: &Reach,
) -> anyhow::Result<()>
where
    S: AsyncRead + AsyncWrite + Verdicts + Hangup + Unpin,
{
    let mut call = Verdict::default();
    let call = &mut call;
    let length = match parse(head) {
        Ok(length) => length,
        Err(why) => return refuse(&mut client, call, "400 Bad Request", &why).await,
    };
    let body = match tokio::time::timeout(BODY_TIMEOUT, read_body(&mut client, rest, length)).await
    {
        Ok(Ok(body)) => body,
        _ => {
            return refuse(
                &mut client,
                call,
                "400 Bad Request",
                "the page's URL didn't arrive whole",
            )
            .await;
        }
    };
    let url = String::from_utf8_lossy(&body).trim().to_string();
    let local = local_page(&url, &opener.ports);
    let here = local.is_some();
    let page = match local.unwrap_or_else(|| check_url(&url)) {
        Ok(page) => page,
        Err(why) => return refuse(&mut client, call, "403 Forbidden", &why).await,
    };
    call.to = page.host.clone();
    // A granted port of this machine is its own grant, never a host's.
    if !reaches(authority, opener, &page.host, here) {
        let why = format!(
            "{} isn't one of the hosts this sandbox may reach",
            page.host
        );
        return refuse(&mut client, call, "403 Forbidden", &why).await;
    }
    // A name that resolves here to this machine or its network
    // (`127.0.0.1.nip.io`) is refused as its address is. What the browser
    // resolves it to later is its own lookup.
    if !here && let Some(why) = resolves_here(&page.host).await {
        return refuse(&mut client, call, "403 Forbidden", &why).await;
    }
    let Some(launcher) = opener.launcher.clone() else {
        return refuse(&mut client, call, "403 Forbidden", NO_DESKTOP).await;
    };
    let served = page.callback.is_some() && opener.inbound.is_some();
    let asking = opener.asking.as_ref();
    let question = question(&opener.asks_as, &url, &page, served).for_agent(asking);
    let wait = crate::bridges::asks::wait_of(asking);
    let left = std::sync::atomic::AtomicBool::new(false);
    let gone = async {
        link_sandbox_route::io::left(&mut client).await;
        left.store(true, std::sync::atomic::Ordering::Relaxed);
    };
    let answer = crate::bridges::asks::ask(
        &opener.dir,
        question,
        opener.desktop.clone(),
        crate::bridges::asks::Waits::Always,
        wait,
        gone,
    )
    .await;
    ensure!(
        !left.load(std::sync::atomic::Ordering::Relaxed),
        "the client left while its page asked you"
    );
    let mut reviewed = None;
    let why = match answer {
        Ok(got) if got.answer == crate::bridges::asks::Answer::Allowed => {
            reviewed = Some(got);
            None
        }
        Ok(got) if got.answer == crate::bridges::asks::Answer::Refused => Some(got.refusal()),
        Ok(_) => Some(format!(
            "opening a page asks you first, and no one answered in {} seconds (lnk sandbox \
             question list shows what's waiting; {} says how long it waits)",
            wait.as_secs(),
            crate::bridges::asks::wait_setting(opener.asking.is_some())
        )),
        Err(err) => Some(format!(
            "opening a page asks you first, and asking failed: {err:#}"
        )),
    };
    if let Some(why) = why {
        return refuse(&mut client, call, "403 Forbidden", &why).await;
    }
    // Asked again after the wait: a host taken back meanwhile is gone.
    let granted = reach
        .still(&page.host, |authority| {
            reaches(authority, opener, &page.host, here)
        })
        .await;
    // Its login's port, listened for before the browser can answer on it.
    // Taken here by another program, the answer would go there: refused.
    let listeners = match (page.callback, &opener.inbound) {
        (Some(port), Some(_)) => match listen(port).await {
            Ok(listeners) => listeners,
            Err(err) => {
                if let Some(reviewed) = reviewed.take() {
                    reviewed.never_made(PORT_TAKEN);
                }
                let why = format!(
                    "its login answers on localhost:{port}, which another program here \
                     listens on: {err:#}"
                );
                return refuse(&mut client, call, "403 Forbidden", &why).await;
            }
        },
        _ => Vec::new(),
    };
    // Its yes unspent, as nobody wants the page any more.
    ensure!(
        !link_sandbox_route::io::has_left(&mut client).await,
        "the client left before its page was opened"
    );
    let live = !link_sandbox_proxy::wire::is_stopped(&opener.dir)
        && !link_sandbox_proxy::wire::paused(&opener.dir)
            .iter()
            .any(|(name, _)| name == &opener.sandbox);
    let claimed = reviewed
        .expect("allowed review")
        .claim(url.as_bytes(), live && granted.is_ok());
    if let Err(why) = granted {
        return refuse(&mut client, call, "403 Forbidden", &why).await;
    }
    let mut application = claimed?;
    // A stop waits only until its launcher runs: the page is out then,
    // however long the browser takes.
    let out = application.going_out();
    let launched = launch::spawn(&launcher, &opener.desktop, &url);
    drop(out);
    let launched = match launched {
        Ok(launched) => launched.opened().await,
        Err(err) => Err(err),
    };
    if let Err(err) = launched {
        application.report(link_interactions::approval::EffectOutcome::Failed {
            reason: format!("{err:#}"),
        })?;
        call.outcome = link_sandbox_route::Outcome::Failed;
        client.say(call).await?;
        let text = format!("Link's sandbox: couldn't open it here: {err:#}\n");
        link_format::Reported::reported(
            respond(&mut client, "502 Bad Gateway", &text).await,
            "tell the caller the page couldn't be reached",
        );
        return Err(err).within("opening the page");
    }
    application.report(link_interactions::approval::EffectOutcome::Applied {
        detail: "The reviewed URL was passed to the browser launcher.".into(),
    })?;
    client.say(call).await?;
    if let (Some(port), Some(inbound)) = (page.callback, &opener.inbound)
        && !listeners.is_empty()
    {
        // Logged as long as it's served: the process's own.
        let wire = wire.map(|wire| &*Box::leak(Box::new(wire)));
        tokio::spawn(callback(listeners, inbound.clone(), port, wire));
    }
    respond(&mut client, "200 OK", "Opened in your browser.\n").await
}

/// The request's body length: a `POST` to the verb, with a length and no
/// more than a URL's.
fn parse(head: &[u8]) -> Result<usize, String> {
    let request = RequestHead::parse(head)?;
    if !request.method.eq_ignore_ascii_case("POST") {
        return Err(format!("{PREFIX} takes a POST, the page's URL as its body"));
    }
    if request.target.trim_end_matches('/') != PREFIX {
        return Err(format!("{} isn't {PREFIX}", request.target));
    }
    if !request.headers.iter().any(|h| h.name == "content-length") {
        return Err("a body without a length".into());
    }
    let length = request.length()? as usize;
    // The URL, and a line end or two.
    if length > MAX_URL + 2 {
        return Err(format!("a URL over {MAX_URL} characters"));
    }
    Ok(length)
}

/// `length` bytes of body: `rest` and what follows it.
async fn read_body<S: AsyncRead + Unpin>(
    client: &mut S,
    mut body: Vec<u8>,
    length: usize,
) -> anyhow::Result<Vec<u8>> {
    ensure!(
        body.len() <= length,
        "more than one request on the connection"
    );
    let mut chunk = [0u8; 4096];
    while body.len() < length {
        let want = (length - body.len()).min(chunk.len());
        let n = client.read(&mut chunk[..want]).await?;
        ensure!(n > 0, "the connection closed mid-body");
        body.extend_from_slice(&chunk[..n]);
    }
    Ok(body)
}

async fn respond<S: AsyncWrite + Unpin>(
    client: &mut S,
    status: &str,
    text: &str,
) -> anyhow::Result<()> {
    client
        .write_all(
            format!(
                "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{text}",
                text.len()
            )
            .as_bytes(),
        )
        .await?;
    client.shutdown().await?;
    Ok(())
}

/// Refuses the call, `why`: its verdict `call`, refused, then `status`.
async fn refuse<S: AsyncWrite + Verdicts + Unpin>(
    client: &mut S,
    call: &mut Verdict,
    status: &str,
    why: &str,
) -> anyhow::Result<()> {
    call.outcome = link_sandbox_route::Outcome::Refused;
    client.say(call).await?;
    link_format::Reported::reported(
        respond(client, status, &format!("Link's sandbox: {why}\n")).await,
        "tell the caller why it was refused",
    );
    bail!("refused: {why}")
}

#[cfg(test)]
mod tests;
