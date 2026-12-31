//! `lnk sandbox check`'s first step: this machine set up to sandbox.

use link_format::{
    Command, Foreign, Out, Path, Question, Report, Verbatim, WithinExt, cmd, prose, sentence,
};
use link_sandbox_confine::linux::bwrap::Blocked;
use link_sandbox_confine::linux::setup::{self, Stops};

/// Makes sure the sandbox can run here, asking again: what was kept of
/// this machine forgotten first (`lnk sandbox check --ready`).
pub(crate) fn ready_again(out: &mut Out, ask: bool) -> Result<(), Report> {
    link_sandbox_confine::linux::kept::forget();
    match ask {
        true => ready(out, true),
        false => ready_unasked(out),
    }
}

/// A report for a machine the sandbox can't run on, and where one can.
fn no_sandbox(headline: link_format::Sentence) -> Report {
    Report::error(headline).next(cmd!("lnk box create"), "make a Linux box to run it on")
}

/// Bubblewrap isn't installed: installed by the system's own command
/// (`install`), where sudo asks your password, never only where it needs
/// none.
fn missing(install: Option<&setup::Install>) -> Report {
    let report = Report::error(sentence!(
        "The sandbox needs bubblewrap, which isn't installed."
    ));
    match install {
        Some(setup::Install {
            command,
            first: None,
        }) => report.next(Command::written(command), "install it"),
        Some(setup::Install {
            command,
            first: Some(first),
        }) => report
            .why(link_format::Prose::from(link_format::Sentence::adopt(
                first,
            )))
            .next(Command::written(command), "install it, once you have"),
        None => report.why(prose!(
            "Link doesn't know this system. Install its bubblewrap package with its \
             package manager."
        )),
    }
    .next(
        cmd!("lnk sandbox check --ready"),
        "check again once you have",
    )
}

/// Bubblewrap can't make the sandbox: what it said, and what gets past
/// what stops it.
fn blocked(why: &str, stops: &Stops) -> Report {
    let report = Report::error(sentence!("Bubblewrap can't make the sandbox here."));
    let said = Foreign::new(why);
    match stops {
        Stops::Kernel(allow) => report
            .why(prose!(
                "This kernel has user namespaces off. The line below turns them on until \
                 the machine restarts. In a container, run it on the machine that runs the \
                 container. Bubblewrap said: {}.",
                said
            ))
            .next(Command::written(allow), "turn user namespaces on"),
        Stops::Container => report
            .why(prose!(
                "Link is in a container, which keeps bubblewrap from what it needs. \
                 Start the container with the options below, which take away part of its \
                 own protection. Podman names the last one unmask=ALL. Where the machine \
                 outside is Ubuntu 23.10 or newer, it may also need \
                 kernel.apparmor_restrict_unprivileged_userns set to 0. Bubblewrap said: {}.",
                said
            ))
            .next(
                Command::written(
                    "docker run --security-opt seccomp=unconfined --security-opt \
                     apparmor=unconfined --security-opt systempaths=unconfined <image>",
                ),
                "start the container again",
            ),
        Stops::Unknown => report
            .why(prose!("Bubblewrap said: {}.", said))
            .next(cmd!("lnk box create"), "make a Linux box to run it on"),
    }
    .next(
        cmd!("lnk sandbox check --ready"),
        "check again once you have",
    )
}

/// Makes sure the sandbox can run here. On Linux, where Ubuntu's AppArmor
/// rule stops bubblewrap, offers (`ask`, in a terminal) to allow it.
pub(crate) fn ready(out: &mut Out, ask: bool) -> Result<(), Report> {
    if cfg!(target_os = "macos") {
        let exec = std::path::Path::new("/usr/bin/sandbox-exec");
        if !exec.is_file() {
            return Err(no_sandbox(sentence!(
                "The sandbox needs {}, which this Mac doesn't have.",
                Path::new(exec)
            )));
        }
        return Ok(());
    }
    if !cfg!(target_os = "linux") {
        return Err(no_sandbox(sentence!("Link has no sandbox for this OS.")));
    }
    let bwrap = link_sandbox_confine::linux::bwrap::bwrap()
        .map_err(|_| missing(setup::install_command_here().as_ref()))?;
    // Asked once per boot, kernel and bubblewrap: each sandbox started
    // after reads that it worked.
    match link_sandbox_confine::linux::bwrap::worked(bwrap) {
        Ok(()) if !link_sandbox_confine::linux::bwrap::unproven_for_users() => return Ok(()),
        Ok(()) => {}
        Err(Blocked::Other(why)) => return Err(blocked(&why, &setup::stops_here())),
        // A container can't add the profile: its machine's rule stops it.
        Err(Blocked::AppArmor) if setup::in_container() => {
            return Err(blocked("AppArmor stops user namespaces", &Stops::Container));
        }
        Err(Blocked::AppArmor) => {}
    }
    let terminal = std::io::IsTerminal::is_terminal(&std::io::stdin());
    let allowed = ask
        && terminal
        && out.ask(Question::confirm(sentence!("Add it?"), true).why(prose!(
            "This system (Ubuntu 23.10 or newer) lets only programs AppArmor names make \
                 the user namespaces a sandbox needs. Link can name bubblewrap, which makes \
                 the sandbox, in {} (it needs sudo).",
            Path::new(link_sandbox_confine::linux::bwrap::APPARMOR_PROFILE)
        )))?;
    if !allowed {
        let mut lines = Verbatim::new();
        for line in link_sandbox_confine::linux::bwrap::apparmor_commands(bwrap).lines() {
            lines = lines.line(line);
        }
        out.block(lines);
        return Err(Report::error(sentence!(
            "The sandbox can't run until bubblewrap may make user namespaces."
        ))
        .why(prose!("Run the lines above, then try again."))
        .next(
            cmd!("lnk sandbox check --ready"),
            "check again once you have",
        ));
    }
    link_sandbox_confine::linux::bwrap::allow_bwrap(bwrap).within("allowing bubblewrap")?;
    link_sandbox_confine::linux::bwrap::works(bwrap).map_err(still_blocked)
}

/// Bubblewrap can't make the sandbox even after it was allowed.
fn still_blocked(why: Blocked) -> Report {
    let said = match why {
        Blocked::Other(said) => said,
        Blocked::AppArmor => "AppArmor still stops user namespaces".into(),
    };
    blocked(&said, &setup::stops_here())
}

/// [`ready`] without asking, where sudo needs no password (`sudo -n`), as
/// on a box: bubblewrap installed with apt if it's missing, apt fetching
/// a dropped download again ([`super::apt`]), and allowed
/// where AppArmor stops it.
pub(crate) fn ready_unasked(out: &mut Out) -> Result<(), Report> {
    if cfg!(target_os = "linux") && link_sandbox_confine::linux::bwrap::bwrap().is_err() {
        let install = setup::install_command_here();
        // Link installs it itself only with apt, a box's.
        if let Some(other) = install
            .as_ref()
            .filter(|with| !with.command.starts_with("sudo apt "))
        {
            return Err(missing(Some(other)));
        }
        // apt writes to this terminal itself.
        let _hand = out.hand_over();
        let installed = link_secretive::process::command("sudo")
            .args(super::apt::install("bubblewrap").within("reading apt's options")?)
            .env("DEBIAN_FRONTEND", "noninteractive")
            .stdin(std::process::Stdio::null())
            .status()
            .within("running sudo apt-get")?;
        if !installed.success() {
            return Err(Report::error(sentence!("Couldn't install bubblewrap."))
                .why(prose!("The install with apt did not succeed."))
                .next(cmd!("sudo apt install bubblewrap"), "install it yourself"));
        }
    }
    if !cfg!(target_os = "linux") {
        return ready(out, false);
    }
    let bwrap = link_sandbox_confine::linux::bwrap::bwrap()?;
    let tried = link_sandbox_confine::linux::bwrap::works(bwrap);
    let unproven = tried.is_ok() && link_sandbox_confine::linux::bwrap::unproven_for_users();
    match tried {
        Err(Blocked::AppArmor) => allow_unasked(bwrap),
        Ok(()) if unproven => allow_unasked(bwrap),
        _ => ready(out, false),
    }
}

/// Link's AppArmor profile added with `sudo -n`, then bubblewrap tried again.
fn allow_unasked(bwrap: &str) -> Result<(), Report> {
    link_sandbox_confine::linux::bwrap::allow_bwrap_unasked(bwrap).within("allowing bubblewrap")?;
    link_sandbox_confine::linux::bwrap::works(bwrap).map_err(still_blocked)
}

#[cfg(test)]
mod tests {
    use link_format::{Report, render};
    use link_sandbox_confine::linux::setup::Stops;

    fn said(report: &Report) -> String {
        render::report(report, None, &render::Ctx::plain())
    }

    /// Each system's own command installs bubblewrap, never apt where
    /// there's none, and the check follows.
    #[test]
    fn a_missing_bubblewrap_is_installed_by_the_system_s_command() {
        let fedora = said(&super::missing(Some(&super::setup::Install {
            command: "sudo dnf install bubblewrap".into(),
            first: None,
        })));
        assert!(fedora.contains("sudo dnf install bubblewrap"), "{fedora}");
        assert!(!fedora.contains("apt"), "{fedora}");
        assert!(fedora.contains("lnk sandbox check --ready"), "{fedora}");
        let unknown = said(&super::missing(None));
        assert!(!unknown.contains("apt"), "{unknown}");
        assert!(unknown.contains("bubblewrap package"), "{unknown}");
    }

    /// Where bubblewrap is stopped, the Next changes what stops it, never
    /// only the check that just failed.
    #[test]
    fn a_blocked_bubblewrap_says_what_gets_past_it() {
        let kernel = said(&super::blocked(
            "no",
            &Stops::Kernel("sudo sysctl -w user.max_user_namespaces=15000"),
        ));
        assert!(
            kernel.contains("sudo sysctl -w user.max_user_namespaces=15000"),
            "{kernel}"
        );
        let container = said(&super::blocked("no", &Stops::Container));
        for option in [
            "seccomp=unconfined",
            "apparmor=unconfined",
            "systempaths=unconfined",
        ] {
            assert!(container.contains(option), "{container}");
        }
        let unknown = said(&super::blocked("odd", &Stops::Unknown));
        assert!(unknown.contains("lnk box create"), "{unknown}");
        assert!(unknown.contains("odd"), "{unknown}");
    }
}
