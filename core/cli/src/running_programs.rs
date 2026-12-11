//! What still runs a module's program as `lnk module remove` removes
//! it, such as the browser tool's server an agent's sandbox started.

/// How long a removal waits for what still runs a module's program to
/// end once told to, before it ends it outright.
const RUNNING_END: std::time::Duration = std::time::Duration::from_secs(5);

/// Ends every process of this user still running `program`, as a
/// sandbox's tool server runs a tool's: told to stop (SIGTERM), then,
/// past [`RUNNING_END`], ended outright. Read from `/proc`, so on Linux
/// alone. A link to a program elsewhere ends nothing: removing it leaves
/// that program, and whatever runs it, as it is.
#[expect(
    clippy::disallowed_methods,
    reason = "polls processes other programs run until they end"
)]
pub(crate) fn end(program: &std::path::Path) {
    if !cfg!(target_os = "linux") {
        return;
    }
    use std::os::unix::fs::MetadataExt;
    if std::fs::symlink_metadata(program).is_ok_and(|m| m.file_type().is_symlink()) {
        return;
    }
    let Ok(program) = program.canonicalize() else {
        return;
    };
    let Ok(me) = std::fs::metadata("/proc/self").map(|m| m.uid()) else {
        return;
    };
    let running = || -> Vec<String> {
        let Ok(entries) = std::fs::read_dir("/proc") else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .bytes()
                    .all(|b| b.is_ascii_digit())
            })
            .filter(|entry| entry.metadata().is_ok_and(|m| m.uid() == me))
            .filter(|entry| {
                std::fs::read_link(entry.path().join("exe")).is_ok_and(|exe| exe == program)
            })
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect()
    };
    let signal = |signal: &str, pids: &[String]| {
        if !pids.is_empty() {
            let _ = link_secretive::process::command("kill")
                .arg(signal)
                .args(pids)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
    };
    signal("-TERM", &running());
    let deadline = std::time::Instant::now() + RUNNING_END;
    while !running().is_empty() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    signal("-KILL", &running());
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::path::Path;

    /// A module removed while something still runs its program, as an
    /// agent's sandbox runs `lnk-browser-tool serve`, ends what runs it:
    /// nothing runs a program `lnk module list` no longer has.
    #[test]
    fn removing_a_module_ends_what_still_runs_it() {
        let home = link_test_kit::TempDir::new("module-remove-running");
        let own = home.join("own");
        std::fs::create_dir_all(&own).unwrap();
        let lnk = own.join("lnk");
        link_test_kit::copy_program(&link_test_kit::programs().join("lnk"), &lnk).unwrap();
        // A module's program running, a real one so its process runs it.
        let program = own.join("lnk-lasting");
        link_test_kit::copy_program(Path::new("/bin/sleep"), &program).unwrap();
        let mut running = link_test_kit::env::command(&program, &home);
        running.arg("300");
        let running = link_test_kit::ChildGroup::spawn(&mut running).unwrap();
        let output = link_test_kit::env::command(&lnk, &home)
            .args(["module", "remove", "lasting"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(!program.exists());
        assert!(
            running.try_status().unwrap().is_some(),
            "its program ran on once removed"
        );
    }
}
