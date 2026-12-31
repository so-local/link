//! A startup failure keeps the browser's diagnostic and an owner action:
//! the line naming its cause, then its final lines. And which Chromium
//! starts, and what its way out paused says.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use link_browser_tool_contract::written::Written;
use link_browser_tool_contract::{constants, find};

use crate::{chromium_program, settings};

pub(super) fn failure(err: &anyhow::Error, stderr: &str) -> String {
    let settings = crate::settings::get();
    // A program the browser's own sandbox refused: its fix names a spec's
    // `[commands] allow`, which never reaches the browser's sandbox, so
    // it's dropped, and the next step names the browser's program.
    let mut refused = false;
    let lines: Vec<_> = stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| match line.starts_with(&settings.refused) {
            true => {
                refused = true;
                // The fix after the program's path, whatever it says.
                let path = line.len().min(settings.refused.len());
                match line[path..].find(": ") {
                    Some(at) => &line[..path + at],
                    None => line,
                }
            }
            false => line,
        })
        .collect();
    let tail = lines.len().saturating_sub(5);
    let mut said: Vec<&str> = Vec::new();
    if let Some(cause) = lines[..tail].iter().find(|line| {
        settings
            .causes
            .iter()
            .any(|cause| line.contains(cause.as_str()))
    }) {
        said.extend([*cause, "…"]);
    }
    said.extend(&lines[tail..]);
    let details = match said.is_empty() {
        true => String::new(),
        false => format!(": {}", said.join(" / ")),
    };
    if refused {
        return format!(
            "The browser didn't start ({err:#}){details}. No page was opened. The browser's own sandbox refused a program its Chromium started, which an agent's [commands] allow never reaches: Chromium's program is a launcher script, or starts another program. Next: name the Chromium engine itself as [tool.browser] program in the agent's spec, then run lnk agent restart."
        );
    }
    format!(
        "The browser didn't start ({err:#}){details}. No page was opened. Next: run lnk agent restart to reload its browser tool, then try again. If startup still fails, run lnk agent log show for the tool's failure; on macOS also include the crash report's Termination Reason."
    )
}

/// The browser that last ran: its sandbox, and those paused before it started.
#[derive(Clone, Debug, Default)]
pub(super) struct Last {
    pub(super) sandbox: String,
    pub(super) before: Vec<String>,
}

impl Last {
    /// The sandbox whose way out is paused, and why, while it is: its own, or
    /// the one `lnk sandbox run` started, which adds a word of its own to it.
    /// A run killed outright leaves its pause, and another may have its
    /// process number, so none that was there before is this one's.
    pub(super) fn paused(&self) -> Option<(String, String)> {
        let dir = link_sandbox_client::wire_dir().ok()?;
        let wires = link_sandbox_client::Wires::read(&dir).ok()?;
        wires
            .paused
            .into_iter()
            .find(|p| {
                let own = p.sandbox.strip_prefix(&self.sandbox);
                let started = || !self.before.contains(&p.sandbox);
                own.is_some_and(|own| own.is_empty() || own.starts_with('-') && started())
            })
            .map(|p| (p.sandbox, p.why))
    }
}

/// The sandboxes whose way out is paused now.
pub(super) fn pauses() -> Vec<String> {
    let wires =
        link_sandbox_client::wire_dir().and_then(|dir| Ok(link_sandbox_client::Wires::read(&dir)?));
    match wires {
        Ok(wires) => wires.paused.into_iter().map(|p| p.sandbox).collect(),
        Err(err) => {
            link_format::aside_failed("read which sandboxes are paused", &err);
            Vec::new()
        }
    }
}

/// The browser's way out paused, said with how it opens again.
pub(super) fn paused_note(sandbox: &str, why: &str) -> String {
    format!(
        "the browser's way out is paused ({why}), so no page opens: its sandbox's proxy \
         pauses it when a page reaches for what no normal page does. Your owner \
         can see why with lnk sandbox list --paused and open it again with lnk sandbox start {sandbox}"
    )
}

/// Refuses Chromium `program`, its DevTools' `product`
/// (`HeadlessChrome/131.0.6778.33`), below the oldest major version
/// supported.
pub(super) fn supported(product: &str, program: &Path) -> Result<()> {
    let least = settings::get().minimum_major;
    let major = product
        .rsplit_once('/')
        .and_then(|(_, version)| version.split('.').next())
        .and_then(|major| major.parse::<u32>().ok());
    match major {
        Some(major) if major >= least => Ok(()),
        _ => bail!(
            "{} is {product:?}, and the browser starts Chromium {least} or newer: it runs \
             behind one wall, Link's sandbox or Chromium's own, so an older one's known holes \
             would be open. Update it, or name a newer one ([tool.browser] program in the \
             agent's spec)",
            program.display()
        ),
    }
}

/// Whether `folder` is among the system's programs the sandbox reads.
pub(super) fn system(folder: &Path) -> bool {
    constants::SYSTEM_ROOTS
        .iter()
        .any(|root| folder.starts_with(root))
}

/// The browser's program: the one given (`--chromium`, an agent's
/// `[tool.browser] program`), else the one found here, a distribution
/// launcher resolved to its engine either way, and what the search passed
/// over. Neither is taken from a folder of `agent_write`, which the agent
/// writes.
pub(super) fn chosen(
    given: Option<PathBuf>,
    agent_write: &[PathBuf],
) -> Result<(PathBuf, Vec<PathBuf>)> {
    let written = Written::new(agent_write)?;
    let Some(given) = given else {
        let found = find::find_launch(&written)?;
        return Ok((found.engine, found.passed));
    };
    let program = chromium_program(given.clone());
    for program in [&given, &program] {
        link_browser_tool_contract::program::unwritten(program, "the browser's program", &written)?;
    }
    Ok((program, Vec::new()))
}

#[cfg(test)]
mod tests {
    use super::failure;

    /// A crash as Chromium reports it: the cause, then a stack and
    /// registers that fill the last five lines.
    #[test]
    fn a_crash_keeps_its_cause_before_its_registers() {
        let stderr = "[1:1:FATAL:zygote_host_impl_linux.cc(127)] No usable sandbox!\n\
                      Received signal 6\n#0 0x55 base::debug::StackTrace\n#1 0x56 abort\n\n\
                      di: 0000000000000007  si: 0000000000000007\n\
                      dx: 0000000000000006  ax: 0000000000000000\n\
                      ip: 00007fde3869ec0c efl: 0000000000000246\n\
                      trp: 0000000000000000 msk: 0000000000000000\n[end of stack trace]\n";
        let said = failure(&anyhow::anyhow!("it closed its pipe"), stderr);
        assert!(
            said.contains(
                ": [1:1:FATAL:zygote_host_impl_linux.cc(127)] No usable sandbox! / … / di:"
            ),
            "{said}"
        );
        assert!(said.contains("[end of stack trace]. No page"), "{said}");
    }

    /// A refusal by the browser's own sandbox loses the fix naming a
    /// spec's `[commands] allow`, which never reaches it, and names the
    /// browser's program setting instead.
    #[test]
    fn a_refusal_by_the_browsers_sandbox_names_its_program_setting() {
        let said = failure(
            &anyhow::anyhow!("it closed its pipe"),
            "lnk sandbox: refused /usr/bin/id: grant its toolchain, shell (--commands.toolchains \
             shell), or add it to [commands] allow\n\
             lnk sandbox: refused /opt/pw-browsers/chromium: add it to [commands] allow\n",
        );
        assert!(
            said.contains(
                "lnk sandbox: refused /usr/bin/id / lnk sandbox: refused /opt/pw-browsers/chromium."
            ),
            "{said}"
        );
        assert!(!said.contains("add it to [commands] allow"), "{said}");
        assert!(!said.contains("--commands.toolchains"), "{said}");
        assert!(said.contains("as [tool.browser] program"), "{said}");
    }

    /// A short failure is said whole, its cause already among its last lines.
    #[test]
    fn a_short_failure_is_said_whole() {
        let said = failure(
            &anyhow::anyhow!("it closed its pipe"),
            "ERROR: cannot open display\n",
        );
        assert!(
            said.contains("(it closed its pipe): ERROR: cannot open display. No page"),
            "{said}"
        );
    }
}
