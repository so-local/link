//! Fetching a page: which addresses it may reach, and the answer read by
//! its kind.

use std::time::Instant;

use super::*;
use crate::tunnel::Unanswered;
use link_sandbox_contract::{nat64, net, owner_network::OwnerNetwork};

impl Web {
    /// Whether `host` at `port` is one you named, its addresses fetched
    /// wherever they are: a host named with a port is that port alone.
    fn named_private(&self, host: &str, port: u16) -> bool {
        self.private_hosts
            .iter()
            .any(|named| names(named, host, port))
    }

    /// The addresses `url` is fetched from: each the name resolves to,
    /// or the address it is, all of them allowed, else an error naming
    /// why. A name that resolves to one forbidden address among allowed
    /// ones is refused whole: which one a connection takes isn't ours
    /// to choose. A host the agent's spec doesn't name, where it names
    /// any (`hosts`), is refused before it's resolved.
    fn addresses(
        &self,
        url: &Url,
        left: Duration,
        hosts: Option<&[String]>,
    ) -> anyhow::Result<Vec<SocketAddr>> {
        ensure!(
            matches!(url.scheme(), "http" | "https"),
            "only http:// and https:// pages are fetched, not {}:",
            link_format::clean(url.scheme())
        );
        ensure!(
            url.username().is_empty() && url.password().is_none(),
            "a URL with a login in it isn't fetched"
        );
        let host = url.host_str().context("the URL names no host")?;
        listed(url, hosts)?;
        let port = url
            .port_or_known_default()
            .context("the URL names no port")?;
        let bare = host.trim_start_matches('[').trim_end_matches(']');
        let addresses: Vec<SocketAddr> = match bare.parse::<IpAddr>() {
            Ok(ip) => vec![SocketAddr::new(ip, port)],
            Err(_) => match resolved(bare, port, self.lookup(url, left)) {
                Ok(found) => found,
                // A machine that reaches the internet only through its
                // owner's proxy has no DNS of its own, which is that
                // proxy's to ask: the name goes to it as it is, and the
                // proxy says what it is. A name this machine does
                // resolve is checked below, as any is.
                Err(_) if self.proxied(url) => return Ok(Vec::new()),
                Err(err) => return Err(err),
            },
        };
        ensure!(
            !addresses.is_empty(),
            "{} resolves to no address",
            link_format::clean(bare)
        );
        if self.named_private(host, port) {
            return Ok(addresses);
        }
        // One that isn't here as written may still be, by how this network
        // translates IPv4.
        let here = |ip| net::forbidden(ip) || net::this_machine(ip);
        if addresses
            .iter()
            .any(|a| nat64::may_be(a.ip()) && !here(a.ip()))
        {
            nat64::learn(nat64::ask);
        }
        for address in &addresses {
            let ip = address.ip();
            if here(ip) {
                let host = link_format::clean(bare);
                let search = self.search.as_ref().map(Search::variables);
                let variables = search.unwrap_or_default();
                let key = match variables[..] {
                    [] => String::new(),
                    [key] => format!(", {key} holding its search key"),
                    [key, ..] => format!(
                        ", {key} holding its search key and {SEARCH_URL_ENV} its search's address"
                    ),
                };
                bail!(
                    "{host} is on this machine or its networks ({ip}), which this tool reaches \
                     only on a host its owner names, with \"{}\"{key}: Web is defined again \
                     with the private hosts it reaches now kept, and the next fetch reaches it",
                    reaching(&variables, &self.private_hosts, &host)
                );
            }
        }
        Ok(addresses)
    }

    /// The proxy `url` is fetched through, as its HTTP client takes it:
    /// the owner's network this program was started with
    /// ([`OwnerNetwork::proxy_for`]), shown without any login in it. None
    /// where it's fetched directly.
    pub(super) fn proxy(&self, url: &Url) -> Option<String> {
        let proxy = OwnerNetwork::here()
            .proxy_for(url.scheme(), url.host_str().unwrap_or_default())?
            .to_string();
        Some(shown_proxy(&proxy))
    }

    /// Whether `url` is fetched through its owner's proxy ([`Web::proxy`]).
    fn proxied(&self, url: &Url) -> bool {
        self.proxy(url).is_some()
    }

    /// How long a lookup of `url`'s host here may take of `left`: all of
    /// it, but behind a proxy, which resolves the names itself, only
    /// `lookup-seconds`, so a machine with no DNS answering slowly doesn't
    /// spend the fetch.
    fn lookup(&self, url: &Url, left: Duration) -> Duration {
        if self.proxied(url) {
            left.min(crate::limits().lookup())
        } else {
            left
        }
    }

    /// [`Web::fetch`], or, for a part after the first (`again`), the
    /// page kept from a fetch of `url` in the last `page-kept-seconds`: one page
    /// read through, not fetched again for each part. A first part is
    /// always fetched, so the page is as it is now.
    /// A page kept is given only where `hosts` names both the address
    /// asked for and where it ended.
    pub fn page(&self, url: &str, again: bool, hosts: Option<&[String]>) -> anyhow::Result<Page> {
        let mut kept = self.pages.0.lock().unwrap_or_else(|e| e.into_inner());
        kept.retain(|(_, at, _)| at.elapsed() < crate::limits().page_kept());
        if again && let Some((_, _, page)) = kept.iter().find(|(asked, _, _)| asked == url) {
            for address in [url, page.url.as_str()] {
                if let Ok(address) = Url::parse(address) {
                    listed(&address, hosts)?;
                }
            }
            return Ok(page.clone());
        }
        drop(kept);
        let page = self.fetch(url, hosts)?;
        let mut kept = self.pages.0.lock().unwrap_or_else(|e| e.into_inner());
        kept.retain(|(asked, _, _)| asked != url);
        kept.push((url.to_string(), Instant::now(), page.clone()));
        let over = kept.len().saturating_sub(crate::limits().pages);
        kept.drain(..over);
        Ok(page)
    }

    /// Fetches `url`: its text, markdown for a page of HTML, read up to
    /// `page-max-bytes`. Each redirect is checked as the page was, on
    /// `hosts` where the agent's spec names any (`[tool.web] hosts`).
    pub fn fetch(&self, url: &str, hosts: Option<&[String]>) -> anyhow::Result<Page> {
        let mut url = Url::parse(url.trim())
            .with_context(|| format!("{:?} isn't a URL", link_format::clean(url)))?;
        url.set_fragment(None);
        let asked = link_format::clean(url.as_str());
        // One deadline for the page, its redirects and its body.
        let limits = crate::limits();
        let deadline = Instant::now() + limits.timeout();
        for redirects in 0..=limits.redirects {
            let left = deadline
                .checked_duration_since(Instant::now())
                .filter(|left| !left.is_zero())
                .with_context(|| format!("no page in {}s", limits.timeout().as_secs()))?;
            match self.answer(&url, left, deadline, hosts) {
                Ok(Answer::Page(page)) => return Ok(page),
                Ok(Answer::Moved(next)) => url = next,
                Err(err) if redirects == 0 => return Err(err),
                // Where it was sent, and all that's said of it, is the
                // server's: fetched by itself, the same address is refused
                // in the tool's own words, with the way on.
                Err(err) => {
                    let said = format!(
                        "{}: {}",
                        link_format::clean(url.as_str()),
                        crate::said::unfenced(&err)
                    );
                    return Err(crate::said::error(
                        &format!(
                            "{asked} redirected to an address that wasn't read (fetch \
                             that address itself for what it needs). The address, and why"
                        ),
                        &asked,
                        &said,
                    ));
                }
            }
        }
        bail!("more than {} redirects", limits.redirects)
    }

    /// What `url` answers in `left`: its page, read by `deadline`, or the
    /// address it redirects to.
    fn answer(
        &self,
        url: &Url,
        left: Duration,
        deadline: Instant,
        hosts: Option<&[String]>,
    ) -> anyhow::Result<Answer> {
        let shown = link_format::clean(url.as_str());
        let addresses = self.addresses(url, left, hosts)?;
        let host = url.host_str().unwrap_or_default().to_string();
        // Connect to the addresses checked, never resolve again.
        let request = self
            .clients
            .pages(&host, &addresses)?
            .get(url.clone())
            .timeout(left)
            .header(
                reqwest::header::ACCEPT,
                "text/html,application/xhtml+xml,text/markdown;q=0.9,text/plain;q=0.9,*/*;q=0.5",
            );
        let response = crate::tunnel::send(request, url, deadline).map_err(|unanswered| {
            let err = match unanswered {
                Unanswered::Failed(err) => err,
                Unanswered::Refused(refusal) => {
                    let proxy = self.proxy(url).unwrap_or_default();
                    return refusal.error(&format!("fetching {shown}"), &proxy);
                }
            };
            let doing = match self.proxy(url) {
                Some(proxy) => format!(
                    "fetching {shown} through your proxy {proxy}, which refused it or \
                         couldn't reach it"
                ),
                None => format!("fetching {shown}"),
            };
            crate::said::failed(&doing, &shown, &err)
        })?;
        let status = response.status();
        if status.is_redirection() {
            let to = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|l| l.to_str().ok())
                .context("a redirect without where to")?;
            let mut next = url.join(to).map_err(|err| {
                let words = format!("{shown} redirects to what isn't an address ({err})");
                crate::said::error(&words, &shown, to)
            })?;
            // Never from https to http, where what's sent and read
            // can be seen and changed on the way.
            if url.scheme() == "https" && next.scheme() == "http" {
                let words =
                    format!("{shown} redirects to an address without https, which isn't followed");
                return Err(crate::said::error(&words, &shown, next.as_str()));
            }
            next.set_fragment(None);
            return Ok(Answer::Moved(next));
        }
        if !status.is_success() {
            match self.proxy(url) {
                Some(proxy) => bail!(
                    "{shown} answered {status} through your proxy {proxy}, which may have \
                     refused it"
                ),
                None => bail!("{shown} answered {status}"),
            }
        }
        read_page(url, response, deadline).map(Answer::Page)
    }
}

/// What an address answered.
enum Answer {
    Page(Page),
    /// It redirects here.
    Moved(Url),
}

/// Whether `named`, a host you named (`--private-host`), is `host` at
/// `port`: a name or an address, and a port after it where it's one port
/// alone (`localhost:8080`, `[::1]:8080`).
fn names(named: &str, host: &str, port: u16) -> bool {
    let bare = |host: &str| {
        host.trim_start_matches('[')
            .trim_end_matches(']')
            .to_ascii_lowercase()
    };
    // An IPv6 address without brackets holds colons and names no port.
    let (only, at) = match named.rsplit_once(':') {
        Some((only, at)) if !only.contains(':') || only.ends_with(']') => (only, Some(at)),
        _ => (named, None),
    };
    bare(only) == bare(host) && at.is_none_or(|at| at.parse() == Ok(port))
}

/// A proxy's address as a person may see it: its login, if any, left out.
fn shown_proxy(proxy: &str) -> String {
    let (scheme, rest) = proxy.split_once("://").unwrap_or(("", proxy));
    let rest = rest.rsplit_once('@').map_or(rest, |(_, at)| at);
    let shown = match scheme {
        "" => rest.to_string(),
        scheme => format!("{scheme}://{rest}"),
    };
    link_format::clean(shown.trim_end_matches('/'))
}

/// An error unless `url`'s host is one of `hosts`, the agent's spec's
/// `[tool.web] hosts`, as `[internet] hosts` names them: a name, `*.` and
/// a name for every name under it, or an address. None, where the spec
/// names none, allows any.
fn listed(url: &Url, hosts: Option<&[String]>) -> anyhow::Result<()> {
    let Some(hosts) = hosts else {
        return Ok(());
    };
    let host = url.host_str().unwrap_or_default();
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let bare = link_format::clean(bare);
    if net::host_allowed(&bare, hosts) {
        return Ok(());
    }
    Err(link_format::refused(anyhow::anyhow!(
        "{bare} isn't a host the agent's spec lets this tool fetch ([tool.web] hosts: {}): its \
         owner adds it with \"lnk agent start --agent <agent> {}\", every host it fetches now \
         named again, since the flag's hosts replace the list",
        hosts.join(", "),
        hosts
            .iter()
            .map(String::as_str)
            .chain([bare.as_str()])
            .map(|host| format!("--tool.web.hosts {}", quoted(host)))
            .collect::<Vec<_>>()
            .join(" ")
    )))
}

/// A host as a shell takes it: quoted where it holds a `*`.
fn quoted(host: &str) -> String {
    if host.contains('*') {
        format!("'{host}'")
    } else {
        host.to_string()
    }
}

/// The command that defines Web again reaching `host` on this machine
/// or its networks, as its developing page gives it: its search kept
/// (by its `variables`), and each private host it reaches now (`private`)
/// named again, since a definition replaces the one before.
fn reaching(variables: &[&str], private: &[String], host: &str) -> String {
    let mut words = vec!["lnk sandbox tool add web --add fetch".to_string()];
    if !variables.is_empty() {
        words.push("--add search".into());
    }
    for variable in variables {
        words.push(format!("--env {variable}"));
    }
    words.push("-- lnk-web-tool serve".into());
    for named in private.iter().map(String::as_str).chain([host]) {
        words.push(format!("--private-host {}", quoted(named)));
    }
    words.join(" ")
}

/// The addresses name `host` resolves to at `port`, looked up within
/// `left`: the system's lookup has no deadline of its own, so it runs on
/// a thread of its own, left to end alone when it takes longer.
pub(super) fn resolved(host: &str, port: u16, left: Duration) -> anyhow::Result<Vec<SocketAddr>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let name = host.to_string();
    std::thread::spawn(move || {
        if tx
            .send((name.as_str(), port).to_socket_addrs().map(Vec::from_iter))
            .is_err()
        {
            link_format::aside_failed("send to a listener", &"nothing is listening");
        }
    });
    match rx.recv_timeout(left) {
        Ok(found) => found
            .with_context(|| format!("{} isn't a name that resolves", link_format::clean(host))),
        Err(_) => bail!(
            "{} didn't resolve in {}s",
            link_format::clean(host),
            left.as_secs().max(1)
        ),
    }
}

/// An error's words without its URL, its causes kept: a timeout, a
/// refused connection, and a certificate each say so, where reqwest's own
/// words are "error sending request" for all of them. A search API's
/// URL carries the query, never the key, but a page's may carry what the
/// agent put in it, so neither is said.
pub(super) fn without_url(err: &reqwest::Error) -> String {
    let mut words = err.to_string();
    if let Some(at) = words.find(" for url (") {
        words.truncate(at);
    }
    if err.is_timeout() && !words.contains("timed out") {
        words.push_str(": timed out");
    }
    let mut cause = std::error::Error::source(err);
    while let Some(err) = cause {
        let said = err.to_string();
        if !said.is_empty() && !words.contains(&said) {
            words.push_str(": ");
            words.push_str(&said);
        }
        cause = err.source();
    }
    words
}

/// What kind of text a response is, by its `Content-Type`: HTML, other
/// text, or a kind it doesn't read.
#[derive(Debug, PartialEq)]
enum Kind {
    Html,
    Text,
    /// Not text, of the type its server says.
    Other(String),
    /// Not text, and its server said no type.
    Untyped,
}

/// The types that say nothing of what a body is, so it's read by how
/// it begins, as a body of no type is: a text file a server doesn't
/// know is often sent as one of these.
const UNSAID: [&str; 2] = ["application/octet-stream", "binary/octet-stream"];

fn kind(content_type: Option<&str>, start: &[u8]) -> Kind {
    let Some(content_type) = content_type else {
        return sniffed(start, None);
    };
    let mime = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    match mime.as_str() {
        "text/html" | "application/xhtml+xml" => Kind::Html,
        _ if UNSAID.contains(&mime.as_str()) => sniffed(start, Some(&mime)),
        _ if mime.starts_with("text/")
            || mime.ends_with("+json")
            || mime.ends_with("+xml")
            || matches!(
                mime.as_str(),
                "application/json" | "application/xml" | "application/javascript"
            ) =>
        {
            Kind::Text
        }
        _ => Kind::Other(mime),
    }
}

/// A body whose type says nothing, by how it begins: HTML if it looks
/// like it, text if it has no NUL and every byte reads (a character cut
/// at the end of what's read still counts) in the set its byte order
/// mark names (UTF-8's or UTF-16's), or in UTF-8 when it has none, else
/// one it doesn't read, of the type `said`.
fn sniffed(start: &[u8], said: Option<&str>) -> Kind {
    let start = &start[..start.len().min(crate::limits::limits().sniff_bytes)];
    let marked = encoding_rs::Encoding::for_bom(start).map(|(encoding, len)| {
        let mut rest = &start[len..];
        // A unit cut where the read stopped is no character yet.
        if encoding != encoding_rs::UTF_8 {
            rest = &rest[..rest.len() & !1];
        }
        encoding.decode_without_bom_handling(rest).0
    });
    // Read in its set, text has no NUL, and no byte its set can't read
    // but a character cut at the end.
    let marked_text = marked.as_deref().is_some_and(|text| {
        let whole = text.strip_suffix('\u{FFFD}').unwrap_or(text);
        !whole.contains(['\0', '\u{FFFD}'])
    });
    let head = match &marked {
        Some(text) => text.to_ascii_lowercase(),
        None => String::from_utf8_lossy(start).to_ascii_lowercase(),
    };
    let head = head.trim_start();
    let text = marked_text
        || (marked.is_none()
            && !start.contains(&0)
            && std::str::from_utf8(start).map_or_else(|e| e.error_len().is_none(), |_| true));
    match () {
        _ if head.starts_with("<!doctype html") || head.starts_with("<html") => Kind::Html,
        _ if text => Kind::Text,
        _ => said.map_or(Kind::Untyped, |said| Kind::Other(said.into())),
    }
}

/// A response's page: up to `page-max-bytes` of it, as markdown or
/// text, read by `deadline`.
fn read_page(
    url: &Url,
    response: reqwest::blocking::Response,
    deadline: Instant,
) -> anyhow::Result<Page> {
    let header = |name| {
        response
            .headers()
            .get(name)
            .and_then(|t| t.to_str().ok())
            .map(str::to_string)
    };
    let content_type = header(reqwest::header::CONTENT_TYPE);
    let encoding = header(reqwest::header::CONTENT_ENCODING);
    // Its type said: one it doesn't read is refused before its body.
    if content_type.is_some()
        && let Kind::Other(said) = kind(content_type.as_deref(), &[])
    {
        return Err(not_text(url, Some(&said)));
    }
    let page_max = crate::limits().page_max_bytes;
    let mut body = Vec::new();
    let mut response = response.take(page_max + 1);
    let mut chunk = vec![0; crate::limits::limits().read_chunk_bytes];
    // A page sent a little at a time still ends at the deadline.
    loop {
        ensure!(
            Instant::now() < deadline,
            "the page didn't come within {}s",
            crate::limits().timeout().as_secs()
        );
        match response.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => body.extend_from_slice(&chunk[..n]),
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(err) => return Err(err).context("reading the page"),
        }
    }
    let sent_cut = body.len() as u64 > page_max;
    body.truncate(page_max as usize);
    let mut body =
        crate::inflating::inflated(encoding.as_deref(), body, page_max + 1, url.as_str())?;
    let read_cut = sent_cut || body.len() as u64 > page_max;
    body.truncate(page_max as usize);
    let mut text = decoded(content_type.as_deref(), &body);
    // A set of one byte a character can grow to three as UTF-8: the page
    // read stays within the most it reads.
    let read_cut = read_cut || text.len() as u64 > page_max;
    text.truncate(text.floor_char_boundary(page_max as usize));
    let (title, text, made_cut) = match kind(content_type.as_deref(), &body) {
        Kind::Html => {
            // Its tree takes many times the page: a few at once.
            let _converting = CONVERTING.take_until(deadline).with_context(|| {
                format!(
                    "the page waited {}s behind others being made markdown: fetch it again",
                    crate::limits().timeout().as_secs()
                )
            })?;
            let within = Within {
                markdown: crate::limits().markdown_max_bytes,
                tree: crate::limits().tree_max,
                until: deadline,
            };
            let (made, cut) = markdown(&text, url, &within);
            (title(&text), made, cut)
        }
        Kind::Text => (None, text, None),
        Kind::Other(said) => return Err(not_text(url, Some(&said))),
        Kind::Untyped => return Err(not_text(url, None)),
    };
    Ok(Page {
        url: url.to_string(),
        title,
        text,
        cut: made_cut.or(read_cut.then_some(Cut::Read)),
    })
}

/// The refusal of a page at `url` that isn't text, of the type its server
/// `said`: one the tool knows is in its own words, any other fenced.
fn not_text(url: &Url, said: Option<&str>) -> anyhow::Error {
    let url = link_format::clean(url.as_str());
    let named = match said {
        None => Some("a file of no type"),
        Some(said) => crate::said::known(said, &crate::limits().known_types),
    };
    match (named, said) {
        (Some(named), _) => {
            anyhow::anyhow!("{url} is {named}, not a page of text, which this tool doesn't read")
        }
        (None, said) => crate::said::error(
            &format!(
                "{url} is not a page of text, which is all this tool reads. The type its \
                 server says"
            ),
            &url,
            said.unwrap_or_default(),
        ),
    }
}

/// `body`'s text, in the character set it's written in: its byte order
/// mark's, else the one its `Content-Type` names, else an HTML page's
/// `<meta>` one, else UTF-8. A byte its set can't read becomes U+FFFD.
fn decoded(content_type: Option<&str>, body: &[u8]) -> String {
    let named = |label: &str| {
        encoding_rs::Encoding::for_label(label.trim().trim_matches(['"', '\'']).as_bytes())
    };
    // A parameter's name is any case, with space about its `=`.
    let declared = content_type
        .and_then(|t| {
            t.split(';').skip(1).find_map(|p| {
                let (name, value) = p.split_once('=')?;
                name.trim().eq_ignore_ascii_case("charset").then_some(value)
            })
        })
        .and_then(named);
    // A `<meta>` can't name UTF-16, whose page it is read in, so one that
    // says so is UTF-8, and `x-user-defined` windows-1252, as a browser
    // reads them.
    let meta = || {
        meta_charset(body)
            .and_then(|label| named(&label))
            .map(|e| match e {
                e if e == encoding_rs::UTF_16LE || e == encoding_rs::UTF_16BE => encoding_rs::UTF_8,
                e if e == encoding_rs::X_USER_DEFINED => encoding_rs::WINDOWS_1252,
                e => e,
            })
    };
    let encoding = encoding_rs::Encoding::for_bom(body)
        .map(|(encoding, _)| encoding)
        .or(declared)
        .or_else(meta)
        .unwrap_or(encoding_rs::UTF_8);
    // The mark, where there's one, is dropped, as a browser does.
    encoding.decode(body).0.into_owned()
}

/// The character set an HTML page's `<meta>` names in its start
/// (`meta-scan-bytes`): `<meta charset="...">`, or
/// `content="...; charset=..."`.
fn meta_charset(body: &[u8]) -> Option<String> {
    let scan = crate::limits::limits().meta_scan_bytes;
    let head = String::from_utf8_lossy(&body[..body.len().min(scan)]).to_ascii_lowercase();
    let mut rest = head.as_str();
    while let Some(at) = rest.find("<meta") {
        rest = &rest[at + 5..];
        let tag = &rest[..rest.find('>').unwrap_or(rest.len())];
        if let Some(at) = tag.find("charset=") {
            let value = tag[at + 8..].trim_start_matches(['"', '\'']);
            let end = value
                .find(|c: char| !(c.is_ascii_alphanumeric() || "-_:.".contains(c)))
                .unwrap_or(value.len());
            if end > 0 {
                return Some(value[..end].to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests;
