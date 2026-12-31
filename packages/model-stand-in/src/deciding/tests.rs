//! What a rule says to a turn by its content: several calls, words
//! beside them, a call made again, none when told to call none,
//! arguments picked from the owner's words, and a skill picked by them.

use serde_json::{Value, json};

use crate::{Request, StandIn};

fn stand_in(script: &str) -> StandIn {
    StandIn::from_toml(script).unwrap()
}

/// What it answers a Chat Completions request of `body`, whole.
fn message(stand_in: &StandIn, body: Value) -> Value {
    let answer = stand_in.answer(&Request::post("/v1/chat/completions", &body));
    let text = String::from_utf8(answer.body()).unwrap();
    serde_json::from_str::<Value>(&text).unwrap()["choices"][0]["message"].clone()
}

fn tools(names: &[&str]) -> Value {
    (names.iter())
        .map(|name| json!({"type": "function", "function": {"name": name}}))
        .collect()
}

/// Each call's name and arguments.
fn calls(message: &Value) -> Vec<(String, Value)> {
    (message["tool_calls"].as_array().into_iter().flatten())
        .map(|call| {
            let arguments = call["function"]["arguments"].as_str().unwrap();
            (
                call["function"]["name"].as_str().unwrap().to_string(),
                serde_json::from_str(arguments).unwrap(),
            )
        })
        .collect()
}

/// The owner's `text`, its call `name` answered `result`.
fn answered(text: &str, name: &str, result: &str) -> Value {
    json!([{"role": "user", "content": text},
        {"role": "assistant", "tool_calls": [{"id": "c", "type": "function",
            "function": {"name": name, "arguments": "{}"}}]},
        {"role": "tool", "tool_call_id": "c", "content": result}])
}

/// A rule calls its `tool` and each offered tool its `calls` name in one
/// answer, its `before` said with them; one it isn't offered is left
/// out, and none offered says `no_tool`.
#[test]
fn a_rule_makes_several_calls_with_words_beside_them() {
    let stand_in = stand_in(
        r#"
[[rules]]
when = "Look"
tool = "search"
arguments = { query = "first" }
calls = [
  { name = "slow__wait" },
  { name = "slow__wait", id = "second" },
  { name = "absent__tool" },
]
before = "Let me look."
say = "Found {result}"
no_tool = "No tools here."
"#,
    );
    let asked = json!([{"role": "user", "content": "Look it up."}]);
    let said = message(
        &stand_in,
        json!({"messages": asked, "tools": tools(&["memory__search", "slow__wait"])}),
    );
    assert_eq!(said["content"], "Let me look.");
    assert_eq!(
        calls(&said),
        [
            ("memory__search".into(), json!({"query": "first"})),
            ("slow__wait".into(), json!({})),
            ("slow__wait".into(), json!({})),
        ]
    );
    assert_eq!(said["tool_calls"][2]["id"], "second");
    let none = message(
        &stand_in,
        json!({"messages": asked, "tools": tools(&["other"])}),
    );
    assert_eq!(none["content"], "No tools here.");
    // Streamed, its words come before its calls.
    let streamed = stand_in.answer(&Request::post(
        "/v1/chat/completions",
        &json!({"messages": asked, "tools": tools(&["slow__wait"]), "stream": true}),
    ));
    let body = String::from_utf8(streamed.body()).unwrap();
    let words = body.find("Let me look.").expect("its words");
    assert!(words < body.find("slow__wait").unwrap(), "{body}");
    // Anthropic's: a text block, then its tool use.
    let anthropic = stand_in.answer(&Request::post(
        "/v1/messages",
        &json!({"messages": asked, "tools": [{"name": "slow__wait"}]}),
    ));
    let anthropic: Value = serde_json::from_slice(&anthropic.body()).unwrap();
    assert_eq!(anthropic["content"][0]["text"], "Let me look.");
    assert_eq!(anthropic["content"][1]["type"], "tool_use");
    assert_eq!(anthropic["stop_reason"], "tool_use");
}

/// Once results come it says `say`, `{result}` the last; with `again` it
/// calls again; told to call none, it says `say`, `{result}` the last
/// result anywhere in the conversation.
#[test]
fn a_rule_calls_again_or_never_as_it_is_told() {
    let script = |again: bool| {
        stand_in(&format!(
            "[[rules]]\nwhen = \"\"\ntool = \"search\"\nagain = {again}\nsay = \"Found it. {{result}}\"\n"
        ))
    };
    let offered = tools(&["memory__search"]);
    let after = answered("Find it.", "memory__search", "Albuquerque");
    let said = message(&script(false), json!({"messages": after, "tools": offered}));
    assert_eq!(said["content"], "Found it. Albuquerque");
    let stubborn = message(&script(true), json!({"messages": after, "tools": offered}));
    assert_eq!(calls(&stubborn)[0].0, "memory__search");
    // Told why it may call none, after its results, in the owner's words.
    let mut told = after.as_array().unwrap().clone();
    told.push(json!({"role": "user", "content": "Answer in words."}));
    for tool_choice in [json!("none"), json!({"type": "none"})] {
        let body = json!({"messages": told, "tools": offered, "tool_choice": tool_choice});
        let said = message(&script(true), body);
        assert_eq!(said["content"], "Found it. Albuquerque", "{tool_choice}");
        assert!(said.get("tool_calls").is_none(), "{said}");
    }
    // Told by the last message alone, its tools still offered, as Link's
    // last round is: the same.
    let mut noted = after.as_array().unwrap().clone();
    noted.push(
        json!({"role": "user", "content": "[note from Link]\nSo no tool can be called now."}),
    );
    let said = message(&script(true), json!({"messages": noted, "tools": offered}));
    assert_eq!(said["content"], "Found it. Albuquerque");
    // Its cued calls are made only where it may call.
    let cued = json!([{"role": "user", "content": "cue-call search {}"}]);
    let body = json!({"messages": cued, "tools": offered, "tool_choice": "none"});
    let calling = StandIn::from_toml("[cues]\ncall = \"cue-call\"").unwrap();
    assert!(message(&calling, body).get("tool_calls").is_none());
}

/// A rule's `pick` takes each call's arguments from the owner's words,
/// over its own; a turn it doesn't match goes on to the next rule, and
/// a pick that isn't a pattern is refused.
#[test]
fn a_rule_picks_its_arguments_from_the_owners_words() {
    let stand_in = stand_in(
        r#"
otherwise = "Hello."

[[rules]]
when = ""
pick = "Remember: (?P<note>.+)"
tool = "remember"
say = "Noted: {result}"

[[rules]]
when = ""
pick = "Forget: (?P<replaces>.+)"
tool = "remember"
arguments = { note = "" }
"#,
    );
    let offered = tools(&["notepad__remember"]);
    let ask = |text: &str| {
        let asked = json!([{"role": "user", "content": text}]);
        calls(&message(
            &stand_in,
            json!({"messages": asked, "tools": offered}),
        ))
    };
    assert_eq!(
        ask("(at noon)\nRemember: My sister is Maya."),
        [(
            "notepad__remember".into(),
            json!({"note": "My sister is Maya."})
        )]
    );
    assert_eq!(
        ask("Forget: sister"),
        [(
            "notepad__remember".into(),
            json!({"note": "", "replaces": "sister"})
        )]
    );
    assert!(ask("Hi.").is_empty());
    let after = answered("Remember: Maya.", "notepad__remember", "added");
    let said = message(&stand_in, json!({"messages": after, "tools": offered}));
    assert_eq!(said["content"], "Noted: added");
    let refused = StandIn::from_toml("[[rules]]\nwhen = \"\"\npick = \"(\"\n");
    assert!(refused.is_err());
}

/// With `skills`, the skill whose description holds one of the owner's
/// words is read through its tool, then `say` is said; a turn none
/// shares a word with says `none`, and a turn not offered the tool goes
/// on as the rest of the script says.
#[test]
fn a_skill_is_picked_by_the_owners_words_and_read() {
    let stand_in = stand_in("[skills]\ntool = \"memory__read\"\nsay = \"From {result}\"\n");
    let system = "You help.\n\n# Skills\n\n- sourdough: Bake bread from a starter.\n\
        - tides: Read a tide table for sailing.\n\n# Notes\n\n- bake: not a skill.\n";
    let ask = |text: &str, names: &[&str]| {
        let messages = json!([{"role": "system", "content": system},
            {"role": "user", "content": text}]);
        message(
            &stand_in,
            json!({"messages": messages, "tools": tools(names)}),
        )
    };
    assert_eq!(
        calls(&ask("How do I start baking bread?", &["memory__read"])),
        [(
            "memory__read".into(),
            json!({"path": "skills/sourdough/SKILL.md"})
        )]
    );
    assert_eq!(
        calls(&ask("When is sailing best?", &["memory__read"]))[0].1,
        json!({"path": "skills/tides/SKILL.md"})
    );
    assert_eq!(
        ask("Hello there.", &["memory__read"])["content"],
        "No skill for that."
    );
    assert_eq!(ask("How do I bake?", &["other"])["content"], "ok");
    let mut after = answered("How do I bake bread?", "memory__read", "1. Feed it.")
        .as_array()
        .unwrap()
        .clone();
    after.insert(0, json!({"role": "system", "content": system}));
    let said = message(
        &stand_in,
        json!({"messages": after, "tools": tools(&["memory__read"])}),
    );
    assert_eq!(said["content"], "From 1. Feed it.");
}

/// A script's `turn` makes its calls one an answer, in order, the next
/// after as many tools' results as came, each only where its tool is
/// offered, then answers as the rest of the script says.
#[test]
fn a_turn_makes_its_calls_in_order_then_answers() {
    let stand_in = stand_in(
        r#"
turn = [
  { name = "file", arguments = { action = "read", path = "plan.txt" } },
  { name = "run", arguments = { command = "true" } },
]
"#,
    );
    let offered = tools(&["file", "run"]);
    let mut asked = vec![json!({"role": "user", "content": "Go."})];
    for (want, arguments) in [
        ("file", json!({"action": "read", "path": "plan.txt"})),
        ("run", json!({"command": "true"})),
    ] {
        let said = message(&stand_in, json!({"messages": asked, "tools": offered}));
        assert_eq!(calls(&said), [(want.to_string(), arguments)]);
        asked.push(
            json!({"role": "assistant", "tool_calls": [{"id": want, "type": "function",
            "function": {"name": want, "arguments": "{}"}}]}),
        );
        asked.push(json!({"role": "tool", "tool_call_id": want, "content": "done"}));
    }
    let said = message(&stand_in, json!({"messages": asked, "tools": offered}));
    assert_eq!(said["content"], "ok");
    // Where its tools aren't offered, it answers at once.
    let alone = json!({"messages": [asked[0]]});
    assert_eq!(message(&stand_in, alone)["content"], "ok");
}
