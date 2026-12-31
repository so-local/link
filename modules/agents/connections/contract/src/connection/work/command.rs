//! What the owner's commands are, read from what they typed.

use link_agent_state_protocol::steering::Busy;
use link_interactions::stops::Change;

/// What the owner is told who asks to delete single artifacts.
pub(super) const ARTIFACTS: &str = "Artifacts can't be deleted one by one. /work delete \
                                    conversation erases this chat";

const VERBS: &str = "/work takes list, status, pause, resume, start, archive, unarchive, delete \
                     conversation, delete task, queue, steer and redirect";

/// A command, read.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Command {
    pub(super) verb: Verb,
    /// The conversations or jobs it names. None: the chat it's sent in.
    pub(super) targets: Vec<String>,
    pub(super) reach: Reach,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Verb {
    List,
    Status,
    Do(Does),
    /// Deletes a job the scheduler keeps.
    Task,
    Artifacts,
    /// `text` is the conversation's next message.
    Say {
        text: String,
        busy: Busy,
    },
}

/// What a command does to a conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Does {
    Stop,
    Pause,
    Resume,
    Start,
    Archive,
    Unarchive,
    Delete,
}

impl Does {
    pub(super) fn change(self) -> Change {
        match self {
            Self::Stop => Change::Stop,
            Self::Pause => Change::Pause,
            Self::Resume | Self::Start => Change::Resume,
            Self::Archive => Change::Archive,
            Self::Unarchive => Change::Unarchive,
            Self::Delete => Change::Delete,
        }
    }

    /// Whether what runs there ends.
    pub(super) fn ends(self) -> bool {
        !matches!(self, Self::Resume | Self::Start | Self::Unarchive)
    }
}

/// Which conversations a command is for, beside those it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reach {
    Alone,
    /// Its subagents too, and theirs.
    Subtree,
    /// Its subagents, and not itself.
    Descendants,
}

impl Command {
    /// What it does to each conversation it's for, if it changes any.
    pub(super) fn does(&self) -> Option<Does> {
        match &self.verb {
            Verb::Do(does) => Some(*does),
            Verb::Say {
                busy: Busy::Interrupt,
                ..
            } => Some(Does::Stop),
            _ => None,
        }
    }

    /// Whether it's for `own`, the conversation it's sent in, itself.
    pub(super) fn names(&self, own: &str) -> bool {
        let named = self.targets.is_empty() || self.targets.iter().any(|one| one == own);
        named && self.reach != Reach::Descendants
    }
}

/// `text` without what leads it: none, it isn't a command.
fn words(text: &str) -> Option<&str> {
    let text = text.trim();
    if text == "/stop" {
        return Some("stop");
    }
    if text == "/work" {
        return Some("");
    }
    if let Some(rest) = text.strip_prefix("/work ") {
        return Some(rest.trim_start());
    }
    let queued = text.starts_with("/chat:queue ") || text.starts_with("/chat:steer ");
    text.strip_prefix("/chat:").filter(|_| queued)
}

pub(super) fn is(text: &str) -> bool {
    words(text).is_some()
}

/// The command `text` is, or what's wrong with it: none, it isn't one.
pub(super) fn read(text: &str) -> Option<Result<Command, String>> {
    words(text).map(parsed)
}

fn parsed(words: &str) -> Result<Command, String> {
    let (verb, mut rest) = next(words);
    let (mut targets, mut reach) = (Vec::new(), Reach::Alone);
    loop {
        let (head, tail) = next(rest);
        match head {
            "--subtree" => reach = Reach::Subtree,
            "--descendants" => reach = Reach::Descendants,
            _ => match head.strip_prefix("--target=") {
                Some(named) => {
                    let named = named.split(',').filter(|one| !one.is_empty());
                    targets.extend(named.map(str::to_string));
                    if targets.is_empty() {
                        return Err("--target= needs a conversation or a job: /work list \
                                    shows them"
                            .into());
                    }
                }
                None => break,
            },
        }
        rest = tail;
    }
    if reach != Reach::Alone && targets.len() > 1 {
        return Err("Subagents are reached from one conversation at a time: name one".into());
    }
    let verb = match verb {
        "queue" | "steer" | "redirect" => said(verb, rest, &targets, reach)?,
        "delete" => match next(rest) {
            ("conversation", "") => Verb::Do(Does::Delete),
            ("task", "") if targets.is_empty() => {
                return Err(
                    "Which one? /work delete --target=ID task, by its ID in /work list".into(),
                );
            }
            ("task", "") => Verb::Task,
            ("artifacts", _) => Verb::Artifacts,
            _ => {
                return Err(
                    "What of it? /work delete conversation, or /work delete --target=ID task"
                        .into(),
                );
            }
        },
        "pause" if rest == "--immediate" => Verb::Do(Does::Pause),
        "list" | "status" | "stop" | "pause" | "resume" | "start" | "archive" | "unarchive"
            if !rest.is_empty() =>
        {
            return Err(format!(
                "/work {verb} doesn't take {}",
                link_format::clean(rest)
            ));
        }
        "list" => Verb::List,
        "status" => Verb::Status,
        "stop" => Verb::Do(Does::Stop),
        "pause" => Verb::Do(Does::Pause),
        "resume" => Verb::Do(Does::Resume),
        "start" => Verb::Do(Does::Start),
        "archive" => Verb::Do(Does::Archive),
        "unarchive" => Verb::Do(Does::Unarchive),
        _ => return Err(VERBS.into()),
    };
    Ok(Command {
        verb,
        targets,
        reach,
    })
}

/// The first word of `text`, and the rest.
fn next(text: &str) -> (&str, &str) {
    let text = text.trim_start();
    let (word, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    (word, rest.trim_start())
}

fn said(verb: &str, text: &str, targets: &[String], reach: Reach) -> Result<Verb, String> {
    if targets.len() > 1 || reach != Reach::Alone {
        return Err(format!("/work {verb} is for one conversation: name one"));
    }
    if text.trim().is_empty() {
        return Err(format!("/work {verb} needs the message after it"));
    }
    Ok(Verb::Say {
        text: text.into(),
        busy: match verb {
            "queue" => Busy::Queue,
            "steer" => Busy::Steer,
            _ => Busy::Interrupt,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(text: &str) -> Command {
        read(text).unwrap().unwrap()
    }

    #[test]
    fn commands_are_told_from_messages() {
        for text in [
            "/stop",
            " /stop ",
            "/work list",
            "/chat:queue later",
            "/work",
        ] {
            assert!(is(text), "{text}");
        }
        for text in [
            "/stop now",
            "/workshop",
            "/chat:verbose",
            "stop",
            "/stopped",
        ] {
            assert!(!is(text), "{text}");
        }
    }

    #[test]
    fn a_command_says_what_it_does_and_to_what() {
        assert_eq!(done("/stop"), done("/work stop"));
        assert_eq!(done("/work pause --immediate"), done("/work pause"));
        let subtree = done("/work stop --target=telegram:42 --subtree");
        assert_eq!(subtree.targets, ["telegram:42"]);
        assert_eq!(subtree.reach, Reach::Subtree);
        assert!(subtree.names("telegram:42") && !subtree.names("telegram:43"));
        assert!(!done("/work stop --descendants").names("telegram:42"));
        let steer = done("/chat:steer look at   the tests");
        assert_eq!(
            steer.verb,
            Verb::Say {
                text: "look at   the tests".into(),
                busy: Busy::Steer
            }
        );
        assert_eq!(steer.does(), None);
        assert_eq!(done("/work redirect do X").does(), Some(Does::Stop));
        assert_eq!(done("/work delete --target=a1b2 task").verb, Verb::Task);
    }

    #[test]
    fn a_command_that_isnt_one_says_what_is() {
        for (text, words) in [
            ("/work", "takes list"),
            ("/work hold", "takes list"),
            ("/work release x", "takes list"),
            ("/work batch x", "takes list"),
            ("/work receipt x", "takes list"),
            ("/work queue", "needs the message"),
            ("/work steer --subtree look", "one conversation"),
            ("/work stop --target=a,b --subtree", "one conversation"),
            ("/work stop --target=", "/work list"),
            ("/work pause later", "doesn't take later"),
            ("/work delete", "/work delete conversation"),
            ("/work delete task", "--target=ID"),
        ] {
            let why = read(text).unwrap().unwrap_err();
            assert!(why.contains(words), "{text}: {why}");
        }
    }
}
