//! The AppArmor profile that lets bubblewrap work where Ubuntu's rule
//! stops it: its text, and putting it in place with sudo.

use anyhow::Context;

pub use link_files::bubblewrap::APPARMOR_PROFILE;

/// The AppArmor profile that lets bubblewrap at `bwrap` make user
/// namespaces, and nothing else: it stays unconfined otherwise, as
/// without the rule.
pub fn apparmor_profile(bwrap: &str) -> String {
    format!(
        "# Written by lnk: lets bubblewrap make the sandbox Link runs your agent in.\n\
         abi <abi/4.0>,\n\
         include <tunables/global>\n\
         \n\
         profile lnk-bwrap {bwrap} flags=(unconfined) {{\n\
         \x20 userns,\n\
         \x20 include if exists <local/lnk-bwrap>\n\
         }}\n"
    )
}

/// The commands that install [`apparmor_profile`], for the user to run
/// or for [`allow_bwrap`] to run with sudo.
pub fn apparmor_commands(bwrap: &str) -> String {
    format!(
        "printf '%s' '{}' | sudo tee {APPARMOR_PROFILE} >/dev/null\n\
         sudo apparmor_parser -r {APPARMOR_PROFILE}",
        apparmor_profile(bwrap).replace('\'', "'\\''")
    )
}

/// Installs [`apparmor_profile`] with sudo (which asks for the password).
pub fn allow_bwrap(bwrap: &str) -> anyhow::Result<()> {
    allow_bwrap_with(bwrap, &[])
}

/// [`allow_bwrap`] where sudo needs no password (`sudo -n`, a box's).
pub fn allow_bwrap_unasked(bwrap: &str) -> anyhow::Result<()> {
    allow_bwrap_with(bwrap, &["-n"])
}

fn allow_bwrap_with(bwrap: &str, sudo: &[&str]) -> anyhow::Result<()> {
    use std::io::Write;
    let mut tee = link_secretive::process::command("sudo")
        .args(sudo)
        .args(["tee", APPARMOR_PROFILE])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()
        .context("running sudo")?;
    tee.stdin
        .take()
        .context("no input to sudo tee")?
        .write_all(apparmor_profile(bwrap).as_bytes())?;
    anyhow::ensure!(tee.wait()?.success(), "writing {APPARMOR_PROFILE} failed");
    let status = link_secretive::process::command("sudo")
        .args(sudo)
        .args(["apparmor_parser", "-r", APPARMOR_PROFILE])
        .status()
        .context("running sudo apparmor_parser")?;
    anyhow::ensure!(status.success(), "loading {APPARMOR_PROFILE} failed");
    Ok(())
}
