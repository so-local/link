//! A box's first boot: the cloud-config `lnk box create` writes, which an
//! adapter adds to. Its files and commands are list items two spaces in,
//! under `write_files:` and `runcmd:`, as the box module writes its own:
//! a line out of step makes the whole file one cloud-init can't read, and
//! it then sets up none of it. Whoever adds to it or takes from it does so
//! here.

/// The guest's deadline: a unit that powers the machine off, and its timer.
pub const DEADLINE_SERVICE: &str = "/etc/systemd/system/lnk-deadline.service";
pub const DEADLINE_TIMER: &str = "/etc/systemd/system/lnk-deadline.timer";

/// The deadline's end when its time is already past, read from its timer:
/// systemd never fires a calendar timer first started after its time, so
/// a box whose first boot outlasts its deadline would never end.
macro_rules! end_if_past {
    () => {
        "[ \"$(date +%s)\" -lt \"$(sed -n s/^OnCalendar=@//p \
         /etc/systemd/system/lnk-deadline.timer)\" ] || "
    };
}

/// What starts the deadline's timer, first in `runcmd:`, and ends the box
/// there and then when its time is already past.
const DEADLINE_COMMANDS: &str = concat!(
    "  - [systemctl, daemon-reload]\n",
    "  - [systemctl, enable, --now, lnk-deadline.timer]\n",
    "  - [sh, -c, '",
    end_if_past!(),
    "systemctl start lnk-deadline.service']\n"
);

/// A file under `write_files:`, root's, `0644`, holding `lines`.
pub fn file(path: &str, lines: &[&str]) -> String {
    let content: String = lines.iter().map(|l| format!("      {l}\n")).collect();
    format!(
        "  - path: {path}\n    owner: root:root\n    permissions: '0644'\n    content: |\n{content}"
    )
}

/// `init` with `files` at the end of its `write_files:`, and `commands`
/// at the end of its `runcmd:`, which is last.
pub fn with(init: &str, files: &str, commands: &str) -> String {
    let mut init = init.replacen("\nruncmd:\n", &format!("\n{files}runcmd:\n"), 1);
    init.push_str(commands);
    init
}

/// [`with`], its `commands` before every other: what must happen however
/// the rest of the first boot goes.
pub fn with_first(init: &str, files: &str, commands: &str) -> String {
    with(init, files, "").replacen("\nruncmd:\n", &format!("\nruncmd:\n{commands}"), 1)
}

/// The files and commands of a root-owned calendar timer that powers the
/// machine off at Unix time `until`: it survives a reboot and a missed
/// deadline.
pub fn deadline(until: u64) -> (String, String) {
    let files: String = deadline_units(until)
        .iter()
        .map(|(path, lines)| file(path, &lines.iter().map(String::as_str).collect::<Vec<_>>()))
        .collect();
    (files, DEADLINE_COMMANDS.to_string())
}

/// [`deadline`]'s timer as shell lines run on the box as its user, with
/// sudo: what puts it back on a running box whose first boot is over.
pub fn deadline_script(until: u64) -> String {
    // Any step's failure is the script's: its last line alone would say
    // that the timer is back when it isn't.
    let mut script = String::from("set -e\n");
    for (path, lines) in deadline_units(until) {
        let quoted: Vec<String> = lines.iter().map(|l| format!("'{l}'")).collect();
        script.push_str(&format!(
            "printf '%s\\n' {} | sudo -n tee {path} >/dev/null\n",
            quoted.join(" ")
        ));
    }
    script.push_str(&format!(
        "sudo -n chmod 0644 {DEADLINE_SERVICE} {DEADLINE_TIMER}\n\
         sudo -n systemctl daemon-reload\n\
         sudo -n systemctl enable --now lnk-deadline.timer\n\
         {}sudo -n systemctl start lnk-deadline.service\n",
        end_if_past!()
    ));
    script
}

/// The deadline's two units, each its path and lines, ending at Unix
/// time `until`.
fn deadline_units(until: u64) -> [(&'static str, Vec<String>); 2] {
    let lines = |lines: &[&str]| lines.iter().map(|l| l.to_string()).collect::<Vec<_>>();
    [
        (
            DEADLINE_SERVICE,
            lines(&[
                "[Unit]",
                "Description=End this box at its deadline",
                "[Service]",
                "Type=oneshot",
                "ExecStart=/sbin/poweroff",
            ]),
        ),
        (
            DEADLINE_TIMER,
            lines(&[
                "[Timer]",
                &format!("OnCalendar=@{until}"),
                "Persistent=true",
                "AccuracySec=1s",
                "[Install]",
                "WantedBy=timers.target",
            ]),
        ),
    ]
}

/// `init` without [`deadline`]'s files and commands, whatever its time:
/// for a cloud whose own deadline a guest poweroff would clear.
pub fn without_deadline(init: &str) -> String {
    let init = without_file(&without_file(init, DEADLINE_SERVICE), DEADLINE_TIMER);
    init.replace(DEADLINE_COMMANDS, "")
}

/// `init` without the file at `path`: its item's line, and the lines
/// further in that follow it.
fn without_file(init: &str, path: &str) -> String {
    let item = format!("  - path: {path}");
    let mut out = String::with_capacity(init.len());
    let mut inside = false;
    for line in init.split_inclusive('\n') {
        if line.trim_end() == item {
            inside = true;
        } else if inside && line.starts_with("    ") {
        } else {
            inside = false;
            out.push_str(line);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOOT: &str = "#cloud-config\nwrite_files:\n  - path: /etc/lnk/kind.toml\n    \
                        owner: root:root\n    permissions: '0644'\n    content: |\n      \
                        kind = \"box\"\nruncmd:\n  - [chmod, '0755', /etc/lnk]\n";

    #[test]
    fn a_deadline_is_two_spaces_in_and_comes_out_whole() {
        let (files, commands) = deadline(14500);
        let init = with_first(BOOT, &files, &commands);
        let items: Vec<_> = init
            .lines()
            .filter(|l| l.trim_start().starts_with("- "))
            .collect();
        assert_eq!(items.len(), 7, "{init}");
        assert!(items.iter().all(|l| l.starts_with("  - ")), "{init}");
        assert!(init.contains("      OnCalendar=@14500\n"));
        assert!(init.find(DEADLINE_TIMER).unwrap() < init.find("runcmd:").unwrap());
        // First of the commands: one after it that hangs still has an end.
        assert!(init.find("lnk-deadline.timer]").unwrap() < init.find("chmod").unwrap());
        assert_eq!(without_deadline(&init), BOOT);
    }

    #[test]
    fn a_deadline_put_back_is_the_first_boots_timer() {
        let script = deadline_script(14500);
        assert!(
            script.contains("'OnCalendar=@14500'")
                && script.contains(&format!("sudo -n tee {DEADLINE_TIMER} >"))
                && script.contains(&format!("sudo -n tee {DEADLINE_SERVICE} >"))
                && script.contains("sudo -n systemctl enable --now lnk-deadline.timer\n"),
            "{script}"
        );
        // The first boot's lines, the same ones.
        let (files, _) = deadline(14500);
        for (_, lines) in deadline_units(14500) {
            for line in lines {
                assert!(files.contains(&format!("      {line}\n")), "{files}");
                assert!(script.contains(&format!("'{line}'")), "{script}");
            }
        }
    }

    /// systemd never fires a timer whose time was already past when it
    /// first started, as after a slow first boot: the box is ended then.
    #[test]
    fn a_deadline_past_by_the_end_of_the_first_boot_ends_the_box() {
        let dir = link_test_kit::TempDir::new("past-deadline");
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let log = dir.join("systemctl.log");
        for program in ["systemctl", "sudo"] {
            let body = match program {
                "sudo" => "shift; exec \"$@\"".to_string(),
                _ => format!("echo \"$*\" >> {}", log.display()),
            };
            link_test_kit::write_program(&bin.join(program), format!("#!/bin/sh\n{body}\n"))
                .unwrap();
        }
        let ended = |until: u64| {
            std::fs::write(&log, "").unwrap();
            let timer = dir.join("lnk-deadline.timer");
            let service = dir.join("lnk-deadline.service");
            let script = deadline_script(until)
                .replace(DEADLINE_TIMER, &timer.display().to_string())
                .replace(DEADLINE_SERVICE, &service.display().to_string());
            let output = link_test_kit::env::command("/bin/sh", &dir)
                .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
                .arg("-c")
                .arg(script)
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            std::fs::read_to_string(&log)
                .unwrap()
                .contains("start lnk-deadline.service")
        };
        assert!(ended(100));
        assert!(!ended(4_000_000_000));
        // The first boot makes the same check.
        assert!(deadline(100).1.contains(end_if_past!()));
    }

    /// A step that fails is said, though the last one passes: a box must
    /// not be taken as having its deadline back. Run as it is on a box, on
    /// `sh -s`'s input.
    #[test]
    fn a_deadline_that_cant_be_put_back_fails() {
        use std::io::Write;
        let dir = link_test_kit::TempDir::new("deadline-fails");
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        for (program, body) in [
            ("systemctl", "[ \"$1\" != enable ]"),
            ("sudo", "shift; exec \"$@\""),
        ] {
            link_test_kit::write_program(&bin.join(program), format!("#!/bin/sh\n{body}\n"))
                .unwrap();
        }
        let script = deadline_script(4_000_000_000)
            .replace(
                DEADLINE_TIMER,
                &dir.join("lnk-deadline.timer").display().to_string(),
            )
            .replace(
                DEADLINE_SERVICE,
                &dir.join("lnk-deadline.service").display().to_string(),
            );
        let mut child = link_test_kit::env::command("/bin/sh", &dir)
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .arg("-s")
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        input.write_all(script.as_bytes()).unwrap();
        drop(input);
        assert!(!child.wait().unwrap().success());
    }

    #[test]
    fn a_file_is_added_beside_the_first_boots_own() {
        let init = with(BOOT, &file("/etc/lnk/end.json", &["{}"]), "");
        assert!(
            init.contains("      kind = \"box\"\n  - path: /etc/lnk/end.json\n"),
            "{init}"
        );
        assert!(
            init.ends_with("      {}\nruncmd:\n  - [chmod, '0755', /etc/lnk]\n"),
            "{init}"
        );
    }
}
