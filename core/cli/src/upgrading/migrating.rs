//! What an upgrade changes in the files Link writes, by the release's
//! own programs (`link_files::upgrade`): each is asked what it will
//! change before anything is installed, trying each conversion on what
//! the release's transfers leave, the list is shown and agreed to once,
//! and then each runs its transfers, then its conversions, from the
//! folder it was downloaded to, making only what was agreed. History is never rewritten,
//! and a spec you wrote is offered for `lnk spec convert`, never
//! rewritten here.

use std::io::Write;
use std::path::{Path, PathBuf};

use link_files::upgrade::{Answer, Change, Request, Stage};
use link_format::{Note, Question, Table};

use super::before::{self, Before};
use super::*;

/// Ask `program` to do `stage`, given `request`, none for the first plan
/// a core asks: its answer, in the version it speaks to this core, which
/// each later request to it is written in.
fn ask(program: &Path, stage: Stage, request: Option<Request>) -> anyhow::Result<Answer> {
    let name = program
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let asking = || format!("asking {name} what it changes");
    let mut command = link_secretive::process::command(program);
    link_files::upgrade::asking(&mut command);
    let mut child = command
        .args([link_spec::entry::UPGRADE, stage.word()])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .within(asking())?;
    let request = request
        .map(|request| serde_json::to_vec(&request))
        .transpose()?;
    let written = child
        .stdin
        .take()
        .map(|mut stdin| stdin.write_all(request.as_deref().unwrap_or_default()))
        .transpose();
    let answer = child.wait_with_output().within(asking())?;
    ensure!(
        answer.status.success(),
        "{name} couldn't {} its files: {}",
        stage.word(),
        link_format::clean(String::from_utf8_lossy(&answer.stderr).trim())
    );
    // A program that answered without reading all of it has said its say.
    if let Err(err) = written
        && err.kind() != std::io::ErrorKind::BrokenPipe
    {
        return Err(err).within(asking());
    }
    Answer::parse(&name, &answer.stdout)
}

/// The protocol version each program of a plan answered in, in the
/// order they were asked, which each later request to it is written in.
pub(super) struct Spoken(Vec<u32>);

/// What `programs` will change, changing nothing, and the version each
/// speaks: asked twice, first for the transfers they'll run, then for
/// every change, each conversion tried on what those transfers leave.
pub(super) fn plan(programs: &[PathBuf]) -> anyhow::Result<(Vec<Change>, Spoken)> {
    let mut transfers = Vec::new();
    let mut spoken = Vec::new();
    for program in programs {
        let answer = ask(program, Stage::Plan, None)?;
        spoken.push(answer.protocol);
        transfers.extend(
            answer
                .changes
                .into_iter()
                .filter(|change| matches!(change, Change::Transfer { .. })),
        );
    }
    // A format several programs write, each owning it, plans its change
    // in each: it's shown and agreed once, and the first program asked to
    // make it does, the others finding it made.
    let mut changes: Vec<Change> = Vec::new();
    for (program, &version) in programs.iter().zip(&spoken) {
        let request = Request::stating(transfers.clone(), version);
        for change in ask(program, Stage::Plan, Some(request))?.changes {
            if !changes.contains(&change) {
                changes.push(change);
            }
        }
    }
    Ok((changes, Spoken(spoken)))
}

/// Whether the person agrees to `installing` (what's installed, if
/// anything) and `plan`, asked once: `yes` agrees ahead, and with no one
/// to ask and no `yes` it's refused, naming the flag.
pub(super) fn agreed(
    out: &mut Out,
    installing: Option<format::Sentence>,
    plan: &[Change],
    yes: bool,
) -> Result<bool, Report> {
    let mut table = Table::new(
        ["Change", "File", "To"],
        sentence!("No file Link writes changes."),
    );
    for change in plan {
        match change {
            Change::Convert {
                file,
                kind,
                from,
                to,
            } => table.row([
                Value::from(format!("Converted from {kind} schema {from}")),
                Value::from(Shown::new(file)),
                Value::from(format!("schema {to}")),
            ]),
            Change::Transfer {
                source,
                from,
                into,
                kind,
                paths,
            } => table.row([
                Value::from(format!("Moves {} from {from} to {kind}", paths.join(", "))),
                Value::from(Shown::new(source)),
                Value::from(Shown::new(into)),
            ]),
            Change::Kept {
                file,
                kind,
                from,
                why,
                ..
            } => table.row([
                Value::from(format!("Kept at {kind} schema {from}: {why}")),
                Value::from(Shown::new(file)),
                Value::from(format!("schema {from}")),
            ]),
            Change::Unread { file, kind, why } => table.row([
                Value::from(format!(
                    "Kept as it is, this release can't read its {kind}: {why}"
                )),
                Value::from(Shown::new(file)),
                Value::from("as it is"),
            ]),
            Change::Offer { .. } => {}
        }
    }
    if let Some(installing) = installing {
        out.block(Note(installing));
    }
    out.block(table);
    for (file, kind, from, to) in offers(plan) {
        out.block(Note(sentence!(
            "Your {} spec {} is in schema {}: {} converts it to schema {}, keeping its comments.",
            kind.clone(),
            Shown::new(file),
            from.to_string(),
            lnk_command(["spec", "convert", &file.display().to_string()]),
            to.to_string()
        )));
    }
    out.ask(
        Question::confirm(sentence!("Upgrade, changing these?"), true)
            .why(prose!(
                "History (conversations, logs and ledgers) is never rewritten, and your specs \
                 are left as you wrote them."
            ))
            .yes(yes),
    )
}

/// Each spec of yours a plan offers to convert: its file, kind and
/// schemas.
pub(super) fn offers(plan: &[Change]) -> impl Iterator<Item = (&PathBuf, &String, &u32, &u32)> {
    plan.iter().filter_map(|change| match change {
        Change::Offer {
            file,
            kind,
            from,
            to,
        } => Some((file, kind, from, to)),
        _ => None,
    })
}

/// Have `programs` make the changes of `agreed`, the plan the person
/// agreed to: every transfer, then every conversion, so a record is
/// taken in the schema it was written in. Each is asked in the version
/// it spoke to the plan (`spoken`, in the same order). A file a step
/// refuses is kept and named, and the rest go on. What they made.
pub(super) fn apply(
    programs: &[PathBuf],
    spoken: &Spoken,
    agreed: &[Change],
) -> anyhow::Result<Vec<Change>> {
    ensure!(
        programs.len() == spoken.0.len(),
        "the programs to change files aren't the ones that planned it"
    );
    let mut made = Vec::new();
    for stage in [Stage::Transfer, Stage::Convert] {
        for (program, &version) in programs.iter().zip(&spoken.0) {
            let request = Request::stating(agreed.to_vec(), version);
            made.extend(ask(program, stage, Some(request))?.changes);
        }
    }
    Ok(made)
}

/// Says what `made` changed and kept, and what stopped first for the
/// person to start again.
pub(super) fn said(out: &mut Out, made: &[Change], stopped: &[String]) {
    let changed = made
        .iter()
        .filter(|change| matches!(change, Change::Convert { .. } | Change::Transfer { .. }))
        .count();
    if changed > 0 {
        out.block(Note(sentence!(
            "Converted the files Link writes to this release's shapes ({} changes).",
            changed.to_string()
        )));
    }
    for change in made {
        match change {
            Change::Kept { file, why, .. } => out.block(Note(sentence!(
                "Kept {} as it was: {}.",
                Shown::new(file),
                link_format::clean(why)
            ))),
            Change::Unread { file, why, .. } => out.block(Note(sentence!(
                "Kept {} as it was: {}. Mend it or move it elsewhere, then run {} again.",
                Shown::new(file),
                link_format::clean(why),
                cmd!("lnk upgrade")
            ))),
            _ => {}
        }
    }
    say_stopped(out, stopped);
}

/// What ran on the old shapes stopped first, and starts again once the
/// person starts it.
pub(super) fn say_stopped(out: &mut Out, stopped: &[String]) {
    for stops in stopped {
        out.block(Note(format::Sentence::adopt(&link_format::clean(stops))));
    }
    if !stopped.is_empty() {
        out.block(Note(sentence!(
            "They stopped so no older program read the files as they changed: start them again."
        )));
    }
}

/// Stops what each of `modules`, installed programs, runs (its services,
/// as `lnk module remove` stops them), before files of `agreed` change:
/// nothing still running reads or writes an older shape once they change.
/// One whose module declares no removal runs nothing. One that can't say
/// what it runs, or can't stop it, is stopped by the program the release
/// brings in its place, which `incoming` gives where there is one: an
/// upgrade is what mends it. What they stop is listed in `before` ahead
/// of the first, since an upgrade killed meanwhile says it to nobody. What
/// each said it stopped is added to `stopped`, for the person to start
/// again.
pub(super) fn stop_readers(
    modules: &[PathBuf],
    incoming: impl Fn(&Path) -> Option<PathBuf>,
    agreed: &[Change],
    before: &Before,
    stopped: &mut Vec<String>,
) -> anyhow::Result<()> {
    if !agreed
        .iter()
        .any(|change| !before::written(change).is_empty())
    {
        return Ok(());
    }
    let runs = |program: &&PathBuf| {
        let declared = program
            .file_name()
            .and_then(|name| name.to_str()?.strip_prefix("lnk-"))
            .and_then(|module| registry::REGISTRY.get(module));
        declared.is_none_or(|declared| declared.removal.is_some())
    };
    let modules: Vec<&PathBuf> = modules.iter().filter(runs).collect();
    // Listed before the first stops: one that fails partway would list
    // only what still runs.
    let listed: Vec<String> = modules
        .iter()
        .map(|program| {
            crate::installing::stops(program)
                .or_else(|| crate::installing::stops(&incoming(program)?))
                .unwrap_or_default() // one that can't say is asked again as it stops
        })
        .collect();
    let said_before: Vec<String> = listed.iter().filter(|s| !s.is_empty()).cloned().collect();
    before.stopping(&said_before)?;
    for (program, listed) in modules.into_iter().zip(listed) {
        let said = crate::installing::stop_module(program)
            .or_else(|err| match incoming(program) {
                Some(new) => crate::installing::stop_module(&new)
                    .with_context(|| format!("{err:#}; and its new release's")),
                None => Err(err),
            })
            .with_context(|| {
                format!(
                    "stopping what {} runs before its files change; nothing was changed",
                    program.display()
                )
            });
        // One that failed may have stopped some of what it runs.
        let stops = match &said {
            Ok(said) if listed.is_empty() => said.stops_again.clone(),
            _ => listed,
        };
        stopped.extend(Some(stops).filter(|stops| !stops.is_empty()));
        said?;
    }
    Ok(())
}

/// The next steps a plan leaves: converting each spec of yours.
pub(super) fn next(done: Done, plan: &[Change]) -> Done {
    offers(plan).fold(done, |done, (file, ..)| {
        done.next(
            lnk_command(["spec", "convert", &file.display().to_string()]),
            phrase!("convert your spec to this release's schema"),
        )
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// What a module stops is said with the command that starts each thing
    /// it ran again, for an upgrade that then fails or was killed.
    #[test]
    fn what_was_stopped_is_named_with_its_command() {
        let dir = link_test_kit::TempDir::new("upgrade-start-again");
        let program = dir.join("lnk-agent");
        let parts = r#"{"parts": [], "stops": "Your agents stop: main.", "running": [{"what": "Your agent main", "restart": ["agent", "restart", "--agent", "main"]}]}"#;
        let script = format!(
            "#!/bin/sh\ncase \"$*\" in\n'uninstall --parts --json') echo '{parts}' ;;\nuninstall) ;;\nesac\n"
        );
        link_test_kit::write_program(&program, script).unwrap();
        let listed = crate::installing::stops(&program).unwrap();
        let stopped = crate::installing::stop_module(&program).unwrap();
        assert_eq!(stopped.stops, "Your agents stop: main.");
        let stopped = stopped.stops_again;
        for said in [listed, stopped] {
            assert!(said.starts_with("Your agents stop: main."), "{said}");
            assert!(said.contains("lnk agent restart --agent main"), "{said}");
        }
    }

    /// Before files change, each module stops what it runs, as `lnk module
    /// remove` stops it, and what it said it stopped is kept to say; a
    /// plan changing no file stops nothing, and one that can't stop
    /// stops the change. What they'll stop is listed before the first does.
    #[test]
    fn what_runs_stops_before_its_files_change() {
        let dir = link_test_kit::TempDir::new("upgrade-stop-readers");
        let stopped = dir.join("stopped");
        let module = |name: &str, stops: &str, stop: &str| {
            let script = format!(
                "#!/bin/sh\ncase \"$*\" in\n\
                 'uninstall --parts --json') echo '{{\"parts\": [], \"stops\": \"{stops}\"}}' ;;\n\
                 uninstall) {stop} ;;\nesac\n"
            );
            link_test_kit::write_program(&dir.join(name), script).unwrap();
        };
        let log = |name: &str| format!("echo {name} >> '{}'", stopped.display());
        let (kept, listed) = (dir.join("kept"), dir.join("listed"));
        let list = format!(
            "cat '{}/1/.stopped' > '{}'",
            kept.display(),
            listed.display()
        );
        let busy = format!("{list}; {}", log("busy"));
        module("lnk-busy", "Your workers stop: main.", &busy);
        module("lnk-quiet", "", &log("quiet"));
        let programs = [dir.join("lnk-busy"), dir.join("lnk-quiet")];
        let convert = Change::Convert {
            file: dir.join("settings.toml"),
            kind: "settings".into(),
            from: 1,
            to: 2,
        };
        let before = Before::new(&kept).unwrap();
        let stop = |programs: &[PathBuf], agreed: &[Change]| {
            let mut stopped = Vec::new();
            stop_readers(programs, |_| None, agreed, &before, &mut stopped).map(|()| stopped)
        };
        assert!(stop(&programs, &[]).unwrap().is_empty());
        assert!(!stopped.exists(), "a plan changing no file stops nothing");
        let said = stop(&programs, std::slice::from_ref(&convert)).unwrap();
        assert_eq!(said, ["Your workers stop: main."]);
        assert_eq!(std::fs::read_to_string(&stopped).unwrap(), "busy\nquiet\n");
        assert_eq!(
            std::fs::read_to_string(&listed).unwrap(),
            "Your workers stop: main.\n"
        );
        // A module of Link's that declares no removal runs nothing, and
        // answers no `uninstall`: it's never asked. What an agent started
        // of it stops with the agent.
        assert!(registry::REGISTRY["memory-tool"].removal.is_none());
        module("lnk-memory-tool", "", "exit 1");
        let tool = [dir.join("lnk-memory-tool")];
        assert!(
            stop(&tool, std::slice::from_ref(&convert))
                .unwrap()
                .is_empty()
        );
        module("lnk-stuck", "Your workers stop: main, idle.", "exit 1");
        let mut stopped = Vec::new();
        let stuck = [dir.join("lnk-stuck")];
        let refused =
            stop_readers(&stuck, |_| None, &[convert], &before, &mut stopped).unwrap_err();
        assert_eq!(stopped, ["Your workers stop: main, idle."]);
        assert!(
            format!("{refused:#}").contains("nothing was changed"),
            "{refused:#}"
        );
    }
}
