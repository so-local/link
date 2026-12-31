//! A chat's conversations and their goals, as its events say them: the
//! stretches of its one log that `/chat:reset`, `/chat:fork` and
//! `/chat:resume` begin, and what sets and ends the goal each pursues. The
//! harness that goes on toward a goal and whoever carries a chat somewhere
//! else read them here, so neither takes for ended what the other pursues.
//!
//! The chat's first events are its first conversation. `/chat:reset`
//! begins one holding nothing before it, `/chat:fork` one holding the
//! conversation it was sent in as it stood, and `/chat:resume <n>` takes
//! conversation `n` up again where it left off. `/chat:rename` names the
//! conversation it's sent in.

/// How a `/chat:reset` that ran is kept: as its name, or as `/new`, its
/// alias and its name before the namespaces.
const NEW_RAN: [&str; 2] = [NEW, "/new"];
pub const NEW: &str = "/chat:reset";
const FORK: &str = "/chat:fork";
/// How a `/chat:resume` that ran begins, its number after it.
pub const RESUME: &str = "/chat:resume";
const RENAME: &str = "/chat:rename";

/// How the owner's message that sets a goal begins, which the agent goes
/// on toward by itself.
pub const GOAL: &str = "/goal ";

/// How a command's event that ends a goal begins.
pub const GOAL_ENDED: &str = "/goal ended:";

/// The command's event that ends the goal of every conversation of its
/// chat: what a log brought from somewhere else ends with.
pub const EVERY_GOAL_ENDED: &str =
    "/goal ended: every goal in this chat was set where the agent came from";

/// How a `/chat:goal --clear` that ran is kept: as its name, or as `/goal`,
/// its alias and its name before the namespaces.
const CLEAR_RAN: [&str; 2] = ["/chat:goal --clear", "/goal --clear"];

/// What of an event says where a conversation begins and what it pursues.
#[derive(Clone, Copy, Debug, Default)]
pub struct Line<'a> {
    /// A command that ran, never one refused.
    pub ran: bool,
    /// A message of the owner's, never another person's.
    pub owner: bool,
    pub text: &'a str,
}

impl<'a> Line<'a> {
    /// Of `event`, as a log's line holds it.
    fn of(event: &'a serde_json::Value) -> Self {
        let role = event["role"].as_str();
        Self {
            ran: role == Some("command") && event["failed"] != true,
            owner: role == Some("user") && event["from"].is_null(),
            text: event["text"].as_str().unwrap_or_default(),
        }
    }
}

/// What a command that ran began.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Began {
    /// A conversation holding nothing before it.
    New,
    /// A conversation holding the one it was sent in, as it stood.
    Fork,
    /// Conversation `n`, from 1, taken up again.
    Resume(usize),
}

/// What `line` began.
pub fn began(line: Line<'_>) -> Option<Began> {
    if !line.ran {
        return None;
    }
    if NEW_RAN.contains(&line.text) {
        return Some(Began::New);
    }
    let (name, rest) = line.text.split_once(' ').unwrap_or((line.text, ""));
    match name {
        FORK => Some(Began::Fork),
        RESUME => rest.trim().parse().ok().map(Began::Resume),
        _ => None,
    }
}

/// The name a `/chat:rename` or `/chat:fork` that ran gave its
/// conversation.
fn renamed(line: Line<'_>) -> Option<&str> {
    if !line.ran {
        return None;
    }
    [RENAME, FORK]
        .iter()
        .find_map(|name| line.text.strip_prefix(name))
        .and_then(|rest| rest.strip_prefix(' '))
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

/// One conversation of a chat: its name if it has one, and what its
/// reader made of its events.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stretch<S> {
    pub name: Option<String>,
    pub read: S,
    /// The conversation it forked, and the event it forked it at.
    from: Option<(usize, usize)>,
    /// Its own events, never the ones it holds of what it forked.
    own: Vec<usize>,
}

/// A chat's conversations, each event of its log held once, however many
/// of them hold it: a log is anyone's to write.
#[derive(Clone, Debug, PartialEq)]
pub struct Chat<S> {
    pub all: Vec<Stretch<S>>,
    /// The index of the one it's on.
    pub on: usize,
    /// The events of every conversation there was ([`EVERY_GOAL_ENDED`]).
    every: Vec<usize>,
}

impl<S> Chat<S> {
    /// The events of the conversation at `index`, by their index in the
    /// chat's, in order.
    pub fn events(&self, index: usize) -> Vec<usize> {
        let (mut at, mut until) = (index, usize::MAX);
        let mut held = Vec::new();
        while let Some((forked, by)) = {
            let own = &self.all[at].own;
            held.extend(&own[..own.partition_point(|event| *event < until)]);
            self.all[at].from
        } {
            (at, until) = (forked, by);
        }
        let since = match at {
            0 => 0,
            _ => self.all[at].own.first().copied().unwrap_or_default(),
        };
        held.extend(self.every.iter().filter(|event| **event >= since));
        held.sort_unstable();
        held
    }
}

/// The conversations of a chat whose events, from its first, are `lines`.
/// `read` is handed each event with its index and what was read of its
/// conversation before it, a fork's as what it forked had it, but for one
/// of every conversation ([`EVERY_GOAL_ENDED`]).
pub fn conversations<'a, S: Clone + Default>(
    lines: impl Iterator<Item = Line<'a>>,
    mut read: impl FnMut(&mut S, usize, Line<'a>),
) -> Chat<S> {
    let mut chat: Chat<S> = Chat {
        all: vec![Stretch::default()],
        on: 0,
        every: Vec::new(),
    };
    for (i, line) in lines.enumerate() {
        match began(line) {
            Some(Began::New) => {
                chat.all.push(Stretch::default());
                chat.on = chat.all.len() - 1;
            }
            Some(Began::Fork) => {
                chat.all.push(Stretch {
                    name: renamed(line).map(str::to_string),
                    read: chat.all[chat.on].read.clone(),
                    from: Some((chat.on, i)),
                    own: Vec::new(),
                });
                chat.on = chat.all.len() - 1;
            }
            Some(Began::Resume(n)) if (1..=chat.all.len()).contains(&n) => chat.on = n - 1,
            _ if line.ran && line.text == EVERY_GOAL_ENDED => {
                chat.every.push(i);
                continue;
            }
            _ => {
                if let Some(name) = renamed(line) {
                    chat.all[chat.on].name = Some(name.to_string());
                }
            }
        }
        let on = &mut chat.all[chat.on];
        on.own.push(i);
        read(&mut on.read, i, line);
    }
    chat
}

/// The events of the conversation a chat is on, by their index in `lines`,
/// the chat's events from its first: none said earlier than it began, and
/// what it forked or took up again.
pub fn current<'a>(lines: impl Iterator<Item = Line<'a>>) -> Vec<usize> {
    let chat = conversations(lines, |(): &mut (), _, _| {});
    chat.events(chat.on)
}

/// What an event does to its conversation's goal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goal<'a> {
    /// The owner set it. One with no condition pursues nothing.
    Set(&'a str),
    Ended,
}

/// What `line` does to its conversation's goal, none for most.
pub fn goal(line: Line<'_>) -> Option<Goal<'_>> {
    if line.owner {
        let rest = line.text.strip_prefix(GOAL)?;
        return Some(Goal::Set(
            rest.split("\n\n").next().unwrap_or_default().trim(),
        ));
    }
    (line.ran && (line.text.starts_with(GOAL_ENDED) || CLEAR_RAN.contains(&line.text)))
        .then_some(Goal::Ended)
}

/// Each goal a conversation of a chat whose log is `events` still pursues,
/// or would once the chat is on it again: one a fork holds too, once.
pub fn goals(events: &[String]) -> anyhow::Result<Vec<String>> {
    let events: Vec<serde_json::Value> = events
        .iter()
        .map(|line| serde_json::from_str(line))
        .collect::<Result<_, _>>()?;
    // Where the goal each pursues was set.
    let chat = conversations(
        events.iter().map(Line::of),
        |set: &mut Option<usize>, i, line| match goal(line) {
            Some(Goal::Set(condition)) => *set = (!condition.is_empty()).then_some(i),
            Some(Goal::Ended) => *set = None,
            None => {}
        },
    );
    let ended = chat.every.last().copied();
    let mut said = std::collections::BTreeSet::new();
    let pursued = chat.all.iter().filter_map(|c| c.read);
    Ok(pursued
        .filter(|set| ended.is_none_or(|ended| *set > ended))
        .filter_map(|set| match goal(Line::of(&events[set])) {
            Some(Goal::Set(condition)) => Some(condition),
            _ => None,
        })
        .filter(|condition| said.insert(*condition))
        .map(str::to_string)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log(said: &[(&str, &str)]) -> Vec<String> {
        said.iter()
            .map(|(role, text)| serde_json::json!({"role": role, "text": text}).to_string())
            .collect()
    }

    /// Each conversation's goal, whichever the chat is on, and none once
    /// every one ended.
    #[test]
    fn a_chats_goals_are_each_conversations() {
        let mut said = vec![
            ("user", "/goal one\n\n[more]"),
            ("command", "/chat:fork"),
            ("command", "/new"),
            ("user", "/goal two"),
            ("command", "/chat:reset"),
            ("user", "/goal three"),
            ("command", "/goal --clear"),
        ];
        assert_eq!(goals(&log(&said)).unwrap(), ["one", "two"]);
        said.push(("user", EVERY_GOAL_ENDED));
        // The owner's own words set one more: only a command ends any.
        assert_eq!(goals(&log(&said)).unwrap()[..2], ["one", "two"]);
        said.push(("command", EVERY_GOAL_ENDED));
        assert!(goals(&log(&said)).unwrap().is_empty());
    }

    /// A log that forks at every line, each fork's goal its own: what's
    /// held grows with the log, never with its forks times its events.
    #[test]
    fn a_log_of_forks_is_read_in_its_own_size() {
        let mut said = vec![("user", "/goal one")];
        said.extend([("command", FORK), ("command", EVERY_GOAL_ENDED)].repeat(15_000));
        said.push(("user", "/goal two"));
        said.extend(vec![("command", FORK); 15_000]);
        assert_eq!(goals(&log(&said)).unwrap(), ["two"]);
    }
}
