//! What holds an agent here, asked in one place: a start, a restart, the
//! wake of one asleep and a deletion all ask [`what_holds`], under the
//! agent's lock, and go by the same answer.
//!
//! A start ends another computer's hold and a pause, so an agent whose
//! move was lost is never stuck. Nothing else does: the others refuse, and
//! name the start that would.

use link_agent::{bridge, moved, settings::Settings};
use link_format::{Foreign, Name, Out, Report, Sentence, WithinExt, cmd, prose, sentence};

use super::held::is_part;
use crate::moving::journal::{self, Ending};
use crate::moving::lock::{
    MovingLock, being_moved, kept_asleep, try_moving_lock, try_starting_lock,
};
use crate::moving::{claim, teams};

/// What holds an agent here, whether or not its lock is held.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Holder {
    /// A move from this computer, its own or its team's, that hasn't
    /// ended: it may answer at `there`.
    Move { move_id: String, there: String },
    /// Another computer's move, `lnk agent pause --move` here.
    Claim { move_id: String },
    /// A pause no move here or elsewhere says is its.
    Pause,
    /// A restore of it that hasn't finished.
    Restore,
    /// Its arrival here by another computer's move didn't finish.
    Arrival,
}

impl Holder {
    /// Why nothing else is done with agent `name` meanwhile, and what ends
    /// it: a start, which finishes a move from here or takes it back, and
    /// ends any other hold but a restore, which is run again.
    pub(crate) fn refusal(&self, name: &str) -> Report {
        let agent = Name::new("agent", name);
        let start = cmd!("lnk agent start --agent {}", &agent);
        match self {
            Holder::Move { there, .. } => Report::error(sentence!(
                "{} may run on {}: its move hasn't ended.",
                &agent,
                Foreign::new(there)
            ))
            .why(prose!("One place runs the agent at a time."))
            .next(start, "finish the move, or take it back"),
            Holder::Claim { .. } => Report::error(sentence!(
                "{} is held by a move from another computer.",
                &agent
            ))
            .why(prose!(
                "That move finishes, or takes it back. If it was lost, a start here ends it."
            ))
            .next(start, "end that move, and start it here"),
            Holder::Restore => journal::half_restored(name).into(),
            Holder::Arrival => journal::not_arrived(name).into(),
            Holder::Pause => Report::error(sentence!("{} is paused for a move.", &agent))
                .why(prose!("A start here ends the pause."))
                .next(start, "start it here"),
        }
    }
}

/// What [`what_holds`] found.
pub(crate) struct Asked {
    /// The agent's lock, shared with other starts: none while another
    /// `lnk` moves, migrates or deletes it.
    pub(crate) lock: Option<MovingLock>,
    pub(crate) by: Option<Holder>,
}

/// What holds agent `agent` here, asked under its lock: its own moves'
/// journal, its team's (to a box, and to or from an account), another
/// computer's claim, and a pause. One this machine can't read is an error,
/// never taken for none.
pub(crate) fn what_holds(agent: &Settings) -> anyhow::Result<Asked> {
    let Some(id) = agent.agent_id() else {
        return Ok(Asked {
            lock: None,
            by: None,
        });
    };
    // Its lock first: nothing takes it once it's looked at.
    let lock = try_starting_lock(id)?;
    Ok(Asked {
        lock,
        by: holder(id, &agent.name)?,
    })
}

/// What holds agent `name` (`id`), its lock the caller's; without it, as it
/// is at this look.
pub(crate) fn holder(id: &str, name: &str) -> anyhow::Result<Option<Holder>> {
    if journal::restoring(id)?.is_some() {
        return Ok(Some(Holder::Restore));
    }
    holder_but_a_restore(id, name)
}

/// [`holder`], but for a restore cut short.
fn holder_but_a_restore(id: &str, name: &str) -> anyhow::Result<Option<Holder>> {
    if let Some(journal::Unfinished { move_id, there }) = journal::unfinished(id)? {
        return Ok(Some(Holder::Move { move_id, there }));
    }
    if journal::half_arrived(id)? {
        return Ok(Some(Holder::Arrival));
    }
    if let Some(move_id) = claim::holder(id)? {
        return Ok(Some(Holder::Claim { move_id }));
    }
    Ok(bridge::paused(name).then_some(Holder::Pause))
}

/// Refuses agent `agent`, its lock the caller's, while anything else holds
/// it.
pub(crate) fn refuse_held(agent: &Settings) -> Result<(), Report> {
    let Some(id) = agent.agent_id() else {
        return Ok(());
    };
    match holder(id, &agent.name)? {
        Some(holder) => Err(holder.refusal(&agent.name)),
        None => Ok(()),
    }
}

/// Agent `agent` held to be restarted, backed up, or to change or delete a
/// harness, until what's returned is dropped: refused while anything holds
/// it.
pub(crate) fn to_restart(agent: &Settings) -> Result<Option<MovingLock>, Report> {
    let asked = what_holds(agent)?;
    if asked.lock.is_none() && agent.agent_id().is_some() {
        return Err(being_moved(&agent.name).into());
    }
    match asked.by {
        Some(holder) => Err(holder.refusal(&agent.name)),
        None => Ok(asked.lock),
    }
}

/// Agent `agent` held for a restore of its state, until what's returned is
/// dropped: refused while anything holds it but such a restore cut short,
/// which goes on.
pub(crate) fn to_restore(agent: &Settings) -> Result<Option<MovingLock>, Report> {
    let Some(id) = agent.agent_id() else {
        return Ok(None);
    };
    let lock = try_moving_lock(id)?.ok_or_else(|| being_moved(&agent.name))?;
    match holder_but_a_restore(id, &agent.name)? {
        Some(holder) => Err(holder.refusal(&agent.name)),
        None => Ok(Some(lock.keep_asleep()?)),
    }
}

/// Whether agent `name`, asleep, may wake, and its lock while it does. A
/// move that only copies it holds the lock and lets it answer, so then it
/// wakes with none; a deletion or a migration of it doesn't.
pub(crate) fn to_wake(name: &str) -> anyhow::Result<Option<Box<dyn std::any::Any>>> {
    let agent = Settings::load(name)?;
    let asked = what_holds(&agent)?;
    if let (None, Some(id)) = (&asked.lock, agent.agent_id())
        && kept_asleep(id)?
    {
        return crate::lossy(Err(being_moved(name).into()));
    }
    // A move cut before its pause never took it from here: one that holds
    // the lock still isn't cut.
    let cut = match (&asked.by, &asked.lock, agent.agent_id()) {
        (Some(Holder::Move { .. }), Some(_), Some(id)) => journal::cut_unpaused(id, name)?,
        _ => false,
    };
    if let Some(holder) = asked.by
        && !cut
    {
        return crate::lossy(Err(holder.refusal(name)));
    }
    Ok(asked
        .lock
        .map(|lock| Box::new(lock) as Box<dyn std::any::Any>))
}

/// An agent held to be deleted, until it's dropped.
pub(crate) struct Deleting {
    /// Only what a restore of it cut short put here goes: the agent is
    /// elsewhere, and keeps its ID, its teams and this computer's word of
    /// it.
    pub(crate) only_here: bool,
    _held: Option<MovingLock>,
}

/// Agent `name` (`id`), which this computer's note puts at `at` (none for
/// one here), held to be deleted: an earlier move of it, or of its team,
/// finished or taken back first. Refused where that says it answers
/// elsewhere, where the other end can't say, or while another holds it.
/// Over a restore or an arrival of it cut short while it's elsewhere, only
/// what that put here is to go ([`Deleting::only_here`]).
pub(crate) fn to_delete(
    out: &mut Out,
    (name, id): (&str, &str),
    at: Option<&moved::Place>,
) -> Result<Deleting, Report> {
    // The move or migration it's a part of holds it already.
    if is_part(name) {
        return Ok(Deleting {
            only_here: false,
            _held: try_moving_lock(id)?,
        });
    }
    let agent = Name::new("agent", name);
    teams::recover_member(out, id, Ending::Delete).map_err(|err| undeleted(&agent, err))?;
    let lock = try_moving_lock(id)?
        .ok_or_else(|| being_moved(name))?
        .keep_asleep()?;
    journal::recover(out, id, Ending::Delete).map_err(|err| undeleted(&agent, err))?;
    let now = moved::of_id(id)?;
    // A restore or an arrival of it cut short is given up: where it's
    // elsewhere, that copy and all that names it stay.
    let half_here =
        journal::restoring(id)? == Some(journal::Restore::Agent) || journal::half_arrived(id)?;
    if at.is_none() && half_here && (now.is_some() || journal::copy_left(id)?.is_some()) {
        return Ok(Deleting {
            only_here: true,
            _held: Some(lock),
        });
    }
    if let Some(note) = &now
        && at != Some(&note.to)
    {
        return Err(Report::error(sentence!(
            "{} runs on {}, where its move finished, so it wasn't deleted.",
            &agent,
            note.place()
        ))
        .next(
            cmd!("lnk agent move here --agent {}", &agent),
            "bring it back, to delete it here",
        ));
    }
    if now.is_none() && at.is_some() {
        return Err(Report::error(sentence!(
            "{} is here now, where its move finished, so it wasn't deleted.",
            &agent
        ))
        .next(cmd!("lnk agent delete {}", &agent), "delete it here"));
    }
    if let Some(there) = journal::copy_left(id)? {
        use crate::moving::machines::{cut_off, waits};
        let mut kept = Report::error(sentence!(
            "A copy of {} is still on {}, stopped, and it doesn't answer.",
            &agent,
            Name::new("box", &there)
        ))
        .why(prose!(
            "Deleting it here would lose word of that copy. It's removed once the box answers."
        ));
        if cut_off(&there, &waits(&there)?)? {
            kept = kept.next(
                cmd!("lnk box delete {}", Name::new("box", &there)),
                "finish its deletion, which was cut off, and the copy goes with it",
            );
        }
        return Err(kept
            .next(
                cmd!("lnk box start {}", Name::new("box", &there)),
                "start the box if it's stopped",
            )
            .next(cmd!("lnk agent delete {}", &agent), "delete it then")
            .next(
                cmd!("lnk agent start --agent {}", &agent),
                "keep it, and start it here",
            ));
    }
    match holder_but_a_restore(id, name).within("looking what holds it")? {
        // One paused and no more is only stopped, and what half arrived
        // is all that goes.
        None | Some(Holder::Pause | Holder::Arrival) => Ok(Deleting {
            only_here: false,
            _held: Some(lock),
        }),
        Some(holder) => Err(holder.refusal(name)),
    }
}

/// `err`, what kept agent `agent`'s move from ending, as why it wasn't
/// deleted.
fn undeleted(agent: &Name, err: Report) -> Report {
    let why = match &err.why {
        Some(why) => format!("{} {why}", err.headline),
        None => err.headline.to_string(),
    };
    let mut report = Report::error(sentence!(
        "{} wasn't deleted: a move of it hasn't ended.",
        agent
    ))
    .why(Sentence::adopt(&why));
    report.exit = err.exit;
    report.next = err.next.clone();
    report.next(cmd!("lnk agent delete {}", agent), "delete it once it has")
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "a1b2c3d4e5f6";
    const MOVE: &str = "0123456789abcdef0123456789abcdef";

    /// What each hold of an agent asleep does to its wake, each in a home
    /// of its own: a move that only copies it lets it answer, and nothing
    /// else does.
    #[test]
    fn each_hold_but_a_copys_keeps_an_agent_from_waking() {
        const HOLD: &str = "LNK_TEST_HOLD";
        let holds = [
            ("nothing", true),
            ("copying", true),
            ("come-here", true),
            ("cut-at-its-pause", true),
            ("paused-and-cut", false),
            ("switched", false),
            ("pausing", false),
            ("deleting", false),
            ("migrating", false),
            ("landing", false),
            ("team", false),
            ("hosted-team", false),
            ("claim", false),
            ("pause", false),
        ];
        if let Ok(hold) = std::env::var(HOLD) {
            let (_, wakes) = holds.iter().find(|(name, _)| *name == hold).unwrap();
            let lock = held_by(&hold);
            let woken = to_wake("main");
            assert_eq!(woken.is_ok(), *wakes, "{hold}: {:?}", woken.err());
            // The lock is the wake's where nobody else has it.
            if let Ok(held) = woken {
                assert_eq!(held.is_none(), lock.is_some(), "{hold}");
            }
            return;
        }
        let thread = std::thread::current();
        let test = thread.name().unwrap();
        for (hold, _) in holds {
            let home = link_test_kit::TempDir::short_out_of_tmp("holds");
            if !link_test_kit::gate::settings(&home.join("Safe/Agents/main/agent.toml")) {
                return;
            }
            let log = home.join("fixture.log");
            let mut command = link_test_kit::process::rerun(test, &home, &log).unwrap();
            command.env(HOLD, hold);
            let process = link_test_kit::ChildGroup::spawn(&mut command).unwrap();
            let status = link_test_kit::eventually(
                "a hold's scenario",
                std::time::Duration::from_secs(30),
                || process.try_status().unwrap(),
            );
            let said = link_test_kit::process::rerun_said(&log);
            assert!(status.success(), "{hold}: {said}");
        }
    }

    /// Agent main here, held by `hold`, and its lock where a move has it.
    fn held_by(hold: &str) -> Option<MovingLock> {
        let mut agent = Settings::new("main");
        agent.id = Some(link_agent::settings::ids::workload(ID).unwrap());
        agent.save().unwrap();
        let moving = link_files::layout::Hidden::Moving.path();
        link_files::create_private_dir(&moving).unwrap();
        let ends = |from: &str, to: &str, step: &str| {
            let end = |name: &str| match name {
                "here" => "{ kind = \"here\" }".to_string(),
                name => format!("{{ kind = \"box\", name = \"{name}\" }}"),
            };
            format!(
                "name = \"main\"\nid = \"{ID}\"\nmove_id = \"{MOVE}\"\nfrom = {}\nto = {}\n\
                 step = \"{step}\"\n",
                end(from),
                end(to)
            )
        };
        let own = |from, to, step| {
            let journal = format!("schema = 1\n\n[[move]]\n{}", ends(from, to, step));
            link_files::write_private(&moving.join(format!("{ID}.toml")), journal.as_bytes())
                .unwrap();
        };
        match hold {
            "copying" => {
                own("here", "b1", "copy");
                return try_moving_lock(ID).unwrap();
            }
            // A move at its pause, not cut.
            "pausing" => {
                own("here", "b1", "paused");
                return try_moving_lock(ID).unwrap();
            }
            "deleting" => {
                let deleting = to_delete(&mut Out::capture(false, &[]).0, ("main", ID), None);
                return deleting.map_err(|err| err.headline.clone()).unwrap()._held;
            }
            "migrating" => {
                let held = crate::moving::lock::moving_lock(ID, "main").unwrap();
                return Some(held.keep_asleep().unwrap());
            }
            "come-here" => own("b1", "here", "switched"),
            "switched" => own("here", "b1", "switched"),
            "cut-at-its-pause" => own("here", "b1", "paused"),
            "paused-and-cut" => {
                own("here", "b1", "paused");
                link_files::write_private(&bridge::pause_mark("main"), b"").unwrap();
            }
            "landing" => own("b1", "here", "paused"),
            "team" => {
                let teams = moving.join("teams");
                link_files::create_private_dir(&teams).unwrap();
                let journal = format!(
                    "schema = 1\nteam = \"company\"\nteam_id = \"t4m9q2x7k1ab\"\n\
                     move_id = \"{MOVE}\"\nfrom = {{ kind = \"here\" }}\n\
                     to = {{ kind = \"box\", name = \"b1\" }}\nstep = \"paused\"\n\
                     file = \"\"\n\n[[member]]\n{}",
                    ends("here", "b1", "paused")
                );
                link_files::write_private(&teams.join("t4m9q2x7k1ab.toml"), journal.as_bytes())
                    .unwrap();
            }
            "hosted-team" => {
                let root = link_files::layout::Hidden::TeamMoving.path().join(MOVE);
                link_files::create_private_dir(&root).unwrap();
                let finish = serde_json::json!({
                    "schema": 1, "account": "host", "incoming": true, "no_start": false,
                    "step": "paused",
                    "group": {"id": MOVE, "file": "", "folder": "", "members": [
                        {"id": ID, "name": "main", "movement": MOVE}
                    ]},
                });
                link_files::write_private(&root.join("finish.json"), finish.to_string().as_bytes())
                    .unwrap();
            }
            "claim" => {
                link_files::write_private(&moving.join(format!("{ID}.claim")), MOVE.as_bytes())
                    .unwrap();
            }
            "pause" => link_files::write_private(&bridge::pause_mark("main"), b"").unwrap(),
            _ => {}
        }
        None
    }
}
