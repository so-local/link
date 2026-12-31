//! The hosted model route: its key added outside the sandbox.
//!
//! A program behind a proxy reaches its provider at
//! `http://127.0.0.1:40781/_link/model` ([`link_model_contract::route::url`])
//! with a placeholder key. The proxy hands each call to this bridge,
//! which reads its request, passes it on only if it's inference (as for a
//! local model), puts the real key in, and speaks TLS to the provider
//! itself. The key is never in the sandbox: nothing there to find or send
//! elsewhere.
//!
//! A provider's own tools that run on its servers (web search, web fetch,
//! code execution, MCP servers, a URL it fetches for an image) are a
//! network of their own: through them a program allowed only its model
//! would reach the internet. Unless the policy allows them, they're
//! removed from each request, and a request asking the provider to fetch
//! a URL is refused.

use std::time::Duration;

use anyhow::bail;
use link_model_contract::policy::{self, Policy};
use link_model_contract::route::{At, Hosted, ModelKey};
use link_sandbox_route::Verdict;
use link_sandbox_route::Verdicts;
use link_sandbox_route::http::RequestHead;
use link_sandbox_route::pool::{Pool, WayOut};
use link_secretive::Duplicate;
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

mod answered;
#[cfg(test)]
mod betas;
pub(super) mod dropped;
pub(super) mod form;
pub(super) mod named;
#[cfg(test)]
mod passing;
#[cfg(test)]
mod private;
mod relaying;
pub(super) mod room;
mod shapes;
mod tools;
pub(super) use tools::only_own_tools;

#[cfg(test)]
pub(super) use relaying::relay_to;
pub use relaying::stand_in;
pub(super) use relaying::{body_within, relay_built};
pub(super) use room::Whose;
use shapes::Rules;
use tools::{brings_tools, searching, strip_server_tools};

/// The largest request body passed on (a provider's own limit is about
/// this: images and documents ride in it).
const MAX_BODY: usize = 32 * 1024 * 1024;
/// OpenRouter's header for keeping an answer for the next request that asks
/// the same, for up to a day; those of how it's kept start with it too.
const KEPT_ANSWER: &str = "X-OpenRouter-Cache";
/// How long a request's body may take to arrive.
pub(super) const BODY_TIMEOUT: Duration = Duration::from_secs(120);

/// A provider's address, and what of its API is inference.
struct Provider {
    host: &'static str,
    /// Its API's path before `/v1` (OpenRouter's is `/api/v1`).
    root: &'static str,
    allowed: &'static [(&'static str, &'static str)],
}

fn provider(name: &str) -> Option<Provider> {
    Some(match name {
        "anthropic" => Provider {
            host: "api.anthropic.com",
            root: "",
            allowed: &[
                ("POST", "/v1/messages"),
                ("POST", "/v1/messages/count_tokens"),
                ("GET", "/v1/models"),
            ],
        },
        "openai" => Provider {
            host: "api.openai.com",
            root: "",
            allowed: &[
                ("POST", "/v1/chat/completions"),
                ("POST", "/v1/responses"),
                ("POST", "/v1/embeddings"),
                ("POST", "/v1/audio/transcriptions"),
                ("GET", "/v1/models"),
            ],
        },
        "openrouter" => Provider {
            host: "openrouter.ai",
            root: "/api",
            allowed: &[
                ("POST", "/v1/chat/completions"),
                ("POST", "/v1/completions"),
                ("POST", "/v1/responses"),
                ("POST", "/v1/embeddings"),
                ("GET", "/v1/models"),
            ],
        },
        _ => return None,
    })
}

/// Whether `method` on `path` (without its `?query`) is inference at
/// `provider`: messages, completions, embeddings, a voice note's
/// transcription, the models' list. Never
/// files, batches, fine-tuning or the account. Paths are matched as sent:
/// an encoded or relative one is refused.
pub fn allowed(provider_name: &str, method: &str, path: &str) -> bool {
    let Some(provider) = provider(provider_name) else {
        return false;
    };
    if provider.allowed.contains(&(method, path)) {
        return true;
    }
    method == "GET"
        && path.strip_prefix("/v1/models/").is_some_and(|name| {
            !name.is_empty()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.:/".contains(&b))
                && !name.contains("..")
                && !name.contains("//")
        })
}

/// A request ready for the provider: its host, and the bytes to send.
#[derive(Debug)]
pub struct Prepared {
    pub host: String,
    pub bytes: Vec<u8>,
    /// What it asks, when it asks for a model's answer.
    pub asked: Option<crate::bridge::context::Asked>,
    /// The names of what was dropped from it.
    pub dropped: dropped::Dropped,
}

/// Whose rules hold for a request to `host`: the provider's that host
/// is, whatever API it's asked by, or else the one its `key` names, at an
/// address of the owner's own.
fn rules<'a>(key: &'a ModelKey, host: &str) -> Rules<'a> {
    // On a port of its own, it's still that provider's.
    let host = policy::portless(host).trim_end_matches('.');
    let is = |name: &&&str| {
        provider(name).is_some_and(|provider| {
            // OpenRouter's API is at its bare name, and could be at others.
            let bare = provider.host == "openrouter.ai";
            let under = || host.strip_suffix(provider.host)?.strip_suffix('.');
            host == provider.host || bare && under().is_some()
        })
    };
    match ["anthropic", "openai", "openrouter"].iter().find(is) {
        Some(name) => Rules {
            provider: name,
            own: false,
        },
        None => Rules {
            provider: &key.provider,
            own: true,
        },
    }
}

/// A request's body, as [`prepared`] is given it.
#[derive(Debug)]
pub enum Body {
    /// As it came.
    Bytes(Vec<u8>),
    /// Built here from a typed action, never written and read again, with
    /// the length of the request it was built from. What it asks is
    /// counted where it's built.
    Built { request: Value, length: usize },
}

impl Body {
    fn length(&self) -> usize {
        match self {
            Self::Bytes(bytes) => bytes.len(),
            Self::Built { length, .. } => *length,
        }
    }
}

/// A request's head, parsed.
struct Head<'a> {
    method: &'a str,
    path: &'a str,
    query: Option<&'a str>,
    /// Headers passed on as they are, if they're listed ([`Rules::header`]).
    kept: Vec<&'a str>,
    /// Its `Content-Type`s, which are passed on too.
    kinds: Vec<&'a str>,
    length: usize,
    /// What the program sent as its key (`x-api-key`, or a bearer
    /// token): its placeholder, if it's the program.
    credentials: Vec<&'a str>,
}

fn parse(head: &[u8], at: bool) -> Result<Head<'_>, String> {
    use link_model_contract::route::{HOSTED, HOSTED_AT, HOSTED_AT_FALLBACK};
    let request = RequestHead::parse(head)?;
    // Its route's prefix: the provider's, or an address of its own's.
    let prefixes: &[&str] = match at {
        false => &[HOSTED],
        true => &[HOSTED_AT_FALLBACK, HOSTED_AT],
    };
    let Some(rest) = prefixes.iter().find_map(|prefix| {
        request
            .target
            .strip_prefix(prefix)
            .filter(|rest| rest.is_empty() || rest.starts_with(['/', '?']))
    }) else {
        return Err(format!("{} isn't on the wire", request.target));
    };
    let (path, query) = match rest.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (rest, None),
    };
    let too_long = || format!("a body over {} MB", MAX_BODY / 1024 / 1024);
    let length = usize::try_from(request.length()?).map_err(|_| too_long())?;
    let mut head = Head {
        method: request.method,
        path,
        query,
        kept: Vec::new(),
        kinds: Vec::new(),
        length,
        credentials: Vec::new(),
    };
    for header in &request.headers {
        let value = header.value;
        match header.name.as_str() {
            "upgrade" => return Err("no switching protocols".into()),
            // What it asks couldn't be read, nor whether it may be sent.
            "content-encoding" if !matches!(&*value.to_ascii_lowercase(), "" | "identity") => {
                return Err("a compressed body (content-encoding), which can't be checked".into());
            }
            "content-encoding" => {}
            // Read above, once for all of them.
            "content-length" | "transfer-encoding" => {}
            "x-api-key" => head.credentials.push(value),
            "authorization" => head.credentials.push(
                value
                    .split_once(' ')
                    .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
                    .map_or("", |(_, token)| token.trim()),
            ),
            // Link's to set: where it goes, the key, one request.
            "host" | "expect" | "connection" | "keep-alive" | "te" | "trailer" => {}
            other if other.starts_with("proxy-") => {}
            "content-type" => {
                head.kinds.push(value);
                head.kept.push(header.line);
            }
            _ => head.kept.push(header.line),
        }
    }
    if head.length > MAX_BODY {
        return Err(too_long());
    }
    Ok(head)
}

/// The request to send `key`'s provider for `head` and `body`, at its
/// provider's address or the one of its own it's at, or why not:
/// inference only, its server-side tools removed unless allowed, the
/// real key in place of whatever the program sent. `listed`: the
/// sandbox's policy lists the hosts it may reach, so a model that
/// searches the web by nature is refused too. The body is read once and
/// written once: what's sent is what was checked, and no other copy of it
/// is left. A prompt goes only where the owner's data rule lets it.
pub fn prepared(key: &ModelKey, head: &[u8], body: Body, listed: bool) -> Result<Prepared, String> {
    prepared_under(key, head, body, listed, policy::load)
}

/// Why a prompt can't go to `provider`, or to the address of its own it's
/// `at`, under the owner's `policy` and the rule the request `asked` for itself,
/// or none.
pub(super) fn refused(
    policy: &Policy,
    provider: &str,
    at: Option<&At>,
    asked: Option<policy::Data>,
) -> Option<String> {
    let service = match at {
        Some(at) => policy::service_at(provider, &at.host),
        None => provider.to_string(),
    };
    policy::refused_for(policy, &service, asked)
}

/// The owner's policy as `load` reads it; one that can't be read says so,
/// and nothing is sent.
fn owners(load: impl FnOnce() -> anyhow::Result<Policy>) -> Result<Policy, String> {
    load().map_err(|err| format!("the model policy can't be read: {err:#}"))
}

/// [`prepared`], with the owner's policy as `load` reads it.
fn prepared_under(
    key: &ModelKey,
    head: &[u8],
    body: Body,
    listed: bool,
    load: impl FnOnce() -> anyhow::Result<Policy>,
) -> Result<Prepared, String> {
    let Some(provider) = provider(&key.provider) else {
        return Err(format!(
            "{} isn't a provider Link adds keys for",
            key.provider
        ));
    };
    let parsed = parse(head, key.at.is_some())?;
    // At an address of its own, its host and root: the provider's API,
    // inference alone, there.
    let (host, root) = match &key.at {
        Some(at) => (at.host.clone(), at.root.as_str()),
        None => (provider.host.to_string(), provider.root),
    };
    // Only the program given the placeholder gets the key added: on
    // macOS anyone on this machine can reach the proxy's port.
    let placeholder = key.placeholder.expose();
    let shown = |c: &&str| link_secretive::equal(c.as_bytes(), placeholder.as_bytes());
    if parsed.credentials.is_empty() || !parsed.credentials.iter().all(shown) {
        return Err("no key, or not the placeholder this sandbox was given".into());
    }
    if !allowed(&key.provider, parsed.method, parsed.path) {
        return Err(format!(
            "{} {} isn't inference (messages, completions, embeddings, the models' list)",
            parsed.method, parsed.path
        ));
    }
    // Every body sent is a prompt, or text of one: a chat, an embedding,
    // a count, a voice note.
    let policy = match parsed.method {
        "POST" => Some(owners(load)?),
        _ => None,
    };
    if let Some(why) = policy
        .as_ref()
        .and_then(|policy| refused(policy, &key.provider, key.at.as_deref(), None))
    {
        return Err(why);
    }
    let api =
        link_model_contract::context::Api::of(parsed.path).filter(|_| parsed.method == "POST");
    // Read as JSON to be checked, and to take what a model's request
    // asks: one that isn't JSON is refused only where it's checked.
    // OpenRouter routes by the request: whatever the program asked, only
    // hosts that keep the owner's data rule see the prompt. That is every
    // body sent to OpenRouter, at its own host or at an address of one's
    // own that is it, and a body that isn't JSON can't be made to say so.
    let rules = rules(key, &host);
    let openrouter = rules.provider == "openrouter";
    let empty = matches!(&body, Body::Bytes(bytes) if bytes.is_empty());
    let private = policy.as_ref().filter(|_| openrouter && !empty);
    // One held to a list of models is read, and written again as it was.
    let models = key.models.as_deref();
    let held = models.is_some_and(|models| models.allow.is_some()) && parsed.method == "POST";
    // A voice note is a form, checked as one. It holds no data rule, so none
    // goes to OpenRouter.
    let is_form =
        (!key.server_tools || held) && !openrouter && form::is_form(parsed.path, &parsed.kinds);
    // What it says as JSON, and its bytes where they're sent as they are.
    let mut form_kind = None;
    let mut dropped = dropped::Dropped::default();
    let built = matches!(body, Body::Built { .. });
    let length = body.length();
    let (json, mut as_it_is) = match body {
        Body::Built { request, .. } => (Some(request), None),
        // What only lists models asks nothing by its body.
        Body::Bytes(_) if !key.server_tools && !empty && parsed.method != "POST" => {
            dropped.add("body".into());
            (None, Some(Vec::new()))
        }
        Body::Bytes(bytes) if is_form => {
            let form = form::checked(Some(rules), models, &parsed.kinds, &bytes, listed)?;
            form_kind = Some(form.content_type);
            dropped = form.dropped;
            (None, Some(form.body))
        }
        Body::Bytes(bytes) if bytes.is_empty() => (None, Some(bytes)),
        Body::Bytes(bytes) if !key.server_tools || private.is_some() || held => {
            let json = serde_json::from_slice::<Value>(&bytes);
            (
                Some(json.map_err(|_| "a request body that isn't JSON")?),
                None,
            )
        }
        Body::Bytes(bytes) => {
            // A model's request says who asks too, which is held whatever
            // its key allows.
            let json = api.map(|_| serde_json::from_slice::<Value>(&bytes));
            let json = json.transpose();
            (
                json.map_err(|_| "a request body that isn't JSON")?,
                Some(bytes),
            )
        }
    };
    let is_json = json.is_some();
    let mut asked = None;
    let mut written = Vec::new();
    // Asked for a host that keeps nothing, by the owner's rule or the
    // request's own, OpenRouter keeps no answer itself.
    let mut keeps_nothing = false;
    if let Some(mut json) = json {
        if parsed.method == "POST" && (as_it_is.is_none() || held) {
            named::held(models, rules.provider, &mut json)?;
        }
        // A tool that stays may run a model of its own, as an advisor does.
        if key.server_tools && held {
            named::tools_held(models, rules.provider, &json)?;
        }
        if !key.server_tools {
            if let Some(why) = brings_tools(parsed.path, &json) {
                return Err(why);
            }
            dropped = strip_server_tools(rules, parsed.path, &mut json)?;
            if let Some(model) = searching(rules.provider, &json).filter(|_| listed) {
                return Err(format!(
                    "{model} searches the web by nature, past this sandbox's list of hosts \
                     (server-side tools are off)"
                ));
            }
        }
        if key.server_tools
            && let Some(told) = rules.hold_told(&mut json)
        {
            dropped = told;
            as_it_is = None;
        }
        if let Some(policy) = private {
            let rule = policy::data(policy);
            link_model_contract::chat::client::privacy::route_private(&mut json, rule);
            keeps_nothing = json["provider"]["zdr"] == true;
        }
        if !built {
            asked = api.and_then(|api| crate::bridge::context::Asked::of(api, &json, None));
        }
        // Always what was checked, written again, even when nothing was
        // removed: the program's own bytes could mean something else to
        // the provider's parser (a key given twice, say).
        if as_it_is.is_none() {
            written = written_from(&json, length).map_err(|e| e.to_string())?;
        }
    }
    let mut bytes = as_it_is.unwrap_or(written);
    let query = match parsed.query {
        Some(query) if key.server_tools => format!("?{query}"),
        Some(query) => rules.query(parsed.path, query, &mut dropped),
        None => String::new(),
    };
    let target = format!("{root}{}{query}", parsed.path);
    let mut out = format!("{} {target} HTTP/1.1\r\nHost: {host}\r\n", parsed.method);
    // What was read as JSON is said to be, whatever the program said.
    let kind = form_kind.or_else(|| is_json.then(|| "application/json".into()));
    if keeps_nothing {
        out.push_str(&format!("{KEPT_ANSWER}: false\r\n"));
    }
    // Anthropic's betas go as one list, whoever asked for each.
    let mut betas: Vec<&str> = Vec::new();
    // Its answer comes uncompressed, for a model's usage to be read
    // ([`crate::usage`]) and the key taken out of a refusal.
    for line in parsed.kept {
        let line_is = |name: &str| line.to_ascii_lowercase().starts_with(name);
        if line_is("accept-encoding:") || kind.is_some() && line_is("content-type:") {
            continue;
        }
        let name = line.split(':').next().unwrap_or_default().trim();
        let keeps = || {
            let start = name.get(..KEPT_ANSWER.len());
            start.is_some_and(|start| start.eq_ignore_ascii_case(KEPT_ANSWER))
        };
        if !rules.header(&key.provider, name) || keeps_nothing && keeps() {
            let name = shapes::plain(&name.to_ascii_lowercase()).to_string();
            dropped.add(format!("headers.{name}"));
            continue;
        }
        if key.provider == "anthropic" && name.eq_ignore_ascii_case("anthropic-beta") {
            betas.extend(line.split_once(':').map(|(_, value)| value));
            continue;
        }
        out.push_str(line);
        out.push_str("\r\n");
    }
    let betas = betas.join(",");
    let sent = link_model_contract::route::KeyHeader::betas(&key.provider, &key.key, Some(&betas));
    if let Some(betas) = sent {
        out.push_str(&format!("anthropic-beta: {betas}\r\n"));
    }
    out.push_str("Accept-Encoding: identity\r\n");
    if let Some(kind) = &kind {
        out.push_str(&format!("Content-Type: {kind}\r\n"));
    }
    // Written into the request as it goes, with no copy of its own. An
    // address that takes none is sent none.
    if !key.key.is_empty() {
        let header = link_model_contract::route::KeyHeader::of(&key.provider, &key.key);
        out.push_str(header.name());
        out.push_str(": ");
        out.push_str(header.prefix());
        out.push_str(key.key.expose());
        out.push_str("\r\n");
    }
    if !bytes.is_empty() || parsed.method == "POST" {
        out.push_str(&format!("Content-Length: {}\r\n", bytes.len()));
    }
    if !link_sandbox_route::pool::carries_another(head) {
        out.push_str("Connection: close\r\n");
    }
    out.push_str("\r\n");
    // Its head goes before its body where that is, with no second copy.
    bytes.reserve_exact(out.len());
    bytes.splice(0..0, out.into_bytes());
    Ok(Prepared {
        host,
        bytes,
        asked,
        dropped,
    })
}

/// `request` as JSON, in a buffer made at once for the call of `length`
/// bytes it came from, its new head too, rather than grown copy by copy.
pub(super) fn written_from(request: &Value, length: usize) -> serde_json::Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(length + HEAD_ROOM);
    serde_json::to_writer(&mut bytes, request)?;
    Ok(bytes)
}

/// Room for what a request gains here: its head, and the fields its
/// provider's API asks for.
const HEAD_ROOM: usize = 4 * 1024;

/// [`prepared`] for a body as it came, as the tests give it.
#[cfg(test)]
fn prepare(key: &ModelKey, head: &[u8], body: &[u8], listed: bool) -> Result<Prepared, String> {
    prepared(key, head, Body::Bytes(body.to_vec()), listed)
}

#[cfg(test)]
fn prepare_under(
    key: &ModelKey,
    head: &[u8],
    body: &[u8],
    listed: bool,
    load: impl FnOnce() -> anyhow::Result<Policy>,
) -> Result<Prepared, String> {
    prepared_under(key, head, Body::Bytes(body.to_vec()), listed, load)
}

/// An error unless the proxy can add `key`: a provider it knows, and a
/// placeholder Link made for it.
pub fn check_key(key: &ModelKey) -> anyhow::Result<()> {
    if provider(&key.provider).is_none() {
        bail!("{} isn't a provider Link adds keys for", key.provider);
    }
    key.check_placeholder()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// The placeholder `key()`'s program is given for its run.
    const PLACEHOLDER: &str = "sk-link-wire-00112233445566778899aabbccddeeff";

    pub(in crate::bridge) fn key(provider: &str) -> ModelKey {
        ModelKey {
            provider: provider.into(),
            key: "sk-real-key".to_string().into(),
            placeholder: PLACEHOLDER.to_string().into(),
            server_tools: false,
            at: None,
            models: None,
        }
    }

    /// `head` with the placeholder the program is given for `key()`'s
    /// key, in place of any other it names, or added.
    pub(in crate::bridge) fn wired(head: &[u8]) -> Vec<u8> {
        let placeholder = PLACEHOLDER;
        let text = String::from_utf8_lossy(head)
            .replace("sk-ant-api03-link-wire", placeholder)
            .replace("sk-or-v1-link-wire", placeholder);
        if text.to_ascii_lowercase().contains("x-api-key:")
            || text.to_ascii_lowercase().contains("authorization:")
        {
            return text.into_bytes();
        }
        let (line, rest) = text.split_once("\r\n").unwrap_or((&text, ""));
        format!("{line}\r\nx-api-key: {placeholder}\r\n{rest}").into_bytes()
    }

    /// A key comes with its program's placeholder, one Link made.
    #[test]
    fn a_key_without_a_placeholder_link_made_is_refused() {
        check_key(&key("anthropic")).unwrap();
        for placeholder in ["", "sk-link-wire-", "sk-real-key"] {
            let unplaced = ModelKey {
                placeholder: placeholder.to_string().into(),
                ..key("anthropic")
            };
            assert!(check_key(&unplaced).is_err(), "{placeholder:?}");
        }
    }

    /// Only the program given the placeholder gets the key added: none,
    /// another placeholder, or the real key itself is refused.
    #[test]
    fn only_the_placeholder_gets_the_key() {
        let placeholder = PLACEHOLDER;
        // Made for the same key, by another run or holder.
        let another = link_model_contract::route::placeholder(
            &link_sandbox_route::Placeholders::new().unwrap(),
            &key("anthropic").key,
        );
        for credential in [
            String::new(),
            ["x-api-key: ", another.expose(), "\r\n"].concat(),
            "x-api-key: sk-ant-api03-link-wire\r\n".into(),
            "x-api-key: sk-real-key\r\n".into(),
            format!("x-api-key: {placeholder}x\r\n"),
            format!("x-api-key: {placeholder}\r\nAuthorization: Bearer other\r\n"),
            format!("Authorization: Basic {placeholder}\r\n"),
        ] {
            let head = format!(
                "POST /_link/model/v1/messages HTTP/1.1\r\n{credential}Content-Length: 2\r\n\r\n"
            );
            let err = prepare(&key("anthropic"), head.as_bytes(), b"{}", false).unwrap_err();
            assert!(err.contains("placeholder"), "{credential:?}: {err}");
        }
        for credential in [
            format!("x-api-key: {placeholder}"),
            format!("Authorization: Bearer {placeholder}"),
            format!("authorization: bearer  {placeholder} "),
        ] {
            let head = format!(
                "POST /_link/model/v1/messages HTTP/1.1\r\n{credential}\r\nContent-Length: 2\r\n\r\n"
            );
            assert!(
                prepare(&key("anthropic"), head.as_bytes(), b"{}", false).is_ok(),
                "{credential}"
            );
        }
    }

    pub(super) fn sent(prepared: &Prepared) -> String {
        String::from_utf8(prepared.bytes.clone()).unwrap()
    }

    /// A model's request is taken part by part before it's sent, as it's
    /// checked or passed as it is; anything else isn't.
    #[test]
    fn a_models_request_is_taken_part_by_part() {
        let head = b"POST /_link/model/v1/messages HTTP/1.1\r\nContent-Length: 1\r\n\r\n";
        let body = serde_json::to_vec(&serde_json::json!({
            "model": "claude-opus-5-6",
            "system": "Be brief.",
            "tools": [{"name": "read", "input_schema": {}}],
            "messages": [{"role": "user", "content": "hi"}]
        }))
        .unwrap();
        for server_tools in [false, true] {
            let key = ModelKey {
                server_tools,
                ..key("anthropic")
            };
            let asked = prepare(&key, &wired(head), &body, false)
                .unwrap()
                .asked
                .expect("asked");
            assert_eq!(asked.model.as_deref(), Some("claude-opus-5-6"));
            assert!(asked.chat.starts_with("opening-"));
            let paths: Vec<&str> = asked.parts.iter().map(|p| p.path.as_str()).collect();
            assert_eq!(paths, ["tools/read", "instructions", "conversation/user"]);
        }
        let models = b"GET /_link/model/v1/models HTTP/1.1\r\n\r\n";
        assert!(
            prepare(&key("anthropic"), &wired(models), &[], false)
                .unwrap()
                .asked
                .is_none()
        );
        // One that isn't JSON can't be checked, so it's refused, whatever its
        // key allows.
        let allowing = ModelKey {
            server_tools: true,
            ..key("anthropic")
        };
        for path in ["messages", "responses", "chat/completions"] {
            let key = ModelKey {
                provider: match path {
                    "messages" => "anthropic".into(),
                    _ => "openai".into(),
                },
                ..Duplicate::duplicate(&allowing)
            };
            let head = format!("POST /_link/model/v1/{path} HTTP/1.1\r\nContent-Length: 1\r\n\r\n");
            let Err(why) = prepare(&key, &wired(head.as_bytes()), b"not json", false) else {
                panic!("{path} passed");
            };
            assert_eq!(why, "a request body that isn't JSON");
        }
    }

    /// A program cannot loosen the data rule: OpenRouter is asked for hosts
    /// that never train on the prompt, whatever the program's request said.
    #[test]
    fn a_request_to_openrouter_denies_data_collection_whatever_it_asked() {
        let head =
            wired(b"POST /_link/model/v1/chat/completions HTTP/1.1\r\nContent-Length: 1\r\n\r\n");
        let body = serde_json::to_vec(&serde_json::json!({
            "model": "moonshotai/kimi-k3.1-pro",
            "provider": {"data_collection": "allow"},
            "messages": [{"role": "user", "content": "hi"}]
        }))
        .unwrap();
        for server_tools in [false, true] {
            let key = ModelKey {
                server_tools,
                ..key("openrouter")
            };
            let prepared = prepare(&key, &head, &body, false).unwrap();
            let sent = sent(&prepared);
            assert!(sent.contains("\"data_collection\":\"deny\""), "{sent}");
            assert!(!sent.contains("allow"), "{sent}");
        }
    }

    /// Every body to OpenRouter carries the rule, embeddings included, and a
    /// body that can't be read as JSON is refused, never passed on.
    #[test]
    fn openrouter_embeddings_carry_the_rule_and_a_body_that_is_not_json_is_refused() {
        let head = wired(b"POST /_link/model/v1/embeddings HTTP/1.1\r\nContent-Length: 1\r\n\r\n");
        let body = br#"{"model":"m","input":["hi"],"provider":{"data_collection":"allow"},"provider":{"data_collection":"allow"}}"#;
        for server_tools in [false, true] {
            let key = ModelKey {
                server_tools,
                ..key("openrouter")
            };
            let sent = sent(&prepare(&key, &head, body, false).unwrap());
            assert!(sent.contains("\"data_collection\":\"deny\""), "{sent}");
            assert!(!sent.contains("allow"), "{sent}");
            assert!(prepare(&key, &head, b"not json", false).is_err());
        }
    }

    /// The owner's policy, its `[filter]` holding `filter`.
    fn under(filter: &str) -> impl Fn() -> anyhow::Result<Policy> {
        let text = format!("schema = 1\n[filter]\n{filter}\n");
        move || policy::parse(&text)
    }

    /// Every body a program sends a direct provider is held to the owner's
    /// data rule: refused under `zero_retention` until its own agreement is
    /// confirmed, and sent as it was under the other rules.
    #[test]
    fn a_direct_providers_prompts_are_held_to_the_data_rule() {
        let sends = |provider: &str, path: &str, filter: &str| {
            let head = wired(
                format!("POST /_link/model{path} HTTP/1.1\r\nContent-Length: 1\r\n\r\n").as_bytes(),
            );
            let key = ModelKey {
                server_tools: true,
                ..key(provider)
            };
            let body = br#"{"model": "m"}"#;
            prepare_under(&key, &head, body, false, under(filter)).map(|_| ())
        };
        let strict = "data = \"zero_retention\"";
        for (provider, other) in [("anthropic", "openai"), ("openai", "anthropic")] {
            for (_, path) in super::provider(provider)
                .unwrap()
                .allowed
                .iter()
                .filter(|(method, _)| *method == "POST")
            {
                let why = sends(provider, path, strict).unwrap_err();
                assert!(why.contains("let it keep your prompts"), "{path}: {why}");
                let agreed =
                    |name: &str| format!("{strict}\nzero_retention_agreements = [\"{name}\"]");
                sends(provider, path, &agreed(provider)).unwrap();
                sends(provider, path, &agreed(other)).unwrap_err();
                for data in ["no_training", "training_allowed"] {
                    sends(provider, path, &format!("data = \"{data}\"")).unwrap();
                }
            }
            // The models' list holds no prompt.
            let list = wired(b"GET /_link/model/v1/models HTTP/1.1\r\n\r\n");
            prepare_under(&key(provider), &list, b"", false, under(strict)).unwrap();
        }
        sends("openrouter", "/v1/chat/completions", strict).unwrap();
        // A policy that can't be read sends nothing.
        let head = wired(b"POST /_link/model/v1/messages HTTP/1.1\r\nContent-Length: 1\r\n\r\n");
        let unread = || anyhow::bail!("reading it");
        let why = prepare_under(&key("anthropic"), &head, b"{}", false, unread).unwrap_err();
        assert!(why.contains("can't be read"), "{why}");
    }

    /// An address of its own is judged by its host, whatever API it speaks.
    #[test]
    fn an_address_of_its_own_is_held_to_the_data_rule_by_its_host() {
        let strict = |agreed: &str| {
            format!("data = \"zero_retention\"\nzero_retention_agreements = [\"{agreed}\"]")
        };
        let head =
            wired(b"POST /_link/model-at/v1/responses HTTP/1.1\r\nContent-Length: 1\r\n\r\n");
        for (agreed, url, sent) in [
            ("openai", "https://eu.api.openai.com/v1", true),
            ("openai", "https://gw.example/v1", false),
            ("gw.example", "https://gw.example/v1", true),
            ("other.example", "https://gw.example/v1", false),
        ] {
            let key = ModelKey {
                at: Some(Box::new(At::new("openai", url).unwrap())),
                ..key("openai")
            };
            let asked = prepare_under(&key, &head, b"{}", false, under(&strict(agreed)));
            assert_eq!(asked.is_ok(), sent, "{agreed} {url}");
            if let Err(why) = asked {
                assert!(why.contains("the terms of gw.example"), "{why}");
            }
        }
        // One that takes no key, and a voice note's form, are held to it too.
        let voice = wired(
            b"POST /_link/model-at/v1/audio/transcriptions HTTP/1.1\r\nContent-Type: multipart/form-data; boundary=b\r\nContent-Length: 1\r\n\r\n",
        );
        let mut at = At::new("openai", "https://gw.example/v1").unwrap();
        at.keyless = true;
        let keyless = ModelKey {
            at: Some(Box::new(at)),
            ..key("openai")
        };
        for head in [&head, &voice] {
            let filter = strict("other.example");
            let rule = under(&filter);
            let why = prepare_under(&keyless, head, b"{}", false, rule).unwrap_err();
            assert!(why.contains("the terms of gw.example"), "{why}");
        }
    }

    /// A model at an address of its own (a provider a module adds, a `base_url`) is
    /// sent to its host under its root, inference alone, its provider's
    /// server tools removed, as a provider's own is: never its files or
    /// its account, and never on the provider's route.
    #[test]
    fn a_model_at_its_own_address_passes_inference_only() {
        let at =
            link_model_contract::route::At::new("openai", "https://gw.example/openai/v1").unwrap();
        let key = ModelKey {
            at: Some(at.into()),
            ..key("openai")
        };
        let body = serde_json::to_vec(&serde_json::json!({
            "model": "gpt-6.2-sol",
            "tools": [{"type": "web_search"}, {"type": "function", "function": {"name": "read"}}],
            "messages": [{"role": "user", "content": "hi"}]
        }))
        .unwrap();
        let head = |route: &str, path: &str| {
            wired(format!("POST {route}{path} HTTP/1.1\r\nContent-Length: 1\r\n\r\n").as_bytes())
        };
        for route in ["/_link/model-at", "/_link/model-at-fallback"] {
            let prepared = prepare(&key, &head(route, "/v1/chat/completions"), &body, false)
                .unwrap_or_else(|why| panic!("{route}: {why}"));
            let sent = sent(&prepared);
            assert_eq!(prepared.host, "gw.example");
            assert!(
                sent.starts_with(
                    "POST /openai/v1/chat/completions HTTP/1.1\r\nHost: gw.example\r\n"
                ),
                "{sent}"
            );
            assert!(sent.contains("Authorization: Bearer sk-real-key"), "{sent}");
            assert!(!sent.contains("web_search"), "{sent}");
            assert!(sent.contains("\"read\""), "{sent}");
        }
        // Not inference, or not on its own route: refused.
        for (route, path) in [
            ("/_link/model-at", "/v1/files"),
            ("/_link/model-at", "/v1/fine_tuning/jobs"),
            ("/_link/model-at", "/v1/organization/costs"),
            ("/_link/model", "/v1/chat/completions"),
            ("/_link/model-attic", "/v1/chat/completions"),
        ] {
            assert!(
                prepare(&key, &head(route, path), &body, false).is_err(),
                "{route}{path}"
            );
        }
    }

    #[test]
    fn only_inference_passes() {
        for (provider, method, path) in [
            ("anthropic", "POST", "/v1/messages"),
            ("anthropic", "POST", "/v1/messages/count_tokens"),
            ("anthropic", "GET", "/v1/models"),
            ("anthropic", "GET", "/v1/models/claude-opus-5-6"),
            ("openai", "POST", "/v1/responses"),
            ("openai", "POST", "/v1/chat/completions"),
            ("openai", "POST", "/v1/audio/transcriptions"),
            ("openrouter", "POST", "/v1/chat/completions"),
            ("openrouter", "GET", "/v1/models/anthropic/claude-opus-5.6"),
        ] {
            assert!(
                allowed(provider, method, path),
                "{provider} {method} {path}"
            );
        }
        for (provider, method, path) in [
            ("anthropic", "POST", "/v1/messages/batches"),
            ("anthropic", "POST", "/v1/files"),
            ("anthropic", "GET", "/v1/messages"),
            ("anthropic", "POST", "/v1/messages/../files"),
            ("anthropic", "GET", "/v1/models/../files"),
            ("anthropic", "GET", "/v1/models/"),
            ("openai", "POST", "/v1/files"),
            ("openai", "POST", "/v1/audio/speech"),
            ("openrouter", "POST", "/v1/audio/transcriptions"),
            ("openai", "POST", "/v1/fine_tuning/jobs"),
            ("openai", "DELETE", "/v1/models/ft:x"),
            ("openrouter", "GET", "/v1/credits"),
            ("openrouter", "POST", "/v1/keys"),
            ("ollama", "POST", "/v1/chat/completions"),
        ] {
            assert!(
                !allowed(provider, method, path),
                "{provider} {method} {path}"
            );
        }
    }

    #[test]
    fn the_real_key_replaces_the_placeholder() {
        let head = b"POST /_link/model/v1/messages?beta=true HTTP/1.1\r\n\
            Host: 127.0.0.1:40781\r\nx-api-key: sk-ant-api03-link-wire\r\n\
            anthropic-version: 2023-06-01\r\nConnection: keep-alive\r\n\
            Content-Length: 2\r\n\r\n";
        let prepared = prepare(&key("anthropic"), &wired(head), b"{}", false).unwrap();
        assert_eq!(prepared.host, "api.anthropic.com");
        assert_eq!(
            sent(&prepared),
            "POST /v1/messages?beta=true HTTP/1.1\r\nHost: api.anthropic.com\r\n\
             anthropic-version: 2023-06-01\r\nAccept-Encoding: identity\r\n\
             Content-Type: application/json\r\nx-api-key: sk-real-key\r\nContent-Length: 2\r\n\r\n{}"
        );
        let head = b"GET /_link/model/v1/models HTTP/1.1\r\n\
            Authorization: Bearer sk-or-v1-link-wire\r\n\r\n";
        let prepared = prepare(&key("openrouter"), &wired(head), b"", false).unwrap();
        assert_eq!(prepared.host, "openrouter.ai");
        assert_eq!(
            sent(&prepared),
            "GET /api/v1/models HTTP/1.1\r\nHost: openrouter.ai\r\n\
             Accept-Encoding: identity\r\nAuthorization: Bearer sk-real-key\r\n\r\n"
        );
    }

    #[test]
    fn requests_that_arent_inference_are_refused() {
        for head in [
            &b"POST /_link/model/v1/files HTTP/1.1\r\nContent-Length: 2\r\n\r\n"[..],
            b"POST /v1/messages HTTP/1.1\r\nContent-Length: 2\r\n\r\n",
            b"POST /_link/model/v1/messages HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n",
            b"GET /_link/model/v1/models HTTP/1.1\r\nUpgrade: websocket\r\n\r\n",
            b"POST /_link/model/v1/messages HTTP/2\r\n\r\n",
            b"POST /_link/model/v1/messages HTTP/1.1\r\nA: b\r\n x-api-key: k\r\n\r\n",
            // A length hidden where a server that ends a line at a bare \n
            // would read it.
            b"POST /_link/model/v1/messages HTTP/1.1\r\nA: b\nContent-Length: 0\r\n\r\n",
            b"POST /_link/model/v1/messages HTTP/1.1\r\nA: b\0\r\n\r\n",
        ] {
            assert!(
                prepare(&key("anthropic"), &wired(head), b"{}", false).is_err(),
                "{}",
                String::from_utf8_lossy(head)
            );
        }
        let head = b"POST /_link/model/v1/messages HTTP/1.1\r\nContent-Length: 3\r\n\r\n";
        assert!(
            prepare(&key("anthropic"), &wired(head), b"a=b", false).is_err(),
            "not JSON"
        );
    }
}
