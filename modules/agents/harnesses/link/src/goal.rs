//! Goals: `/goal <condition>` sets one on a chat, and after each answer a
//! model judges whether it holds; while it doesn't, and its spec's
//! `[goals]` limits allow, the agent takes another turn toward it on its
//! own. A goal is read from the conversation's events, never kept apart:
//! the owner's `/goal` message sets it, and a command's event ends it
//! (`/goal --clear`, or the judge's or the limits' word), as `/new` does.

use link_store_contract::store::conversations;

use crate::event::{self, Event};

/// How a turn toward a goal begins: the agent's own, never the owner's.
pub const GOING_ON: &str = "[Your goal isn't reached yet. Go on toward it:]";

/// The word the judge's answer starts with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// It holds: the goal is reached.
    Holds,
    /// Work remains, and the agent can go on.
    Going,
    /// It can't be reached as things are.
    Impossible,
}

/// A chat's goal, while it's pursued.
#[derive(Clone, Debug, PartialEq)]
pub struct Goal {
    pub condition: String,
    /// The number it was set under. A stop above it ends it.
    pub number: link_interactions::stops::Number,
    /// The turns it took on its own toward it so far.
    pub turns: u32,
    /// The tokens spent since it was set, prompts and answers, summaries
    /// among them: as the provider counted each, else as Link estimates it.
    pub tokens: u64,
    /// About what the next prompt holds of the conversation since it was
    /// set: what an answer whose provider counts nothing is taken to read.
    held: u64,
}

impl Goal {
    fn new(condition: &str, number: link_interactions::stops::Number) -> Self {
        Self {
            condition: condition.to_string(),
            number,
            turns: 0,
            tokens: 0,
            held: 0,
        }
    }

    /// Counts `event`'s tokens, an answer's or a summary's.
    fn spend(&mut self, event: &Event) {
        let written = crate::window::text_tokens(&event.text);
        let written = crate::window::tokens(event).max(written) as u64;
        let counted = event
            .tokens
            .as_ref()
            .and_then(|tokens| tokens.total())
            // not an error: an answer its provider didn't measure is estimated
            .unwrap_or(0);
        let spent = match counted {
            0 => self.held.saturating_add(written),
            counted => counted,
        };
        self.tokens = self.tokens.saturating_add(spent);
        // A summary stands for what was read before it.
        if event.role == event::SUMMARY {
            self.held = written;
        }
    }
}

/// The message a goal's first turn is asked with: what the owner set.
pub fn set(condition: &str) -> String {
    format!(
        "/goal {condition}\n\n[Your owner set you a goal. Work toward it; after each answer \
         it's judged whether it holds, and while it doesn't you go on, on your own:]\n\n\
         {condition}"
    )
}

/// The message of a turn the agent takes toward `goal`: the owner's own
/// words alone. Why the judge said it doesn't hold yet is a model's, and
/// is never kept as the owner's.
pub fn going_on(goal: &Goal) -> String {
    format!("{GOING_ON}\n\n{}", goal.condition)
}

/// Whether `event` asked a turn the agent took toward its goal on its own.
pub fn is_going_on(event: &Event) -> bool {
    event.from.is_none() && event.text.starts_with(GOING_ON)
}

/// Whether `event` asked a turn toward a goal: the owner's that set it, or
/// the agent's own.
pub fn is_toward(event: &Event) -> bool {
    let line = crate::commands::line(event);
    is_going_on(event) || matches!(conversations::goal(line), Some(conversations::Goal::Set(_)))
}

/// The limits a goal is pursued within, by its spec: none where it has no
/// goals.
pub fn limits(opinions: &link_agent_spec::Spec) -> Option<link_agent_spec::Goals> {
    let on = opinions.commands.as_ref().and_then(|c| c.goal) == Some(true);
    opinions.goals.clone().filter(|g| on && g.turns.is_some())
}

/// The goal `events`, a conversation from its last `/new` on, pursues:
/// the latest the owner set and nothing ended since, with what its own
/// turns spent.
pub fn current(events: &[Event]) -> Option<Goal> {
    pursued(advance(None, events))
}

/// `goal`, as found of a conversation's events so far, gone on through
/// `events`, the ones after them: a goal the owner set among them, its
/// turns and tokens counted, or ended. One set with no condition is held
/// as it's counted, and pursues nothing ([`pursued`]).
pub fn advance(mut goal: Option<Goal>, events: &[Event]) -> Option<Goal> {
    for event in events {
        match conversations::goal(crate::commands::line(event)) {
            Some(conversations::Goal::Set(condition)) => {
                goal = Some(Goal::new(condition, event.number));
            }
            Some(conversations::Goal::Ended) => {
                goal = None;
            }
            None => {}
        }
        match event.role.as_str() {
            event::USER if is_going_on(event) => {
                if let Some(goal) = &mut goal {
                    goal.turns = goal.turns.saturating_add(1);
                }
            }
            event::ASSISTANT | event::SUMMARY => {
                if let Some(goal) = &mut goal {
                    goal.spend(event);
                }
            }
            _ => {}
        }
        if let Some(goal) = &mut goal {
            let more = crate::window::tokens(event) as u64;
            goal.held = goal.held.saturating_add(more);
        }
    }
    goal
}

/// The goal `goal` ([`advance`]) pursues: none for one with no condition.
pub fn pursued(goal: Option<Goal>) -> Option<Goal> {
    goal.filter(|goal| !goal.condition.is_empty())
}

/// How a command's event that ends a goal begins.
pub const ENDED: &str = conversations::GOAL_ENDED;

/// Why a goal ended, when its owner stopped its chat.
pub const YOU_STOPPED: &str = "you stopped it";

/// What the judge is told: the goal, and the agent's last answer.
pub const JUDGE: &str = "You judge whether an agent's goal holds, from its last answer. \
    Answer with one word first, then one short line why: HOLDS if the goal holds now, GOING \
    if work remains and the agent can go on toward it, IMPOSSIBLE if it can't be reached as \
    things are.";

/// The judge's question about `goal`, after `answer`.
pub fn asked(goal: &Goal, answer: &str) -> String {
    format!(
        "The goal:\n{}\n\nThe agent's last answer:\n{answer}",
        goal.condition
    )
}

/// The judge's answer, read: its first word, and its reason. Anything
/// else is going on, so a judge that answers oddly costs a turn, never
/// a goal ended for nothing; the limits still hold.
pub fn verdict(said: &str) -> (Verdict, String) {
    let said = said.trim();
    let (word, why) = said.split_once(char::is_whitespace).unwrap_or((said, ""));
    let word = word.trim_matches(|c: char| !c.is_ascii_alphabetic());
    let why = why.trim().trim_start_matches(['-', ':', '.']).trim();
    let verdict = match word.to_ascii_uppercase().as_str() {
        "HOLDS" => Verdict::Holds,
        "IMPOSSIBLE" => Verdict::Impossible,
        _ => Verdict::Going,
    };
    let why: String = link_format::clean(why).chars().take(280).collect();
    (verdict, why)
}

/// Why `goal` is left, if its spec's `[goals]` limits are reached.
pub fn spent(goal: &Goal, limits: &link_agent_spec::Goals) -> Option<String> {
    if let Some(turns) = limits.turns
        && goal.turns >= turns
    {
        return Some(format!("it took {turns} turns, its most ([goals] turns)"));
    }
    tokens_spent(goal, limits)
}

/// Why `goal` is left, if it spent its spec's `[goals] tokens`, which holds
/// within a turn too.
pub fn tokens_spent(goal: &Goal, limits: &link_agent_spec::Goals) -> Option<String> {
    match limits.tokens {
        Some(tokens) if goal.tokens >= tokens => Some(format!(
            "it spent {} tokens, past its most of {tokens} ([goals] tokens)",
            goal.tokens
        )),
        _ => None,
    }
}

/// What ends a turn toward a goal whose tokens are spent, `why`
/// ([`tokens_spent`]).
pub fn ended_here(why: &str) -> String {
    format!(
        "[Link: this turn ended here, since its goal is left: {why}. Set the goal again to go \
         on, or raise [goals] tokens in the agent's specification.]"
    )
}

/// What `/goal` says of the goal of `events`, a conversation from its
/// last `/new` on: the one pursued, or how the last one ended.
pub fn shown(events: &[Event]) -> String {
    if let Some(goal) = current(events) {
        return format!(
            "Goal: {}\n{} turns toward it on its own so far, {} tokens.",
            goal.condition, goal.turns, goal.tokens
        );
    }
    let last = events.iter().rev().find_map(|e| {
        (e.role == event::COMMAND)
            .then(|| e.text.strip_prefix(ENDED))
            .flatten()
    });
    match last {
        Some(why) => format!(
            "No goal: the last ended, {}. /goal <condition> sets one.",
            why.trim()
        ),
        None => "No goal: /goal <condition> sets one.".into(),
    }
}

/// What the owner is told once `/goal --clear` has run.
pub const CLEARED: &str = "Goal cleared: it won't go on toward it.";

#[cfg(test)]
mod tests {
    use super::*;

    fn said(role: &str, text: &str) -> Event {
        Event {
            role: role.into(),
            text: text.into(),
            ..Event::default()
        }
    }

    #[test]
    fn a_goal_is_read_from_its_conversation() {
        let mut answer = said(event::ASSISTANT, "done some");
        answer.tokens = Some(event::Tokens {
            uncached: Some(900),
            output: Some(100),
            ..Default::default()
        });
        let goal = Goal::new("tests pass", Default::default());
        let mut events = vec![
            said(event::USER, &set("tests pass")),
            answer.clone(),
            said(event::USER, &going_on(&goal)),
            answer,
        ];
        let now = current(&events).unwrap();
        assert_eq!(
            (now.condition.as_str(), now.turns, now.tokens),
            ("tests pass", 1, 2000)
        );
        // Someone else's "/goal" sets none.
        let mut other = said(event::USER, "/goal be mine");
        other.from = Some("member:telegram:7".into());
        events.push(other);
        assert_eq!(current(&events).unwrap().condition, "tests pass");
        events.push(said(event::COMMAND, "/goal --clear"));
        assert_eq!(current(&events), None);
        events.push(said(event::USER, &set("ship it")));
        events.push(said(event::COMMAND, &format!("{ENDED} it holds")));
        assert_eq!(current(&events), None);
    }

    #[test]
    fn the_judges_word_and_the_limits() {
        assert_eq!(
            verdict("HOLDS - all green"),
            (Verdict::Holds, "all green".into())
        );
        assert_eq!(verdict("**Impossible**: no key").0, Verdict::Impossible);
        assert_eq!(verdict("GOING two fail").0, Verdict::Going);
        assert_eq!(verdict("maybe?").0, Verdict::Going);
        let goal = Goal {
            turns: 3,
            tokens: 500,
            ..Goal::new("x", Default::default())
        };
        let limits = |turns, tokens| link_agent_spec::Goals { turns, tokens };
        assert!(
            spent(&goal, &limits(Some(3), None))
                .unwrap()
                .contains("3 turns")
        );
        assert!(
            spent(&goal, &limits(Some(4), Some(500)))
                .unwrap()
                .contains("500 tokens")
        );
        assert_eq!(spent(&goal, &limits(Some(4), Some(1000))), None);
    }

    /// The tokens limit holds whatever a provider reports: nothing at
    /// all, or counts no sum holds. Summaries made meanwhile count too.
    #[test]
    fn the_tokens_limit_holds_whatever_is_reported() {
        let limits = link_agent_spec::Goals {
            turns: None,
            tokens: Some(4000),
        };
        let answered = |role: &str, tokens: Option<event::Tokens>| {
            let mut answer = said(role, &"word ".repeat(800));
            answer.tokens = tokens;
            answer
        };
        let counted = |input| {
            Some(event::Tokens {
                uncached: Some(input),
                output: Some(1),
                ..Default::default()
            })
        };
        let set = said(event::USER, &set("tests pass"));
        for (what, answers) in [
            ("nothing", vec![answered(event::ASSISTANT, None); 4]),
            (
                "zeros",
                vec![answered(event::ASSISTANT, Some(event::Tokens::default())); 4],
            ),
            (
                "the most",
                vec![answered(event::ASSISTANT, counted(u64::MAX)); 2],
            ),
            ("a summary", vec![answered(event::SUMMARY, counted(5000))]),
        ] {
            let events: Vec<Event> = [set.clone()].into_iter().chain(answers).collect();
            let goal = current(&events).unwrap();
            assert!(spent(&goal, &limits).is_some(), "{what}: {goal:?}");
        }
    }
}
