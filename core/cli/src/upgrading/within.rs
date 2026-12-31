//! An upgrade asked for from within what it may stop: an agent, or a
//! program of one's.

use std::path::Path;

use super::*;

/// [`upgrade`], asked for by what an agent here runs: whoever would start
/// again what it stops may be stopped with it, so each that ran before and
/// doesn't after is started again here, whether the upgrade was made or not.
pub(crate) async fn upgrade_here(
    out: &mut Out,
    version: Option<link_version::Version>,
    yes: bool,
) -> Result<Done, Report> {
    let (exe, dir) = install_dir()?;
    let runs = || {
        registry::installed(&registry::REGISTRY, &dir)
            .into_iter()
            .map(|module| &registry::REGISTRY[module])
            .filter(|module| module.removal.is_some())
            .filter_map(|module| crate::installing::running(&dir.join(&module.component.program)))
            .flatten()
            .collect::<Vec<_>>()
    };
    let before = runs();
    let done = upgrade(out, version, yes).await;
    start_again(out, &exe, &before, &runs());
    done
}

/// Starts each of `before` that isn't in `after`, by the command its module
/// gave, with `lnk`; one that doesn't start is named with that command.
fn start_again(
    out: &mut Out,
    lnk: &Path,
    before: &[link_core::uninstall::Running],
    after: &[link_core::uninstall::Running],
) {
    for stopped in before {
        // Its last word names it: the rest may have changed with its state.
        let named = stopped.restart.last();
        if named.is_none() || after.iter().any(|runs| runs.restart.last() == named) {
            continue;
        }
        let what = link_format::clean(&stopped.what);
        let started = link_secretive::process::ours(lnk)
            .args(&stopped.restart)
            .stdin(std::process::Stdio::null())
            .output();
        let why = match started {
            Ok(output) if output.status.success() => {
                out.block(Note(sentence!("{} is started again.", what)));
                continue;
            }
            Ok(output) => link_format::said_as_written(&output.stderr),
            Err(why) => why.to_string(),
        };
        out.block(
            Report::warning(sentence!("{} didn't start again.", what))
                .why(format::Prose::from(format::Sentence::adopt(&why)))
                .next(lnk_command(&stopped.restart), phrase!("start it")),
        );
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// An upgrade asked for by what an agent runs starts again each agent it
    /// stopped, the one that asked among them, never one that still runs,
    /// and names one that doesn't start with its command.
    #[test]
    fn what_an_upgrade_from_within_stopped_starts_again() {
        let dir = link_test_kit::TempDir::new("upgrade-within");
        let (lnk, asked) = (dir.join("lnk"), dir.join("asked"));
        let script = format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\n[ \"$4\" != stuck ] || {{ echo no >&2; exit 1; }}\n",
            asked.display()
        );
        link_test_kit::write_program(&lnk, script).unwrap();
        let runs = |name: &str| link_core::uninstall::Running {
            what: format!("Your agent {name}"),
            restart: ["agent", "restart", "--agent", name]
                .map(Into::into)
                .to_vec(),
        };
        let (mut out, captured) = Out::capture(false, &["lnk", "upgrade"]);
        let before = ["main", "work", "stuck"].map(runs);
        start_again(&mut out, &lnk, &before, &[runs("work")]);
        out.finish(Ok(Done::success(sentence!("Installed."))));
        let asked = std::fs::read_to_string(&asked).unwrap();
        assert_eq!(
            asked,
            "agent restart --agent main\nagent restart --agent stuck\n"
        );
        let said = format!("{}{}", captured.stdout(), captured.stderr());
        assert!(said.contains("Your agent main is started again"), "{said}");
        assert!(said.contains("stuck didn't start again"), "{said}");
        assert!(said.contains("lnk agent restart --agent stuck"), "{said}");
    }
}
