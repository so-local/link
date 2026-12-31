//! `lnk sandbox stop`, `start` and `list`: the kill switch, one
//! sandbox's way out, and the sandboxes they reach.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use link_format::{
    Done, Exit, Foreign, Name, Note, Out, Report, Table, Text, Value, WithinExt, cmd, phrase,
    prose, sentence,
};
use link_sandbox::cli::{self};
use link_sandbox_proxy::wire;

use super::users;

/// Whether a sandbox named `name` runs here, or has.
fn known(name: &str) -> anyhow::Result<bool> {
    let running = wire::traffic(&traffic_dir()?);
    Ok(running.iter().any(|t| t.sandbox == name)
        || wire::read(&wire::dir()?).iter().any(|e| e.sandbox == name)
        || users::is(name)?)
}

/// The name the wire of `name` goes by: a session of a specification's, as
/// its questions name it ([`super::run::started`]), shares that one's.
fn wired(name: String) -> anyhow::Result<String> {
    let session = name.rsplit_once('-').filter(|(_, own)| {
        own.len() == link_sandbox::constants::STARTED_CHARS
            && own.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    });
    Ok(match session {
        Some((spec, _)) if !known(&name)? && known(spec)? => spec.to_string(),
        _ => name,
    })
}

/// `lnk sandbox stop <name>`: one sandbox's wire closed, its program
/// left running.
fn pause(name: String) -> Result<Done, Report> {
    let name = wired(name)?;
    if users::names()?.contains(&name) {
        users::run_as(&name, &["stop", &name])?;
        return Ok(paused(&name));
    }
    let dir = wire::dir()?;
    // A sandbox running now, or one that has run: never a name no
    // sandbox has, which would be paused for nothing.
    if !known(&name)? {
        return Err(Report::error(sentence!(
            "No sandbox named {} runs or has run here.",
            Name::typed("sandbox", &name)
        ))
        .exit(Exit::Usage)
        .next(
            cmd!("lnk sandbox list"),
            "see the sandboxes that run or have run",
        ));
    }
    // Kept as written: `lnk agent show` and `lnk sandbox list --json` show it, backticks and all.
    wire::pause(&dir, &name, "by \u{60}lnk sandbox stop\u{60}")?;
    Ok(paused(&name))
}

/// What pausing `name`'s wire says.
fn paused(name: &str) -> Done {
    Done::success(sentence!(
        "{}'s wire refuses everything now, in every session of it.",
        Name::new("sandbox", name)
    ))
    .next(
        cmd!("lnk sandbox start {}", Name::new("sandbox", name)),
        "open it again",
    )
}

/// `lnk sandbox list`: every sandbox this machine knows, its proxy
/// running or its calls only in the log, and why each paused one is;
/// with `paused`, only those paused.
pub(crate) fn list(
    out: &mut Out,
    cli::SandboxListArgs { json, paused }: cli::SandboxListArgs,
) -> Result<Done, Report> {
    let dir = wire::dir()?;
    let state = link_sandbox_client::Wires::read(&dir).within("reading the wires")?;
    let running: BTreeSet<String> = wire::traffic(&traffic_dir()?)
        .into_iter()
        .map(|t| t.sandbox)
        .collect();
    // A box's users' too, each from their own wire.
    let theirs = users::answers(&["list", "--json"], |text| {
        Ok(serde_json::from_str::<Theirs>(text)?.sandboxes)
    })?;
    let why: BTreeMap<&str, &str> = state
        .paused
        .iter()
        .map(|p| (p.sandbox.as_str(), p.why.as_str()))
        .collect();
    let mut names: BTreeSet<String> = running.clone();
    names.extend(wire::read(&dir).into_iter().map(|e| e.sandbox));
    names.extend(state.paused.iter().map(|p| p.sandbox.clone()));
    let known: Vec<(String, &str, Option<&str>)> = names
        .into_iter()
        .map(|name| {
            let kind = match running.contains(&name) {
                true => "running",
                false => "ended",
            };
            let reason = why.get(name.as_str()).copied();
            (name, kind, reason)
        })
        .chain(theirs.iter().flatten().map(|row| {
            let kind = match row.state.as_str() {
                "running" => "running",
                _ => "ended",
            };
            (row.sandbox.clone(), kind, row.paused.as_deref())
        }))
        .filter(|(_, _, reason)| !paused || reason.is_some())
        .collect();
    if json {
        let sandboxes: Vec<serde_json::Value> = known
            .iter()
            .map(|(name, kind, reason)| {
                let mut row = serde_json::json!({"sandbox": name, "state": kind});
                if let Some(reason) = reason {
                    row["paused"] = serde_json::Value::from(*reason);
                }
                row
            })
            .collect();
        link_actions::answer::reply::<link_sandbox_contract::spec::Sandboxes>(
            out,
            &serde_json::json!({"stopped": state.stopped, "sandboxes": sandboxes}),
        )?;
        return Ok(Done::shown());
    }
    let mut done = Done::shown();
    if state.stopped {
        out.block(Text(match users::others()? {
            true => prose!("Your own wires are stopped."),
            false => prose!("Every wire is stopped."),
        }));
        done = done.next(cmd!("lnk sandbox start"), "open them again");
    }
    let none = match paused {
        true => sentence!("Every sandbox's way out is open."),
        false => sentence!("No sandbox runs or has run here."),
    };
    let mut table = Table::new(["SANDBOX", "STATE", "PAUSED"], none);
    for (name, kind, reason) in &known {
        table.row([
            Value::from(Name::new("sandbox", name)),
            Value::from(*kind),
            Value::from(Foreign::new(reason.unwrap_or("-"))),
        ]);
        if reason.is_some() {
            done = done.next(
                cmd!("lnk sandbox start {}", Name::new("sandbox", name)),
                phrase!("open {}'s wire again", Name::new("sandbox", name)),
            );
        }
    }
    out.block(table);
    users::say_left_out(out)?;
    Ok(done)
}

/// What `lnk sandbox list --json` says for one of the box's users.
#[derive(serde::Deserialize)]
struct Theirs {
    sandboxes: Vec<TheirSandbox>,
}

#[derive(serde::Deserialize)]
struct TheirSandbox {
    sandbox: String,
    state: String,
    paused: Option<String>,
}

/// Where the proxies this is asked about say what they carry: a box
/// user's beside their wire, this user's in the runtime folder.
pub(super) fn traffic_dir() -> anyhow::Result<PathBuf> {
    let places = link_sandbox_contract::box_users::Places::here();
    match link_files::try_installation_dir()?.starts_with(places.wires()) {
        true => Ok(wire::traffic_in(&wire::dir()?)),
        false => wire::traffic_dir(),
    }
}

/// `lnk sandbox start <name>`: one sandbox's wire opened again.
fn resume(out: &mut Out, name: String) -> Result<Done, Report> {
    let name = wired(name)?;
    if users::names()?.contains(&name) {
        users::run_as(&name, &["start", &name])?;
        return Ok(Done::success(sentence!(
            "{}'s wire is open again.",
            Name::new("sandbox", &name)
        )));
    }
    match wire::resume(&wire::dir()?, &name)? {
        true => Ok(Done::success(sentence!(
            "{}'s wire is open again.",
            Name::new("sandbox", &name)
        ))),
        false => {
            out.block(Note(sentence!(
                "{}'s wire isn't paused.",
                Name::new("sandbox", &name)
            )));
            Ok(Done::shown())
        }
    }
}

/// `lnk sandbox start`: the wires stopped opened again, or with `name`,
/// one sandbox's.
pub(crate) fn start(out: &mut Out, name: Option<String>) -> Result<Done, Report> {
    if let Some(name) = name {
        return resume(out, name);
    }
    wire::stop(&wire::dir()?, false)?;
    left(users::failed(&["start"])?, "open")?;
    Ok(Done::success(sentence!("The wires carry calls again."))
        .next(cmd!("lnk agent start"), "start what stopped"))
}

/// `lnk sandbox stop`: every wire stopped, then every agent running
/// here; or with `name`, one sandbox's wire. The flag comes first and
/// needs nothing from any sandbox, so a misbehaving agent can't hold it
/// up.
pub(crate) fn stop(out: &mut Out, name: Option<String>) -> Result<Done, Report> {
    if let Some(name) = name {
        return pause(name);
    }
    let dir = wire::dir()?;
    wire::stop(&dir, true)?;
    let left_open = users::failed(&["stop"])?;
    let others = users::others()?;
    out.block(match left_open.is_empty() && !others {
        true => Note(sentence!(
            "Every sandbox's wire refuses everything now; calls in progress end within a second."
        )),
        false => Note(sentence!(
            "Your own sandboxes' wires refuse everything now; calls in progress end within a second."
        )),
    });
    if !users::names()?.is_empty() {
        out.block(Note(sentence!(
            "A box user added from now on isn't stopped; run this again after adding one."
        )));
    }
    if others {
        out.block(Note(sentence!(
            "This box's users keep their wires: only its owner stops them."
        )));
    }
    run_on_stop(out)?;
    left(left_open, "stop")?;
    // The last line is the one believed: never "every" where some carry on.
    if others {
        let places = link_sandbox_contract::box_users::Places::here();
        let lnk = places.programs().join("lnk").display().to_string();
        return Ok(Done::success(sentence!("Your own wires are stopped."))
            .next(
                cmd!("sudo {} sandbox stop", lnk),
                "stop the box's users' too, as root",
            )
            .next(cmd!("lnk sandbox start"), "open your wires again"));
    }
    Ok(Done::success(sentence!("Every wire is stopped."))
        .next(cmd!("lnk sandbox log show"), "see the log, which stays")
        .next(cmd!("lnk sandbox start"), "open the wires again"))
}

/// A failure when any of the box's users in `names` was left as they were
/// when every wire was to `stop` or `open`.
fn left(names: Vec<String>, verb: &'static str) -> Result<(), Report> {
    if names.is_empty() {
        return Ok(());
    }
    let users = Value::List(names.iter().map(|n| Name::new("user", n).into()).collect());
    Err(Report::error(match verb {
        "stop" => sentence!("Couldn't stop the sessions of {}.", users),
        _ => sentence!("Couldn't open the wires of {}.", users),
    })
    .why(prose!(
        "Every other wire is done. Reaching a box user's takes sudo with no password."
    ))
    .next(cmd!("lnk box user list"), "see the box's users"))
}

/// Where what runs on `stop` is kept, one file per name: in Link's
/// settings, which no sandbox reaches.
/// What runs on `stop` for one name: `lnk <args>`.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct OnStop {
    args: Vec<String>,
}

link_files::specification!(OnStop, include_str!("stop/on_stop.schema.toml"));

/// Each sandbox's on-stop file, which an upgrade converts.
pub(crate) fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<OnStop>()
}

pub(crate) fn on_stop_dir() -> anyhow::Result<PathBuf> {
    let dir = wire::dir()?.join("on-stop");
    link_files::create_private_dir(&dir)?;
    Ok(dir)
}

/// `lnk sandbox on-stop <name> -- <args>`: `lnk <args>` runs on `stop`
/// for `name`; no args, nothing does anymore.
pub(crate) fn on_stop(name: &str, args: &[String]) -> Result<Done, Report> {
    let plain = !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('-')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    if !plain {
        return Err(
            Report::error(sentence!("{} isn't a name.", Name::typed("on-stop", name)))
                .why(prose!("A name is letters, digits and dashes."))
                .exit(Exit::Usage),
        );
    }
    let file = on_stop_dir()?.join(format!("{name}.json"));
    if args.is_empty() {
        link_format::aside_unless_missing(&file, std::fs::remove_file(&file));
        return Ok(Done::success(sentence!(
            "Nothing runs on stop for {} anymore.",
            Name::new("on-stop", name)
        )));
    }
    // Never the kill switch itself, run again.
    if args[0] == "sandbox" {
        return Err(
            Report::error(sentence!("Sandbox doesn't run itself on stop."))
                .exit(Exit::Usage)
                .next(
                    cmd!("lnk sandbox on-stop <name> -- <command>"),
                    "give another command",
                ),
        );
    }
    link_files::write_private(
        &file,
        &link_files::saved::print_json(&OnStop {
            args: args.to_vec(),
        })
        .within("writing it")?,
    )
    .within("keeping it")?;
    Ok(Done::success(sentence!(
        "{} runs on stop.",
        Name::new("on-stop", name)
    )))
}

/// Runs what asked to stop with the wires (`on-stop`), each `lnk <args>`,
/// saying which didn't.
pub(crate) fn run_on_stop(out: &mut Out) -> anyhow::Result<()> {
    let dir = on_stop_dir()?;
    let mut entries: Vec<PathBuf> = std::fs::read_dir(&dir)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    entries.sort();
    let (mut stopped, mut failed) = (Vec::new(), Vec::new());
    for file in entries {
        let name = file
            .file_stem()
            .map(|s| link_format::clean(&s.to_string_lossy()))
            .unwrap_or_default();
        let args: Vec<String> = match std::fs::read(&file)
            .ok()
            .and_then(|b| link_files::saved::parse_json::<OnStop>(&b).ok())
        {
            Some(on_stop) => on_stop.args,
            None => {
                failed.push(name);
                continue;
            }
        };
        if args.first().is_none_or(|a| a == "sandbox") {
            failed.push(name);
            continue;
        }
        let ran = link_core::lnk()
            .args(&args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        match ran {
            true => stopped.push(name),
            false => failed.push(name),
        }
    }
    if !stopped.is_empty() {
        out.block(Note(sentence!(
            "Stopped {}.",
            Value::List(
                stopped
                    .iter()
                    .map(|n| Name::new("on-stop", n).into())
                    .collect()
            )
        )));
    }
    if !failed.is_empty() {
        out.block(
            Report::warning(sentence!(
                "Couldn't stop {}.",
                Value::List(
                    failed
                        .iter()
                        .map(|n| Name::new("on-stop", n).into())
                        .collect()
                )
            ))
            .why(prose!("Their wires refuse everything; stop each yourself.")),
        );
    }
    Ok(())
}
