//! How a request goes on the wire: the body its route sends, built once
//! for the client that sends it, and the same bytes in pieces for a
//! caller that fingerprints a request without writing its whole body
//! again: the body with its messages left out, and each message's items
//! as they stand in it.

use std::io::Write;

use super::canonical::Named;
use super::*;
use crate::policy::Data;

/// Where a request is sent, which says the shape of its body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wire {
    /// A provider's own API, the model by its name: Anthropic's
    /// Messages, OpenAI's Responses, else Chat Completions ([`api`]).
    Provider { provider: String, name: String },
    /// Link's model namespace, sent the prompt as the model contract
    /// writes it and the model by its name; none, the namespace's
    /// default.
    Namespace { name: Option<String> },
}

impl Default for Wire {
    /// The namespace's default model: what a model with no route of its
    /// own, such as a test's, is sent.
    fn default() -> Self {
        Wire::Namespace { name: None }
    }
}

/// `prompt` with no messages.
fn without_messages<'a>(prompt: &Prompt<'a>) -> Prompt<'a> {
    Prompt {
        messages: &[],
        ..*prompt
    }
}

impl Wire {
    /// Writes to `out` the bytes of `prompt`'s body with its messages
    /// left out: their list empty, or holding only what comes before
    /// the first (Chat Completions' instructions). The body sent is these
    /// bytes with each message's ([`Self::message`]) in that list, after
    /// what it holds, a comma between each two. A provider that routes to
    /// several hosts is asked for ones that never train on prompts, the
    /// rule an owner who set none has.
    pub fn rest(&self, prompt: &Prompt<'_>, out: impl Write) -> serde_json::Result<()> {
        let whole = prompt;
        let prompt = without_messages(prompt);
        match self {
            Wire::Namespace { name } => serde_json::to_writer(
                out,
                &Named {
                    prompt: &prompt,
                    name: name.as_deref(),
                },
            ),
            Wire::Provider { provider, name } => {
                let rest = match api(provider) {
                    Api::Anthropic => anthropic_rest(name, whole),
                    Api::Responses => responses_rest(name, &prompt),
                    _ => openai_rest(name, provider, &prompt, Data::NoTraining),
                };
                serde_json::to_writer(out, &rest)
            }
        }
    }

    /// Writes to `out` the bytes message `i` of `prompt` takes in its
    /// body: its items, a comma between each two, as they stand there.
    /// A message's bytes change only while it's the last: Anthropic
    /// marks the last for the cache.
    pub fn message(
        &self,
        prompt: &Prompt<'_>,
        i: usize,
        mut out: impl Write,
    ) -> serde_json::Result<()> {
        let m = &prompt.messages[i];
        let items = match self {
            Wire::Namespace { .. } => return serde_json::to_writer(out, m),
            Wire::Provider { provider, name } => match api(provider) {
                Api::Anthropic => vec![anthropic_message(name, prompt, i)],
                Api::Responses => {
                    let mut items = Vec::new();
                    responses_items(m, name, &mut items);
                    items
                }
                _ => {
                    let mut items = Vec::new();
                    openai_items(m, provider, name, &mut items);
                    items
                }
            },
        };
        for (n, item) in items.iter().enumerate() {
            if n > 0 {
                out.write_all(b",").map_err(serde_json::Error::io)?;
            }
            serde_json::to_writer(&mut out, item)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "wire/tests.rs"]
mod tests;
