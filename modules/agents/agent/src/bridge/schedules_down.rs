//! An agent's owner told once that its schedules have been down for a
//! while, and once that they run again: a mark beside its settings, where
//! no harness reaches, keeps that they were told, so a bridge started
//! again tells nothing twice.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use link_scheduler_tool_contract::health::{Runs, Spell};

use super::carrying::PAUSE_LOOK;
use super::*;
use crate::constants::{
    SCHEDULES_DOWN_FOR, SCHEDULES_DOWN_TRIES, SCHEDULES_LOOK, schedules_back, schedules_down,
};

/// A runner's starts and ends, kept as it's watched.
#[derive(Clone, Default)]
pub(crate) struct Spelled(Arc<Mutex<Spell>>);

impl Spelled {
    pub(crate) fn started(&self) {
        self.with(|spell| spell.started(crate::moved::now()));
    }

    pub(crate) fn failed(&self) {
        self.with(|spell| spell.failed(crate::moved::now()));
    }

    pub(crate) fn runs(&self) -> Option<Runs> {
        self.with(|spell| spell.runs(crate::moved::now()))
    }

    fn with<T>(&self, act: impl FnOnce(&mut Spell) -> T) -> T {
        act(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// An agent's own runner: each end said in the log ([`crate::kept::Said`]),
/// and kept.
pub(crate) struct Own(pub crate::kept::Said, pub Spelled);

impl crate::kept::Watch for Own {
    fn started(&mut self, child: &mut std::process::Child) {
        self.1.started();
        self.0.started(child);
    }

    fn ended(&mut self, how: &std::io::Result<std::process::ExitStatus>) -> bool {
        self.1.failed();
        self.0.ended(how)
    }
}

/// The mark that agent `agent`'s owner was told its schedules are down:
/// `~/.lnk/safe/agents/<agent>/schedules-down`.
pub(crate) fn mark(agent: &str) -> PathBuf {
    settings::config_of(agent).join("schedules-down")
}

/// What the owner is still to be told of schedules that run as `runs`
/// says, at `now`, `told` whether they were told they're down.
pub(crate) fn owed(runs: Runs, told: bool, now: u64) -> Option<String> {
    match runs {
        Runs::Down { since, tries } => {
            let down = Duration::from_secs(now.saturating_sub(since));
            (!told && down >= SCHEDULES_DOWN_FOR && tries >= SCHEDULES_DOWN_TRIES)
                .then(|| schedules_down(down))
        }
        Runs::Steady => told.then(schedules_back),
    }
}

/// Tells the owner through `way_in` what they're owed of `runs` at `now`,
/// if anything, `mark` kept first that they were told: where it can't be,
/// they aren't, rather than at each look. It's put back when telling them
/// fails, so they're told later.
pub(crate) fn tell(way_in: &WayIn, mark: &Path, runs: Runs, now: u64) -> anyhow::Result<()> {
    let Some(text) = owed(runs, mark.exists(), now) else {
        return Ok(());
    };
    let down = matches!(runs, Runs::Down { .. });
    keep(mark, down)?;
    way_in
        .tell_owner(&text)
        .map_err(|err| match keep(mark, !down) {
            Ok(()) => err,
            Err(back) => err.context(format!("and it isn't tried again: {back:#}")),
        })
}

/// Keeps in `mark` whether the owner was `told` what it marks.
pub(super) fn keep(mark: &Path, told: bool) -> anyhow::Result<()> {
    match told {
        true => link_files::write_private(mark, b"").within(format!("writing {}", mark.display())),
        false => std::fs::remove_file(mark).within(format!("removing {}", mark.display())),
    }
}

/// [`tell`]s agent `agent`'s owner how its own runner, `spelled`, runs,
/// until `stop`.
#[expect(
    clippy::disallowed_methods,
    reason = "looks how long its runner has been down, which nothing announces"
)]
pub(super) fn keep_telling(way_in: &WayIn, agent: &str, spelled: &Spelled, stop: &AtomicBool) {
    let mut looked = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        if looked.elapsed() >= SCHEDULES_LOOK {
            looked = Instant::now();
            if let Some(runs) = spelled.runs()
                && let Err(err) = tell(way_in, &mark(agent), runs, crate::moved::now())
            {
                link_format::daemon::warn!("telling the owner how its schedules run: {err:#}");
            }
        }
        std::thread::sleep(PAUSE_LOOK);
    }
}
