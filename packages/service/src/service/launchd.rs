//! Unloading a launchd job, and ending what it ran that launchd let go.

use super::*;

/// How long an unload waits for launchd to let a job go: past [`ENDS`], so
/// a job still ending, as one with a database open is, is never killed
/// sooner than launchd would.
pub(super) const UNLOADS: Duration = ENDS.saturating_add(Duration::from_secs(5));

/// Unloads the job and ends all it ran ([`unload_job`]): launchd ends a
/// job's own process and its group, and forgets the job, while a program
/// it ran in a session of its own can run on. Those are asked to end too,
/// and killed after [`ENDS`]: an error, naming them, when any still runs.
/// What it ran is kept in the runtime folder until it's seen gone, so the
/// unload after one that failed or was cut off still ends it.
pub(super) fn unload(label: &str) -> anyhow::Result<()> {
    unload_within(label, ENDS)
}

/// [`unload`], what the job leaves given `grace` to end.
pub(super) fn unload_within(label: &str, grace: Duration) -> anyhow::Result<()> {
    if !managed() {
        return Ok(());
    }
    let kept = tree::Left::of(label)?;
    let mut ran = kept.known();
    // Seen while the job's process is there to say what it runs: where it
    // can't be, nothing is stopped, so the next try can see it.
    if let Some(pid) = states::launchd_pid(label)
        && let Some(mut now) = Tree::of(pid)
            .with_context(|| format!("couldn't look at what {label} runs: it isn't stopped"))?
    {
        if let Some(before) = ran.take() {
            now.join(before);
        }
        ran = Some(now);
    }
    let Some(mut ran) = ran else {
        return unload_job(label, || {});
    };
    kept.begin(&ran);
    let mut unseen = Ok(());
    let unloaded = unload_job(label, || {
        if unseen.is_ok() {
            unseen = ran.grow();
        }
    });
    // Whatever launchd said: nothing the job ran is left running.
    let ended = match unloaded.is_ok() {
        true => unseen.and_then(|()| ran.end(label, grace)),
        false => unseen,
    };
    let done =
        unloaded.and(ended.with_context(|| format!("couldn't end all that {label} left running")));
    kept.settle(done, &ran)
}

/// Unloads the job, waiting up to [`UNLOADS`] until launchd has let it go:
/// `bootout` returns before the job is gone, and refuses one that isn't
/// loaded. One that stays is killed and unloaded once more: an error when
/// it's still loaded then. `look` is called while it's waited for.
#[expect(
    clippy::disallowed_methods,
    reason = "launchd says nothing when an unload is done: its state is polled"
)]
fn unload_job(label: &str, mut look: impl FnMut()) -> anyhow::Result<()> {
    let target = target_of(label);
    let loaded = || {
        link_secretive::process::command("launchctl")
            .args(["print", &target])
            .output()
            .is_ok_and(|o| o.status.success())
    };
    let mut refused = None;
    for killing in [false, true] {
        if killing && let Err(why) = launchctl(&["kill", "SIGKILL", &target]) {
            link_format::daemon::debug!("launchd didn't kill {label}: {why:#}");
        }
        // A job slow to end is still unloading ("36: Operation now in
        // progress"), so it's waited for too.
        refused = launchctl(&["bootout", &target])
            .err()
            .filter(|why| !format!("{why:#}").contains("in progress"));
        let every = Duration::from_millis(200);
        let polls = match refused {
            Some(_) => 0,
            None => UNLOADS.as_millis() / every.as_millis(),
        };
        for poll in 0..=polls {
            if poll > 0 {
                std::thread::sleep(every);
            }
            if !loaded() {
                return Ok(());
            }
            look();
        }
    }
    let still =
        format!("launchd still has {label} loaded: unload it with launchctl bootout {target}");
    Err(match refused {
        Some(why) => why.context(still),
        None => anyhow::anyhow!(still),
    })
}
