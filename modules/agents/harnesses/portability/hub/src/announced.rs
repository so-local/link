//! The calls each turn says it makes, as its harness announces them over
//! ACP on the turn's own session. What one turn left running may call while
//! another is answered, of the same conversation, or of any where a harness
//! takes one set of tools for all ([`crate::Tools::shared`]), and nothing in
//! the call says so. So a call is the running turn's when that turn's
//! session said it makes that very call.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use agent_client_protocol::schema::v1::{Meta, SessionUpdate, ToolCallStatus};
use serde_json::{Value, json};
use tokio::sync::watch;

/// How long a call waits to be announced: the harness may make it a moment
/// before it says so.
const WAIT: Duration = Duration::from_secs(2);

/// What the turns say they make, and the calls waiting to be found there.
#[derive(Default)]
struct State {
    /// The turn of each session that has one.
    turns: HashMap<String, Turn>,
    waiting: Vec<Asked>,
}

#[derive(Default)]
struct Turn {
    /// Its calls that haven't ended, by the id the harness gave each.
    calls: HashMap<String, Call>,
    /// Every call it made.
    begun: HashSet<String>,
}

#[derive(Default)]
struct Call {
    /// The tool's name as the model has it, where the harness says it apart
    /// from the title.
    name: Option<String>,
    title: String,
    input: Option<Value>,
    /// Whether a call was found to be this one: each is made once.
    made: bool,
}

/// A call of the tool `name` of the server `tool`, taken for `session`'s.
#[derive(Clone, PartialEq)]
struct Asked {
    session: String,
    tool: String,
    name: String,
    arguments: Value,
}

/// The call a session said it makes, found.
pub(crate) struct Found {
    session: String,
    id: String,
}

#[derive(Clone)]
pub(crate) struct Announced(watch::Sender<State>);

impl Default for Announced {
    fn default() -> Self {
        Self(watch::channel(State::default()).0)
    }
}

/// A call no longer waits once it's found, given up on or hung up.
struct Waiting<'a>(&'a Announced, Asked);

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.0.send_modify(|state| {
            if let Some(at) = state.waiting.iter().position(|asked| *asked == self.1) {
                state.waiting.swap_remove(at);
            }
        });
    }
}

impl Announced {
    /// A turn of `session` begins, none of its calls announced yet.
    pub fn begin(&self, session: &str) {
        self.0.send_modify(|state| {
            state.turns.insert(session.to_string(), Turn::default());
        });
    }

    /// `session`'s turn ended: what it says from now on is of no turn.
    pub fn end(&self, session: &str) {
        self.0.send_modify(|state| {
            state.turns.remove(session);
        });
    }

    /// `session` said `update`.
    pub fn heard(&self, session: &str, update: &SessionUpdate) {
        self.0.send_modify(|state| {
            let Some(turn) = state.turns.get_mut(session) else {
                return;
            };
            match update {
                SessionUpdate::ToolCall(said) => {
                    // What an earlier turn left running made it.
                    if starter(said.meta.as_ref()).is_some_and(|by| !turn.begun.contains(by)) {
                        return;
                    }
                    let id = said.tool_call_id.0.to_string();
                    turn.begun.insert(id.clone());
                    let call = turn.calls.entry(id).or_default();
                    call.name.clone_from(&said.name);
                    call.title.clone_from(&said.title);
                    if said.raw_input.is_some() {
                        call.input.clone_from(&said.raw_input);
                    }
                    turn.ended(&said.tool_call_id.0, Some(said.status));
                }
                SessionUpdate::ToolCallUpdate(said) => {
                    if let Some(call) = turn.calls.get_mut(&*said.tool_call_id.0) {
                        if let Some(title) = &said.fields.title {
                            call.title.clone_from(title);
                        }
                        if said.fields.raw_input.is_some() {
                            call.input.clone_from(&said.fields.raw_input);
                        }
                    }
                    turn.ended(&said.tool_call_id.0, said.fields.status);
                }
                _ => {}
            }
        });
    }

    /// The call of `name` of the server `tool` with `arguments` that
    /// `session` says it makes, now or within [`WAIT`]. When more such calls
    /// wait than it says it makes, none is known to be its own, and what
    /// it said is spent when one gives up.
    pub async fn find(
        &self,
        session: &str,
        tool: &str,
        name: &str,
        arguments: &Value,
    ) -> Option<Found> {
        let asked = Asked {
            session: session.into(),
            tool: tool.into(),
            name: name.into(),
            arguments: arguments.clone(),
        };
        let mut changes = self.0.subscribe();
        self.0
            .send_modify(|state| state.waiting.push(asked.clone()));
        let waiting = Waiting(self, asked);
        let found = async {
            loop {
                changes.mark_unchanged();
                if let Some(id) = self.take(&waiting.1) {
                    return Some(id);
                }
                if changes.changed().await.is_err() {
                    return None;
                }
            }
        };
        let Ok(id) = tokio::time::timeout(WAIT, found).await else {
            self.0.send_modify(|state| {
                for (_, call) in open(state, &waiting.1) {
                    call.made = true;
                }
            });
            return None;
        };
        let id = id?;
        Some(Found {
            session: session.into(),
            id,
        })
    }

    /// Takes one of the calls `asked` may be, if there's one for each that
    /// waits.
    fn take(&self, asked: &Asked) -> Option<String> {
        let mut taken = None;
        self.0.send_if_modified(|state| {
            let waiting = state.waiting.iter().filter(|other| *other == asked).count();
            let mut open: Vec<_> = open(state, asked).collect();
            if open.len() >= waiting
                && let Some((id, call)) = open.pop()
            {
                call.made = true;
                taken = Some(id.clone());
            }
            false
        });
        taken
    }

    /// The tool didn't take the call `found`: the harness may make it again.
    pub fn untaken(&self, found: &Found) {
        self.0.send_modify(|state| {
            let turn = state.turns.get_mut(&found.session);
            if let Some(call) = turn.and_then(|turn| turn.calls.get_mut(&found.id)) {
                call.made = false;
            }
        });
    }
}

/// The calls `asked` may be that its session says it makes, and that none
/// was found to be.
fn open<'a>(
    state: &'a mut State,
    asked: &'a Asked,
) -> impl Iterator<Item = (&'a String, &'a mut Call)> {
    let turn = state.turns.get_mut(&asked.session);
    turn.into_iter()
        .flat_map(|turn| &mut turn.calls)
        .filter(move |(_, call)| !call.made && call.is(asked))
}

/// The call that started what made this one, as a harness says it in the
/// call's `_meta`, under a key of its own: a subagent's, by the call that
/// started the subagent.
fn starter(meta: Option<&Meta>) -> Option<&str> {
    let mut own = meta?.values();
    own.find_map(|said| said.get("parentToolUseId")?.as_str())
}

impl Turn {
    /// Its call `id` ended, if `status` says so.
    fn ended(&mut self, id: &str, status: Option<ToolCallStatus>) {
        if let Some(ToolCallStatus::Completed | ToolCallStatus::Failed) = status {
            self.calls.remove(id);
        }
    }
}

impl Call {
    /// Whether it's the call `asked`. With no name apart, its title is the
    /// tool's as the model has it (`kit__look`, `mcp__kit__look`), and may
    /// go on with what it's given after a colon.
    fn is(&self, asked: &Asked) -> bool {
        let nothing = json!({});
        let given = |input: &Value| match input {
            Value::Null => nothing.clone(),
            input => input.clone(),
        };
        let plain = |text: &str| {
            let kept = text.chars().filter(|c| c.is_alphanumeric());
            kept.flat_map(char::to_lowercase).collect::<String>()
        };
        let named = plain(&format!("{}{}", asked.tool, asked.name));
        let title = self.title.split(": ").next().unwrap_or_default();
        let called = self.name.as_deref().unwrap_or(title);
        [named.clone(), format!("mcp{named}")].contains(&plain(called))
            && same(
                &given(self.input.as_ref().unwrap_or(&nothing)),
                &given(&asked.arguments),
            )
    }
}

/// Whether `said`, what the model wrote, is `made`, what the harness called
/// with once it mended the types for the tool's schema: a string for what
/// it spells, and a value alone for a list of it.
fn same(said: &Value, made: &Value) -> bool {
    use Value::{Array, Number, Object, String};
    if said == made {
        return true;
    }
    match (said, made) {
        (Number(a), Number(b)) => (a.is_f64() || b.is_f64()) && a.as_f64() == b.as_f64(),
        (Array(a), Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (Object(a), Object(b)) => {
            let each = |(key, a)| b.get(key).is_some_and(|b| same(a, b));
            a.len() == b.len() && a.iter().all(each)
        }
        (String(text), other) | (other, String(text)) if spells(text, other) => true,
        (one, Array(list)) => matches!(&list[..], [only] if same(one, only)),
        _ => false,
    }
}

/// Whether `text` spells `value`, which is no string.
fn spells(text: &str, value: &Value) -> bool {
    let text = text.trim();
    match value {
        Value::Null | Value::Bool(_) => text.eq_ignore_ascii_case(&value.to_string()),
        Value::Number(number) => text.parse().is_ok_and(|n: f64| Some(n) == number.as_f64()),
        Value::Array(_) | Value::Object(_) => serde_json::from_str::<Value>(text)
            .is_ok_and(|said| said == *value || { !said.is_string() && same(&said, value) }),
        Value::String(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A harness announces what the model wrote, and calls with what the
    /// tool's schema makes of it.
    #[test]
    fn a_call_is_the_announced_one_once_its_types_are_mended() {
        for (said, made) in [
            (json!("5"), json!(5)),
            (json!(" 5.0 "), json!(5)),
            (json!("2.5"), json!(2.5)),
            (json!("9007199254740993"), json!(9_007_199_254_740_992_u64)),
            (json!("True"), json!(true)),
            (json!("null"), json!(null)),
            (json!(r#"["a", 1]"#), json!(["a", 1])),
            (json!(r#"{"a": "1"}"#), json!({"a": 1})),
            (json!({"a": ["1", "b"]}), json!({"a": [1, "b"]})),
            (json!([r#"{"a": 1}"#]), json!([{"a": 1}])),
            (json!("https://a.example"), json!(["https://a.example"])),
            (json!(5), json!([5])),
            (json!("5"), json!([5])),
            (json!(5), json!("5")),
            (json!(1), json!(1.0)),
        ] {
            assert!(same(&said, &made), "{said} is {made}");
        }
        for (said, made) in [
            (json!("5"), json!(6)),
            (json!(5), json!(6)),
            (json!("five"), json!(5)),
            (json!("true"), json!(1)),
            (json!("5"), json!("5.0")),
            (json!("a"), json!(["b"])),
            (json!("a"), json!(["a", "b"])),
            (json!(["a"]), json!(["a", "b"])),
            (json!({"a": 1}), json!({"a": 1, "b": 2})),
            (json!({"a": 1, "b": 2}), json!({"a": 1, "c": 2})),
            (json!(null), json!("")),
        ] {
            assert!(!same(&said, &made), "{said} isn't {made}");
        }
    }
}
