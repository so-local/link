//! Link browser as an MCP server over stdio: a JSON-RPC message a line,
//! each way, each call answered in turn, since they all act on one page.
//! Its tools:
//!
//! - `open`: a page opened, loaded and read.
//! - `read`: the page's text, each part that can be clicked or typed
//!   into numbered (`[3]`), a part at a time (`start`).
//! - `click`, `type` and `select`: on a part, by its number.
//! - `key`, `back` and `hover`: a key pressed, the page before, the
//!   pointer moved over a part.
//! - `scroll`: the page down or up, or a part into view.
//! - `screenshot`: what the window shows, as an image.
//! - `dialog`: how the page's next confirm, prompt, or leave-page
//!   question is answered, each dismissed unless it says OK.
//! - `close`: the conversation's page closed; the profile, sign-ins and
//!   all, stays.
//!
//! Each call acts on its own conversation's page, as its `_meta` names
//! it ([`crate::Who`]).

use std::io::{BufRead, Write};
use std::sync::mpsc::RecvTimeoutError;
use std::time::Instant;

use anyhow::{Context, Result};
use link_sandbox_contract::constants::{ASKED, DESCRIBE};
use serde_json::{Value, json};

use crate::{Browser, Reading, Who, part};

/// The MCP versions it speaks, the newest first.
const VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

/// Answers the messages on `input` on `output`, until `input` ends; the
/// browser closes then, and while nobody uses it ([`Browser::rest`]).
pub fn serve(
    mut browser: Browser,
    input: impl BufRead + Send + 'static,
    mut output: impl Write,
) -> Result<()> {
    // Read on a thread of its own, one line ahead: this one, which starts
    // the browser and so must outlive it, waits for the clock too.
    let (read, lines) = std::sync::mpsc::sync_channel(0);
    std::thread::spawn(move || {
        for line in input.lines() {
            if read.send(line).is_err() {
                // The server is ending: nobody is left to answer it.
                return;
            }
        }
    });
    loop {
        let line = match browser.rests_in(Instant::now()) {
            None => lines.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(wait) => lines.recv_timeout(wait),
        };
        let line = match line {
            Ok(line) => line.context("reading a message")?,
            Err(RecvTimeoutError::Timeout) => {
                browser.rest(Instant::now());
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        };
        if line.trim().is_empty() {
            continue;
        }
        let reply = answer(&mut browser, &line);
        browser.answered();
        if let Some(reply) = reply {
            writeln!(output, "{reply}").and_then(|_| output.flush())?;
        }
    }
    browser.quit();
    Ok(())
}

/// The reply to message `line`: `None` for a notification, or a reply
/// the client sent to a request of ours (it sends none: we ask nothing).
pub fn answer(browser: &mut Browser, line: &str) -> Option<Value> {
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return Some(error(Value::Null, -32700, "not JSON".into()));
    };
    if !message.is_object() {
        return Some(error(Value::Null, -32600, "not a JSON-RPC message".into()));
    }
    let method = message.get("method").and_then(Value::as_str)?;
    let id = message.get("id")?.clone();
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    Some(match method {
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
                    "capabilities": {"tools": {},
                        "experimental": {DESCRIBE: {"calls": crate::describing::CALLS}}},
                    "serverInfo": {"name": "link-browser", "version": env!("CARGO_PKG_VERSION")},
                }),
            )
        }
        DESCRIBE => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let arguments = params.get("arguments").cloned().unwrap_or(json!({}));
            let described = crate::cli::check_call(name, &arguments)
                .map_err(anyhow::Error::from)
                .and_then(|()| browser.who(params.get("_meta")))
                .and_then(|who| {
                    let described = browser.described(&who, name, &arguments)?;
                    browser.waits(&who);
                    Ok(described)
                });
            match described {
                Ok(does) => result(id, json!({"words": does.words, "asked": does.asked})),
                Err(why) => error(id, -32602, format!("{why:#}")),
            }
        }
        "ping" => result(id, json!({})),
        "tools/list" => match offered(&browser.config.private_hosts) {
            Ok(tools) => result(id, json!({"tools": tools})),
            Err(why) => error(id, -32603, format!("{why:#}")),
        },
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let arguments = params.get("arguments").cloned().unwrap_or(json!({}));
            let known = link_browser_tool_contract::calls()
                .is_ok_and(|calls| calls.iter().any(|c| c == name));
            // A call it has, its arguments refused by their declaration
            // before its handler, and one naming no conversation refused.
            let outcome = match crate::cli::check_call(name, &arguments) {
                Ok(()) => match browser.who(params.get("_meta")) {
                    Ok(who) => match params["_meta"][ASKED].as_str() {
                        Some(asked) => match browser.still(&who, name, &arguments, asked) {
                            Ok(()) => call(browser, &who, name, &arguments, Some(asked)),
                            Err(changed) => Some(Err(changed)),
                        },
                        None => call(browser, &who, name, &arguments, None),
                    },
                    Err(refused) if known => Some(Err(refused)),
                    Err(_) => None,
                },
                Err(refused) if known => Some(Err(refused.into())),
                Err(_) => None,
            };
            let Some(outcome) = outcome else {
                return Some(error(id, -32602, format!("no tool {name:?}")));
            };
            result(
                id,
                match outcome {
                    Ok(content) => json!({"content": content}),
                    Err(err) => json!({
                        "content": [{"type": "text", "text": format!("{err:#}")}],
                        "isError": true,
                    }),
                },
            )
        }
        other => error(id, -32601, format!("no method {other:?}")),
    })
}

/// Call `name`'s content, on `who`'s page, as its question `asked`; `None`
/// for a tool it hasn't.
fn call(
    browser: &mut Browser,
    who: &Who,
    name: &str,
    arguments: &Value,
    asked: Option<&str>,
) -> Option<Result<Value>> {
    let text = |lines: Vec<String>| json!([{"type": "text", "text": noted(lines)}]);
    Some(match name {
        "open" => (|| {
            let url = string(arguments, "url")?;
            let (reading, notes) = browser.go(who, &url)?;
            Ok(json!([{"type": "text", "text": page(&reading, 0, notes)?}]))
        })(),
        "read" => (|| {
            let start = number(arguments, "start")?.unwrap_or(0) as usize;
            let (reading, notes) = browser.read(who)?;
            Ok(json!([{"type": "text", "text": page(&reading, start, notes)?}]))
        })(),
        "find" => (|| {
            let words = string(arguments, "text")?;
            let (reading, notes) = browser.read(who)?;
            Ok(json!([{"type": "text", "text": found(&reading, &words, notes)?}]))
        })(),
        "click" => (|| Ok(text(browser.click(who, part_of(arguments)?, asked)?)))(),
        "type" => (|| {
            let submit = arguments
                .get("submit")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let typed = string(arguments, "text")?;
            Ok(text(browser.type_into(
                who,
                part_of(arguments)?,
                &typed,
                submit,
                asked,
            )?))
        })(),
        "select" => (|| {
            let values: Vec<String> = arguments
                .get("values")
                .and_then(Value::as_array)
                .context("it needs 'values', the options to choose")?
                .iter()
                .map(|v| v.as_str().map(String::from).context("each value is text"))
                .collect::<Result<_>>()?;
            Ok(text(browser.select(who, part_of(arguments)?, &values)?))
        })(),
        "scroll" => (|| {
            let down = match arguments.get("direction").and_then(Value::as_str) {
                None | Some("down") => true,
                Some("up") => false,
                Some(other) => anyhow::bail!("'direction' is up or down, not {other:?}"),
            };
            Ok(text(browser.scroll(
                who,
                number(arguments, "part")?,
                down,
            )?))
        })(),
        "screenshot" => (|| {
            let (png, notes) = browser.screenshot(who)?;
            use base64::Engine;
            let data = base64::engine::general_purpose::STANDARD.encode(png);
            // An image can't be fenced: the fence's note comes before it.
            let note = crate::by_page(link_untrusted::Kind::Screenshot, "the page", "")?;
            let mut content = vec![
                json!({"type": "text", "text": note}),
                json!({"type": "image", "data": data, "mimeType": "image/png"}),
            ];
            if !notes.is_empty() {
                content.push(json!({"type": "text", "text": noted(notes)}));
            }
            Ok(Value::Array(content))
        })(),
        "key" => (|| Ok(text(browser.key(who, &string(arguments, "key")?)?)))(),
        "back" => (|| Ok(text(browser.back(who)?)))(),
        "hover" => (|| Ok(text(browser.hover(who, part_of(arguments)?)?)))(),
        "dialog" => (|| {
            let accept = arguments
                .get("accept")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let answer = arguments.get("prompt_text").and_then(Value::as_str);
            Ok(text(browser.dialog(who, accept, answer)?))
        })(),
        "close" => Ok(text(vec![match browser.close(who) {
            true => "Closed this conversation's page. The browser's sign-ins stay.".into(),
            false => "This conversation had no page open.".into(),
        }])),
        _ => return None,
    })
}

/// `notes` as an answer's lines, at most `notes_bytes` of them
/// (`browser.toml`), the rest cut and counted.
fn noted(notes: Vec<String>) -> String {
    let most = crate::settings::get().notes_bytes;
    let mut out = String::new();
    let mut cut = 0;
    for note in notes {
        if cut > 0 || out.len() + note.len() > most {
            cut += 1;
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&note);
    }
    if cut > 0 {
        out.push_str(&format!("\n[{cut} more notes cut.]"));
    }
    out
}

/// Said of a page whose text is more than a read collects.
const CUT: &str = "\n[The page is too long to read whole: only its start is here.]";

/// A read's answer: the page's title, its address, and its text from
/// `start`, with where the rest starts and what came of the call, all
/// within [`READ`] bytes but the fence's own marks. The address is the
/// page's to set (`history.pushState`), so it's fenced with its text.
fn page(reading: &Reading, start: usize, notes: Vec<String>) -> Result<String> {
    let mut out = noted(notes);
    if !out.is_empty() {
        out.push('\n');
    }
    let room = crate::settings::get()
        .read_bytes
        .saturating_sub(out.len() + 2 * reading.url.len() + reading.title.len() + 2);
    let (text, next) = part(&reading.text, start, room);
    let total = reading.text.len();
    if text.is_empty() && start > 0 {
        out.push_str(&format!(
            "[Nothing from {start}: the text is {total} bytes.]"
        ));
        return Ok(out);
    }
    // What the page says, its address and title too, fenced; the
    // browser's notes on what part it is stay outside.
    let mut said = format!("{}\n", reading.url);
    if !reading.title.is_empty() {
        said.push_str(&format!("# {}\n", reading.title));
    }
    said.push_str(text.trim_end());
    out.push_str(&crate::fencing::page_text(
        link_untrusted::Kind::Page,
        &reading.url,
        &said,
    )?);
    out.push('\n');
    // Where the part starts: `start`, moved back to a character's start.
    let from = reading.text.floor_char_boundary(start.min(total));
    match next {
        Some(next) => out.push_str(&format!(
            "\n[Bytes {from} to {next} of {total}. The rest: read again with start = {next}.]"
        )),
        None if from > 0 => {
            out.push_str(&format!("\n[Bytes {from} to {total} of {total}: the end.]"))
        }
        None => {}
    }
    if reading.cut {
        out.push_str(CUT);
    }
    Ok(out)
}

/// A find's answer: the browser's notes, then each line of the page's
/// text holding `words`, case aside, under the heading it sits below,
/// at most `find_lines` of them and `find_line_bytes` of each
/// (`browser.toml`), fenced with the page's address and title; then how
/// many lines held them. A find reads the page, so its numbers are the
/// ones a click takes next. No line holding them says where to look
/// instead.
fn found(reading: &Reading, words: &str, notes: Vec<String>) -> Result<String> {
    let settings = crate::settings::get();
    let wanted = words.to_lowercase();
    let mut out = noted(notes);
    if !out.is_empty() {
        out.push('\n');
    }
    let (mut heading, mut shown_heading) = (None, None);
    let (mut lines, mut shown, mut held) = (Vec::new(), 0, 0);
    for line in reading.text.lines().map(str::trim) {
        if line.starts_with('#') {
            heading = Some(line);
        }
        if !line.to_lowercase().contains(&wanted) {
            continue;
        }
        held += 1;
        if shown == settings.find_lines {
            continue;
        }
        if heading != shown_heading && heading != Some(line) {
            lines.extend(heading.map(String::from));
        }
        shown_heading = heading;
        lines.push(around(line, &wanted, settings.find_line_bytes));
        shown += 1;
    }
    if held == 0 {
        out.push_str(&format!(
            "[No line of the page holds {words:?}. Read the page for all of it, or take a \
             screenshot if it draws what it shows.]"
        ));
        if reading.cut {
            out.push_str(CUT);
        }
        return Ok(out);
    }
    let mut said = format!("{}\n", reading.url);
    if !reading.title.is_empty() {
        said.push_str(&format!("# {}\n", reading.title));
    }
    said.push_str(&lines.join("\n"));
    out.push_str(&crate::fencing::page_text(
        link_untrusted::Kind::Page,
        &reading.url,
        &said,
    )?);
    let more = match held > shown {
        true => format!(", the first {shown} shown"),
        false => String::new(),
    };
    out.push_str(&format!(
        "\n[{held} line{} of the page hold {words:?}{more}. The numbers are this find's: click by \
         them.]",
        if held == 1 { "" } else { "s" }
    ));
    if reading.cut {
        out.push_str(CUT);
    }
    Ok(out)
}

/// `line`, at most `most` bytes of it, kept around where `wanted` (in
/// lowercase) first is, each cut end marked `...`. Where lowercasing
/// changes the line's length, its start is kept.
fn around(line: &str, wanted: &str, most: usize) -> String {
    if line.len() <= most {
        return line.to_string();
    }
    let lower = line.to_lowercase();
    let at = match lower.len() == line.len() {
        true => lower.find(wanted).unwrap_or(0),
        false => 0,
    };
    let start = line.floor_char_boundary(at.saturating_sub(most / 3));
    let end = line.floor_char_boundary((start + most).min(line.len()));
    let mut kept = String::new();
    if start > 0 {
        kept.push_str("...");
    }
    kept.push_str(&line[start..end]);
    if end < line.len() {
        kept.push_str("...");
    }
    kept
}

fn string(arguments: &Value, key: &str) -> Result<String> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .map(String::from)
        .with_context(|| format!("it needs '{key}'"))
}

fn number(arguments: &Value, key: &str) -> Result<Option<u64>> {
    match arguments.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(n) => Ok(Some(
            n.as_u64()
                .with_context(|| format!("'{key}' is a whole number"))?,
        )),
    }
}

fn part_of(arguments: &Value) -> Result<u64> {
    number(arguments, "part")?.context("it needs 'part', a number a read gave")
}

/// The calls `actions.toml` declares, as its contract renders them.
const TEMPLATE: &str = link_browser_tool_contract::TOOLS;

/// What `open` says of the private hosts it reaches when none is named.
const NO_PRIVATE_HOST: &str = "none";

/// The tools, as `tools/list` gives them, from `actions.toml`: `open`
/// naming `private` (`--private-host`), so a model told a page on one is
/// opened calls it rather than refusing it unasked.
fn offered(private: &[String]) -> Result<Value> {
    use link_actions::tools::{Fill, Fills};
    let private = match private {
        [] => NO_PRIVATE_HOST.to_string(),
        hosts => hosts
            .iter()
            .map(|h| link_format::clean(h))
            .collect::<Vec<_>>()
            .join(", "),
    };
    let fills = Fills {
        values: [
            ("authors", Fill::Text(link_untrusted::page().into())),
            ("private", Fill::Text(private)),
        ]
        .into(),
        ..Fills::default()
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
mod tests {

    /// The declared calls, each page call saying whose words a page's
    /// are, and each title naming what the call works on.
    #[test]
    fn the_declared_tools_are_filled_as_serve_says() {
        let tools = offered(&[]).unwrap();
        let named = |name: &str| {
            tools
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["name"] == name)
                .cloned()
                .unwrap()
        };
        assert!(
            named("open")["description"]
                .as_str()
                .unwrap()
                .ends_with(link_untrusted::page())
        );
        assert_eq!(named("open")["_meta"]["link.local/summary"], json!(["url"]));
        assert_eq!(
            named("type")["_meta"]["link.local/summary"],
            json!(["part"])
        );
        assert_eq!(named("close")["annotations"]["openWorldHint"], false);
        assert_eq!(named("dialog")["annotations"]["openWorldHint"], true);
        assert_eq!(tools.as_array().unwrap().len(), 13);
    }
    use super::*;

    /// `open` says which pages of this machine and its network it opens:
    /// none, or each host `--private-host` named, so a model asked for a
    /// page on one opens it rather than refusing it from the description.
    #[test]
    fn open_names_the_private_hosts_it_reaches() {
        let open = |private: &[String]| {
            let tools = offered(private).unwrap();
            let open = tools
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["name"] == "open");
            open.unwrap()["description"].as_str().unwrap().to_string()
        };
        let none = open(&[]);
        assert!(
            none.contains("the hosts your owner allowed: none."),
            "{none}"
        );
        let named = open(&["localhost:8080".into(), "nas.lan".into()]);
        assert!(
            named.contains("the hosts your owner allowed: localhost:8080, nas.lan."),
            "{named}"
        );
    }

    #[test]
    fn a_long_page_says_where_the_rest_starts() {
        let reading = Reading {
            title: "Notes".into(),
            url: "https://example.com/".into(),
            text: "line\n".repeat(10_000),
            cut: false,
        };
        let first = page(&reading, 0, vec!["Clicked [1].".into()]).unwrap();
        // The browser's notes come first, outside the fence; the page's
        // address, which it may set, its title, and its text are inside.
        assert!(first.starts_with("Clicked [1].\n<untrusted kind=\"page\""));
        let fenced = link_untrusted::fenced(&first).unwrap();
        assert_eq!(fenced.from, "https://example.com/");
        assert!(
            fenced
                .text
                .starts_with("https://example.com/\n# Notes\nline\n"),
            "{first}"
        );
        assert!(
            first.contains("The rest: read again with start = "),
            "{first}"
        );
        let end = page(&reading, 49_000, Vec::new()).unwrap();
        assert!(end.ends_with("of 50000: the end.]"), "{end}");
        // A start inside a character says where the part really starts.
        let wide = Reading {
            title: String::new(),
            url: "https://example.com/".into(),
            text: "é".repeat(10),
            cut: false,
        };
        let mid = page(&wide, 3, Vec::new()).unwrap();
        assert!(mid.ends_with("[Bytes 2 to 20 of 20: the end.]"), "{mid}");
    }

    /// The call's notes count against a read's bytes, and past their own
    /// limit they're cut and counted, so a page's dialogs can't flood the
    /// answer.
    #[test]
    fn notes_count_against_a_read_and_are_capped() {
        let reading = Reading {
            title: "Notes".into(),
            url: "https://example.com/".into(),
            text: "line\n".repeat(10_000),
            cut: false,
        };
        let note = "n".repeat(1000);
        let flood: Vec<String> = (0..100).map(|_| note.clone()).collect();
        let answer = page(&reading, 0, flood).unwrap();
        let most = crate::settings::get().notes_bytes;
        assert!(answer.contains("more notes cut.]"), "{answer}");
        let fence = link_untrusted::fenced(&answer).unwrap();
        // The page's text, the notes and the address within the read's
        // bytes, but the fence's own marks.
        assert!(
            answer.len() - (answer.len() - answer.find("<untrusted").unwrap()) <= most + 100,
            "{}",
            answer.len()
        );
        assert!(
            fence.text.len() + most <= crate::settings::get().read_bytes + 200,
            "{}",
            fence.text.len()
        );
        let quiet = page(&reading, 0, Vec::new()).unwrap();
        let alone = link_untrusted::fenced(&quiet).unwrap();
        assert!(alone.text.len() > fence.text.len());
    }

    /// A find answers only the lines holding its words, case aside, each
    /// under its heading once, fenced as the page's; a long line is cut
    /// around the words; past `find_lines` the rest are counted; and none
    /// says where to look instead.
    #[test]
    fn a_find_answers_only_the_lines_holding_its_words() {
        let reading = Reading {
            title: "Flights".into(),
            url: "https://example.com/search".into(),
            text: "# Results\nLK101 07:15 $491 [3] link \"Book\"\nLK102 09:00 $620\n\
                   ## Help\n[9] button \"Book a call\"\nNothing here"
                .into(),
            cut: false,
        };
        let answer = found(&reading, "BOOK", vec!["Opened.".into()]).unwrap();
        assert!(
            answer.starts_with("Opened.\n<untrusted kind=\"page\""),
            "{answer}"
        );
        let fenced = link_untrusted::fenced(&answer).unwrap();
        assert_eq!(
            fenced.text,
            "https://example.com/search\n# Flights\n# Results\nLK101 07:15 $491 [3] link \
             \"Book\"\n## Help\n[9] button \"Book a call\"",
            "{answer}"
        );
        assert!(
            answer.ends_with(
                "[2 lines of the page hold \"BOOK\". The numbers are this find's: click by them.]"
            ),
            "{answer}"
        );

        let none = found(&reading, "Checkout", Vec::new()).unwrap();
        assert!(!none.contains("<untrusted"), "{none}");
        assert!(
            none.contains("No line of the page holds \"Checkout\""),
            "{none}"
        );

        let most = crate::settings::get().find_lines;
        let many = Reading {
            title: String::new(),
            url: "https://example.com/".into(),
            text: "row $1\n".repeat(most + 5),
            cut: false,
        };
        let cut = found(&many, "$1", Vec::new()).unwrap();
        let rows = link_untrusted::fenced(&cut).unwrap().text.lines().count() - 1;
        assert_eq!(rows, most, "{cut}");
        assert!(cut.contains(&format!("the first {most} shown")), "{cut}");

        let bytes = crate::settings::get().find_line_bytes;
        let long = format!("{}needle{}", "a".repeat(5 * bytes), "b".repeat(5 * bytes));
        let kept = around(&long, "needle", bytes);
        assert!(
            kept.starts_with("...") && kept.ends_with("...") && kept.contains("needle"),
            "{kept}"
        );
        assert!(kept.len() <= bytes + 6, "{}", kept.len());
        assert_eq!(around("short", "x", bytes), "short");
    }
}
