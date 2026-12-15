//! The programs an upgrade takes away: each renamed, once its new name
//! is in place, and each of a module the release no longer has.

use super::*;

/// Removes from `dir` each program `renamed` names, once its new name,
/// by `incoming`, is in place, and each program `removed` names, saying
/// why. Each is stopped first, through `lnk module remove`'s own path, so
/// nothing it runs is left with no program to stop it: one that can't
/// stop is kept, and named, for `lnk module remove` or a rerun to take.
/// One already gone is passed over, so a rerun finishes what an upgrade
/// stopped partway left.
pub(super) fn retire(
    out: &mut Out,
    incoming: &std::collections::BTreeMap<String, link_component::Resolved>,
    dir: &Path,
    renamed: &[(String, String)],
    removed: &[(String, link_spec::history::WireRemoved)],
) -> anyhow::Result<()> {
    // What it said stopping it, once `stop` stopped it and it's gone;
    // none where it was gone already or couldn't stop, which is said.
    let gone = |out: &mut Out,
                program: &str,
                why: &str,
                stop: Stop|
     -> anyhow::Result<Option<crate::installing::Stopped>> {
        let path = dir.join(program);
        if !path.is_file() {
            return Ok(None);
        }
        let stopped = stop(&path);
        let stopped = match stopped {
            Ok(stopped) => stopped,
            Err(err) => {
                let module = program.strip_prefix("lnk-").unwrap_or(program);
                out.block(
                    Report::warning(sentence!(
                        "Kept {}: it couldn't stop what it runs.",
                        Product::new(program.to_string())
                    ))
                    .why(format::Prose::from(format::Sentence::adopt(
                        &link_format::clean(&format!("{err:#}")),
                    )))
                    .next(
                        lnk_command(["module", "remove", module]),
                        phrase!("remove it once it can stop"),
                    ),
                );
                return Ok(None);
            }
        };
        match std::fs::remove_file(&path) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            removed => removed
                .within(format!("removing {program}, {why}"))
                .map(|()| Some(stopped)),
        }
    };
    for (program, now) in renamed {
        let Some(resolved) = incoming.get(now) else {
            continue;
        };
        let new = &resolved.component.program;
        if !dir.join(new).is_file() {
            continue;
        }
        // One whose module declares no removal keeps and runs nothing.
        let stop: Stop = match resolved.removal.is_some() {
            true => crate::installing::stop_module,
            false => unasked,
        };
        let Some(stopped) = gone(out, program, &format!("now lnk-{now}"), stop)? else {
            continue;
        };
        out.block(Note(sentence!(
            "Replaced {} with {}, its new name.",
            Product::new(program.clone()),
            Product::new(new.clone())
        )));
        // What the old one ran stopped with it, and runs again once
        // started under the new name.
        if !stopped.stops.is_empty() {
            out.block(Note(format::Sentence::adopt(&stopped.stops)));
            out.block(Note(sentence!(
                "Start them again as the {} module: {} says how.",
                module_name(now),
                lnk_command([now.as_str(), "--help"])
            )));
        }
    }
    // A module the release no longer ships: uninstalled, saying why.
    for (program, removed) in removed {
        // The release no longer knows it: this lnk's registry says
        // whether it answers `uninstall`, and one it doesn't know either
        // is asked to stop.
        let module = program.strip_prefix("lnk-").unwrap_or(program);
        let stop: Stop = match registry::REGISTRY.get(module) {
            Some(declared) if declared.removal.is_none() => unasked,
            _ => crate::installing::stop_module,
        };
        let Some(stopped) = gone(out, program, "a module removed", stop)? else {
            continue;
        };
        let kept = stopped.kept;
        out.block(Note(sentence!(
            "Removed {}: the {} module is removed since {}.",
            Product::new(program.clone()),
            link_format::clean(&removed.module),
            Version::new(removed.since.to_string())
        )));
        out.block(Note(format::Sentence::adopt(&link_format::clean(
            &removed.why,
        ))));
        if !kept.is_empty() {
            out.block(Note(sentence!(
                "Its {} stay: {} deletes them.",
                Value::List(kept.iter().map(|k| Value::from(k.as_str())).collect()),
                cmd!("lnk uninstall")
            )));
        }
    }
    Ok(())
}

/// How a program going is stopped first: what it said stopping.
type Stop = fn(&Path) -> anyhow::Result<crate::installing::Stopped>;

/// A program whose module declares no removal: it keeps and runs
/// nothing, so it isn't asked.
fn unasked(_: &Path) -> anyhow::Result<crate::installing::Stopped> {
    Ok(crate::installing::Stopped {
        kept: Vec::new(),
        stops: String::new(),
    })
}
