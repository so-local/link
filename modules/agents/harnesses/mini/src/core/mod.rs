//! The harness loop. Model, tool and recording operations are supplied by its caller.

use link_model_contract::chat::{ANSWER_CUT, TURN_CUT, ended_by_link};
pub use link_model_contract::chat::{Answer, Answered, CUT_SHORT, Call, Message};

/// How a turn ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// The model answered with no call.
    Answered,
    /// Its answer was cut short, and holds this line saying so.
    Cut(&'static str),
    /// It made as many rounds of calls as it may.
    Rounds,
}

/// Ask a model, record its answer, execute and record its tool calls, then repeat.
/// Recording precedes the next operation, so a failed record stops the run.
/// There is no system instruction, provider or filesystem here. It ends after
/// `rounds` rounds of calls, and once an answer with calls is cut short twice
/// in a row, since asking again would only be paid for again.
pub async fn run_turn<M, Asked, T, Called>(
    mut messages: Vec<Message>,
    rounds: u32,
    mut ask_model: M,
    mut call_tool: T,
    mut append_message: impl FnMut(&Message) -> anyhow::Result<()>,
) -> anyhow::Result<Ended>
where
    M: FnMut(Vec<Message>) -> Asked,
    Asked: Future<Output = anyhow::Result<Answered>>,
    T: FnMut(Call) -> Called,
    Called: Future<Output = Answer>,
{
    let mut round = 0;
    let mut cut = false;
    loop {
        let answer = ask_model(messages.clone()).await?;
        let unfinished = answer.unfinished && !answer.interrupted;
        let again = std::mem::replace(&mut cut, unfinished);
        let why = match answer.calls.is_empty() {
            _ if !unfinished => None,
            true => Some(ANSWER_CUT),
            false => again.then_some(TURN_CUT),
        };
        let message = Message {
            role: "assistant".into(),
            text: match why {
                Some(why) => ended_by_link(&answer.text, why),
                None => answer.text,
            },
            // Of an answer that ended there, no call was asked for whole:
            // none is kept, or made.
            calls: match answer.interrupted || why.is_some() {
                true => Vec::new(),
                false => answer.calls,
            },
            thinking: answer.thinking,
            ..Message::default()
        };
        let mut ids = std::collections::BTreeSet::new();
        anyhow::ensure!(
            message
                .calls
                .iter()
                .all(|c| !c.id.is_empty() && ids.insert(&c.id)),
            "tool call IDs must be unique and nonempty"
        );
        if !answer.interrupted || !message.text.is_empty() {
            append_message(&message)?;
        }
        anyhow::ensure!(!answer.interrupted, "the model's answer was interrupted");
        messages.push(message.clone());
        if message.calls.is_empty() {
            return Ok(why.map_or(Ended::Answered, Ended::Cut));
        }
        for call in message.calls {
            let id = call.id.clone();
            // A call of an answer cut short may not be whole.
            let answer = match unfinished {
                true => Answer {
                    call: call.id,
                    text: CUT_SHORT.into(),
                    failed: true,
                    parts: Vec::new(),
                },
                false => call_tool(call).await,
            };
            anyhow::ensure!(answer.call == id, "the tool answered a different call");
            let message = Message {
                role: "user".into(),
                answers: vec![answer],
                ..Message::default()
            };
            append_message(&message)?;
            messages.push(message);
        }
        round += 1;
        if round >= rounds {
            return Ok(Ended::Rounds);
        }
    }
}

#[cfg(test)]
#[path = "../../tests/core/mod.rs"]
mod tests;
