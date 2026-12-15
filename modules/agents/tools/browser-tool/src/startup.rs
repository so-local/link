//! A startup failure keeps the browser's diagnostic and an owner action:
//! the line naming its cause, then its final lines.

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
