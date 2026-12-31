//! What was dropped from requests, by name, with nothing of what it held:
//! said once each in Link's log, and shown with its agent's model.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{LazyLock, Mutex, PoisonError};

use link_format::{Report, Sentence};

use super::room::Whose;

/// The most names said while the bridge runs, and kept of one request: a
/// program chooses them.
pub(super) const MOST: usize = 200;

/// The most of them said for one asker, so none takes up all the log says.
const EACH: usize = 20;

/// The names of what was dropped from one request, each once.
#[derive(Debug, Default)]
pub struct Dropped(BTreeSet<Name>);

impl Dropped {
    pub(super) fn add(&mut self, name: String) {
        if !self.full() {
            self.0.insert(Name(name));
        }
    }

    /// Whether it has all it keeps, so that the next needn't be made.
    pub(super) fn full(&self) -> bool {
        self.0.len() >= MOST
    }

    pub(super) fn names(&self) -> Vec<&str> {
        self.0.iter().map(|name| name.0.as_str()).collect()
    }
}

/// A dropped name, whose comparisons a test counts.
#[derive(Debug, PartialEq, Eq)]
struct Name(String);

impl Ord for Name {
    fn cmp(&self, other: &Self) -> Ordering {
        #[cfg(test)]
        COMPARED.with(|compared| compared.set(compared.get() + 1));
        self.0.cmp(&other.0)
    }
}

impl PartialOrd for Name {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
thread_local! {
    /// How many times this thread compared two dropped names.
    pub(super) static COMPARED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The names said already, and how many of them for each asker.
#[derive(Default)]
struct Said {
    names: BTreeSet<String>,
    each: HashMap<Whose, usize>,
}

impl Said {
    /// Those of `names`, dropped from a request of `whose` to `provider`,
    /// not said before, while there's room to remember them.
    fn fresh<'a>(&mut self, whose: &Whose, provider: &str, names: &[&'a str]) -> Vec<&'a str> {
        let mut said = self.each.get(whose).copied().unwrap_or_default();
        let mut fresh = Vec::new();
        for name in names {
            if said >= EACH || self.names.len() >= MOST {
                break;
            }
            if self.names.insert(format!("{provider} {name}")) {
                fresh.push(*name);
                said += 1;
            }
        }
        if !fresh.is_empty() {
            self.each.insert(whose.clone(), said);
        }
        fresh
    }
}

/// What was dropped from an agent's requests, each `<provider> <name>`: the
/// first [`EACH`], and those after, only counted, up to [`MOST`] in all.
#[derive(Debug, Default)]
struct Kept {
    shown: BTreeSet<String>,
    more: BTreeSet<String>,
}

/// What was dropped from each agent's requests since the bridge started,
/// by the agent's ID.
static OF_AGENTS: Mutex<BTreeMap<String, Kept>> = Mutex::new(BTreeMap::new());

/// Remembers `names`, each with its provider, as dropped from `agent`'s
/// requests.
pub(in crate::bridge) fn keep(agent: &str, names: Vec<String>) {
    if names.is_empty() {
        return;
    }
    let mut agents = OF_AGENTS.lock().unwrap_or_else(PoisonError::into_inner);
    let kept = agents.entry(agent.to_owned()).or_default();
    for name in names {
        if kept.shown.contains(&name) {
            continue;
        }
        if kept.shown.len() < EACH {
            kept.shown.insert(name);
        } else if EACH + kept.more.len() < MOST {
            kept.more.insert(name);
        }
    }
}

/// What was dropped from `agent`'s requests, as [`keep`] was told, and last
/// how many more were, since a program that makes names up could take every
/// place.
pub(in crate::bridge) fn of(agent: &str) -> Vec<String> {
    let agents = OF_AGENTS.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(kept) = agents.get(agent) else {
        return Vec::new();
    };
    let more = match kept.more.len() {
        0 => None,
        most if EACH + most == MOST => Some(format!("and at least {most} more")),
        more => Some(format!("and {more} more")),
    };
    kept.shown.iter().cloned().chain(more).collect()
}

/// Says that `dropped` was dropped from a request of `whose` to `provider`,
/// those of its names not said before.
pub(super) fn told(whose: &Whose, provider: &str, dropped: &Dropped) {
    static SAID: LazyLock<Mutex<Said>> = LazyLock::new(Mutex::default);
    let fresh = SAID.lock().unwrap_or_else(PoisonError::into_inner).fresh(
        whose,
        provider,
        &dropped.names(),
    );
    if fresh.is_empty() {
        return;
    }
    let what = format!("Dropped from requests to {provider}: {}.", fresh.join(", "));
    link_format::aside(Report::warning(Sentence::adopt(&what)).why(Sentence::adopt(
        "Link passes on only what it knows. Anything else could turn on the provider's own \
         tools, pick who pays, or say more of you than a model needs.",
    )));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What an agent's names leave no place for is counted, each once, and
    /// the count ends where what's kept does.
    #[test]
    fn names_past_those_shown_are_counted() {
        let made_up = |from: usize, to: usize| (from..to).map(|n| format!("openai n{n}")).collect();
        keep("counted", made_up(0, EACH));
        assert_eq!(of("counted").len(), EACH);
        for _ in 0..2 {
            keep("counted", vec!["openai n0".into(), "openai real".into()]);
        }
        let shown = of("counted");
        assert_eq!(shown.len(), EACH + 1);
        assert_eq!(shown.last().unwrap(), "and 1 more");
        keep("counted", made_up(0, 2 * MOST));
        let most = format!("and at least {} more", MOST - EACH);
        assert_eq!(of("counted").last(), Some(&most));
    }

    /// A name is said once for each provider, and an asker that makes names
    /// up uses only its own share of what the log says.
    #[test]
    fn a_name_is_said_once_and_no_asker_says_them_all() {
        let mut said = Said::default();
        let agent = |name: usize| Whose(format!("agent-{name}"));
        let (one, two) = (agent(1), agent(2));
        assert_eq!(said.fresh(&one, "openai", &["a", "b", "a"]), ["a", "b"]);
        assert!(said.fresh(&two, "openai", &["b", "a"]).is_empty());
        assert_eq!(said.fresh(&one, "anthropic", &["a", "c"]), ["a", "c"]);
        let made_up: Vec<_> = (0..2 * MOST).map(|name| format!("n{name}")).collect();
        let made_up: Vec<_> = made_up.iter().map(String::as_str).collect();
        assert_eq!(said.fresh(&one, "openai", &made_up).len(), EACH - 4);
        assert_eq!(said.fresh(&two, "openai", &["real"]), ["real"]);
        for other in 3..100 {
            said.fresh(&agent(other), "openai", &made_up);
        }
        assert_eq!(said.names.len(), MOST);
    }
}
