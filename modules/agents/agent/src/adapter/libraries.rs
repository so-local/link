//! The shared libraries a harness's programs load from the machine
//! ([`Needs::libraries`]), there before it's installed: its install runs in
//! Link's sandbox, which can't install a system package.

use link_format::{Command, Foreign, Name, Question, Report, WithinExt, cmd, prose, sentence};
use link_harness_contract::harness::{Library, Needs};
use link_machine::libraries::{Installing, found, installing};

use super::step;

/// Sees to each library harness `harness` needs. One this machine lacks is
/// installed by its package manager: unasked with `yes` and on a box, whose
/// sudo asks nothing, and in a terminal once the person agrees. Else it's
/// refused, with the command that installs it, before anything downloads.
pub(super) fn ready(harness: &str, needs: &Needs, yes: bool) -> Result<(), Report> {
    for library in &needs.libraries {
        if there(library)? {
            continue;
        }
        let Some(install) = installing(&library.packages)? else {
            return Err(missing(harness, library, None));
        };
        if !install.can_run() {
            return Err(missing(harness, library, Some(&install)));
        }
        let unasked = yes || link_machine::machine::kind()?.is_box();
        if !unasked && !agreed(harness, library, &install)? {
            return Err(missing(harness, library, Some(&install)));
        }
        let mut said = String::new();
        for commands in install.commands(unasked)? {
            for mut command in commands {
                // What a package manager lists on stdout is its own business;
                // what stops it is on its stderr.
                command.stdout(std::process::Stdio::null());
                let ran = step::run_saying(command, None)
                    .within(format!("installing {}", install.package()))?;
                if !ran.status.success() {
                    said = ran.said();
                }
            }
            if there(library)? {
                break;
            }
        }
        if !there(library)? {
            let report = missing(harness, library, Some(&install));
            return Err(match said.trim() {
                "" => report,
                said => report.why(prose!(
                    "Installing {} failed: {}.",
                    install.package().to_string(),
                    Foreign::new(said.trim_end_matches('.'))
                )),
            });
        }
    }
    Ok(())
}

/// Whether this machine has it, or can't tell: then its install says.
fn there(library: &Library) -> anyhow::Result<bool> {
    Ok(found(&library.name)? != Some(false))
}

/// Whether the person lets Link install it: never where there's no terminal
/// to ask in.
fn agreed(harness: &str, library: &Library, install: &Installing) -> Result<bool, Report> {
    if !std::io::IsTerminal::is_terminal(&std::io::stdin()) {
        return Ok(false);
    }
    link_format::ask_aside(
        Question::confirm(
            sentence!("Install {} with sudo?", install.package().to_string()),
            true,
        )
        .why(prose!(
            "{} needs {}, which this machine doesn't have: {}.",
            Name::new("harness", harness),
            library.name.clone(),
            Foreign::new(&library.why)
        ))
        .flag("--yes"),
    )
}

/// The library isn't here, and what installs it.
fn missing(harness: &str, library: &Library, install: Option<&Installing>) -> Report {
    let report = Report::error(sentence!(
        "{} needs {}, which this machine doesn't have.",
        Name::new("harness", harness),
        library.name.clone()
    ))
    .why(prose!("{}.", Foreign::new(&library.why)));
    match install {
        // In its why too: a move from another machine shows no Next of the
        // start it ran here.
        Some(install) => report
            .why(prose!(
                "{}. {}: {}.",
                Foreign::new(&library.why),
                match install.can_run() {
                    true => "This installs it",
                    false => "This user can't install it, and root can with this",
                },
                Foreign::new(&install.typed().join(" "))
            ))
            .next(Command::typed(install.typed()), "install it"),
        None => report.why(prose!(
            "Install the package of your system that holds {}.",
            library.name.clone()
        )),
    }
    .next(cmd!("lnk agent start"), "start your agent again")
}
