//! `lnk box delete`: a box deleted from its cloud and forgotten.

use super::*;
use link_box::said::Unanswered;
use link_box_contract::Released;
use link_box_contract::going::Hold;
use link_cloud_contract::MachineState;
use link_format::{Question, Refuser, Sentence};

/// What else goes with a box its cloud no longer has. With no installation
/// ID `known`, its cloud may not be able to tell what was the box's.
pub(super) fn forgetting(known: bool) -> link_format::Prose {
    match known {
        true => prose!(
            "Anything there that would start it again, such as a spot request, ends too, with any machine it has started since."
        ),
        false => prose!(
            "Anything there that would start it again, such as a spot request, ends too where its cloud can still tell which was its own. What may be is named and left."
        ),
    }
}

pub(super) fn delete(out: &mut Out, name: &str, yes: bool) -> anyhow::Result<Done> {
    // `<name>@<installation ID>` is that box alone, whatever it's called now.
    let (named, id) = link_box_contract::BoxIdentity::split(name);
    // A box kept with no ID is never found by one.
    if let Some(err) = id.and_then(|id| link_machine::machine::check_id(id).err()) {
        let shown = Name::typed("box", name);
        return Err(said(
            link_box::said::failed(sentence!("Couldn't tell which box {} is.", &shown), err)
                .next(
                    cmd!("lnk box list"),
                    "list your boxes, and give one's name alone",
                )
                .exit(link_format::Exit::Usage),
        ));
    }
    let boxes = Boxes::load()?;
    let name = match id {
        Some(id) => boxes
            .boxes
            .iter()
            .find(|saved| saved.machine_id == id)
            .map_or(name, |saved| saved.name.as_str()),
        None => name,
    };
    if let Some(machine) = link_box::native::find(name)? {
        return delete_here(out, &machine, yes, Holding::Kept);
    }
    if let Some(machine) = link_box::machine::find(name)? {
        return delete_vm(out, &machine, yes, Holding::Kept);
    }
    if boxes.get(name).is_none() && out.can_ask() {
        return say_gone(out, named, id);
    }
    let machine = boxes.pick(Some(name))?.clone();
    let going = going(&machine)?;
    let done = match delete_in_cloud(out, machine.clone(), yes, &going) {
        // No account here can answer for it: only its record can go.
        Err(err) if err.is::<Unanswered>() => forget_record(out, &machine, err),
        done => done,
    }?;
    going.end()?;
    Ok(done)
}

/// Box `machine` held for its deletion, refused while a move to or from it
/// runs, which would end on a box that's gone.
pub(super) fn going(machine: &Machine) -> anyhow::Result<Hold> {
    let shown = Name::new("box", &machine.name);
    link_box_contract::going::goes(&machine.name)?.ok_or_else(|| {
        said(
            Report::error(sentence!("Didn't delete {}, which is in use.", &shown))
                .why(prose!(
                    "An agent is being moved to or from it, or another lnk is deleting it."
                ))
                .exit(Exit::Usage)
                .next(
                    cmd!("lnk box delete {}", &shown),
                    "try again once that's over",
                ),
        )
    })
}

/// `remove`, which asks a cloud to delete machine `id`, one of `boxes`, run
/// with that kept in each of their holds: a move that finds the deletion cut
/// off, its answer lost, takes nothing there. A refusal may come after part
/// of it was done, so only one whose machine still runs never began.
pub(super) fn begun(
    boxes: &[(&Machine, &Hold)],
    id: &str,
    remove: impl FnOnce() -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    for (_, hold) in boxes {
        hold.begin(id)?;
    }
    remove().inspect_err(|err| {
        let refused = err.chain().any(|c| c.is::<link_format::Refused>());
        for (machine, hold) in boxes.iter().filter(|_| refused) {
            // Not known to run: the note stays, and the refusal is said.
            if matches!(link_box::state_of(machine), Ok(Some(MachineState::Running))) {
                link_format::Reported::reported(hold.end(), "note that the deletion never began");
            }
        }
    })
}

/// Box `name` runs, so a deletion of it that was cut off isn't under way.
pub(super) fn kept(name: &str) -> anyhow::Result<()> {
    match link_box_contract::going::goes(name)? {
        Some(hold) => Ok(hold.end()?),
        None => Ok(()),
    }
}

/// What a deletion does with what lives only on the box.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Holding {
    /// Refused while there is any ([`refuse_held`]).
    Kept,
    /// Lost with the box, which was named by its ID, each said.
    Lost,
}

impl Holding {
    pub(super) fn settle(self, out: &mut Out, machine: &Machine) -> anyhow::Result<()> {
        if self == Holding::Kept {
            return refuse_held(machine);
        }
        let lost = held(machine);
        for lost in lost.lives.iter().chain(&lost.unread) {
            out.block(Report::warning(Sentence::adopt(lost)));
        }
        Ok(())
    }
}

/// `lnk box delete --id <id> --cloud here`: the box on this computer of that
/// ID, whatever lives there; one that isn't there is said, as in a cloud.
pub(super) fn delete_here_by_id(out: &mut Out, id: &str, yes: bool) -> anyhow::Result<Done> {
    let named = Boxes::load()?
        .boxes
        .into_iter()
        .find(|machine| machine.here.is_some() && machine.id == id);
    if let Some(machine) = named {
        return delete_here(out, &machine, yes, Holding::Lost);
    }
    if let Some(machine) = link_box::machine::of_id(id)? {
        return delete_vm(out, &machine, yes, Holding::Lost);
    }
    Ok(Done::success(sentence!(
        "No box on this computer has the ID {}.",
        Value::from(id.to_string())
    ))
    .next(cmd!("lnk box list"), "list your boxes"))
}

/// `lnk box delete` of a VM box on this computer: the machine and its disk.
fn delete_vm(
    out: &mut Out,
    machine: &Machine,
    yes: bool,
    holding: Holding,
) -> anyhow::Result<Done> {
    let _going = going(machine)?;
    holding.settle(out, machine)?;
    let shown = Name::new("box", &machine.name);
    if !out.asks(
        Question::confirm(
            sentence!("Delete the VM box {} and its disk?", &shown),
            false,
        )
        .yes(yes),
    )? {
        return Err(said(
            Report::refusal(Refuser::Person, sentence!("Didn't delete {}.", &shown)).next(
                cmd!("lnk box stop {}", &shown),
                "stop it instead, keeping its disk",
            ),
        ));
    }
    let deleting = out.activity(phrase!("Deleting {}", &shown));
    link_box::machine::remove(&machine.name)?;
    let stays = released(&identity(machine));
    drop(deleting);
    for stay in stays {
        out.block(Report::warning(Sentence::adopt(&stay)));
    }
    Ok(
        Done::success(sentence!("{} is gone, with its disk.", &shown))
            .next(cmd!("lnk box list"), "list your boxes"),
    )
}

/// `lnk box delete` of a box whose cloud account can't be asked: its
/// record forgotten, once a person says so knowing its machine may still
/// run. `--yes` never answers that, and with no one to ask, `why` is said,
/// which names both ways on.
fn forget_record(out: &mut Out, machine: &Machine, why: anyhow::Error) -> anyhow::Result<Done> {
    if !out.can_ask() {
        return Err(why);
    }
    let shown = Name::new("box", &machine.name);
    let within = match &machine.cloud_account {
        Some(cloud) => format!("{} ({})", clean(cloud), clean(&machine.account)),
        None => clean(&machine.account),
    };
    let report = link_box::said::failed(sentence!("Couldn't ask about {}.", &shown), why);
    let mut warning = Report::warning(report.headline.clone());
    warning.why = report.why.clone();
    out.block(warning);
    if !out.asks(Question::confirm(
        sentence!(
            "Forget {} here? Its machine in {} may still run, and be billed.",
            &shown,
            Value::from(within.clone())
        ),
        false,
    )
    .why(prose!(
        "What Link gave it, such as a copy of a secret, is forgotten here too, and stays there if the box does."
    )))? {
        return Err(said(report));
    }
    let lost = held(machine);
    for lost in lost.lives.iter().chain(&lost.unread) {
        out.block(Report::warning(Sentence::adopt(lost)));
    }
    drop_record(machine)?;
    for stay in released(&identity(machine)) {
        out.block(Report::warning(Sentence::adopt(&stay)));
    }
    let which = match machine.id.is_empty() {
        true => String::new(),
        false => format!(" {}", clean(&machine.id)),
    };
    Ok(Done::success(sentence!(
        "Forgot {}; its machine{} in {} may still run, and be billed.",
        &shown,
        which,
        Value::from(within)
    ))
    .next(cmd!("lnk box list"), "list your boxes"))
}

/// `lnk box delete` of a box this computer has no record of, as after an
/// uninstall that kept your secrets and not your boxes: only a person can
/// say it's gone, and then what other modules gave it, by its installation
/// ID when it's given and else by its name, is let go of ([`released`]).
fn say_gone(out: &mut Out, name: &str, id: Option<&str>) -> anyhow::Result<Done> {
    check_name(name)?;
    let shown = Name::new("box", name);
    if !out.asks(
        Question::confirm(sentence!("Is {} gone?", &shown), false).why(prose!(
            "This computer has no record of a box with that name, so nothing is deleted in your cloud, where it may still run and be billed. Saying yes only forgets what Link gave it, such as a copy of a secret, which stays there if the box does."
        )),
    )? {
        return Err(said(
            Report::error(sentence!("Couldn't find a box named {}.", &shown))
                .next(cmd!("lnk box list"), "list your boxes")
                .exit(Exit::Usage),
        ));
    }
    for stay in released(&link_box_contract::BoxIdentity {
        name: name.into(),
        machine_id: id.unwrap_or_default().into(),
    }) {
        out.block(Report::warning(Sentence::adopt(&stay)));
    }
    Ok(
        Done::success(sentence!("Forgot what Link gave {}.", &shown))
            .next(cmd!("lnk box list"), "list your boxes"),
    )
}

/// `machine`'s record gone, and the host keys pinned for it, but those of
/// another of your boxes its cloud has given its address to since.
fn drop_record(machine: &Machine) -> anyhow::Result<()> {
    let mut theirs = false;
    let is_it = |saved: &Machine| {
        saved.name == machine.name
            && saved.id == machine.id
            && saved.machine_id == machine.machine_id
    };
    Boxes::update(|boxes| {
        theirs = boxes
            .boxes
            .iter()
            .any(|other| !is_it(other) && other.ip.is_some() && other.ip == machine.ip);
        boxes.boxes.retain(|saved| !is_it(saved));
    })?;
    if let Some(ip) = machine.ip.as_ref().filter(|_| !theirs) {
        ssh::forget(ip);
        ssh::close(ip);
    }
    Ok(())
}

/// `lnk box delete` of a cloud box: its machine gone from its cloud, and
/// its record with it.
fn delete_in_cloud(
    out: &mut Out,
    mut machine: Machine,
    yes: bool,
    going: &Hold,
) -> anyhow::Result<Done> {
    let name = machine.name.clone();
    let shown = Name::new("box", &name);
    if machine.id.is_empty() && link_machine::machine::check_id(&machine.machine_id).is_ok() {
        // Its `lnk box create` may be asking for it still, whatever became
        // of what ran that: its answer is waited for.
        link_box::state::Launch::wait(&machine.machine_id, || {
            link_format::aside(link_format::Note(sentence!(
                "{} is still being made, so this waits for its cloud's answer.",
                &shown
            )));
        })?;
        let known = Boxes::load()?
            .boxes
            .into_iter()
            .find(|saved| saved.machine_id == machine.machine_id);
        let Some(known) = known else {
            return Ok(Done::success(sentence!(
                "{} is gone: never made, or deleted meanwhile.",
                &shown
            ))
            .next(cmd!("lnk box list"), "list your boxes"));
        };
        machine = known;
    }
    if machine.id.is_empty() {
        // A name `lnk box create` kept, stopped before its cloud said which
        // machine it made: one it made all the same is deleted as any is.
        let asking = out.activity(phrase!("Asking {}'s cloud whether it was made", &shown));
        let made = link_box::made(&machine).map_err(|err| unasked(&machine, err))?;
        drop(asking);
        let Some(id) = made else {
            forget(&machine)?;
            return Ok(
                Done::success(sentence!("{} was never made; forgot its name.", &shown))
                    .next(cmd!("lnk box list"), "list your boxes"),
            );
        };
        machine = adopt(machine, id)?;
    }
    // Deleted in its cloud, outside Link: nothing is left there to
    // delete, and what lived on it is lost with it, so it's only forgotten
    // here, saying what it held and how each comes back.
    // Asked whatever is kept here, since one kept as gone may be back.
    let state = link_box::state_of(&machine).map_err(|err| unasked(&machine, err))?;
    let gone = state == Some(MachineState::Gone);
    // One listed as gone is deleted to forget it: back in its cloud, a yes
    // given before it was seen there doesn't delete it with its disk.
    let back = !gone && machine.state == MachineState::Gone.as_str();
    let deleting = if gone {
        let mut seen = machine.clone();
        seen.seen(MachineState::Gone, None);
        keep(&seen)?;
        let lost = held(&machine);
        if !out.asks(
            Question::confirm(
                sentence!("Forget {}, which its cloud no longer has?", &shown),
                false,
            )
            .why(forgetting(!machine.machine_id.is_empty()))
            .yes(yes),
        )? {
            return Err(said(Report::refusal(
                Refuser::Person,
                sentence!("Didn't forget {}.", &shown),
            )));
        }
        for lost in lost.lives.iter().chain(&lost.unread) {
            out.block(Report::warning(Sentence::adopt(lost)));
        }
        out.activity(phrase!("Forgetting {}", &shown))
    } else {
        refuse_held(&machine)?;
        if back {
            let mut seen = machine.clone();
            if let Some(state) = state {
                seen.seen(state, None);
            }
            keep(&seen)?;
        }
        if back && yes && !out.can_ask() {
            return Err(said(
                Report::error(sentence!(
                    "Didn't delete {}: its cloud had lost it, and has it again.",
                    &shown
                ))
                .next(
                    cmd!("lnk box delete {} --yes", &shown),
                    "delete it and its disk, with everything on it",
                )
                .exit(Exit::Usage),
            ));
        }
        if !out.asks(
            Question::confirm(
                sentence!("Delete {} and its disk? Everything on it is lost.", &shown),
                false,
            )
            .yes(yes && !back),
        )? {
            return Err(said(
                Report::refusal(Refuser::Person, sentence!("Didn't delete {}.", &shown)).next(
                    cmd!("lnk box stop {}", &shown),
                    "stop it instead, keeping its disk",
                ),
            ));
        }
        out.activity(phrase!("Deleting {}", &shown))
    };
    let account = account(&machine.account)?;
    let own = &machine.machine_id;
    begun(&[(&machine, going)], &machine.id, || {
        link_box::remove(account.duplicate(), &machine.place, &machine.id, own)
    })?;
    // The adapter deletes what it made for boxes there once none is left.
    let cleaned = cloud::call(
        &account.kind.clone(),
        "cleanup",
        &Request {
            account,
            place: Some(machine.place.clone()),
            spec: Some(cloud_spec(
                &machine.name,
                &machine.size,
                &machine.machine_id,
                &owner().unwrap_or_default(),
                &BoxSpec::default().want(&machine.kind),
                None,
            )?),
            ..Request::default()
        },
    );
    drop_record(&machine)?;
    // Gone from its cloud: what other modules gave it (a key to their
    // storage) is taken back by them.
    let stays = released(&identity(&machine));
    drop(deleting);
    if let Err(err) = cleaned {
        out.block(
            Report::warning(sentence!("Not all Link made for boxes there is gone."))
                .why(words(&err)),
        );
    }
    for stay in stays {
        out.block(Report::warning(Sentence::adopt(&stay)));
    }
    let done = match gone {
        true => sentence!("Forgot {}, which its cloud no longer had.", &shown),
        false => sentence!("{} is gone, with its disk.", &shown),
    };
    Ok(Done::success(done).next(cmd!("lnk box list"), "list your boxes"))
}

/// `err`, which asking `machine`'s cloud about it ended in, with what to do
/// when it goes on: an account that's closed, or whose sign-in was taken
/// back, never answers, and once it's disconnected the box can be
/// forgotten.
fn unasked(machine: &Machine, err: anyhow::Error) -> anyhow::Error {
    if err.is::<Unanswered>() {
        return err;
    }
    let shown = Name::new("box", &machine.name);
    said(
        failed(
            match machine.id.is_empty() {
                true => sentence!("Couldn't find out whether {} was made.", &shown),
                false => sentence!("Couldn't ask {}'s cloud about it.", &shown),
            },
            err,
        )
        .next(cmd!("lnk box delete {}", &shown), "try again")
        .next(
            cmd!(
                "lnk cloud disconnect {}",
                Name::new("account", &machine.account)
            ),
            "if that account is closed or its sign-in was taken back, disconnect it, then delete the box again to forget it here",
        ),
    )
}

/// The question [`link_box_contract::HELD`], in Box's types.
const HELD: link_core::answers::Question<link_box_contract::BoxIdentity, link_box_contract::Held> =
    link_core::answers::Question::new(link_box_contract::HELD, link_box_contract::HELD_PROTOCOL);

/// Refused while box `machine` holds what lives only there, as each
/// module answering [`HELD`] says (an agent that moved there): deleting
/// it would lose that with the box, so each comes home first. A module
/// that can't say may be the one it lives by, so the box is kept then too,
/// and either way it names what deletes it whatever it holds ([`by_id`]).
fn refuse_held(machine: &Machine) -> anyhow::Result<()> {
    let held = held(machine);
    let shown = Name::new("box", &machine.name);
    if held.lives.is_empty() {
        if held.unread.is_empty() {
            return Ok(());
        }
        return Err(said(
            Report::error(sentence!(
                "Didn't delete {}: what lives only there couldn't be read.",
                &shown
            ))
            .why(Sentence::adopt(&held.unread.join(" ")))
            .next(
                cmd!("lnk box delete {}", &shown),
                "try again once that's fixed",
            )
            .next(by_id(machine), "delete it with whatever lives there"),
        ));
    }
    Err(said(
        Report::error(sentence!(
            "Didn't delete {}: it holds what lives only there.",
            &shown
        ))
        .why(Sentence::adopt(&held.lives.join(" ")))
        .exit(Exit::Usage)
        .next(
            by_id(machine),
            "only if none of that can work: delete it and lose what lives there for good",
        ),
    ))
}

/// What deletes box `machine` whatever lives there.
fn by_id(machine: &Machine) -> link_format::Command {
    cmd!(
        "lnk box delete --id {} --cloud {} --zone {}",
        Value::from(machine.id.clone()),
        Name::new("account", &machine.account),
        Value::from(machine.place.clone())
    )
}

/// What lives only on box `machine`, each said with what brings it back,
/// as each module answering [`HELD`] says, and each that couldn't say.
fn held(machine: &Machine) -> Holds {
    let asked = identity(machine);
    let mut holds = Holds::default();
    for answer in HELD.ask(&asked) {
        match answer.reply {
            Ok(held) => holds.lives.extend(held.lives),
            Err(err) => holds.unread.push(format!(
                "The {} module couldn't say what lives only on {}: {}.",
                answer.module,
                machine.name,
                link_format::clean(&format!("{err:#}")).trim_end_matches('.')
            )),
        }
    }
    holds
}

/// What [`held`] finds, each a sentence.
#[derive(Default)]
struct Holds {
    lives: Vec<String>,
    /// Each module that couldn't say, and why.
    unread: Vec<String>,
}

/// The question [`link_box_contract::REMOVED`], in Box's types.
const REMOVED: link_core::answers::Question<link_box_contract::BoxIdentity, Released> =
    link_core::answers::Question::new(
        link_box_contract::REMOVED,
        link_box_contract::REMOVED_PROTOCOL,
    );

/// Box `machine`, as other modules know it.
pub(super) fn identity(machine: &Machine) -> link_box_contract::BoxIdentity {
    link_box_contract::BoxIdentity {
        name: machine.name.clone(),
        machine_id: machine.machine_id.clone(),
    }
}

/// Box `gone` deleted, asked of each module that gave it
/// something ([`REMOVED`]): what each couldn't take back, and each that
/// couldn't say.
pub(super) fn released(gone: &link_box_contract::BoxIdentity) -> Vec<String> {
    REMOVED
        .ask(gone)
        .into_iter()
        .flat_map(|answer| match answer.reply {
            Ok(released) => released.stays,
            Err(err) => vec![format!(
                "The {} module couldn't take back what it gave {}: {}",
                answer.module,
                gone.name,
                link_format::clean(&format!("{err:#}"))
            )],
        })
        .collect()
}

/// `lnk box delete` of a box here: its services stopped and its record
/// gone, and its home, a folder of your data, only once you say so.
fn delete_here(
    out: &mut Out,
    machine: &Machine,
    yes: bool,
    holding: Holding,
) -> anyhow::Result<Done> {
    let _going = going(machine)?;
    holding.settle(out, machine)?;
    let shown = Name::new("box", &machine.name);
    if !out.asks(
        Question::confirm(
            sentence!("Delete {}? Its environment's services stop.", &shown),
            false,
        )
        .yes(yes),
    )? {
        return Err(said(
            Report::refusal(Refuser::Person, sentence!("Didn't delete {}.", &shown))
                .next(cmd!("lnk box stop {}", &shown), "stop it instead"),
        ));
    }
    let home = machine
        .here
        .as_ref()
        .map(|here| here.home.clone())
        .unwrap_or_default();
    let remove_home = home.exists()
        && out.asks(
            Question::confirm(
                sentence!(
                    "Remove its home, {}, and everything in it?",
                    link_format::Path::new(&home)
                ),
                false,
            )
            .yes(yes),
        )?;
    let deleting = out.activity(phrase!("Deleting {}", &shown));
    link_box::native::remove(machine, remove_home)?;
    let stays = released(&identity(machine));
    drop(deleting);
    for stay in stays {
        out.block(Report::warning(Sentence::adopt(&stay)));
    }
    if remove_home || !home.exists() {
        return Ok(
            Done::success(sentence!("{} is gone, with its home.", &shown))
                .next(cmd!("lnk box list"), "list your boxes"),
        );
    }
    Ok(Done::success(sentence!(
        "{} is gone; its home stays at {}.",
        &shown,
        link_format::Path::new(&home)
    ))
    .next(cmd!("lnk box list"), "list your boxes"))
}
