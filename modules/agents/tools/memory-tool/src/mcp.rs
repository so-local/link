//! Link Memory as an MCP server: a JSON-RPC message a line, each way,
//! answered through a [`Reader`] ([`crate::serve::session`]). Its tools,
//! each answering from what's indexed, never waiting for indexing but a
//! `list` since a time, all read-only:
//!
//! - `search`: the documents matching a query's words or its meaning,
//!   of a kind, under a folder or changed after a time, best first, up
//!   to a size in tokens and where to carry on (`next`, then `skip`), each with its kind (`file` or `conversation`), where it
//!   matched and why (`matched`); and, while embedding is behind or off,
//!   how far it got (`embedded`) or why (`semantic`).
//! - `read`: a document's text, or some of its lines, up to a size in
//!   tokens, and where to carry on (`next`); a skill's file too, by its
//!   path, though it's never indexed.
//! - `list`: the documents changed most recently, of a kind, under a
//!   folder or changed after a time; with a time, each new or changed,
//!   and what was removed after it, the folder walked first; what of it
//!   isn't known is said (`unknown`).
//! - `links`: what a document links to and what links to it, inside
//!   the folder.

use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::pages::Page;
use crate::{Filter, Index, Kind, Reader, parse_time, tokens};

/// The MCP versions it speaks, the newest first.
const VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

/// The most each call is asked for, as its declaration bounds it
/// (`actions.toml`'s `maximum`), read once from the calls it renders.
struct Bounds {
    /// The most results a search gives.
    search: usize,
    /// The most documents a list gives.
    list: usize,
    /// The most a call gives, in tokens.
    tokens: usize,
}

/// [`Bounds`], from [`TEMPLATE`].
fn bounds() -> &'static Bounds {
    static BOUNDS: std::sync::LazyLock<Bounds> = std::sync::LazyLock::new(|| {
        let template =
            link_actions::tools::Template::parse(TEMPLATE).expect("memory's tools template");
        let maximum = |call: &str, argument: &str| {
            template
                .tools
                .iter()
                .find(|tool| tool.name == call)
                .and_then(|tool| tool.input_schema["properties"][argument]["maximum"].as_u64())
                .unwrap_or_else(|| panic!("memory's {call} declares the most {argument}"))
                as usize
        };
        Bounds {
            search: maximum("search", "limit"),
            list: maximum("list", "limit"),
            tokens: maximum("search", "tokens"),
        }
    });
    &BOUNDS
}

/// The most a search or a read gives, in tokens, unless asked for
/// another, when Link doesn't say (`serve --tokens`, from the agent's
/// spec): the most any call is asked for (its declared `maximum`), under
/// what Link Harness keeps of a tool's answer (32 KiB).
pub fn tokens_max() -> usize {
    bounds().tokens
}

/// How it serves: the most a search or a read gives unless asked for
/// another.
#[derive(Clone, Debug)]
pub struct Options {
    pub tokens: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            tokens: tokens_max(),
        }
    }
}

/// The reply to message `line`, from `index`'s own reader: `None` for a
/// notification, or a reply the client sent to a request of ours (it
/// sends none: we ask nothing).
pub fn answer(index: &Index, line: &str) -> Option<Value> {
    answer_with(index.reader(), &Options::default(), line)
}

/// [`answer`], through `reader`, as `options` say.
pub fn answer_with(reader: &Reader, options: &Options, line: &str) -> Option<Value> {
    match unopened(options, line) {
        Unopened::Answered(reply) => reply,
        Unopened::Call(id, params) => Some(called(reader, options.tokens, id, &params)),
    }
}

/// A message before the index is open.
pub enum Unopened {
    /// It needs none of the index: its reply, as [`answer`]'s.
    Answered(Option<Value>),
    /// A tool's call, which only the index answers: its ID and what it
    /// asks.
    Call(Value, Value),
}

/// Message `line`, answered where no index is needed: every message but a
/// tool's call.
pub fn unopened(options: &Options, line: &str) -> Unopened {
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return Unopened::Answered(Some(error(Value::Null, -32700, "not JSON".into())));
    };
    if !message.is_object() {
        let why = "not a JSON-RPC message".into();
        return Unopened::Answered(Some(error(Value::Null, -32600, why)));
    }
    let (Some(method), Some(id)) = (
        message.get("method").and_then(Value::as_str),
        message.get("id").cloned(),
    ) else {
        return Unopened::Answered(None);
    };
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    Unopened::Answered(Some(match method {
        "tools/call" => return Unopened::Call(id, params),
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str);
            let version = VERSIONS
                .iter()
                .find(|v| Some(**v) == asked)
                .unwrap_or(&VERSIONS[0]);
            result(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "link-memory", "version": env!("CARGO_PKG_VERSION")},
                }),
            )
        }
        "ping" => result(id, json!({})),
        "tools/list" => match offered(options.tokens) {
            Ok(tools) => result(id, json!({"tools": tools})),
            Err(why) => error(id, -32603, format!("{why:#}")),
        },
        other => error(id, -32601, format!("no method {other:?}")),
    }))
}

/// The reply to call `id`, which couldn't be answered, for `why`.
pub fn failed(id: Value, why: &anyhow::Error) -> Value {
    result(
        id,
        json!({
            "content": [{"type": "text", "text": format!("{why:#}")}],
            "isError": true,
        }),
    )
}

/// The reply to call `id`, as `params` ask it.
fn called(reader: &Reader, tokens: usize, id: Value, params: &Value) -> Value {
    let name = params.get("name").and_then(Value::as_str).unwrap_or("");
    let arguments = params.get("arguments").cloned().unwrap_or(json!({}));
    // Its arguments, refused by their declaration before its handler.
    let checked = || crate::cli::check_call(name, &arguments).map_err(anyhow::Error::from);
    // Every call only reads, the index's to answer.
    if !link_memory_tool_contract::reads().is_ok_and(|reads| reads.iter().any(|r| r == name)) {
        return error(id, -32602, format!("no tool {name:?}"));
    }
    let outcome = checked().and_then(|()| {
        reader.current();
        call(reader, tokens, name, &arguments)
    });
    let outcome = outcome.and_then(|value| {
        let mut presented = value.clone();
        if name == "read"
            && let Some(presented) = presented.as_object_mut()
        {
            presented.remove("read");
        }
        let text = fenced(name, &arguments, &presented.to_string())?;
        Ok((text, value))
    });
    match outcome {
        Ok((text, value)) => result(
            id,
            json!({
                "content": [{"type": "text", "text": text}],
                "structuredContent": structured(name, value),
            }),
        ),
        Err(err) => failed(id, &err),
    }
}

/// Call `name`'s answer as its structured content: without what the
/// documents say, which only the fenced text gives (a title, a snippet,
/// a link as written, a document's text), so a client that gives a
/// model this sees none of it bare. `read`'s read receipt (`read`) stays,
/// naming its text by its digest, which a reader checks against the
/// fenced text.
fn structured(name: &str, mut value: Value) -> Value {
    if name == "read"
        && let Some(document) = value.as_object_mut()
    {
        document.remove("text");
        document.remove("title");
        return value;
    }
    let said: &[(&str, &str)] = match name {
        "search" => &[("results", "title"), ("results", "snippet")],
        "list" => &[("documents", "title"), ("removed", "title")],
        "links" => &[("to", "title"), ("from", "title"), ("missing", "target")],
        _ => return value,
    };
    if name == "links"
        && let Some(links) = value.as_object_mut()
    {
        links.remove("title");
    }
    for (list, field) in said {
        let items = value.get_mut(*list).and_then(Value::as_array_mut);
        for item in items.into_iter().flatten() {
            if let Some(item) = item.as_object_mut() {
                item.remove(*field);
            }
        }
    }
    value
}

/// `text`, call `name`'s answer, fenced as third-party text where it
/// holds what was kept (conversations, documents and their names): a
/// search's from its query, a read's and a document's links from its
/// path, a listing as the memory's.
fn fenced(name: &str, arguments: &Value, text: &str) -> Result<String> {
    use link_untrusted::Kind;
    let asked = |key: &str| arguments.get(key).and_then(Value::as_str);
    let (kind, from) = match name {
        "search" => (Kind::Search, asked("query")),
        "read" | "links" => (Kind::Document, asked("path")),
        "list" => (Kind::File, None),
        _ => return Ok(text.to_string()),
    };
    let source = link_untrusted::Source {
        kind,
        name: from.unwrap_or("your memory"),
    };
    Ok(link_untrusted::fence(source, text)?)
}

fn call(index: &Reader, most: usize, name: &str, arguments: &Value) -> Result<Value> {
    let text = |key: &str| arguments.get(key).and_then(Value::as_str);
    // A number given as another type is refused, never taken as left out.
    let number = |key: &str| -> Result<Option<usize>> {
        match arguments.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(given) => Ok(Some(
                given
                    .as_u64()
                    .with_context(|| format!("'{key}' is a whole number, not {given}"))?
                    as usize,
            )),
        }
    };
    let time = |key: &str| -> Result<Option<i64>> {
        match arguments.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Number(n)) => {
                Ok(Some(n.as_i64().with_context(|| {
                    format!("'{key}' is seconds since 1970")
                })?))
            }
            Some(Value::String(s)) => Ok(Some(parse_time(s)?)),
            Some(_) => anyhow::bail!("'{key}' is a date ('2026-09-01') or seconds since 1970"),
        }
    };
    let filter = Filter {
        kind: text("kind").map(Kind::parse).transpose()?,
        under: text("under").map(str::to_string),
        since: time("since")?,
        until: time("until")?,
    };
    let budget = number("tokens")?.unwrap_or(most).max(1);
    let page = |kind: &str| text("page").map(|page| Page::parse(page, kind)).transpose();
    Ok(match name {
        "search" => {
            let query = text("query").context("search needs a 'query'")?;
            let limit = number("limit")?.unwrap_or(10).clamp(1, bounds().search);
            let from = match page("search")? {
                Some(Page::Search { at }) => at,
                _ => 0,
            };
            // How far indexing has got, read first: what the search finds is
            // at least as current as what it says is indexed.
            let status = serde_json::to_value(index.status()?)?;
            // One more than asked for, to know whether there are more.
            let searched = index.search_from(query, filter, from, limit + 1)?;
            let mut hits = searched.hits;
            let found = hits.len();
            hits.truncate(limit);
            // Whole results while they fit beside what memory has to say, at
            // least one.
            let mut used = match &status["notices"] {
                Value::Null => 0,
                notices => tokens(&notices.to_string()),
            };
            let fit = hits
                .iter()
                .take_while(|hit| {
                    used += tokens(&serde_json::to_string(hit).unwrap_or_default());
                    used <= budget
                })
                .count()
                .max(1);
            hits.truncate(fit);
            let next = hits.last().map(|hit| Page::Search { at: hit.at }.token());
            let mut reply = json!({"results": hits});
            match (
                found > reply["results"].as_array().map_or(0, Vec::len),
                next,
            ) {
                (true, Some(next)) => reply["next"] = json!(next),
                _ if searched.beyond => reply["more"] = json!(PAST_SEARCH),
                _ => {}
            }
            if searched.stopped {
                reply["stopped"] = json!(STOPPED);
            }
            if searched.stale_evidence > 0 {
                reply["stale_evidence"] = json!(searched.stale_evidence);
            }
            // How far embedding has got, or why meaning is off.
            if let Value::Object(status) = status {
                reply.as_object_mut().expect("an object").extend(status);
            }
            reply
        }
        "read" => {
            let path = text("path").context("read needs a 'path'")?;
            let from = number("from")?.unwrap_or(1);
            // A document holds at most one line a byte.
            let lines = number("lines")?
                .map(|n| n.clamp(1, crate::limits::limits().file_max_bytes as usize));
            match index.read(path, from, lines, Some(budget))? {
                Some(document) => serde_json::to_value(document)?,
                None => anyhow::bail!("nothing at {path:?}: 'search' or 'list' give each path"),
            }
        }
        "links" => {
            let path = text("path").context("links needs a 'path'")?;
            let Some(mut links) = index.links(path)? else {
                anyhow::bail!("nothing at {path:?}: 'search' or 'list' give each path");
            };
            // Counted through `to`, `from`, then `missing`.
            let skip = number("skip")?.unwrap_or(0);
            let mut left = skip;
            left -= drain(&mut links.to, left);
            left -= drain(&mut links.from, left);
            drain(&mut links.missing, left);
            // In order: once one is cut, none after it is shown, so `next`
            // counts only what came before where it stopped.
            let mut used = 0;
            let mut cut = fit(&mut links.to, budget, &mut used);
            match cut {
                true => links.from.clear(),
                false => cut = fit(&mut links.from, budget, &mut used),
            }
            match cut {
                true => links.missing.clear(),
                false => cut = fit(&mut links.missing, budget, &mut used),
            }
            let shown = links.to.len() + links.from.len() + links.missing.len();
            let next = cut.then_some(skip + shown);
            with_next(serde_json::to_value(links)?, cut, next)
        }
        _ => {
            let limit = number("limit")?.unwrap_or(50).clamp(1, bounds().list);
            let after = match page("list")? {
                Some(Page::List { changed, path }) => Some((changed, path)),
                _ => None,
            };
            // What changed is asked of the folder as it is now: with a time,
            // it's walked first. The rest of the first page carries on.
            let since = filter.since.filter(|_| after.is_none());
            let current = since.is_none() || index.walked_now();
            // Read before the list, which is at least as current.
            let indexing = index.indexing();
            let mut unknown = Vec::new();
            if !current {
                unknown.push(NOT_WALKED.to_string());
            }
            if let Some(since) = since
                && let Some(first) = index.first_read()?.filter(|first| *first > since)
            {
                unknown.push(first_read_after(first));
            }
            let mut listing = index.list_after(
                &filter,
                after.as_ref().map(|(c, p)| (*c, p.as_str())),
                limit,
            )?;
            // What was removed first: it comes only with the first page,
            // so what's cut of it no `next` reaches. Then the documents,
            // at least one, so a `next` always moves on.
            let mut used = 0;
            let mut cut = false;
            if let Some(removed) = &mut listing.removed {
                cut |= fit(removed, budget, &mut used);
            }
            let spent = used;
            used = 0;
            cut |= fit(
                &mut listing.documents,
                budget.saturating_sub(spent),
                &mut used,
            );
            // Where it stopped, short of the size or the limit.
            let next = listing
                .documents
                .last()
                .filter(|_| cut || listing.more)
                .map(|last| {
                    Page::List {
                        changed: last.changed,
                        path: last.path.clone(),
                    }
                    .token()
                });
            let mut reply = with_next(serde_json::to_value(listing)?, cut, next);
            if let Some(indexing) = indexing {
                reply["indexing"] = serde_json::to_value(indexing)?;
            }
            if !unknown.is_empty() {
                reply["unknown"] = json!(unknown);
            }
            reply
        }
    })
}

/// Keeps the first of `items` while they fit in `budget` tokens, with
/// `used` spent before them: whether any were dropped. A page keeps its
/// first item whatever it costs, so a `next` always moves on, never
/// naming the page it's on.
fn fit<T: serde::Serialize>(items: &mut Vec<T>, budget: usize, used: &mut usize) -> bool {
    let fits = items
        .iter()
        .take_while(|item| {
            let cost = tokens(&serde_json::to_string(item).unwrap_or_default());
            let fits = *used == 0 || *used + cost <= budget;
            if fits {
                *used += cost.max(1);
            }
            fits
        })
        .count();
    let cut = fits < items.len();
    items.truncate(fits);
    cut
}

/// `reply`, saying `cut` when some of it didn't fit, and `next`, what
/// carries on (a `skip` or a `page`), when there's more.
fn with_next(mut reply: Value, cut: bool, next: Option<impl serde::Serialize>) -> Value {
    if let Some(object) = reply.as_object_mut() {
        if cut {
            object.insert("cut".into(), json!(true));
        }
        if let Some(next) = next {
            object.insert("next".into(), json!(next));
        }
    }
    reply
}

/// Drops the first `n` of `items`, at most all: how many it dropped.
fn drain<T>(items: &mut Vec<T>, n: usize) -> usize {
    let n = n.min(items.len());
    items.drain(..n);
    n
}

/// What a list since a time says when the folder wasn't read again in time
/// ([`Reader::walked_now`]).
const NOT_WALKED: &str = "memory hasn't finished reading its folder as it is now, so files added, \
     changed or removed lately may be missing from this list";

/// What a list since a time says where memory `first` read the folder, in
/// seconds since 1970, only after it.
fn first_read_after(first: i64) -> String {
    let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(first.max(0) as u64);
    format!(
        "memory first read this folder at {}: files removed before then aren't known, and one \
         changed before then may be called new",
        link_format::time::rfc3339(at)
    )
}

/// What a search says past the most it ranks, where no `next` reaches.
const PAST_SEARCH: &str =
    "more match, past the most a search goes: narrow it with 'under', 'kind' or 'since'";

/// What a search says when it stopped ranking at its deadline.
const STOPPED: &str = "the search stopped ranking at its deadline: these are the best of what \
    it ranked, and more may match: narrow it with 'under', 'kind' or 'since', or add words";

/// The calls `actions.toml` declares, as its contract renders them.
const TEMPLATE: &str = link_memory_tool_contract::TOOLS;

/// The tools, as `tools/list` gives them, from `actions.toml`.
fn offered(tokens: usize) -> Result<Value> {
    use link_actions::tools::{Fill, Fills};
    let fills = Fills {
        values: [("tokens", Fill::Text(tokens.to_string()))].into(),
        conditions: Default::default(),
    };
    link_actions::tools::offer(TEMPLATE, &fills)
}

fn result(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn error(id: Value, code: i64, message: String) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

#[cfg(test)]
mod read_receipts;

#[cfg(test)]
mod tests {
    use super::*;

    mod declared;

    /// An item past the budget alone is still kept, first on its page,
    /// so a model following `next` moves on; after it, nothing past.
    #[test]
    fn a_page_keeps_its_first_item_whatever_it_costs() {
        let mut items = vec!["x".repeat(400), "y".into(), "z".into()];
        let mut used = 0;
        assert!(fit(&mut items, 10, &mut used));
        assert_eq!(items.len(), 1);
        let mut more = vec!["w".to_string()];
        assert!(fit(&mut more, 10, &mut used));
        assert!(more.is_empty());
    }

    /// `since` as the handler reads it.
    #[test]
    fn since_is_declared_as_the_handler_reads_it() {
        let tools = offered(6000).unwrap();
        let since = &tools[1]["inputSchema"]["properties"]["since"];
        let pattern = regex::Regex::new(since["pattern"].as_str().unwrap()).unwrap();
        for good in [
            "2026-09-01",
            "2026-09-01T14:30:00Z",
            "2026-09-01 14:30",
            "1788000000",
        ] {
            assert!(pattern.is_match(good), "{good}");
            crate::reading::parse_time(good).unwrap();
        }
        for bad in ["yesterday", "2026-09", "-5", ""] {
            assert!(!pattern.is_match(bad), "{bad}");
        }
    }

    /// The declared calls as serve offers them, each limit the one the
    /// handler keeps to, and each title naming what its call works on.
    #[test]
    fn the_declared_tools_are_filled_as_serve_says() {
        let names = |tools: &Value| -> Vec<String> {
            tools
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t["name"].as_str().unwrap().to_string())
                .collect()
        };
        let tools = offered(6000).unwrap();
        assert_eq!(names(&tools), ["links", "list", "read", "search"]);
        let named = |name: &str| {
            tools
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["name"] == name)
                .cloned()
                .unwrap()
        };
        let search = named("search");
        let most = |call: &str, argument: &str| {
            named(call)["inputSchema"]["properties"][argument]["maximum"].clone()
        };
        assert_eq!(most("search", "limit"), json!(bounds().search));
        assert!(search.to_string().contains("6000 if left out"));
        // No call asks for more than the most it's given unasked: each
        // declares the same most.
        for call in ["search", "read", "list", "links"] {
            assert_eq!(most(call, "tokens"), json!(tokens_max()), "{call}");
        }
        assert_eq!(most("list", "limit"), json!(bounds().list));
        assert!(bounds().search > 0 && bounds().list >= bounds().search);
        assert_eq!(search["_meta"]["link.local/summary"], json!(["query"]));
    }

    /// A query is refused past its longest before a word of it is looked
    /// up: one service answers every agent's.
    #[test]
    fn a_query_past_its_longest_is_refused() {
        let asked = |words: usize| {
            let query = json!({"query": "word ".repeat(words)});
            crate::cli::check_call("search", &query)
        };
        asked(800).unwrap();
        asked(1000).unwrap_err();
    }
}
