//! Why a teammate didn't answer a message, where that's its agent here: it's
//! stopped, held by a move or away. Its scheduler says only that nothing
//! answers for it; this adds the command that starts it, for the asker to
//! give its owner.
//!
//! Only of a teammate the message was sent to, so an agent learns nothing of
//! one it can't message. One asleep isn't away: a message wakes it.

use std::time::{Duration, Instant};

use link_agent::{moved, service, settings, settings::Settings, unstarted};
use link_agent_contract::namespace::{Reply, Sent};

use crate::launching::holding;

/// Where a teammate that didn't answer is.
#[derive(Clone, Debug, PartialEq)]
enum Absent {
    /// Stopped here, as agent `name`; `failed`, its last start failed.
    Stopped { name: String, failed: bool },
    /// Agent `name` here, held by a move or a restore that hasn't ended.
    Held { name: String },
    /// Agent `name`, gone from here to `place`.
    Away { name: String, place: String },
    /// Another owner's, here or not: that's all that's said of it.
    Others,
}

impl Absent {
    /// What the asker is told, with the command its owner runs.
    fn said(&self) -> String {
        match self {
            Absent::Stopped { name, failed } => {
                let why = match failed {
                    true => {
                        format!(" Its last start failed: lnk agent show --agent {name} says why.")
                    }
                    false => String::new(),
                };
                format!(
                    "It's stopped. Tell your owner, who starts it with lnk agent start --agent \
                     {name}.{why}"
                )
            }
            Absent::Held { name } => format!(
                "A move or a restore of it hasn't ended. Tell your owner, who runs lnk agent \
                 start --agent {name}, which ends that or says how."
            ),
            Absent::Away { name, place } => format!(
                "It's on {place}. Tell your owner, who brings it back with lnk agent move here \
                 --agent {name}."
            ),
            Absent::Others => "It's another owner's, who alone can start it.".into(),
        }
    }
}

/// Adds to each of `sent`, `agent`'s messages to teammates, that wasn't
/// answered why its teammate can't answer, where it can't.
pub(crate) fn tell(agent: &Settings, sent: &mut Sent) {
    let now = Instant::now();
    let mut call = None;
    for each in &mut sent.sent {
        // One whose wait only ended is looked at once: it may be at work.
        let (why, watched) = match &mut each.reply {
            Some(Reply::Failed { why }) => (why, true),
            Some(Reply::Later { why, put_off }) => (why, *put_off),
            _ => continue,
        };
        let until = until(watched, now, &mut call, || watch(agent));
        match absent(agent, &each.to, until) {
            Ok(Some(absent)) => {
                *why = format!("{}. {}", why.trim_end_matches('.'), absent.said());
            }
            Ok(None) => {}
            // What its scheduler said still goes.
            Err(err) => link_format::aside_failed("look whether a teammate runs", &err),
        }
    }
}

/// Where teammate `to` of `agent` (its name on their team, or
/// `<team>/<name>`) is, when it isn't running here, or stops by `until`: none
/// for one that is.
fn absent(agent: &Settings, to: &str, until: Instant) -> anyhow::Result<Option<Absent>> {
    let Some(me) = agent.agent_id() else {
        return Ok(None);
    };
    let (team, member) = match to.split_once('/') {
        Some((team, member)) => (Some(team), member),
        None => (None, to),
    };
    let Some(mate) = settings::teams_of(me)?
        .into_iter()
        .filter(|on| team.is_none_or(|team| on.name == team))
        .find_map(|on| on.members.get(member).cloned())
        .filter(|mate| mate.id != me)
    else {
        return Ok(None);
    };
    let id = mate.id;
    let owner = agent.owner()?;
    let others = |name: &str| -> anyhow::Result<bool> {
        let theirs = mate.owner.as_ref().is_some_and(|its| *its != owner);
        Ok(theirs || settings::owner_of(name)? != owner)
    };
    // Its note first: what it left here may still list it.
    if let Some(note) = moved::of_id(&id)? {
        return Ok(Some(match others(&note.name)? {
            true => Absent::Others,
            false => Absent::Away {
                place: note.place(),
                name: note.name,
            },
        }));
    }
    let here = settings::names()?
        .into_iter()
        .find(|name| settings::key_of(name) == id);
    let Some(name) = here else {
        return Ok(None);
    };
    if !stops(&name, until) {
        return Ok(None);
    }
    if others(&name)? {
        return Ok(Some(Absent::Others));
    }
    if holding::holder(&id, &name)?.is_some() {
        return Ok(Some(Absent::Held { name }));
    }
    let failed = unstarted::why(&name)?.is_some();
    Ok(Some(Absent::Stopped { name, failed }))
}

/// The longest a call watches its teammates for a stop to end: a harness
/// ends first, and what runs it a moment later.
const WATCH: Duration = Duration::from_secs(3);

/// How long `agent`'s call watches all its teammates together: at most half
/// of what's left before its harness stops waiting on it.
fn watch(agent: &Settings) -> Duration {
    match crate::run_file::margin(agent, "scheduler") {
        Ok(margin) => margin.map_or(WATCH, |margin| (margin / 2).min(WATCH)),
        Err(err) => {
            link_format::aside_failed("read how long a call may take", &err);
            Duration::ZERO
        }
    }
}

/// When a teammate is last looked at: `now` for one that isn't `watched`,
/// and else when the whole `call` ends its watch, `now` and `watch` later.
fn until(
    watched: bool,
    now: Instant,
    call: &mut Option<Instant>,
    watch: impl FnOnce() -> Duration,
) -> Instant {
    match watched {
        true => *call.get_or_insert_with(|| now + watch()),
        false => now,
    }
}

/// Whether agent `name` isn't running, or stops by `until`.
#[expect(
    clippy::disallowed_methods,
    reason = "polls an agent another program is stopping"
)]
fn stops(name: &str, until: Instant) -> bool {
    while service::running_anywhere(name) {
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

#[cfg(test)]
mod tests {
    use link_agent_contract::namespace::Recipient;

    use super::*;

    /// An agent saved here as `name`, its owner `owner`.
    fn made(name: &str, owner: &str) -> Settings {
        let mut agent = Settings::new(name);
        let id = settings::ids::reserve().unwrap();
        agent.id = Some(settings::ids::workload(&id).unwrap());
        agent.owner = Some(owner.into());
        agent.save().unwrap();
        agent
    }

    /// What's told of a message to `to` its teammate didn't answer.
    fn told(agent: &Settings, to: &str, reply: Reply) -> Reply {
        let mut sent = Sent {
            sent: vec![Recipient {
                to: to.into(),
                id: "aaaaaaaaaab1".into(),
                held: false,
                reply: Some(reply),
            }],
        };
        tell(agent, &mut sent);
        sent.sent.remove(0).reply.unwrap()
    }

    fn later() -> Reply {
        Reply::Later {
            why: "bob isn't running".into(),
            put_off: true,
        }
    }

    /// However many teammates a call has, it watches them for one wait, and
    /// none that's only slow to answer.
    #[test]
    fn a_whole_team_is_watched_for_one_wait() {
        let now = Instant::now();
        let mut call = None;
        for _ in 0..3 {
            let slow = until(false, now, &mut call, || panic!("it isn't watched"));
            assert_eq!(slow, now);
        }
        assert_eq!(until(true, now, &mut call, || WATCH), now + WATCH);
        let next = until(true, now, &mut call, || panic!("the call's wait is set"));
        assert_eq!(next, now + WATCH);
    }

    /// A lead whose teammate is stopped is told so with the command that
    /// starts it, by its agent's name, whatever its name on the team. An
    /// agent on no team of its own is told nothing of, nor is one that
    /// answered.
    #[test]
    fn a_stopped_teammate_is_told_with_its_start() {
        let _config = crate::tests::own_config();
        let owner = link_agent_contract::identity::local_owner().unwrap();
        let lead = made("absent-lead", &owner);
        let bob = made("absent-bob", &owner);
        let outside = made("absent-outside", "someone-else");
        made("absent-stranger", &owner);
        let path = settings::team_path("absent-crew");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let member = |name: &str, agent: &Settings| {
            let (id, service) = (agent.agent_id().unwrap(), agent.key());
            format!("[member.{name}]\nid = \"{id}\"\nservice = \"service:{service}\"\n")
        };
        std::fs::write(
            &path,
            format!(
                "schema = 1\nid = \"t4m9q2x7k1ac\"\nname = \"absent-crew\"\n{}{}{}",
                member("lead", &lead),
                member("bob", &bob),
                member("outside", &outside)
            ),
        )
        .unwrap();
        for to in ["bob", "absent-crew/bob"] {
            let Reply::Later { why, .. } = told(&lead, to, later()) else {
                panic!("it's still on its way")
            };
            assert!(why.starts_with("bob isn't running. It's stopped."), "{why}");
            assert!(why.contains("lnk agent start --agent absent-bob"), "{why}");
        }
        let failed = Reply::Failed {
            why: "bob was stopped.".into(),
        };
        let Reply::Failed { why } = told(&lead, "bob", failed) else {
            panic!("it failed")
        };
        assert!(why.starts_with("bob was stopped. It's stopped."), "{why}");
        let answered = Reply::Answered {
            answer: "Done.".into(),
        };
        assert_eq!(told(&lead, "bob", answered.clone()), answered);
        // Another owner's: no name of its agent here, and no command.
        let Reply::Later { why, .. } = told(&lead, "outside", later()) else {
            panic!("it's still on its way")
        };
        assert!(why.contains("another owner's"), "{why}");
        assert!(!why.contains("absent-outside"), "{why}");
        for stranger in ["absent-stranger", "stranger"] {
            assert_eq!(told(&lead, stranger, later()), later());
        }
        // Held by a pause: never said to be only stopped.
        let mark = link_agent::bridge::pause_mark("absent-bob");
        std::fs::write(&mark, "").unwrap();
        let Reply::Later { why, .. } = told(&lead, "bob", later()) else {
            panic!("it's still on its way")
        };
        std::fs::remove_file(&mark).unwrap();
        assert!(why.contains("a restore of it hasn't ended"), "{why}");
        // Asleep: the bridge that wakes it carries it, so it's not away.
        let mark = link_agent::bridges::dir().join("asleep").join(bob.key());
        let record = link_agent::bridges::record_of(&bob.key());
        for path in [&mark, &record] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        }
        std::fs::write(&mark, "").unwrap();
        let carried = link_agent::bridges::Record {
            name: "absent-bob".into(),
            runner: None,
            foreground: false,
            sleep: None,
        };
        std::fs::write(&record, link_files::saved::print_json(&carried).unwrap()).unwrap();
        let bridge = std::fs::File::create(link_agent::bridges::dir().join("serve.lock")).unwrap();
        bridge.lock().unwrap();
        let waited = Reply::Later {
            why: "bob hasn't answered in 240 s".into(),
            put_off: false,
        };
        assert_eq!(told(&lead, "bob", waited.clone()), waited);
        assert_eq!(told(&lead, "bob", later()), later());
        drop(bridge);
        for path in [&mark, &record] {
            std::fs::remove_file(path).unwrap();
        }
        // Its last start failed: where that's said.
        unstarted::failed("absent-bob", "no key");
        let Reply::Later { why, .. } = told(&lead, "bob", later()) else {
            panic!("it's still on its way")
        };
        assert!(why.contains("lnk agent show --agent absent-bob"), "{why}");
        // Gone to a box: where, and what brings it back.
        let to = moved::Place {
            name: "gcp-1".into(),
            ..Default::default()
        };
        let mut note = moved::Note::new(bob.agent_id().map(Into::into), "absent-bob", to);
        note.save().unwrap();
        let Reply::Later { why, .. } = told(&lead, "bob", later()) else {
            panic!("it's still on its way")
        };
        note.remove();
        assert!(why.contains("your box gcp-1"), "{why}");
        assert!(
            why.contains("lnk agent move here --agent absent-bob"),
            "{why}"
        );
        std::fs::remove_file(&path).unwrap();
    }
}
