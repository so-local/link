//! The programs an upgrade takes away: each renamed, once its new name
//! is in place, and each of a module the release no longer has.

use super::*;

/// Each program in `dir` that `history` says is another module of
/// `incoming` now, with that module, and each of a module it says was
/// removed. A module added from outside Link, one of `pinned`, keeps its
/// name whatever Link's history says of it.
pub(super) fn retired(
    history: &link_spec::history::Wire,
    incoming: &std::collections::BTreeMap<String, link_component::Resolved>,
    dir: &Path,
    pinned: Option<&outside::Pinned>,
) -> anyhow::Result<Retired> {
    let names: Vec<&str> = incoming
        .keys()
        .chain(pinned.into_iter().flat_map(|pinned| pinned.modules.keys()))
        .map(String::as_str)
        .collect();
    let renamed = history
        .renamed_in(dir, &names)?
        .into_iter()
        .filter(|(_, now)| incoming.contains_key(*now))
        .map(|(program, now)| (program, now.to_string()))
        .collect();
    let removed = history
        .removed_in(dir, &names)
        .into_iter()
        .map(|(program, removed)| (program, removed.clone()))
        .collect();
    Ok((renamed, removed))
}

/// Each program to retire: renamed, with the module it is now, and
/// removed, with why.
pub(super) type Retired = (
    Vec<(String, String)>,
    Vec<(String, link_spec::history::WireRemoved)>,
);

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
        stops_again: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name a module from outside Link has is never retired, whichever
    /// way the history retires it, nor is a program taken for the older
    /// name of one from outside.
    #[test]
    fn a_module_from_outside_link_keeps_a_retired_name() {
        let dir = link_test_kit::TempDir::new("retired-names");
        for module in ["gone", "was", "ours-gone", "ours-was", "ours-old"] {
            std::fs::write(dir.join(format!("lnk-{module}")), "").unwrap();
        }
        let removed = |module: &str| {
            format!(
                "[[removed]]\nmodule = \"{module}\"\nwhy = \"Unused.\"\nsince = \"0.0.4\"\nuntil = \"0.0.6\"\n"
            )
        };
        let renamed = |module: &str, now: &str| {
            format!(
                "[[renamed]]\nmodule = \"{module}\"\nnow = \"{now}\"\nsince = \"0.0.4\"\nuntil = \"0.0.6\"\n"
            )
        };
        let history = [
            removed("gone"),
            removed("ours-gone"),
            renamed("was", "storage"),
            renamed("ours-was", "storage"),
            renamed("ours-old", "other"),
        ];
        let history = link_spec::history::History::parse(&history.concat()).unwrap();
        let source = outside::Source {
            source: "https://github.com/someone/module".into(),
            signer: "ssh-ed25519 key".into(),
        };
        let pinned = outside::Pinned {
            modules: ["gone", "was", "other"]
                .map(|name| (name.to_string(), source.clone()))
                .into(),
            noted: Vec::new(),
        };
        let (renamed, removed) =
            retired(&history.wire(), link_cli::registry(), &dir, Some(&pinned)).unwrap();
        assert_eq!(renamed, [("lnk-ours-was".into(), "storage".into())]);
        let removed: Vec<_> = removed
            .iter()
            .map(|(program, _)| program.as_str())
            .collect();
        assert_eq!(removed, ["lnk-ours-gone"]);
    }
}
