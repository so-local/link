//! The pinned OpenClaw honors the variable that ends its own resuming of a
//! turn a restart cut off, asked of its own functions, where Link's
//! install of it is on `PATH`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use link_test_kit::{Deadline, TempDir, gate};

const SCOPE: &str = "OPENCLAW_GATEWAY_RESTART_RESUME_SCOPE";

/// Node and OpenClaw's `dist`, from the launcher Link's install writes.
fn install() -> Option<(PathBuf, PathBuf)> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).find_map(|dir| {
        let launcher = std::fs::read_to_string(dir.join("openclaw")).ok()?;
        let run = launcher
            .lines()
            .find_map(|line| line.strip_prefix("exec "))?;
        let mut words = run.split_whitespace();
        let (node, entry) = (words.next()?, Path::new(words.next()?));
        Some((node.into(), entry.parent()?.into()))
    })
}

#[test]
fn a_turn_cut_off_never_resumes_under_another_scope() {
    let Some((node, dist)) = install() else {
        gate::lacks("OpenClaw", "Link's install of it isn't on PATH", None);
        return;
    };
    let holds = |path: &PathBuf| {
        path.extension().is_some_and(|ext| ext == "mjs")
            && std::fs::read_to_string(path).is_ok_and(|text| text.contains(SCOPE))
    };
    let module = std::fs::read_dir(&dist)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(holds)
        .expect("OpenClaw no longer reads the variable that ends its resuming");
    let home = TempDir::new("openclaw-resume-scope");
    let script = home.join("resume_scope.mjs");
    std::fs::write(&script, include_str!("resume_scope.mjs")).unwrap();
    let mut command = link_test_kit::env::command(node, &home);
    command.arg(&script).arg(&module);
    let out = Deadline::new("OpenClaw's functions", Duration::from_secs(60)).output(&mut command);
    let said = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        said.trim(),
        r#"{"same":true,"another":false}"#,
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
