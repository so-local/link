//! What a call may stand as, whatever it says of itself: a sandbox's own
//! program writes its calls, and beside a harness that runs its model's
//! commands in the same sandbox, any of those may write one too. Link's
//! side keeps which turns are being answered, and whether anyone but the
//! owner has had one since the agent started ([`link_interactions::turns`]).
//! Once someone has, a call stands as a member's at most, and as nobody's
//! when its conversation isn't being answered. It then names a conversation
//! only while someone waits for that one's answer.
use anyhow::Context;
use link_interactions::turns::{Start, Turn, Turns, name_of_start};
use link_interactions::{NO_TURN_HOPS, NO_TURN_NEXT, Standing};
use link_sandbox_bridge::meta::{LEFT_META, STANDING_META, THREAD_META};
use link_secretive::Secret;
use serde_json::{Value, json};

use super::gating::{ALL, FROM, HOPS};
use super::route::Tools;
use super::{Ask, By, Tool};

/// The requests that do something, each held to its turn.
const HELD: [&str; 3] = ["tools/call", "resources/read", "prompts/get"];

/// Whose a call is, as Link's side has it.
#[derive(Debug, Default)]
pub(super) struct Whose {
    /// Whether its tool asks for being someone else's too ([`Ask::Others`]).
    pub(super) asks: bool,
    /// The turn it's from, while its conversation is being answered.
    turn: Option<Turn>,
    /// That turn's messages, by the names they keep until it ends.
    names: Vec<String>,
    /// Whether it says it's from none of them, but from something less.
    left: bool,
    /// Whether only the harness makes calls here, so it's as it says.
    vouched: bool,
}

impl Whose {
    /// What its question says of it, before the call's own words.
    pub(super) fn notes(&self) -> Vec<String> {
        let mut notes = vec![
            "Asked since someone else may have told the agent to: they've talked to it since \
             it started, or write where it's answering."
                .to_string(),
        ];
        if self.left {
            notes.push(
                "It says it's for someone other than who's being answered now: something an \
                 earlier turn left running may have made it."
                    .into(),
            );
        } else if let Some(turn) = &self.turn
            && turn.standing == Standing::Owner
        {
            let of = match self.vouched {
                true => "It's from",
                false => "It names",
            };
            let shared = match turn.is_owners() {
                true => "",
                false => ", in a chat others write in",
            };
            let doubt = match self.vouched {
                true => "",
                false => ", but a job an earlier turn left running could name it too",
            };
            notes.push(format!("{of} a turn you started{shared}{doubt}."));
        }
        notes
    }

    /// An error where nobody can be asked, or needn't be: it's from no turn,
    /// or its owner already refused this very call of `tool` in this one.
    pub(super) fn check(
        &self,
        tools: &Tools,
        tool: &str,
        call: &str,
        arguments: &Value,
    ) -> anyhow::Result<()> {
        if self.names.is_empty() {
            return Err(anyhow::anyhow!(
                "{tool}'s {call} asks you first once someone else has talked to the agent, and \
                 this call is from no conversation the agent is answering: ask for it in a chat \
                 of your own with the agent ({NO_TURN_NEXT})"
            ));
        }
        let refused = tools.refused.lock().unwrap_or_else(|e| e.into_inner());
        let which = exactly(tool, call, arguments);
        match self
            .names
            .iter()
            .any(|name| refused.contains(&(which, name.clone())))
        {
            true => Err(anyhow::anyhow!(
                "you refused this very call of {tool}'s {call} in this turn, so it isn't asked \
                 again: a new message asks anew"
            )),
            false => Ok(()),
        }
    }

    /// Its owner refused this call of `tool`, with these arguments: for the
    /// rest of its turn. Any other is asked about.
    pub(super) fn refuse(&self, tools: &Tools, tool: &str, call: &str, arguments: &Value) {
        let mut refused = tools.refused.lock().unwrap_or_else(|e| e.into_inner());
        let which = exactly(tool, call, arguments);
        refused.extend(self.names.iter().map(|name| (which, name.clone())));
    }
}

/// One call of a tool by a number, however long its arguments are.
fn exactly(tool: &str, call: &str, arguments: &Value) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    (tool, call, arguments).hash(&mut hasher);
    hasher.finish()
}

/// Who says what turn a call is from.
#[derive(Clone, Copy, PartialEq)]
enum Said {
    /// Its harness, with each call of a tool.
    Harness,
    /// Nobody: a program's action names a conversation at most.
    Nobody,
}

/// Holds a call of `tool`, in `message`, to the turn it's from: whose
/// it is, and its metadata's standing, sender, conversation and hops put
/// right where the agent's harness can't vouch for them. No sandbox's call
/// asks for every conversation's, which is the owner's command line's.
pub(super) fn hold(tools: &Tools, tool: &Tool, message: &mut Value) -> anyhow::Result<Whose> {
    held(tools, tools.caller.as_deref(), tool, message, Said::Harness)
}

/// [`hold`], for an action a program in `agent`'s sandbox posted, which
/// says nothing of whose it is: beside a harness that vouches for its
/// calls, only that harness could post it, so it stands as its turn does.
/// One of an agent nobody named is refused. Its metadata is `said`, its
/// caller's own, whatever holding it for another tool made of that.
pub(super) fn hold_action(
    tools: &Tools,
    agent: Option<&str>,
    tool: &Tool,
    message: &mut Value,
    said: &Option<Value>,
) -> anyhow::Result<Whose> {
    if let Some(params) = message["params"].as_object_mut() {
        params.remove("_meta");
        params.extend(said.clone().map(|said| ("_meta".to_string(), said)));
    }
    anyhow::ensure!(
        agent.is_some() || tools.by == By::Owner,
        "a namespace told no agent takes only calls held to their turns"
    );
    held(tools, agent, tool, message, Said::Nobody)
}

fn held(
    tools: &Tools,
    agent: Option<&str>,
    tool: &Tool,
    message: &mut Value,
    said: Said,
) -> anyhow::Result<Whose> {
    let held = message["method"]
        .as_str()
        .is_some_and(|method| HELD.contains(&method));
    if !held || tools.by == By::Owner {
        return Ok(Whose::default());
    }
    if let Some(meta) = message
        .pointer_mut("/params/_meta")
        .and_then(Value::as_object_mut)
    {
        meta.remove(ALL);
        meta.remove(LEFT_META);
    }
    let Some(agent) = agent else {
        return Ok(Whose::default());
    };
    let key = bound(tools, agent)?;
    let whose = turned(tools, Start { agent, key: &key }, tool, message, said)?;
    // Its turns are forgotten once its key is gone: read while it was there,
    // they were all it has.
    bound(tools, agent)?;
    Ok(whose)
}

/// The key of the start of `agent`'s that proved its calls, while it's the
/// one bound: a call outlives its start by a moment, and is no later start's.
fn bound(tools: &Tools, agent: &str) -> anyhow::Result<Secret> {
    let start = tools
        .start
        .as_deref()
        .context("nothing says which start of the agent made this call")?;
    tools
        .keys
        .read_bound(agent)?
        .map(|bound| bound.key)
        .filter(|key| name_of_start(key) == start)
        .context("the agent has stopped or started again since it made this call")
}

/// [`held`], by the turns `start` is answering.
fn turned(
    tools: &Tools,
    start: Start<'_>,
    tool: &Tool,
    message: &mut Value,
    said: Said,
) -> anyhow::Result<Whose> {
    let turns = Turns::at(&crate::bridges::asks::approvals(&tools.dir)?);
    let meta = &message["params"]["_meta"];
    let claimed = match meta.get(STANDING_META) {
        None => None,
        Some(said) => Some(
            serde_json::from_value::<Standing>(said.clone())
                .context("a call's standing is owner, member or stranger, or left out")?,
        ),
    };
    let running = match meta.get(THREAD_META).and_then(Value::as_str) {
        Some(thread) => turns.running(start, thread)?,
        None => Vec::new(),
    };
    let sender = meta.get(FROM).and_then(Value::as_str).map(str::to_owned);
    let another = sender.is_some() && running.iter().all(|open| open.turn.from != sender);
    let waited = running.iter().any(|open| open.waited);
    let (names, turns_of): (Vec<_>, Vec<_>) = running
        .into_iter()
        .map(|open| (open.name, open.turn))
        .unzip();
    let turn = turns_of.into_iter().reduce(joined);
    // Whether it claims no more than the turn has.
    let below = |turn: &Turn| claimed.is_none_or(|said| said.at_most(turn.standing) == said);
    let left = turn.as_ref().is_some_and(|turn| {
        another || (below(turn) && claimed.is_some_and(|said| said != turn.standing))
    });
    let vouches = tools.asking.as_ref().is_some_and(|asking| asking.vouches);
    if vouches && said == Said::Harness {
        let shared = turn.as_ref().is_some_and(|turn| turn.shared);
        return Ok(Whose {
            asks: tool.ask == Ask::Others && (shared || claimed != Some(Standing::Owner)),
            turn,
            names,
            left,
            vouched: vouches,
        });
    }
    if !turns.others(start)? {
        // An action names only the conversation being answered, whoever has
        // had a turn: a program in the sandbox could post one naming any.
        if said == Said::Nobody && !waited {
            left_there(&mut message["params"]["_meta"]);
        }
        return Ok(Whose::default());
    }
    let asks = match tool.ask {
        Ask::Others => !vouches || !turn.as_ref().is_some_and(Turn::is_owners),
        // Another's is its tool's to refuse, told whose it is.
        Ask::Owners => turn
            .as_ref()
            .is_some_and(|turn| turn.standing == Standing::Owner && !vouches),
        Ask::All | Ask::None => false,
    };
    let stands = match &turn {
        None => Standing::Stranger,
        Some(turn) => {
            let stands = claimed.unwrap_or(Standing::Owner).at_most(turn.standing);
            // One the owner is asked about stands as its turn does, as one
            // only the harness could make.
            match asks || vouches {
                true => stands,
                false => stands.at_most(Standing::Member),
            }
        }
    };
    let params = message
        .get_mut("params")
        .and_then(Value::as_object_mut)
        .context("a call with no parameters")?;
    let meta = params
        .entry("_meta")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .context("a call's metadata is an object")?;
    meta.insert(STANDING_META.into(), json!(stands));
    // The owner is shown who it names, so the tool is told the same.
    let from = match asks && another && turn.as_ref().is_some_and(below) {
        true => sender,
        false => turn.as_ref().and_then(|turn| turn.from.clone()),
    };
    match from {
        Some(from) => meta.insert(FROM.into(), json!(from)),
        None => meta.remove(FROM),
    };
    let hops = turn.as_ref().map_or(NO_TURN_HOPS, |turn| turn.hops);
    meta.insert(HOPS.into(), json!(hops));
    // A conversation opens what's kept of it: its schedules, its files.
    // Its owner's stops there hold the call all the same.
    if !waited {
        left_there(&mut message["params"]["_meta"]);
    }
    Ok(Whose {
        asks,
        turn,
        names,
        left,
        vouched: vouches,
    })
}

/// Has a call's metadata name its conversation only as one nobody waits in:
/// its owner's stops there hold it, and it opens nothing kept of it.
fn left_there(meta: &mut Value) {
    if let Some(meta) = meta.as_object_mut()
        && let Some(thread) = meta.remove(THREAD_META)
    {
        meta.insert(LEFT_META.into(), thread);
    }
}

/// Two messages one turn answers, as one: no more than the lesser.
fn joined(one: Turn, two: Turn) -> Turn {
    let standing = one.standing.at_most(two.standing);
    Turn {
        shared: one.shared || two.shared,
        from: if one.standing == standing {
            one.from
        } else {
            two.from
        },
        standing,
        hops: one.hops.max(two.hops),
        thread: one.thread,
    }
}

#[cfg(test)]
#[path = "standing_tests.rs"]
mod tests;
