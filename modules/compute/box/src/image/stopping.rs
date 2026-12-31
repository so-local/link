//! A box stopped for `lnk box image create` to save its disk, and put
//! back as it was when it couldn't be.

use super::*;
use link_box::state::Machine;

/// Stops `machine`, running at `ip`, its disk ready to save: with a
/// deadline, the timer that ends it is left out of the image. It's marked
/// as out first, so the box's next start puts it back whatever comes of
/// the save.
pub(super) fn stop(
    out: &mut Out,
    steps: &mut Steps,
    machine: &Machine,
    ip: &str,
) -> anyhow::Result<()> {
    let shown = Name::new("box", &machine.name);
    // Before the trim, which drops the file's blocks.
    ssh::script_output(ip, link_box::setup::WITHOUT_SWAP).map_err(|err| {
        said(
            failed(
                sentence!(
                    "Couldn't turn off the swap of {}, so didn't save it.",
                    &shown
                ),
                err,
            )
            .next(
                cmd!("lnk box stop {}", &shown),
                "stop it, which empties its swap",
            )
            .next(
                cmd!("lnk box start {}", &shown),
                "then start it, and save it again",
            ),
        )
    })?;
    // The freed blocks of what was deleted (the old secrets among them)
    // are dropped from the disk, where the cloud's copy can't read them.
    // A disk that doesn't take it keeps them.
    link_format::Reported::reported(
        ssh::script_output(ip, "sudo -n fstrim -a 2>&1 || true\n"),
        "trim the box's disk before saving it",
    );
    let timed = ssh::script_output(ip, &link_box::setup::has_deadline())
        .within("reading whether the box has a deadline")?
        .trim()
        == "timed";
    if timed {
        saved(machine, |kept| kept.timer_off = true)?;
    }
    ssh::script_output(ip, link_box::setup::WITHOUT_DEADLINE)
        .within("leaving the box's deadline out of its image")?;
    out.step(steps, phrase!("Stopping {}", &shown));
    call(machine, "stop")?;
    ssh::close(ip);
    saved(machine, |kept| kept.state = "stopped".into())
}

/// `machine`, which couldn't be stopped, as it was before: its deadline's
/// timer and, when the save `removed` it, its keeper of secrets are put
/// back at once. A timer that can't be now is at its next start.
pub(super) fn still_running(out: &mut Out, machine: &Machine, ip: &str, removed: bool) {
    let shown = Name::new("box", &machine.name);
    let timer = Boxes::load().and_then(|boxes| {
        let mut kept = boxes.pick(Some(&machine.name))?.clone();
        crate::reaching::timer_back(&mut kept, ip)
    });
    if let Err(err) = timer {
        out.block(
            Report::warning(sentence!(
                "{} doesn't end at its deadline until it is started again.",
                &shown
            ))
            .why(words(&err))
            .next(cmd!("lnk box start {}", &shown), "put its deadline back"),
        );
    }
    link_format::Reported::reported(
        ssh::script_output(ip, &link_box::setup::swap_back()),
        "turn the box's swap back on",
    );
    if removed && let Err(err) = keeper_back(ip) {
        out.block(keeper_missing(&shown, &err));
    }
}

/// Saves `change` to `machine` as this computer keeps it now.
fn saved(machine: &Machine, change: impl FnOnce(&mut Machine)) -> anyhow::Result<()> {
    Boxes::update(|boxes| {
        if let Some(kept) = boxes.get_mut(&machine.name)
            && kept.id == machine.id
        {
            change(kept);
        }
    })
}
