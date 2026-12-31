//! Crossing harnesses: a command of Link's namespaces, or a name another
//! harness gives one (`/chat:reset`, `/new`, `/clear`, `/reset`), typed to a harness
//! that knows the action by another of its names, goes to it by that
//! one, so nothing an owner used is lost in the move.

use std::collections::HashSet;

use agent_client_protocol::schema::v1::{ContentBlock, PromptRequest, TextContent};
use link_component::actions::{Actions, Surface, command_name};
use link_harness_contract::store::conversations::NEW;

/// Those of Link's actions whose command carries a message to the model.
const ASKS: [&str; 4] = ["chat:goal", "chat:queue", "chat:steer", "skill:write"];

/// Each action an agent's commands offer: its name, then its aliases,
/// without their `/`, as the namespaces' modules' `actions.toml` say.
pub(crate) struct Names(Vec<Vec<String>>);

impl Names {
    /// Of Link's namespaces: the agent module's (`chat`, `skill`) and the
    /// model module's. Read once, and only the names kept: each message
    /// asks for them, and the files hold every command of Link's, flags
    /// and all.
    pub fn link() -> &'static Self {
        static NAMES: std::sync::LazyLock<Names> = std::sync::LazyLock::new(|| {
            Names::of([
                link_agent_contract::read_actions(),
                link_model_contract::actions(),
            ])
        });
        &NAMES
    }

    pub fn of(actions: impl IntoIterator<Item = Actions>) -> Self {
        let names = actions
            .into_iter()
            .flatten()
            .filter(|(_, action)| action.on(Surface::Command))
            .map(|(path, action)| {
                std::iter::once(command_name(&path))
                    .chain(
                        action
                            .aliases
                            .iter()
                            .map(|a| a.trim_start_matches('/').to_string()),
                    )
                    .collect()
            })
            .collect();
        Self(names)
    }

    /// Whether `text` names a registered command whose spelling may need
    /// the session's advertised commands.
    pub fn recognizes(&self, text: &str) -> bool {
        self.typed(text).is_some()
    }

    /// The action `text` is the command of, by the name Link's commands
    /// give it (`chat:stop`), whichever of its names was typed.
    pub fn typed(&self, text: &str) -> Option<&str> {
        let typed = text.trim().strip_prefix('/')?;
        let name = typed.split_whitespace().next()?;
        let named = self.0.iter().find(|names| names.iter().any(|n| n == name));
        named?.first().map(String::as_str)
    }

    /// Whether `text`, a command its harness offers, controls the harness: one
    /// of its own `controls`, or an action of Link's. Any other, such as a
    /// skill's, asks the model something, and so is a message.
    pub fn controls(&self, text: &str, controls: &[&str]) -> bool {
        let typed = text.trim().strip_prefix('/').unwrap_or_default();
        let name = typed.split_whitespace().next().unwrap_or_default();
        controls.contains(&name)
            || self
                .typed(text)
                .is_some_and(|action| !ASKS.contains(&action))
    }

    /// Whether `text` begins the conversation anew, whichever of the
    /// command's names was typed.
    pub fn clears(&self, text: &str) -> bool {
        self.typed(text) == NEW.strip_prefix('/')
    }

    /// `text` as the harness, which offers the commands `offered`, knows
    /// it: a command it offers, or one that isn't an action's, as it is;
    /// else as the first of the action's names it offers. None when it's
    /// already right, or it offers none of them.
    pub fn crossed(&self, text: &str, offered: &HashSet<String>) -> Option<String> {
        let typed = text.trim().strip_prefix('/')?;
        let (name, rest) = typed
            .split_once(char::is_whitespace)
            .map_or((typed, ""), |(name, rest)| (name, rest.trim()));
        if offered.contains(name) {
            return None;
        }
        let names = self
            .0
            .iter()
            .find(|names| names.iter().any(|n| n == name))?;
        let known = names.iter().find(|n| offered.contains(*n))?;
        Some(format!("/{known} {rest}").trim_end().to_string())
    }

    /// `prompt` crossed: a prompt of one text, a command, sent by the
    /// name the harness offers.
    pub fn cross(&self, prompt: &mut PromptRequest, offered: &HashSet<String>) {
        if let [ContentBlock::Text(said)] = prompt.prompt.as_mut_slice()
            && let Some(crossed) = self.crossed(&said.text, offered)
        {
            *said = TextContent::new(crossed);
        }
    }
}

/// `prompt`, a harness's own command that begins a conversation anew, as
/// Link names it, then what was typed after it, where its harness
/// `takes_words` as the new one's first message.
pub(crate) fn cleared(prompt: &PromptRequest, takes_words: bool) -> PromptRequest {
    let words = match prompt.prompt.as_slice() {
        [ContentBlock::Text(said)] if takes_words => {
            let after = said.text.trim().split_once(char::is_whitespace);
            after.map(|(_, words)| words.trim())
        }
        _ => None,
    };
    let texts = std::iter::once(NEW).chain(words);
    let blocks = texts.map(|text| ContentBlock::Text(TextContent::new(text)));
    let mut named = prompt.clone();
    named.prompt = blocks.collect();
    named
}

/// Whether `text` is one of the commands a harness has `offered`.
pub(crate) fn offers(offered: &HashSet<String>, text: &str) -> bool {
    let typed = text.trim().strip_prefix('/');
    let name = typed.and_then(|typed| typed.split_whitespace().next());
    name.is_some_and(|name| offered.contains(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offered(names: &[&str]) -> HashSet<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn a_command_goes_by_the_name_its_harness_knows() {
        let names = Names::link();
        // Claude Code's: a new conversation is its /clear.
        let claude = offered(&["clear", "model", "compact"]);
        assert_eq!(
            names.crossed("/chat:reset", &claude).as_deref(),
            Some("/clear")
        );
        assert_eq!(names.crossed("/new", &claude).as_deref(), Some("/clear"));
        assert_eq!(
            names.crossed("/model:set  opus ", &claude).as_deref(),
            Some("/model opus")
        );
        // Codex's has /new: as it is, or to it.
        let codex = offered(&["new", "status"]);
        assert_eq!(names.crossed("/new", &codex), None);
        assert_eq!(
            names.crossed("/chat:reset", &codex).as_deref(),
            Some("/new")
        );
        // Link Harness's names: as they are.
        assert_eq!(
            names.crossed("/chat:reset", &offered(&["chat:reset"])),
            None
        );
    }

    #[test]
    fn what_no_harness_name_fits_goes_as_it_is() {
        let names = Names::link();
        let claude = offered(&["clear"]);
        // Not an action's, offered nowhere, or not a command at all.
        assert_eq!(names.crossed("/deploy now", &claude), None);
        assert_eq!(names.crossed("/skill:write", &claude), None);
        assert_eq!(names.crossed("new", &claude), None);
    }
}
