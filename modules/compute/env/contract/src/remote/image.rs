//! An environment's image: built on a box made for it, which its cloud
//! removes at the image's lifetime if this program never does (or here,
//! on the box itself), found or built in an account, and the setup run
//! where it's asked.

use std::path::Path;
use std::time::Duration;

use anyhow::{anyhow, bail, ensure};
use link_format::{
    Done, Exit, Name, Note, Out, Path as Shown, Report, WithinExt, aside, cmd, prose, sentence,
};

use super::{
    NewBox, Session, billed, box_named, boxes, copy, copy_here, create_by, images, lnk, lnk_apart,
    named, ready,
};
use crate::file::{self, Named, Read};
use crate::here::Action;
use crate::opening::Runs;

/// Builds `read`'s image in `account` now, for the OS and processor
/// `on`: a box made for it, the stages saved in the image run there,
/// given the sealed secrets alone, within `timeout` if one is given,
/// saved with `hash`, and the box removed whatever happened: here, or by
/// its cloud at [`image_lifetime`] if this program never gets to it.
pub fn build_image(
    read: &Read,
    account: &str,
    hash: &str,
    on: Named,
    timeout: Option<Duration>,
) -> anyhow::Result<()> {
    let building = building(read, hash)?;
    if has_saved(read, account, hash)? {
        aside(Note(sentence!(
            "{} has the image of {} already, so nothing is built.",
            Name::new("account", account),
            Name::new("environment", &read.file.name)
        )));
        return Ok(());
    }
    build(read, account, hash, on, timeout, &building)
}

/// Link's tag on a box an image is built on: which image's it is.
const BUILDS: &str = "lnk-image-build";

/// An image's build, held from this computer until dropped.
struct Building {
    _held: std::fs::File,
    /// What [`BUILDS`] says on a box it's built on, the same for every
    /// build of it.
    image: String,
    /// The box this build makes, by name.
    machine: String,
}

/// Where the build of `image` is held.
fn held_at(image: &str) -> std::path::PathBuf {
    link_files::layout::Hidden::Envs
        .path()
        .join(format!("building-{image}"))
}

/// Holds the build of `read`'s image with `hash`: builds started at once
/// (a run of jobs on one environment) each wait for the one before, and
/// so never ask for the same box twice. The boxes this environment's
/// stopped builds left are removed first.
fn building(read: &Read, hash: &str) -> anyhow::Result<Building> {
    let environment = &read.file.name;
    let image = format!("{environment}-image-{}", &hash[..6]);
    let name = |suffix: &str| named(environment, &format!("image-{}{suffix}", &hash[..6]));
    let mut machine = name("");
    link_machine::machine::check_name(&machine)?;
    let held = link_files::lock_of_saying(&held_at(&image), || {
        aside(Note(sentence!(
            "Another build of this image is under way, on {}, so this waits for it.",
            Name::new("box", &machine)
        )));
    })?;
    link_core::modules::ensure("box", &format!("--on {machine}"))?;
    remove_left(environment, &image)?;
    let there = boxes()?;
    for n in 2..1000 {
        let Some(taken) = there.iter().find(|there| there.name == machine) else {
            return Ok(Building {
                _held: held,
                image,
                machine,
            });
        };
        // One of this image's own is said already: it couldn't be deleted.
        if !builds(taken, &image) {
            aside(Note(sentence!(
                "{} wasn't made by a build of this image here, so it's left as it is.",
                Name::new("box", &machine)
            )));
        }
        machine = name(&format!("-{n}"));
    }
    bail!("no free name for a box to build {image} on")
}

/// Deletes each box a stopped build of `environment` left here, of any of
/// its images: `held`'s build is this one's own, and another's is held
/// while its box goes, or is under way and keeps it.
fn remove_left(environment: &str, held: &str) -> anyhow::Result<()> {
    for left in boxes()? {
        let Some(image) = left
            .tags
            .get(BUILDS)
            .filter(|image| is_of(image, environment))
        else {
            continue;
        };
        let _dead = match image == held {
            true => None,
            false => match link_files::try_lock_of(&held_at(image))? {
                Some(dead) => Some(dead),
                None => continue,
            },
        };
        // Its build may have removed it before it let go.
        if !box_named(&left.name)?.is_some_and(|there| builds(&there, image)) {
            continue;
        }
        aside(Note(sentence!(
            "A build of {} that was stopped left its box {}, so it's deleted first.",
            Name::new("environment", environment),
            Name::new("box", &left.name)
        )));
        delete(&left.name);
    }
    Ok(())
}

/// Whether `image`, a box's [`BUILDS`] tag, is an image of `environment`.
fn is_of(image: &str, environment: &str) -> bool {
    image.rsplit_once("-image-").is_some_and(|(name, hash)| {
        name == environment && hash.len() == 6 && hash.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

/// Whether this computer made box `there` to build `image` on. Only a
/// box's record here has the tag: one made by hand, or found in a cloud,
/// where another computer may be building on it, has none.
fn builds(there: &link_box_contract::Listed, image: &str) -> bool {
    there.tags.get(BUILDS).is_some_and(|built| built == image)
}

/// Deletes the box `machine` a build made, the way to delete it said when
/// it can't be. A Ctrl-C meanwhile doesn't cut it off.
fn delete(machine: &str) {
    if let Err(err) = lnk_apart(&["box", "delete", machine, "--yes"], &|| false) {
        undeleted(machine, &err);
    }
}

/// Says a build's box `machine` may still be there, and why.
fn undeleted(machine: &str, err: &anyhow::Error) {
    let shown = Name::new("box", machine);
    aside(
        Report::warning(sentence!(
            "Couldn't delete the box {}, which the image was built on.",
            &shown
        ))
        .why(link_format::Sentence::adopt(&format!("{err:#}")))
        .next(cmd!("lnk box delete {}", &shown), "delete it"),
    );
}

/// Whether Ctrl-C came and `machine`'s cloud has answered with its ID, so
/// nothing its `lnk box create` still does is wanted: before that, ending
/// it could lose which box was made.
fn unwanted(machine: &str) -> bool {
    // One whose record can't be read is waited for: its create ends by itself.
    link_format::stopping() && matches!(box_named(machine), Ok(Some(there)) if !there.id.is_empty())
}

/// An error once Ctrl-C has come.
fn go_on(read: &Read) -> anyhow::Result<()> {
    match link_format::stopping() {
        true => Err(link_format::Stopped(format!(
            "stopped while {}'s image was built",
            read.file.name
        ))
        .into()),
        false => Ok(()),
    }
}

/// [`build_image`], once its build is held. Ctrl-C ends it as anything
/// that fails does, its box deleted.
fn build(
    read: &Read,
    account: &str,
    hash: &str,
    on: Named,
    timeout: Option<Duration>,
    building: &Building,
) -> anyhow::Result<()> {
    let machine = building.machine.as_str();
    aside(Note(sentence!(
        "Building the image of {} ({}) in {}, on a box made for it: {}.",
        Name::new("environment", &read.file.name),
        hash,
        Name::new("account", account),
        Name::new("box", machine)
    )));
    let tag = format!("{BUILDS}={}", building.image);
    let shown = Name::new("box", machine);
    let stopping = link_format::on_stop(
        Report::warning(sentence!(
            "Stopping: the box {} the image is built on is deleted first.",
            &shown
        ))
        .why(prose!(
            "Its cloud bills it until then. Ctrl-C again quits now and leaves it."
        )),
        Report::warning(sentence!(
            "Quit before the box {} was deleted, so its cloud may still bill it.",
            &shown
        ))
        .next(cmd!("lnk box delete {}", &shown), "delete it"),
    );
    let image = image_name(read, hash);
    let (mut created, mut saving) = (false, false);
    let built = (|| {
        // Its name is free for this build's, before anything is billed.
        remove_failed(account, hash, &image)?;
        go_on(read)?;
        create_by(
            account,
            machine,
            NewBox {
                deadline: Some(image_lifetime(timeout)),
                named: on,
                tag: Some(&tag),
                ..NewBox::default()
            },
            &|args| lnk_apart(args, &|| unwanted(machine)),
        )?;
        created = true;
        go_on(read)?;
        ready(machine)?;
        copy(read, machine)?;
        go_on(read)?;
        let given = crate::values::of_build();
        let mut session = Session::start(machine, read, Action::Image, given)?;
        built(
            &mut session,
            &format!("building {}'s image", read.file.name),
            timeout,
            machine,
        )?;
        go_on(read)?;
        saving = true;
        lnk(&[
            "box", "image", "create", machine, &image, "--hash", hash, "--yes",
        ])
    })();
    // One that couldn't be made may be there all the same, its setup
    // failed or its cloud's answer lost: then its record here says so.
    let there = match created {
        true => Ok(true),
        false => box_named(machine)
            .map(|there| there.is_some_and(|there| builds(&there, &building.image))),
    };
    match there {
        // Said already when it fails, and the build's own result stands.
        Ok(true) => delete(machine),
        Ok(false) => {}
        Err(err) => undeleted(machine, &err),
    }
    if saving && link_format::stopping() {
        aside(
            Report::warning(sentence!(
                "{} may still be saving the image {}.",
                Name::new("account", account),
                image.as_str()
            ))
            .why(prose!(
                "A stop here doesn't end a save in the cloud, which bills what it saved. The next build waits for it, or deletes it if it failed."
            ))
            .next(
                cmd!("lnk box image list {} --hash {}", Name::new("account", account), hash),
                "see it",
            ),
        );
    }
    // Stopped, whatever its last step made of it: nothing goes on to a
    // box from this image.
    go_on(read)?;
    drop(stopping);
    built
}

/// What the image of `read` with `hash` is called.
fn image_name(read: &Read, hash: &str) -> String {
    format!("{}-{}", read.file.name, &hash[..8])
}

/// Deletes the image `image` with `hash` in `account` whose save failed: a
/// build of this image left it, it starts no box, and it keeps the name.
fn remove_failed(account: &str, hash: &str, image: &str) -> anyhow::Result<()> {
    let left = images(account, hash)?;
    if !left.iter().any(|i| i.name == image && i.state == "failed") {
        return Ok(());
    }
    aside(Note(sentence!(
        "The image {} in {} was never saved whole, so it's deleted and built again.",
        image,
        Name::new("account", account)
    )));
    lnk(&["box", "image", "delete", image, "--cloud", account, "--yes"])
}

/// The longest an image that's being saved is waited for.
const SAVING: Duration = Duration::from_secs(3600);

/// Whether `account` has a ready image with `hash`, once none is still
/// being saved there, as a build stopped in its save leaves one.
#[expect(
    clippy::disallowed_methods,
    reason = "polls a cloud until its image is saved"
)]
fn has_saved(read: &Read, account: &str, hash: &str) -> anyhow::Result<bool> {
    let started = std::time::Instant::now();
    let mut pause = Duration::from_secs(1);
    let mut said = false;
    loop {
        let found = images(account, hash)?;
        if found.iter().any(|i| i.state == "ready") {
            return Ok(true);
        }
        let Some(saving) = found.iter().find(|i| i.state == "pending") else {
            return Ok(false);
        };
        let name = link_format::clean(&saving.name);
        if !said {
            said = true;
            aside(Note(sentence!(
                "{} is still saving the image {}, so this waits for it.",
                Name::new("account", account),
                name.as_str()
            )));
        }
        if started.elapsed() >= SAVING {
            return Err(link_format::refused(anyhow!(
                "{account} hasn't saved the image {name} of {} in an hour: lnk box image delete \
                 {name} {account} deletes it, and the next build makes it again",
                read.file.name
            )));
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_secs(15));
    }
}

/// How long an image's box lives: its build's `timeout` and a quarter
/// hour to set it up and save it, or four hours without one.
pub fn image_lifetime(timeout: Option<Duration>) -> u64 {
    let build = timeout.map_or(4 * 3600 - 900, |t| t.as_secs());
    build.saturating_add(900).min(7 * 86400)
}

/// `lnk env image create <cloud> --spec <file>`, within `timeout` if one
/// is given: billed by the cloud, so built only once you say yes (`yes`,
/// `--yes`).
pub fn image(
    out: &mut Out,
    read: &Read,
    account: &str,
    timeout: Option<Duration>,
    yes: bool,
) -> Result<Done, Report> {
    let (_staged, read) = crate::environment::captured(read)?;
    let hash = file::hash(&read, read.file.platform())?;
    let from_it = |done: Done| {
        done.next(
            cmd!(
                "lnk env create --cloud {} --spec {}",
                Name::new("account", account),
                Shown::new(&read.path)
            ),
            "make a box from it",
        )
    };
    // Nothing to build, so nothing to pay for: only what its stopped
    // builds left is deleted, as every build does first.
    if super::has_image(account, &hash)? {
        building(&read, &hash)?;
        return Ok(from_it(Done::success(sentence!(
            "The image of {} is in {} already, with hash {}.",
            Name::new("environment", &read.file.name),
            Name::new("account", account),
            hash
        ))));
    }
    billed(
        out,
        account,
        sentence!(
            "Make the image of {} in {}, billed by that cloud?",
            Name::new("environment", &read.file.name),
            Name::new("account", account)
        ),
        prose!(
            "It's built on a box made for it, billed while it runs and removed once the image is saved; the image is billed for its storage until you remove it."
        ),
        yes,
    )?;
    build_image(&read, account, &hash, read.file.named(), timeout)?;
    Ok(from_it(Done::success(sentence!(
        "The image of {} is saved in {}, with hash {}.",
        Name::new("environment", &read.file.name),
        Name::new("account", account),
        hash
    ))))
}

/// The image for `read` in `account`, for the OS and processor `named`,
/// built first when none has its hash; its hash. Asked once any build of
/// it started here at the same time ends: that build's image is this one.
pub fn ensure_image(read: &Read, account: &str, named: Named) -> anyhow::Result<String> {
    let hash = file::hash(read, named.platform())?;
    let building = building(read, &hash)?;
    if has_saved(read, account, &hash)? {
        aside(Note(sentence!(
            "{} has the image of {} ({}), so no stage but those at every start runs.",
            Name::new("account", account),
            Name::new("environment", &read.file.name),
            hash.as_str()
        )));
    } else {
        build(read, account, &hash, named, None, &building)?;
    }
    Ok(hash)
}

/// Waits for `session`, running `read`'s build stages on `machine`, to
/// end, within `timeout` if one is given: an error unless every stage
/// passed. `doing` is what it does, for the timeout's message ("building
/// app's image").
fn built(
    session: &mut Session,
    doing: &str,
    timeout: Option<Duration>,
    machine: &str,
) -> anyhow::Result<()> {
    let ended = session.wait(timeout, &link_format::stopping)?;
    // Stopped here, at the build's timeout, rather than ended there.
    if let (true, None, Some(timeout)) = (ended.timed_out, ended.code, timeout) {
        bail!(
            "{doing} reached its timeout, {}",
            crate::file::Timeout::from_std(timeout)
        );
    }
    ensure!(
        ended.code == Some(0),
        "setting {machine} up failed{}",
        ended
            .failed
            .as_deref()
            .map(|s| format!(" at {s}"))
            .unwrap_or_default()
    );
    Ok(())
}

/// `lnk env image create here --spec <file>`, on a box alone (`/etc/lnk/
/// kind.toml`): the stages saved in its image run here, as on a box
/// made for it, within `timeout` if one is given, for the box's OS and
/// processor. The box is saved as the image from the computer that made
/// it, which holds its cloud account (`lnk box image create`), and says
/// how. On your computer it's refused before anything runs: a computer
/// is never an image.
pub fn image_here(
    path: &Path,
    flags: &link_spec::FieldFlags,
    timeout: Option<Duration>,
) -> Result<Done, Report> {
    let link_machine::machine::Kind::Box { os, arch } = link_machine::machine::kind()? else {
        return Err(Report::error(sentence!(
            "Couldn't make an image of this machine, which is a computer."
        ))
        .why(prose!("A computer is never an image."))
        .next(
            cmd!("lnk env image create <cloud> --spec {}", Shown::new(path)),
            "build it on a box made for it",
        )
        .next(cmd!("lnk cloud list"), "see your cloud accounts")
        .exit(Exit::Usage));
    };
    let read = file::read_with(path, flags)?;
    if let Some(named) = read.file.os.filter(|named| *named != os) {
        return Err(Report::error(sentence!(
            "Couldn't build the image of {} here.",
            Name::new("environment", &read.file.name)
        ))
        .why(prose!(
            "It is for {}, and this box is {}: its image is built on a box of that OS.",
            named.word(),
            os.word()
        ))
        .exit(Exit::Usage));
    }
    let hash = file::hash(&read, file::Platform { os, arch })?;
    let me = link_machine::installation::installation()?;
    aside(Note(sentence!(
        "Building the image of {} ({}) here, on box {}.",
        Name::new("environment", &read.file.name),
        hash.as_str(),
        Name::new("box", &me.name)
    )));
    copy_here(&read)?;
    let file = read.path.file_name().within("the file's name")?;
    let mut session = Session::with_log(
        None,
        &read.file.name,
        Some(Path::new(file)),
        Action::Image,
        crate::values::of_build(),
        None,
    )?;
    built(
        &mut session,
        &format!("building {}'s image", read.file.name),
        timeout,
        &me.name,
    )?;
    Ok(Done::success(sentence!(
        "{} is set up as the image of {}, with hash {}.",
        Name::new("box", &me.name),
        Name::new("environment", &read.file.name),
        hash.as_str()
    ))
    .next(
        cmd!(
            "lnk box image create {} {} --hash {}",
            Name::new("box", &me.name),
            format!("{}-{}", read.file.name, &hash[..8]),
            hash.as_str()
        ),
        "save it, from the computer that made it",
    ))
}

/// `lnk env setup --spec <file> --on <box | here>`: the stages an image
/// would save, run on the box or this machine, within `timeout` if one is
/// given, and no image saved. On a computer a `root` stage is refused
/// before anything runs (`lnk env here`'s `needs_box`); the rest run in
/// their sandboxes, writing only what those let them.
///
/// What they open is said and asked first ([`crate::opening::ask_once`]),
/// and what runs as root on a box, each time, of the copy that then runs;
/// `yes` (`--yes`) answers it.
pub fn setup(
    out: &mut Out,
    read: &Read,
    on: Option<&str>,
    timeout: Option<Duration>,
    yes: bool,
) -> Result<Done, Report> {
    let (_staged, read) = crate::environment::captured(read)?;
    let machine = match on {
        Some(machine) => {
            let Some(listed) = box_named(machine)? else {
                return Err(Report::error(sentence!(
                    "Couldn't set up {}, which isn't one of your boxes.",
                    Name::typed("box", machine)
                ))
                .why(prose!("Setup sets up a box or here."))
                .next(cmd!("lnk box list"), "see your boxes")
                .exit(Exit::Usage));
            };
            ready(machine)?;
            crate::opening::ask_once(out, &read, Some(&listed), Runs::Setup, yes)?;
            copy(&read, machine)?;
            machine.to_string()
        }
        None => {
            crate::opening::ask_once(out, &read, None, Runs::Setup, yes)?;
            copy_here(&read)?;
            "this machine".to_string()
        }
    };
    aside(Note(sentence!(
        "Setting {} up as {} says, saving no image.",
        machine.as_str(),
        Name::new("environment", &read.file.name)
    )));
    let file = read.path.file_name().within("the file's name")?;
    let mut session = Session::with_log(
        on,
        &read.file.name,
        Some(Path::new(file)),
        Action::Setup,
        crate::values::of_build(),
        None,
    )?;
    built(
        &mut session,
        &format!("setting {machine} up"),
        timeout,
        &machine,
    )?;
    Ok(Done::success(sentence!(
        "{} is set up as {} says.",
        machine.as_str(),
        Name::new("environment", &read.file.name)
    )))
}

/// The first of `file`'s stages saved in its image that runs as root, by
/// name.
pub fn root_stage(file: &crate::file::Env) -> Option<&str> {
    root_stages(file).next()
}

/// Each of `file`'s stages saved in its image that runs as root, by name.
pub fn root_stages(file: &crate::file::Env) -> impl Iterator<Item = &str> {
    file.stages()
        .iter()
        .flat_map(|s| s.members())
        .filter(|s| s.saved() && s.root())
        .map(|s| s.name.as_str())
}
