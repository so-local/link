//! Telling a module to stop or delete, and what an uninstall does about
//! one of Link's that can't: it stays, with every other program, until it
//! can, since nothing else removes what it runs, or knows why what it keeps
//! can't go yet.

use std::{path::Path, process::Stdio};

use link_format::{Command, Name, Product, Report, Tail, Value, phrase, prose, sentence};

use super::Keeper;

/// Runs a module's `program` with `args`: on success, what it still said —
/// a part it keeps it couldn't take back from here, such as a box's key,
/// shown under What Stays rather than dropped; on failure, where it failed.
pub(super) fn tell(program: &Path, args: &[String]) -> Result<String, String> {
    let output = link_secretive::process::command(program)
        .args(args)
        .stdin(Stdio::null())
        .output();
    match output {
        Ok(output) if output.status.success() => {
            Ok(String::from_utf8_lossy(&output.stdout).to_string())
        }
        Ok(output) => Err(String::from_utf8_lossy(&output.stderr).to_string()),
        Err(err) => Err(err.to_string()),
    }
}

/// What a module that deleted its parts still printed on success: something
/// it keeps it couldn't take back from here, such as a box's key to buckets
/// it left in a cloud. Shown under What Stays, never dropped for succeeding.
pub(super) fn left_behind(program: &Path, said: &str) -> Report {
    Report::warning(sentence!(
        "{} left something that stays.",
        Product::new(program_name(program))
    ))
    .tail(Tail::last(said, 12))
}

/// `program`'s own name, as `lnk-agent`.
pub(super) fn program_name(program: &Path) -> String {
    program.file_name().map_or_else(
        || program.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// The module `keeper` is, as the registry names it.
fn module_of(keeper: &Keeper) -> String {
    let name = program_name(&keeper.program);
    let name = name
        .strip_suffix(std::env::consts::EXE_SUFFIX)
        .unwrap_or(&name);
    name.strip_prefix("lnk-").unwrap_or(name).to_string()
}

/// Whether one of `held` keeps the part `name`, as it said or as it's
/// declared to, or needs it to delete its own.
pub(super) fn keeps(held: &[&Keeper], name: &str) -> bool {
    held.iter().any(|keeper| {
        needs(keeper, name)
            || keeper.kept.parts.iter().any(|part| part.name == name)
            || declared(keeper).is_some_and(|removal| removal.parts.iter().any(|part| part == name))
    })
}

/// What `keeper`'s `module.toml` declares of its removal.
fn declared(keeper: &Keeper) -> Option<&'static link_component::Removal> {
    crate::registry::REGISTRY
        .get(&module_of(keeper))?
        .removal
        .as_ref()
}

/// What `keeper` is declared to need, where it's declared to keep parts and
/// said none.
fn unsaid_needs(keeper: &Keeper) -> Option<&'static link_component::Removal> {
    declared(keeper).filter(|_| keeper.kept.parts.is_empty())
}

/// Each part `keeper` keeps with one it needs to be deleted, as it said,
/// or, where it couldn't, as it's declared.
fn needing(keeper: &Keeper) -> Vec<(&str, &str)> {
    let said = keeper.kept.parts.iter();
    let said = said.flat_map(|part| part.needs.iter().map(|n| (part.name.as_str(), n.as_str())));
    let unsaid = unsaid_needs(keeper).into_iter().flat_map(|removal| {
        let parts = removal.parts.iter();
        parts.flat_map(|part| removal.needs.iter().map(|n| (part.as_str(), n.as_str())))
    });
    said.chain(unsaid).collect()
}

/// Whether a part `keeper` keeps needs the part `name` to be deleted.
fn needs(keeper: &Keeper, name: &str) -> bool {
    needing(keeper).iter().any(|(_, needed)| *needed == name)
}

/// A module that couldn't say what it keeps and stays, as deleting a part
/// it's declared to keep, that isn't `kept`, may use one that `goes`.
pub(super) fn unsaid(
    keeper: &Keeper,
    kept: impl Fn(&str) -> bool,
    goes: impl Fn(&str) -> bool,
) -> Option<Report> {
    unsaid_needs(keeper)?;
    let (part, needed) = needing(keeper)
        .into_iter()
        .find(|(part, needed)| !kept(part) && goes(needed))?;
    Some(
        Report::warning(sentence!(
            "{} can't say what it keeps, so it stays.",
            Product::new(program_name(&keeper.program))
        ))
        .why(prose!(
            "Deleting {} may need {}, such as to remove a copy of a key from a box, so both stay until it can say.",
            Name::new("part", part),
            Name::new("part", needed)
        )),
    )
}

/// Each part of `keepers` that's `kept` and needs one that `goes`, said:
/// what deleting it later uses won't be there. `keep` is how to keep both.
pub(super) fn parted(
    keepers: &[Keeper],
    kept: impl Fn(&str) -> bool,
    goes: impl Fn(&str) -> bool,
    keep: impl Fn(&str) -> Vec<String>,
) -> Vec<Report> {
    keepers
        .iter()
        .flat_map(needing)
        .filter(|(part, needed)| kept(part) && goes(needed))
        .map(|(part, needed)| {
            Report::warning(sentence!(
                "{} needs {}, which goes.",
                Name::new("part", part),
                Name::new("part", needed)
            ))
            .why(prose!(
                "What it left elsewhere, such as a copy of a key on a box, can't be removed from here once that's gone, not even after a reinstall."
            ))
            .next(Command::typed(keep(needed)), phrase!("keep both"))
        })
        .collect()
}

/// `keepers` in the order they delete: as they come, but each after those
/// that need a part of its own (`Part::needs`). Of ones that need each
/// other's, the first goes first.
pub(super) fn deleting(keepers: &[Keeper]) -> Vec<&Keeper> {
    let mut left: Vec<&Keeper> = keepers.iter().collect();
    let mut ordered = Vec::new();
    while !left.is_empty() {
        let waits = |keeper: &Keeper| {
            left.iter().any(|other| {
                !std::ptr::eq(*other, keeper)
                    && keeper
                        .kept
                        .parts
                        .iter()
                        .any(|part| needs(other, &part.name))
            })
        };
        let next = left.iter().position(|keeper| !waits(keeper)).unwrap_or(0);
        ordered.push(left.remove(next));
    }
    ordered
}

/// A module that stays, as it couldn't delete what it keeps: what it said.
pub(super) fn undeleted(program: &Path, args: &[String], said: &str) -> Report {
    let command =
        Command::typed(std::iter::once(program_name(program)).chain(args.iter().cloned()));
    let report = Report::warning(sentence!(
        "{} didn't delete what it keeps, so it stays.",
        Product::new(program_name(program))
    ));
    match said.trim().is_empty() {
        true => report.why(prose!("{} failed, and didn't say why.", command)),
        false => report.tail(Tail::last(said, 12)),
    }
}

/// A module that stays, as it couldn't stop what it runs: what it said,
/// or, where it said nothing, how to see what runs.
pub(super) fn stays(program: &Path, said: &str) -> Report {
    let report = Report::warning(sentence!(
        "{} didn't stop what it runs, so it stays.",
        Product::new(program_name(program))
    ));
    if !said.trim().is_empty() {
        return report.tail(Tail::last(said, 12));
    }
    let (list, stop) = match cfg!(target_os = "macos") {
        true => (
            &["launchctl", "list"][..],
            &["launchctl", "remove", "<label>"][..],
        ),
        false => (
            &["systemctl", "--user", "list-units", "lnk-*"][..],
            &["systemctl", "--user", "stop", "<unit>"][..],
        ),
    };
    let typed = |words: &[&str]| Command::typed(words.iter().map(|word| word.to_string()));
    report.why(prose!(
        "It didn't say why. {} lists what may still run, and {} stops one.",
        typed(list),
        typed(stop)
    ))
}

/// The parts of `parts` that `args` told a module to delete, where another
/// program deletes each: none where one is Link's own to delete.
pub(super) fn outside(
    parts: &[link_core::uninstall::Part],
    args: &[String],
) -> Option<Vec<String>> {
    let told = || parts.iter().filter(|part| args.contains(&part.name));
    told()
        .all(|part| part.outside)
        .then(|| told().map(|part| part.name.clone()).collect())
}

/// Parts another program couldn't delete, which hold nothing up: what the
/// module said of them, how to delete them by hand among it.
pub(super) fn outlasts(program: &Path, parts: &[String], said: &str) -> Report {
    let report = Report::warning(sentence!(
        "{} couldn't delete {}, and the uninstall goes on.",
        Product::new(program_name(program)),
        names(parts)
    ));
    match said.trim().is_empty() {
        true => report.why(prose!("It didn't say why.")),
        false => report.tail(Tail::last(said, 12)),
    }
}

/// How an uninstall ends that finished but for `parts` ([`outlasts`]): a
/// failure, for a script to see.
pub(super) fn outlasted(parts: &[String]) -> Report {
    Report::error(sentence!(
        "Everything else is uninstalled, but {} couldn't be deleted.",
        names(parts)
    ))
    .why(prose!(
        "Another program holds that, not Link: what's said above deletes it, and nothing of Link's is needed."
    ))
}

fn names(parts: &[String]) -> Value {
    let named = |part: &String| Value::from(Name::new("part", part.as_str()));
    Value::List(parts.iter().map(named).collect())
}

/// How an uninstall ends that `held` couldn't stop or delete for: not
/// done, and `again` finishes it once they can.
pub(super) fn unfinished(held: &[&Keeper], again: Vec<String>) -> Report {
    let modules = held
        .iter()
        .map(|keeper| Value::from(Product::new(program_name(&keeper.program))))
        .collect();
    let gone = std::iter::once("rm".to_string()).chain(
        held.iter()
            .map(|keeper| keeper.program.display().to_string()),
    );
    Report::error(sentence!(
        "{} isn't uninstalled yet: {} didn't finish.",
        Product::new("lnk"),
        Value::List(modules)
    ))
    .why(prose!(
        "What it runs, what it keeps and every program stay, since any of them may be needed to finish, and everything else you didn't keep is gone. Do what's said above, then uninstall again."
    ))
    .next(
        Command::typed(again),
        phrase!("finish, once that's done"),
    )
    .next(
        Command::typed(gone),
        phrase!("give up on it, before uninstalling again"),
    )
}

/// A program that failed and holds nothing up: its command, by the
/// program's name, and what it said, line by line as it printed them.
pub(super) fn module_failed(program: &Path, args: &[String], said: &str) -> Report {
    let command =
        Command::typed(std::iter::once(program_name(program)).chain(args.iter().cloned()));
    Report::warning(sentence!("{} failed, and the uninstall went on.", command))
        .tail(Tail::last(said, 12))
}
