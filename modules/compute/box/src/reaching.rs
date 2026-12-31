//! A box reached: files copied to it, its address found, restarted, and
//! kept in or forgotten from the boxes this machine knows.

use super::*;
use link_format::{Count, Detail, Path};

/// The first folder on the way to `file` that is a link: below `home`
/// any, elsewhere one root doesn't own (the system's own, `/var` on a
/// Mac, are left alone).
fn linked_folder(file: &std::path::Path, home: &std::path::Path) -> Option<std::path::PathBuf> {
    let file = std::path::absolute(file).ok()?;
    let parent = file.parent()?;
    let (mut path, below, in_home) = match parent.strip_prefix(home) {
        Ok(below) => (home.to_path_buf(), below, true),
        Err(_) => (std::path::PathBuf::from("/"), parent, false),
    };
    for part in below.components() {
        path.push(part);
        let link = std::fs::symlink_metadata(&path)
            .ok()
            .filter(|m| m.file_type().is_symlink());
        #[cfg(unix)]
        let link = link.filter(|m| in_home || std::os::unix::fs::MetadataExt::uid(m) != 0);
        #[cfg(not(unix))]
        let _ = in_home;
        if link.is_some() {
            return Some(path);
        }
    }
    None
}

/// At most this many of the files a copy leaves behind are named.
const LEFT_SHOWN: usize = 10;

/// `lnk box copy <name> <files> <dest>`: each file or folder to folder
/// `dest` on the box, over its SSH.
pub(super) fn copy(
    out: &mut Out,
    name: &str,
    files: &[std::path::PathBuf],
    dest: &str,
) -> anyhow::Result<Done> {
    let refuse =
        |headline: Sentence, why: Prose| said(Report::error(headline).why(why).exit(Exit::Usage));
    let mut names = std::collections::BTreeSet::new();
    for file in files {
        let shown = Path::new(file);
        let named = file.file_name().map(|n| n.to_os_string());
        if named.is_some_and(|n| !names.insert(n)) {
            return Err(refuse(
                sentence!("Couldn't copy {}.", shown),
                prose!("It is named like another file given, and each keeps its name there."),
            ));
        }
        // Never a link's target: one planted where you copy from would
        // send what it points to (an SSH key) to the box. That holds for
        // a folder on the way to it too, anywhere in your home.
        if let Some(link) = linked_folder(file, &link_files::home_dir()) {
            return Err(refuse(
                sentence!("Couldn't copy {}.", shown),
                prose!(
                    "The folder {} is a link on the way to it, and lnk box copy never follows one, so copy the file by its own path.",
                    Path::new(link)
                ),
            ));
        }
        let meta = std::fs::symlink_metadata(file).ok();
        if meta.as_ref().is_some_and(|m| m.file_type().is_symlink()) {
            return Err(refuse(
                sentence!("Couldn't copy {}.", shown),
                prose!(
                    "It is a link, and lnk box copy copies files, never a link's target, so copy the file it points to by its own path."
                ),
            ));
        }
        if !meta.is_some_and(|m| m.is_file() || m.is_dir()) {
            return Err(refuse(
                sentence!("Couldn't copy {}.", shown),
                prose!("It isn't a file or a folder, which is all lnk box copy copies."),
            ));
        }
    }
    let listing = ssh::listing(files)?;
    for (path, why) in listing.left.iter().take(LEFT_SHOWN) {
        out.block(Note(sentence!(
            "Left out {}: {}.",
            Path::new(path),
            Detail::new("reason", *why)
        )));
    }
    if listing.left.len() > LEFT_SHOWN {
        out.block(Note(sentence!(
            "Left out {} more.",
            Count::new((listing.left.len() - LEFT_SHOWN) as u64, "file", "files")
        )));
    }
    let count = Count::new(listing.files() as u64, "file", "files");
    if let Some(machine) = link_box::native::find(name)? {
        link_box::native::copy(&machine, &listing, dest)?;
        let (next, why) = link_box::native::use_it(&machine);
        return Ok(Done::success(sentence!(
            "Copied {} to {} in {}.",
            count,
            Path::new(dest),
            Name::new("box", name)
        ))
        .next(next, why));
    }
    ssh::remote_folder(dest)?;
    let ip = reachable(out, Some(name))?;
    out.block(Note(sentence!(
        "Copying {} to {} on {}.",
        count,
        Path::new(dest),
        Name::new("box", name)
    )));
    out.hand_over();
    ssh::send(&ip, &listing, dest)?;
    Ok(Done::success(sentence!(
        "Copied {} to {} on {}.",
        count,
        Path::new(dest),
        Name::new("box", name)
    ))
    .next(
        cmd!("lnk box ssh {}", Name::new("box", name)),
        "open a shell on it",
    ))
}

/// Box `name`'s address (the only box's without one), once this computer
/// gets in ([`reach`]).
pub(super) fn reachable(out: &mut Out, name: Option<&str>) -> anyhow::Result<String> {
    let local = match name {
        Some(name) if link_box::machine::is_here(name) => Some(name.to_string()),
        None if Boxes::load()?.boxes.is_empty() => {
            let local = link_box::machine::bindings()?;
            match local.as_slice() {
                [binding] => Some(binding.name.clone()),
                _ => None,
            }
        }
        _ => None,
    };
    if let Some(name) = local {
        let binding = link_box::machine::inspect(&name)?;
        if binding.state != link_box_contract::BoxState::Ready {
            let shown = Name::new("box", &name);
            return Err(said(
                Report::error(sentence!("Couldn't reach {}, which isn't ready.", &shown))
                    .why(prose!(
                        "It is {}.",
                        format!("{:?}", binding.state).to_lowercase()
                    ))
                    .next(cmd!("lnk box start {}", &shown), "start it"),
            ));
        }
        return Ok(format!("{}{name}", link_box::machine::PREFIX));
    }
    let mut machine = Boxes::load()?.pick(name)?.clone();
    let ip = address(&machine)?;
    if machine.from_cloud || !machine.certified {
        reach(out, &mut machine, &ip)?;
        keep(&machine)?;
    } else if machine.host_keys.is_empty() {
        link_box::pin_keys(out, &mut machine, &ip)?;
        keep(&machine)?;
    }
    Ok(ip)
}

/// After SSH couldn't reach cloud box `name`: refused, saying so in one
/// line, when its cloud says it's gone (deleted there, outside Link), and
/// kept as gone, so what asks next finds it so without another try;
/// nothing when its cloud still has it, or can't be asked.
pub(super) fn refuse_gone(name: &str) -> anyhow::Result<()> {
    let Some(mut machine) = Boxes::load()?.get(name).cloned() else {
        return Ok(());
    };
    if machine.id.is_empty() || link_box::machine::is_here(name) {
        return Ok(());
    }
    // One just made, which its cloud may not know yet, isn't gone.
    if link_box::settling(&machine).is_some() {
        return Ok(());
    }
    let state = match call(&machine, "state") {
        Ok(reply) => reply.state,
        // What SSH said is the caller's to say; this is why it isn't known
        // whether the box is still there.
        Err(err) => {
            link_format::aside_failed(
                &format!("ask {name}'s cloud whether it is still there"),
                &format!("{err:#}"),
            );
            return Ok(());
        }
    };
    if state != Some(MachineState::Gone) {
        return Ok(());
    }
    machine.seen(MachineState::Gone, None);
    keep(&machine)?;
    Err(gone(name))
}

/// Box `name` can't be reached: its cloud no longer has it.
fn gone(name: &str) -> anyhow::Error {
    let shown = Name::new("box", name);
    said(
        Report::error(sentence!(
            "Couldn't reach {}: its cloud no longer has it.",
            &shown
        ))
        .why(prose!("It was deleted in its cloud, outside Link."))
        .next(cmd!("lnk box delete {}", &shown), "forget it here")
        .exit(Exit::Usage),
    )
}

/// Starts box `name` again; its address, once it takes SSH.
pub(super) fn restart(out: &mut Out, name: &str) -> anyhow::Result<String> {
    if link_box::machine::is_here(name) {
        let binding = link_box::machine::binding(link_box::machine::call(
            link_box_contract::HereOperation::Start { name: name.into() },
        )?)?;
        let selector = link_box_contract::BoxIdentity {
            name: binding.name.clone(),
            machine_id: binding.machine_id.clone(),
        }
        .selector();
        if let Some(environment) = &binding.inputs.environment {
            link_box::machine::bootstrap(&selector)?;
            link_box::machine::prepare(&selector, environment, false, true, false)?;
        }
        crate::removing::kept(name)?;
        return Ok(format!("{}{name}", link_box::machine::PREFIX));
    }
    let mut machine = Boxes::load()?.pick(Some(name))?.clone();
    let shown = Name::new("box", name);
    if machine.id.is_empty() {
        return Err(said(
            Report::error(sentence!(
                "Couldn't start {}, which isn't made yet.",
                &shown
            ))
            .why(prose!(
                "Another lnk box create is making it, or stopped before it could."
            ))
            .next(
                cmd!("lnk box delete {}", &shown),
                "forget it if nothing is making it",
            )
            .exit(Exit::Usage),
        ));
    }
    refuse_past(out, &mut machine)?;
    let starting = out.activity(phrase!("Starting {}", &shown));
    let untimed = |err: anyhow::Error| {
        said(
            link_box::said::despite(
                sentence!("{} may be running with no deadline.", &shown),
                err,
            )
            .next(
                cmd!("lnk box start {}", &shown),
                "put its deadline back once it can be reached",
            )
            .next(cmd!("lnk box stop {}", &shown), "or stop it"),
        )
    };
    // One its cloud took may run though its answer was lost: only a
    // refusal says it doesn't.
    let started = call(&machine, "start").and_then(|reply| {
        let ip = reply
            .ip
            .within("the adapter didn't say the box's address")?;
        Ok((ip, reply.cloud_deadline == Some(true)))
    });
    let (ip, by_cloud) = started.map_err(|err| {
        let refused = err.chain().any(|c| c.is::<link_format::Refused>());
        match machine.timer_off && !refused {
            true => untimed(err),
            false => err,
        }
    })?;
    machine.ip = Some(ip.clone());
    machine.state = "running".into();
    machine.stopped_by_cloud = false;
    machine.stop_guessed = false;
    // Its address may be new; its host keys aren't. Kept first, so the
    // box at that address is this one, whose name they're pinned under.
    keep(&machine)?;
    up(out, &mut machine, &ip, by_cloud).map_err(|err| match machine.timer_off {
        true => untimed(err),
        false => err,
    })?;
    drop(starting);
    crate::removing::kept(name)?;
    // Its environment's services and stages at every start run again,
    // from the files captured when it was made.
    if let Some(environment) = &machine.environment {
        let (_staged, env) = link_box::machine::staged_environment(environment)?;
        let given = link_env_contract::values::of_yours(&env)?;
        link_env_contract::remote::start_on(name, &env, given).map_err(said)?;
    }
    Ok(ip)
}

/// `machine`, just started at `ip`, once it takes SSH. A timer that isn't
/// on it goes back first, since until then nothing ends it: whichever
/// computer took it out for an image, or found it never set up. Where its
/// deadline is kept `by_cloud`, it has none to put back.
fn up(out: &mut Out, machine: &mut Machine, ip: &str, by_cloud: bool) -> anyhow::Result<()> {
    link_box::pin_keys(out, machine, ip)?;
    keep(machine)?;
    if machine.from_cloud {
        reach(out, machine, ip)?;
        keep(machine)?;
    }
    ssh::wait(ip, Duration::from_secs(300))?;
    if !by_cloud && !machine.timer_off && machine.deadline.is_some() {
        let set = ssh::script_output(ip, link_box::setup::DEADLINE_SET)
            .within("reading whether the box has its deadline")?;
        if set.trim() != "timed" {
            machine.timer_off = true;
            keep(machine)?;
        }
    }
    timer_back(machine, ip)?;
    // Up, with this computer's key: a box made before certificates is
    // given them now.
    if !machine.certified {
        reach(out, machine, ip)?;
        keep(machine)?;
    }
    Ok(())
}

/// Refused when `machine` is past its deadline, as its cloud has it, and
/// so would end as soon as it ran: with what it's doing now, as its cloud
/// says that too. Refused as gone when its cloud has none.
fn refuse_past(out: &mut Out, machine: &mut Machine) -> anyhow::Result<()> {
    let shown = Name::new("box", &machine.name);
    let state = match link_box::listed(machine, |found| found.id == machine.id) {
        Ok(Some(found)) => {
            machine.deadline = found.deadline.or(machine.deadline);
            Some(found.state)
        }
        Ok(None) => link_box::state_of(machine)?,
        Err(err) => {
            // What this computer keeps of it is gone by, then.
            out.block(
                Report::warning(sentence!("Couldn't ask {}'s cloud about it.", &shown))
                    .why(words(&err)),
            );
            None
        }
    };
    if state == Some(MachineState::Gone) {
        machine.seen(MachineState::Gone, None);
        keep(machine)?;
        return Err(gone(&machine.name));
    }
    if machine.deadline.is_none_or(|until| until > now()) {
        return Ok(());
    }
    let why = match state {
        Some(state) if link_box::state::stopped(state.as_str()) => prose!(
            "It would end as soon as it ran. It is only stopped, so its disk is still billed."
        ),
        Some(_) => prose!("It still runs, and is billed, since nothing ended it."),
        None => prose!("It would end as soon as it ran. Its disk is billed until it's deleted."),
    };
    Err(said(
        Report::error(sentence!(
            "Couldn't start {}, whose deadline has passed.",
            &shown
        ))
        .why(why)
        .next(cmd!("lnk box delete {}", &shown), "delete it and its disk")
        .exit(Exit::Usage),
    ))
}

/// Refused when `machine`'s cloud can only end it, never stop it: `verb`
/// is what needed it stopped. Only a box with a deadline can be one.
pub(super) fn refuse_unstoppable(machine: &Machine, verb: &str) -> anyhow::Result<()> {
    if machine.deadline.is_none() || call(machine, "state")?.stops != Some(false) {
        return Ok(());
    }
    let shown = Name::new("box", &machine.name);
    Err(said(unstoppable(verb, &shown.clone().into()).next(
        cmd!("lnk box delete {}", &shown),
        "delete it and its disk, once what matters on it is saved elsewhere",
    )))
}

/// What says `shown` can't be stopped, which `verb` needed.
pub(super) fn unstoppable(verb: &str, shown: &Value) -> Report {
    Report::error(sentence!("Couldn't {} {}.", verb, shown))
        .why(prose!(
            "A spot machine with a deadline can't be stopped on this cloud, only ended, with its disk."
        ))
        .exit(Exit::Usage)
}

/// Puts back the timer that ends `machine`, running at `ip`, at its
/// deadline, when an image saved from it took it out, or its first boot
/// may not have set it up.
pub(super) fn timer_back(machine: &mut Machine, ip: &str) -> anyhow::Result<()> {
    if !machine.timer_off {
        return Ok(());
    }
    if let Some(until) = machine.deadline {
        ssh::script_output(ip, &link_cloud_contract::first_boot::deadline_script(until))
            .within("putting the box's deadline back")?;
    }
    machine.timer_off = false;
    keep(machine)
}

/// Now, in seconds since 1970.
pub(super) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Saves `machine` as it is now, unless another command removed it (or
/// put another box in its name) meanwhile.
pub(super) fn keep(machine: &Machine) -> anyhow::Result<()> {
    Boxes::update(|boxes| {
        if boxes
            .get(&machine.name)
            .is_some_and(|saved| saved.id == machine.id)
        {
            boxes.put(machine.clone());
        }
    })
}

/// `machine`, kept with no ID in its cloud, now known to be `id` there:
/// saved as that, and as what another command found it to be meanwhile.
pub(super) fn adopt(mut machine: Machine, id: String) -> anyhow::Result<Machine> {
    machine.id = id;
    Boxes::update(|boxes| match boxes.get_mut(&machine.name) {
        Some(saved) if saved.machine_id == machine.machine_id => {
            if saved.id.is_empty() {
                saved.id.clone_from(&machine.id);
            }
            saved.clone()
        }
        // Forgotten or renamed meanwhile: its machine is still there.
        _ => machine.clone(),
    })
}

/// Forgets a box `lnk box create` kept a name for but didn't make.
pub(super) fn forget(machine: &Machine) -> anyhow::Result<()> {
    Boxes::update(|boxes| {
        if boxes
            .get(&machine.name)
            .is_some_and(|saved| saved.id.is_empty() && saved.machine_id == machine.machine_id)
        {
            boxes.remove(&machine.name);
        }
    })
}

/// A running box's address.
fn address(machine: &Machine) -> anyhow::Result<String> {
    let shown = Name::new("box", &machine.name);
    let stopped = |why: Prose| {
        said(
            Report::error(sentence!("Couldn't reach {}, which is stopped.", &shown))
                .why(why)
                .next(cmd!("lnk box start {}", &shown), "start it")
                .exit(Exit::Usage),
        )
    };
    match (&machine.ip, machine.state.as_str()) {
        (_, "stopped") if machine.stopped_by_cloud => Err(stopped(prose!(
            "Its cloud took the spot machine back; starting it says when its cloud starts it again itself."
        ))),
        (_, "stopped") => Err(stopped(prose!("It was stopped, not removed."))),
        (_, state) if state == MachineState::Gone.as_str() => Err(gone(&machine.name)),
        (Some(ip), _) => Ok(ip.clone()),
        (None, _) => Err(said(
            Report::error(sentence!(
                "Couldn't reach {}, which has no address yet.",
                &shown
            ))
            .next(cmd!("lnk box list --refresh"), "ask its cloud for it"),
        )),
    }
}
