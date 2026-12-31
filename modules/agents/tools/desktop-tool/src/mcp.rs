//! Link desktop as an MCP server over stdio: a JSON-RPC message a line,
//! each way, each call answered in turn, since they all act on one
//! desktop. Its tools: `screenshot`, `click`, `type`, `key`, `scroll`
//! and `drag`, at the screenshot's own pixels.

use std::io::{BufRead, Write};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::{Button, Desktop, Scroll};

/// The MCP versions it speaks, the newest first.
const VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

/// Answers the messages on `input` on `output`, until `input` ends.
pub fn serve(mut desktop: Desktop, input: impl BufRead, mut output: impl Write) -> Result<()> {
    for line in input.lines() {
        let line = line.context("reading a message")?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = answer(&mut desktop, &line) {
            writeln!(output, "{reply}").and_then(|_| output.flush())?;
        }
    }
    Ok(())
}

/// The reply to message `line`: `None` for a notification.
pub fn answer(desktop: &mut Desktop, line: &str) -> Option<Value> {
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
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "link-desktop", "version": env!("CARGO_PKG_VERSION")},
                }),
            )
        }
        "ping" => result(id, json!({})),
        "tools/list" => match offered() {
            Ok(tools) => result(id, json!({"tools": tools})),
            Err(why) => error(id, -32603, format!("{why:#}")),
        },
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let arguments = params.get("arguments").cloned().unwrap_or(json!({}));
            // A call it has, its arguments refused by their declaration
            // before its handler, and a pixel off the desktop by its size,
            // however far off, before the declaration's bound, which holds
            // both axes to the larger side, would.
            let checked = match PIXELS.iter().find_map(|key| off_desktop(&arguments, key)) {
                Some(off) => Err(anyhow::anyhow!(off)),
                None => crate::cli::check_call(name, &arguments).map_err(anyhow::Error::from),
            };
            let outcome = match checked {
                Ok(()) => call(desktop, name, &arguments),
                Err(refused)
                    if link_desktop_tool_contract::calls()
                        .is_ok_and(|calls| calls.iter().any(|c| c == name)) =>
                {
                    Some(Err(refused))
                }
                Err(_) => None,
            };
            let Some(outcome) = outcome else {
                return Some(error(id, -32602, format!("no tool {name:?}")));
            };
            // A display started again since the last call: said in this
            // one, since what the model left on it is gone.
            let restarted = desktop
                .restarted()
                .then(|| json!({"type": "text", "text": RESTARTED}));
            result(
                id,
                match outcome {
                    Ok(content) => json!({"content": restarted.into_iter()
                        .chain(content.as_array().cloned().unwrap_or_default())
                        .collect::<Vec<_>>()}),
                    Err(err) => json!({
                        "content": restarted.into_iter()
                            .chain([json!({"type": "text", "text": format!("{err:#}")})])
                            .collect::<Vec<_>>(),
                        "isError": true,
                    }),
                },
            )
        }
        other => error(id, -32601, format!("no method {other:?}")),
    })
}

/// What a call says when the display was started again before it.
const RESTARTED: &str = "The desktop was started again before this call: the programs that \
    were on it ended, and its windows are gone. Start them again with run.";

/// What a screenshot of an empty desktop says, in place of its picture.
const NOTHING_SHOWN: &str = "Nothing is on the screen: no window is open, so there's no picture. \
    Start the program with run in one background command, its server too if it has one, give it \
    a moment, then take another screenshot. If it was started, read that command's output.";

/// What goes before a picture that is all one colour.
const ALL_ONE_COLOUR: &str = "The whole screen is one colour: a window is open and has drawn \
    nothing yet. Don't send this as a result: wait and take another, or read its command's output.";

/// Call `name`'s content; `None` for a tool it hasn't.
fn call(desktop: &mut Desktop, name: &str, arguments: &Value) -> Option<Result<Value>> {
    let said = |text: String| json!([{"type": "text", "text": text}]);
    const SEE: &str = "A screenshot shows what came of it.";
    Some(match name {
        "screenshot" => (|| {
            let shot = desktop.screenshot()?;
            let (width, height) = (shot.width, shot.height);
            // A black picture alone says nothing, and gets sent on as if
            // it showed something.
            if shot.flat && !shot.windows {
                return Ok(said(NOTHING_SHOWN.into()));
            }
            use base64::Engine;
            let data = base64::engine::general_purpose::STANDARD.encode(shot.png);
            // What the screen shows is what its programs drew: the
            // fence's note comes first, as an image can't be fenced.
            let source = link_untrusted::Source {
                kind: link_untrusted::Kind::Screenshot,
                name: "the desktop",
            };
            let mut note =
                link_untrusted::fence(source, &format!("The desktop, {width} by {height}."))?;
            if shot.flat {
                note = format!("{ALL_ONE_COLOUR}\n{note}");
            }
            Ok(json!([
                {"type": "text", "text": note},
                {"type": "image", "data": data, "mimeType": "image/png"},
            ]))
        })(),
        "click" => (|| {
            let (x, y) = coordinate(arguments, "coordinate")?;
            let button = match arguments.get("button").and_then(Value::as_str) {
                None | Some("left") => Button::Left,
                Some("right") => Button::Right,
                Some("middle") => Button::Middle,
                Some(other) => bail!("'button' is left, right, or middle, not {other:?}"),
            };
            let double = arguments
                .get("double")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            desktop.click(x, y, button, double)?;
            let how = if double { "Double-clicked" } else { "Clicked" };
            Ok(said(format!("{how} at ({x}, {y}). {SEE}")))
        })(),
        "type" => (|| {
            let text = arguments
                .get("text")
                .and_then(Value::as_str)
                .context("it needs 'text'")?;
            desktop.type_text(text)?;
            Ok(said(format!(
                "Typed {} characters where the keyboard's focus is. {SEE}",
                text.chars().count()
            )))
        })(),
        "key" => (|| {
            let keys = arguments
                .get("text")
                .and_then(Value::as_str)
                .context("it needs 'text', the keys, such as ctrl+c or Return")?;
            desktop.key(keys)?;
            Ok(said(format!("Pressed {keys}. {SEE}")))
        })(),
        "scroll" => (|| {
            let way = match arguments.get("scroll_direction").and_then(Value::as_str) {
                None | Some("down") => Scroll::Down,
                Some("up") => Scroll::Up,
                Some("left") => Scroll::Left,
                Some("right") => Scroll::Right,
                Some(other) => {
                    bail!("'scroll_direction' is up, down, left or right, not {other:?}")
                }
            };
            let at = match arguments.get("coordinate") {
                None => None,
                Some(_) => Some(coordinate(arguments, "coordinate")?),
            };
            let clicks = match arguments.get("scroll_amount").and_then(Value::as_u64) {
                Some(clicks) => u32::try_from(clicks)?,
                None => crate::limits::limits().scroll_clicks,
            };
            desktop.scroll(at, way, clicks)?;
            Ok(said(format!("Scrolled. {SEE}")))
        })(),
        "drag" => (|| {
            let from = coordinate(arguments, "start_coordinate")?;
            let to = coordinate(arguments, "coordinate")?;
            desktop.drag(from, to)?;
            Ok(said(format!(
                "Dragged from ({}, {}) to ({}, {}). {SEE}",
                from.0, from.1, to.0, to.1
            )))
        })(),
        _ => return None,
    })
}

/// The arguments that are pixels, `[x, y]`, in the calls that take one.
const PIXELS: [&str; 2] = ["coordinate", "start_coordinate"];

/// Why argument `key` is off the desktop, if it's a pixel, two whole
/// numbers, past its edge: the declaration bounds both axes by the larger
/// side, so a y past the height is refused here, by name, and any pixel
/// past an edge says the desktop's size, as its docs promise.
fn off_desktop(arguments: &Value, key: &str) -> Option<String> {
    let pixel = arguments.get(key)?.as_array()?;
    let [x, y] = pixel.as_slice() else {
        return None;
    };
    let (x, y) = (x.as_u64()?, y.as_u64()?);
    let (width, height) = crate::limits::size();
    (x >= u64::from(width) || y >= u64::from(height))
        .then(|| format!("'{key}' [{x}, {y}] is off the desktop, which is {width} by {height}"))
}

/// Argument `key`, a pixel as `[x, y]`, on the desktop
/// ([`off_desktop`]).
fn coordinate(arguments: &Value, key: &str) -> Result<(u16, u16)> {
    if let Some(off) = off_desktop(arguments, key) {
        bail!(off);
    }
    let axis = |n: usize| {
        arguments
            .get(key)
            .and_then(|pixel| pixel.get(n))
            .and_then(Value::as_u64)
            .and_then(|n| u16::try_from(n).ok())
    };
    let (Some(x), Some(y)) = (axis(0), axis(1)) else {
        bail!("it needs '{key}', [x, y], a pixel of the screenshot");
    };
    Ok((x, y))
}

/// The calls `actions.toml` declares, as its contract renders them.
const TEMPLATE: &str = link_desktop_tool_contract::TOOLS;

/// The tools, as `tools/list` gives them, from `actions.toml`.
pub(crate) fn offered() -> anyhow::Result<Value> {
    link_actions::tools::offer(TEMPLATE, &link_actions::tools::Fills::default())
}

fn result(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn error(id: Value, code: i64, message: String) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The declared calls, in computer use's shapes: a pixel `[x, y]`,
    /// a drag's `start_coordinate` and `coordinate`, a key's `text`, a
    /// scroll's `scroll_direction` and `scroll_amount`; each title naming
    /// what its call works on.
    #[test]
    fn the_declared_tools_are_offered() {
        let tools = offered().unwrap();
        let named = |name: &str| {
            tools
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["name"] == name)
                .cloned()
                .unwrap()
        };
        assert_eq!(
            named("drag")["inputSchema"]["required"],
            json!(["coordinate", "start_coordinate"])
        );
        assert_eq!(
            named("click")["_meta"]["link.local/summary"],
            json!(["coordinate"])
        );
        assert_eq!(named("key")["inputSchema"]["required"], json!(["text"]));
        let scroll = &named("scroll")["inputSchema"]["properties"];
        assert!(scroll["scroll_direction"].is_object() && scroll["scroll_amount"].is_object());
        assert!(named("type").get("_meta").is_none());
        assert_eq!(named("screenshot")["annotations"]["readOnlyHint"], true);
        // Each pixel a call takes is two axes, each at most the larger
        // side of the desktop less one, as `limits.toml` sizes it.
        let (width, height) = crate::limits::size();
        for (call, key) in [
            ("click", "coordinate"),
            ("scroll", "coordinate"),
            ("drag", "start_coordinate"),
            ("drag", "coordinate"),
        ] {
            let schema = &named(call)["inputSchema"]["properties"][key];
            assert_eq!(schema["minItems"], 2, "{call} {key}");
            assert_eq!(schema["maxItems"], 2, "{call} {key}");
            assert_eq!(
                schema["items"]["maximum"],
                json!(width.max(height) - 1),
                "{call} {key}"
            );
        }
        assert!(named("type")["inputSchema"]["properties"]["text"]["maxLength"].is_u64());
        // No window manager runs, so no key closes a window.
        assert!(!tools.to_string().contains("alt+F4"));
    }

    /// A call's arguments are held to their declaration before the
    /// display is reached, which here would fail: no X server is there.
    /// A name it has no call by stays a protocol error.
    #[test]
    fn a_call_breaking_its_declaration_is_refused_before_the_display() {
        let home = link_test_kit::TempDir::new("desktop-declared");
        let mut desktop = Desktop::new(crate::Config {
            display: 0,
            auth: home.join("cookie"),
            xvfb: Some(home.join("no-xvfb")),
            sandbox: Vec::new(),
        });
        let ask = |desktop: &mut Desktop, name: &str, arguments: Value| {
            let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {"name": name, "arguments": arguments}});
            answer(desktop, &call.to_string()).unwrap()
        };
        for (arguments, says) in [
            (json!({"coordinate": [-5, 10]}), "-5"),
            (json!({"coordinate": [1.5, 10]}), "invalid type"),
            (json!({"coordinate": [1]}), "fewer than 2"),
            (
                json!({"coordinate": [1, 900]}),
                "off the desktop, which is 1280 by 800",
            ),
            (
                json!({"coordinate": [1500, 10]}),
                "[1500, 10] is off the desktop, which is 1280 by 800",
            ),
            (
                json!({"coordinate": [99999, 99999]}),
                "[99999, 99999] is off the desktop, which is 1280 by 800",
            ),
            (
                json!({"coordinate": [1, 10], "hold": true}),
                "unknown field `hold`",
            ),
        ] {
            let reply = ask(&mut desktop, "click", arguments);
            assert_eq!(reply["result"]["isError"], true, "{reply}");
            let text = reply["result"]["content"][0]["text"].as_str().unwrap();
            assert!(text.contains(says), "{text}");
            assert!(!text.contains("Xvfb"), "{text}");
        }
        // A number past what its narrow integer holds is refused by its
        // declared bound, never by the integer's type.
        let reply = ask(&mut desktop, "scroll", json!({"scroll_amount": 99999}));
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert_eq!(text, "scroll_amount: 99999 is above 50", "{reply}");
        let unknown = ask(&mut desktop, "hover", json!({}));
        assert_eq!(unknown["error"]["code"], -32602, "{unknown}");
    }

    /// What it says to a model keeps to `tool-texts.toml`.
    #[test]
    fn it_says_only_how_its_calls_are_used() {
        let home = link_test_kit::TempDir::new("desktop-said");
        let mut desktop = Desktop::new(crate::Config {
            display: 0,
            auth: home.join("cookie"),
            xvfb: None,
            sandbox: Vec::new(),
        });
        link_test_kit::tool_texts::check("desktop-tool", |line| answer(&mut desktop, line));
    }
}
