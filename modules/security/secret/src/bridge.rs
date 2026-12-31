//! `lnk secret bridge`: the bridge the secret route goes to
//! ([`link_secret_contract::route`]), one for this machine's user, which
//! the first proxy whose call needs it starts: a service's secret added
//! outside the sandbox.
//!
//! A program calling a service whose secret Link keeps out of the sandbox
//! is set up with its proxy as the service's root
//! ([`link_secret_contract::route::url`]) and a placeholder in place of the
//! secret ([`Sealed::placeholder`], random for each run and holder). Each
//! call arrives as `/_link/secret/<name>/<path>`, which its proxy hands
//! here with the secrets its bind gave it. The bridge checks the path
//! against the secret's rule ([`SecretRule`], data the module owning the
//! service gives, or the secret's own sealing), puts the real secret in
//! the path or a header, and speaks TLS to the rule's one host itself, so
//! the secret is never in the sandbox.
//!
//! The rule's paths pass as they are, long polls and uploads too, but
//! for those it refuses: calls that would hand what the secret guards to
//! something outside Link.

use std::future::Future;
use std::time::Duration;

use anyhow::bail;
use link_sandbox_binding::Identity;
use link_sandbox_binding::Limits;
use link_sandbox_route::Call;
use link_sandbox_route::To;
use link_sandbox_route::Verdict;
use link_sandbox_route::Verdicts;
use link_sandbox_route::http::RequestHead;
use link_sandbox_route::pool::Kept;
use link_sandbox_route::pool::{Pool, WayOut};
use link_secret_contract::route::{Given, PREFIX, Sealed, SecretRest, SecretRule};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};

mod granted;
pub(crate) use granted::Granted;
use granted::{while_granted, while_made};

/// What the bridge takes at once: every running workload's calls,
/// long polls among them.
pub const LIMITS: Limits = Limits {
    name: "the secret bridge",
    calls: 256,
    per_agent: 32,
    per_owner: 128,
    action_max: 1 << 20,
    action_wait: Duration::from_secs(10),
    answer_wait: Duration::from_secs(10),
};

/// How long it runs with no call: then it's gone, and the next call
/// starts it again.
pub const IDLE: Duration = Duration::from_secs(10 * 60);

/// The connections it keeps to services, each its caller's alone.
static KEPT: Pool<Kept> = Pool::new();

/// Serves the bridge as `started` says, until idle.
pub async fn serve(started: &link_sandbox_route::bridge::Started) -> anyhow::Result<()> {
    link_sandbox_route::bridge::serve(started, &LIMITS, IDLE, |who, call, stream| {
        handle(Granted::Yours, who, call, stream)
    })
    .await
}

/// One call on the secret route from `who`: the secret its target names
/// added to it, as its proxy was handed it, or by name, read at this call
/// from what `granted` grants `who`, so a secret or grant removed stops
/// at the next call. A call it ends without its answer, refused, unsent
/// or cut short, is a line on its error output ([`ended`]).
pub(crate) async fn handle(
    granted: Granted,
    who: Identity,
    call: Call,
    stream: link_sandbox_binding::stream::Stream,
) -> anyhow::Result<()> {
    let route = call.route.clone();
    let target = match &call.to {
        To::Request { head } => RequestHead::parse(head.as_bytes())
            .map(|request| request.target.to_string())
            .unwrap_or_default(),
        _ => String::new(),
    };
    let mut host = None;
    let carried = carry(granted, who, call, stream, &mut host).await;
    if let Err(err) = &carried {
        link_sandbox_route::bridge::note(&ended(&route, host.as_deref(), &target, err));
    }
    carried
}

/// The line saying why a call on `route` to `host` ended without its
/// answer: never its target, which holds its placeholder, nor any
/// secret, which no error of the bridge's holds.
fn ended(route: &str, host: Option<&str>, target: &str, err: &anyhow::Error) -> String {
    let mut why = format!("{err:#}");
    if !target.is_empty() {
        why = why.replace(target, "<its path>");
    }
    format!(
        "the secret bridge ended a call without its answer: route {route}, host {}, why: {why}",
        host.unwrap_or("not chosen")
    )
}

/// [`handle`]'s call, naming in `host` the host its secret's rule reaches
/// once it's found.
async fn carry(
    granted: Granted,
    who: Identity,
    call: Call,
    mut stream: link_sandbox_binding::stream::Stream,
    host: &mut Option<String>,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        call.route == "secret",
        "the secret bridge serves no route {:?}",
        call.route
    );
    let given: Given = call.read_given(&who.agent)?;
    for secret in &given.secrets {
        check(secret)?;
    }
    let To::Request { head } = &call.to else {
        bail!("a secret's call is a request");
    };
    let target = RequestHead::parse(head.as_bytes())
        .map(|request| request.target.to_string())
        .unwrap_or_default();
    let way = granted.way_out(&who, &call.upstream);
    let which = given.which(&target)?;
    let granted = std::sync::Arc::new(granted);
    let (reading, service) = (granted.clone(), who.service.clone());
    // Read off the runtime's threads: the store is a file, the Keychain
    // or the keeper.
    let (found, token) = tokio::task::spawn_blocking(move || {
        let token = std::cell::RefCell::new(None);
        let found = given.find(
            &who.agent,
            &target,
            |which| reading.to(&who.service, which),
            |host, grants| match &*reading {
                // The own access token of the caller's workload, as its
                // machine signs for it.
                Granted::Yours => {
                    let own = super::tokens::Own::new(&who.agent, host, grants);
                    let (value, ends) = own.made()?;
                    token.replace(Some((own, ends)));
                    Ok(value)
                }
                // The keeper is a user of its own, signed in nowhere.
                Granted::Kept { .. } => anyhow::bail!("a token is made by your own secret bridge"),
            },
        );
        (found, token.into_inner())
    })
    .await?;
    // Not granted its caller (any more), or not the value its
    // route was made for: refused, saying why.
    let found = match found {
        Ok(found) => found,
        Err(err) => return refuse(&mut stream, String::new(), &format!("{err:#}")).await,
    };
    let Some(secret) = found else {
        let why = "no such secret on this sandbox's proxy";
        return refuse(&mut stream, String::new(), why).await;
    };
    check(&secret)?;
    *host = Some(secret.rule.host.clone());
    let secret = &secret;
    let upstream = link_sandbox_route::dial::upstream(&call.upstream)?;
    let answered = async {
        // A socket its rule takes the secret in the first message of.
        if let Some(socket) = &secret.rule.socket
            && crate::socket::is_upgrade(head.as_bytes())
        {
            let host = socket.host.clone();
            return crate::socket::relay(stream, head.as_bytes(), secret, || async move {
                link_sandbox_route::tls::connect(&host, upstream).await
            })
            .await;
        }
        let host = secret.rule.host.clone();
        relay_to(
            stream,
            head.as_bytes(),
            Vec::new(),
            secret,
            &KEPT,
            way,
            || async move { link_sandbox_route::tls::connect(&host, upstream).await },
        )
        .await
    };
    let every = link_sandbox_binding::LOOK_EVERY;
    match (which, token) {
        (Some(which), _) => while_granted(granted, service, which, every, answered).await,
        (None, Some((own, ends))) => {
            let again = move || own.made().map(|(_, ends)| ends);
            while_made(ends, every, again, answered).await
        }
        (None, None) => answered.await,
    }
}

/// The secret named in `target` (a path on the proxy), and the path
/// after its name; None when the target names none.
pub fn named(target: &str) -> Option<(&str, &str)> {
    target.strip_prefix(PREFIX)?.split_once('/')
}

/// Whether `text` can be put in a path as it is: letters, digits, `:`,
/// `_` and `-`.
fn path_safe(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b":_-".contains(&b))
}

/// Whether `text` can be put in a header as it is: visible ASCII.
fn header_safe(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| (0x21..0x7f).contains(&b))
}

/// Whether `rest` is what `kind` lets follow a prefix.
fn rest_allowed(rest: &str, kind: SecretRest) -> bool {
    match kind {
        SecretRest::Name => !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_alphanumeric()),
        SecretRest::Path => {
            !rest.is_empty()
                && rest
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-./".contains(&b))
                && !rest
                    .split('/')
                    .any(|part| part.is_empty() || part == "." || part == "..")
        }
    }
}

/// The request line's target to send the service for `target` (the path
/// on the proxy), the real secret in place of the placeholder when it
/// goes in the path; or why not. Paths are taken as sent: an encoded or
/// relative one is refused.
pub fn rewrite(target: &str, secret: &Sealed) -> Result<String, String> {
    let rule = &secret.rule;
    let Some((name, rest)) = named(target) else {
        return Err(format!("{target} isn't on the wire"));
    };
    if name != secret.name {
        return Err(format!("no secret {name:?} on this sandbox's proxy"));
    }
    let (path, query) = match rest.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (rest, None),
    };
    let in_path = rule.header.is_none();
    if in_path && !path_safe(secret.value.expose()) {
        return Err("a secret of letters, digits, :, _ and - only".into());
    }
    let expected = secret.placeholder.expose();
    let mut shaped = false;
    for allowed in &rule.paths {
        // The part of the path standing for the secret, if the path has
        // this one's shape, and what follows the prefix.
        let (placeholder, after) = match allowed.prefix.split_once("{secret}") {
            Some((before, after_secret)) if in_path => {
                let Some(from) = path.strip_prefix(before) else {
                    continue;
                };
                // The rule's `{secret}/`: the secret is up to the next `/`.
                let Some((placeholder, _)) = from.split_once('/') else {
                    continue;
                };
                let Some(after) = from[placeholder.len()..].strip_prefix(after_secret) else {
                    continue;
                };
                (Some(placeholder), after)
            }
            Some(_) => continue,
            None => match path.strip_prefix(allowed.prefix.as_str()) {
                Some(after) if !in_path => (None, after),
                _ => continue,
            },
        };
        shaped = true;
        // Only the program given the placeholder gets the secret added:
        // on macOS anyone on this machine can reach the proxy's port. A
        // path with another's shape may still be another of the rule's.
        if let Some(placeholder) = placeholder
            && !(path_safe(placeholder)
                && link_secretive::equal(placeholder.as_bytes(), expected.as_bytes()))
        {
            continue;
        }
        if !rest_allowed(after, allowed.rest) {
            return Err(format!("{after:?} isn't a path this service's rule allows"));
        }
        let pattern = format!("{}{after}", allowed.prefix).to_ascii_lowercase();
        if rule
            .refuse
            .iter()
            .any(|refused| refused.to_ascii_lowercase() == pattern)
        {
            return Err(format!(
                "{after} would hand what its secret guards to something outside Link"
            ));
        }
        let sent = match in_path {
            true => allowed.prefix.replace("{secret}", secret.value.expose()),
            false => allowed.prefix.clone(),
        };
        return Ok(match query {
            Some(query) => format!("/{sent}{after}?{query}"),
            None => format!("/{sent}{after}"),
        });
    }
    Err(match shaped {
        true => STALE.into(),
        false => format!("{path:?} isn't a call this service's rule allows"),
    })
}

/// Why a call with another placeholder isn't made: most often one kept since
/// an earlier start, which reads like a token its service refused.
const STALE: &str = "not the placeholder this sandbox was given. The secret isn't at fault: a \
     placeholder ends with the start it was made for, so one kept in a file, such as a checkout's \
     .git/config, is refused later. Use this run's variable, and for git the service's own https:// \
     address with no header of your own";

/// Whether `name`, a header's, has a service that reads it take the call
/// for the method it names. `_` counts as `-`, as a server that hands
/// headers on as variables reads it.
fn names_a_method(name: &str) -> bool {
    [
        "x-http-method-override",
        "x-http-method",
        "x-method-override",
    ]
    .contains(&name.replace('_', "-").as_str())
}

/// The method a server may take a call for by its `query`, that the rule
/// doesn't allow: named by what [`names_a_method`] finds, by `_method` (as
/// Rails, Laravel and Symfony read it), or by `method`, where it names one
/// of HTTP's (as the Graph API reads it) and not a call of the service's
/// own. Its name is read as PHP reads it too ([`as_php_names`]), which
/// makes `_method` of others. A method named in a body isn't looked for: the rule trusts the
/// service for that, as its page says.
fn method_in_query(query: &str, allowed: impl Fn(&str) -> bool) -> Option<String> {
    query.split(['&', ';']).find_map(|pair| {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = decoded(name).to_ascii_lowercase();
        let php = as_php_names(&name);
        let method = decoded(value).trim().to_ascii_uppercase();
        let names = [name.as_str(), php.as_str()]
            .into_iter()
            .any(|name| match name {
                "_method" => true,
                "method" => HTTP_METHODS.contains(&method.as_str()),
                other => names_a_method(other),
            });
        (names && !allowed(&method)).then_some(method)
    })
}

/// The variable PHP makes of a query's `name` (its `parse_str`): cut at a
/// NUL, its leading spaces dropped, and each `.`, space and `[` that opens
/// no index written `_`.
fn as_php_names(name: &str) -> String {
    let name = name.split('\0').next().unwrap_or_default();
    let name = name.trim_start_matches(' ');
    let name = match name.contains(']') {
        true => name.to_string(),
        false => name.replacen('[', "_", 1),
    };
    name.replace(['.', ' '], "_")
}

/// The methods a `method` in a query may name that a rule can refuse.
const HTTP_METHODS: [&str; 9] = [
    "CONNECT", "DELETE", "GET", "HEAD", "OPTIONS", "PATCH", "POST", "PUT", "TRACE",
];

/// `text` of a query as a server reads it: `+` a space, `%xx` its byte,
/// and a `%` that starts neither as it is.
fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let hex = |at: usize| bytes.get(at).and_then(|b| char::from(*b).to_digit(16));
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        match (byte, hex(at + 1), hex(at + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                at += 3;
                continue;
            }
            (b'+', ..) => out.push(b' '),
            _ => out.push(byte),
        }
        at += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `host`, a rule's, with the port it's reached at.
fn reached(host: &str) -> String {
    match host.contains(':') {
        true => host.to_string(),
        false => format!("{host}:{}", link_sandbox_route::net::HTTPS),
    }
}

/// The head to send the service for the program's `head`, or why not:
/// its target rewritten ([`rewrite`]), the rule's `Host`, the secret in
/// its header if it goes in one, the rest of its headers as they are but
/// for those Link sets and a length beside a body in chunks. A header naming a method ([`names_a_method`])
/// names one the rule allows. A request its service may not read whole
/// ([`link_sandbox_route::pool::carries_another`]) is the last on its
/// connection.
pub fn prepare(head: &[u8], secret: &Sealed) -> Result<Vec<u8>, String> {
    let rule = &secret.rule;
    let request = RequestHead::parse(head)?;
    let (method, target) = (request.method, request.target);
    let allowed = |method: &str| match rule.methods.is_empty() {
        true => ["GET", "POST"].contains(&method),
        false => rule.methods.iter().any(|m| m == method),
    };
    if !allowed(method) {
        return Err(format!(
            "{method} isn't a method this service's rule allows"
        ));
    }
    if let Some((_, query)) = target.split_once('?')
        && let Some(named) = method_in_query(query, allowed)
    {
        return Err(format!(
            "{named:?} in its query isn't a method this service's rule allows"
        ));
    }
    let target = rewrite(target, secret)?;
    let mut out = format!("{method} {target} HTTP/1.1\r\nHost: {}\r\n", rule.host);
    let secret_header = rule.header.as_ref().map(|h| h.name.to_ascii_lowercase());
    // A body in chunks says where it ends itself, whatever length is said.
    let chunked = request.header("transfer-encoding").is_some();
    if !chunked {
        request.length()?;
    }
    let mut shown = false;
    for line in &request.headers {
        let name = &line.name;
        if Some(name) == secret_header.as_ref() {
            let header = rule.header.as_ref().expect("a header");
            let expected = header.filled(secret.placeholder.expose());
            if shown || !link_secretive::equal(line.value.as_bytes(), expected.as_bytes()) {
                return Err(STALE.into());
            }
            shown = true;
            continue;
        }
        if names_a_method(name) && !allowed(&line.value.to_ascii_uppercase()) {
            return Err(format!(
                "{:?} in {name} isn't a method this service's rule allows",
                line.value
            ));
        }
        match name.as_str() {
            "upgrade" => return Err("no switching protocols".into()),
            // `expect`: the proxy answers it itself.
            "host" | "authorization" | "connection" | "keep-alive" | "te" | "trailer"
            | "expect" => {}
            "content-length" if chunked => {}
            other if other.starts_with("proxy-") => {}
            _ => {
                out.push_str(line.line);
                out.push_str("\r\n");
            }
        }
    }
    if let Some(header) = &rule.header {
        if !shown {
            return Err(format!(
                "no placeholder in {}: send the header this run's variables give, or for git, use \
                 https://{}/ itself",
                header.name, rule.host
            ));
        }
        if !header_safe(secret.value.expose()) {
            return Err("a secret that can't go in a header".into());
        }
        let value = header.filled(secret.value.expose());
        out.push_str(&format!("{}: {value}\r\n", header.name));
    }
    if !link_sandbox_route::pool::carries_another(out.as_bytes()) {
        out.push_str("Connection: close\r\n");
    }
    out.push_str("\r\n");
    Ok(out.into_bytes())
}

/// One call on the route: its request's head (already read, with `rest`
/// of what came after it) prepared and sent to the rule's host over TLS
/// with the real secret, on a connection kept in `pool` from an earlier
/// call of the same caller's (`way`) if there's one, else made with
/// `connect`, then what follows (its body) and the answer copied
/// through as they come. Its verdict, allowed, is said once the service
/// answers the connection, so a long poll is in the log while it's open.
pub async fn relay_to<S, O, F, Fut>(
    mut client: S,
    head: &[u8],
    rest: Vec<u8>,
    secret: &Sealed,
    pool: &Pool<O>,
    way: WayOut,
    connect: F,
) -> anyhow::Result<()>
where
    S: AsyncRead + AsyncWrite + Verdicts + Unpin,
    O: AsyncRead + AsyncWrite + Unpin,
    F: FnOnce() -> Fut,
    Fut: Future<Output = anyhow::Result<O>>,
{
    let host = secret.rule.host.as_str();
    let to = reached(host);
    let prepared = match prepare(head, secret) {
        Ok(prepared) => prepared,
        Err(why) => return refuse(&mut client, to, &why).await,
    };
    let pooled = pool.take(&way, host);
    let mut origin = match pooled {
        Some(origin) => origin,
        None => match connect().await {
            Ok(origin) => origin,
            Err(err) => {
                client.say(&Verdict::failed(to)).await?;
                let _ = client
                    .write_all(
                        b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    )
                    .await;
                return Err(err);
            }
        },
    };
    client.say(&Verdict::allowed(to)).await?;
    origin.write_all(&prepared).await?;
    let Some(length) = link_sandbox_route::pool::request_length(&prepared) else {
        // A body without one length: to the connection's end, which
        // closes after it.
        origin.write_all(&rest).await?;
        origin.flush().await?;
        link_sandbox_route::io::joined_until_idle(
            client,
            origin,
            link_sandbox_route::io::IDLE,
            &Default::default(),
        )
        .await?;
        return Ok(());
    };
    let another = link_sandbox_route::pool::carries_another(&prepared);
    // Ended once nothing crosses either way for a while, as a tunnel is.
    let activity = link_sandbox_route::io::Activity::new();
    let reused = {
        let mut client = activity.watch(&mut client);
        let mut origin = activity.watch(&mut origin);
        let call = async {
            link_sandbox_route::pool::send_body(&mut client, &mut origin, &rest, length).await?;
            link_sandbox_route::pool::answer(&mut origin, &mut client, host, &prepared).await
        };
        link_sandbox_route::io::until_idle(&activity, call).await?
    };
    if reused && another {
        pool.put(way, host, origin);
    }
    client.shutdown().await?;
    Ok(())
}

/// Refuses the call, `why`: its verdict, to `to`, then a 403 saying why.
async fn refuse<S>(client: &mut S, to: String, why: &str) -> anyhow::Result<()>
where
    S: AsyncWrite + Verdicts + Unpin,
{
    client.say(&Verdict::refused(to)).await?;
    let body = format!("Link's sandbox: {why}\n");
    let _ = client
        .write_all(
            format!(
                "HTTP/1.1 403 Forbidden\r\nContent-Type: text/plain\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
        .await;
    bail!("refused: {why}")
}

/// An error unless the bridge can add `secret`: a name, a value, a
/// placeholder Link made, a rule it can hold to.
pub fn check(secret: &Sealed) -> anyhow::Result<()> {
    link_secret_contract::route::check_secret_name(&secret.name)?;
    anyhow::ensure!(
        !secret.value.expose().trim().is_empty(),
        "secret {} is empty",
        secret.name
    );
    secret.check_placeholder()?;
    check_rule(&secret.rule)
}

/// [`SecretRule::check`], and a secret in a path followed by its `/`.
fn check_rule(rule: &SecretRule) -> anyhow::Result<()> {
    rule.check()?;
    if rule.header.is_none() {
        for path in &rule.paths {
            anyhow::ensure!(
                path.prefix.contains("{secret}/"),
                "{:?}: {{secret}} ends a part of the path",
                path.prefix
            );
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests;
