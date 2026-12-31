//! Whose work a call is, as its `_meta` says, and whether its agent's stops
//! let it go out. The agent is the one the call's proxy serves.

use anyhow::{Context, anyhow, ensure};
use link_interactions::stops::{Going, Number, Out, Stops, Work};
use link_sandbox_bridge::meta::{LEFT_META, NUMBER_META, OWNERS_META, STOPS_META, THREAD_META};
use serde_json::{Value, json};

use super::reply::refusal;
use super::{By, route::Tools};
use crate::bridges::asks::{Stopped, approvals};

/// The requests that hand the sandbox something of a tool's: each is a call.
pub(super) fn is_call(message: &Value) -> bool {
    matches!(
        message["method"].as_str(),
        Some("tools/call" | "resources/read" | "prompts/get")
    )
}

/// The conversation a call is made in and the work it's for. None where it's
/// looked at for no conversation: an agent's harness that names none, the
/// owner's own command line, which is in no turn, or a sandbox that runs no
/// agent.
pub(super) type Named = Option<(String, Work)>;

/// What `message` says of whose work it is, refused where the agent's
/// harness names each call and this one doesn't.
pub(super) fn named(tools: &Tools, message: &Value) -> anyhow::Result<Named> {
    let meta = &message["params"]["_meta"];
    let conversation = match said(meta, THREAD_META, Value::as_str, "text")? {
        None => said(meta, LEFT_META, Value::as_str, "text")?,
        its => its,
    };
    let number = said(meta, NUMBER_META, Value::as_u64, "a whole number")?;
    let owners = said(meta, OWNERS_META, Value::as_bool, "true or false")?.unwrap_or(false);
    let Some(asking) = &tools.asking else {
        return Ok(None);
    };
    let owner = tools.by == By::Owner;
    ensure!(
        owner || asking.unbound || (conversation.is_some() && number.is_some()),
        "this agent's harness names the conversation and the number of every call's work \
         ({THREAD_META}, {NUMBER_META}), and this one doesn't, so nothing ran"
    );
    if owner && number.is_none() {
        return Ok(None);
    }
    // A missing number is the lowest there is.
    let number = Number(number.unwrap_or(0));
    Ok(conversation.map(|conversation| (conversation.into(), Work { number, owners })))
}

/// `meta`'s `key`, as `read` takes it: refused if it's anything else.
fn said<'a, T>(
    meta: &'a Value,
    key: &str,
    read: impl Fn(&'a Value) -> Option<T>,
    what: &str,
) -> anyhow::Result<Option<T>> {
    let value = &meta[key];
    if value.is_null() {
        return Ok(None);
    }
    let value = read(value).ok_or_else(|| anyhow!("a call's {key} is {what}, so nothing ran"))?;
    Ok(Some(value))
}

/// The stops of the agent the calls are made for, if they're for one.
fn stops(tools: &Tools) -> anyhow::Result<Option<Stops>> {
    let Some(asking) = &tools.asking else {
        return Ok(None);
    };
    let stops = Stops::of(&approvals(&tools.dir)?, &asking.id)?;
    // A new agent has its number from here: any other lost it.
    stops.make()?;
    Ok(Some(stops))
}

const UNREAD: &str = "reading what was stopped or paused, so nothing ran";

/// Refuses work that's held now. It takes nothing, and passing says nothing
/// of later.
pub(super) fn look(tools: &Tools, named: &Named) -> anyhow::Result<()> {
    let Some((conversation, work)) = named else {
        return Ok(());
    };
    let Some(stops) = stops(tools).context(UNREAD)? else {
        return Ok(());
    };
    match stops.look(conversation, *work).context(UNREAD)? {
        (None, _) => Ok(()),
        (Some(holds), news) => Err(Stopped { holds, news }.into()),
    }
}

/// What a call for `named` holds until it's handed over, so that no command
/// says its conversation is stopped while it's halfway: refused where it's
/// held. Nothing for a sandbox that runs no agent.
pub(super) fn go_out(tools: &Tools, named: &Named) -> anyhow::Result<Option<Out>> {
    let Some(stops) = stops(tools).context(UNREAD)? else {
        return Ok(None);
    };
    let Some((conversation, work)) = named else {
        return stops.go_out_unnamed().context(UNREAD).map(Some);
    };
    match stops.go_out(conversation, *work).context(UNREAD)? {
        Going::Out(out) => Ok(Some(out)),
        Going::Held(holds, news) => Err(Stopped { holds, news }.into()),
    }
}

/// The answer to the call `id`, refused for `why`: a result that says what
/// holds, where its conversation is held, so its harness hears of it.
pub(super) fn answer(id: &Value, why: &anyhow::Error) -> Value {
    let Some(stopped) = why.downcast_ref::<Stopped>() else {
        return refusal(id, &format!("{why:#}"));
    };
    json!({"jsonrpc": "2.0", "id": id, "result": held(stopped)})
}

/// What a call that `stopped` holds answers.
pub(super) fn held(stopped: &Stopped) -> Value {
    json!({
        "isError": true,
        "content": [{"type": "text", "text": format!("Link's sandbox: {stopped}")}],
        "_meta": {STOPS_META: stopped.news},
    })
}
