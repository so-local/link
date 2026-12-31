//! What a start of an agent already set up does again: only what isn't as
//! it should be already.

use super::*;

impl World {
    /// The `lnk sandbox tool` commands `run` starts, each by its first two
    /// words: `add namespace-task-<key>`.
    fn tool_commands(&mut self, run: impl FnOnce(&World)) -> Vec<String> {
        let (log, counting) = (self.bin.join("asked"), self.bin.join("counting-lnk"));
        let script = format!(
            "#!/bin/sh\n[ \"$1 $2\" = 'sandbox tool' ] && echo \"$3 $4\" >> '{}'\nexec '{}' \"$@\"\n",
            log.display(),
            self.core.display()
        );
        link_test_kit::write_program(&counting, &script).unwrap();
        let core = std::mem::replace(&mut self.core, counting);
        run(self);
        self.core = core;
        let said = std::fs::read_to_string(&log).unwrap_or_default();
        std::fs::remove_file(&log).unwrap();
        said.lines().map(str::to_string).collect()
    }
}

/// A start of an agent whose tools are defined already lists them once
/// and defines its context provider alone, which takes its environment
/// from each start. One changed by hand is defined again.
#[test]
fn a_start_registers_only_what_changed() {
    let mut world = World::new("registers");
    let start = |world: &World| {
        ok(&world.start("main", &["start"]));
    };
    ok(&world.start("main", &["create", "main", "--harness", "fake"]));
    let again = world.tool_commands(start);
    let count = |said: &[String], what: &str| said.iter().filter(|s| s.starts_with(what)).count();
    assert_eq!(count(&again, "list"), 1, "{again:?}");
    assert_eq!(count(&again, "remove"), 0, "{again:?}");
    assert_eq!(count(&again, "add"), 1, "{again:?}");
    assert_eq!(count(&again, "add context-"), 1, "{again:?}");

    let tools = link_files::layout::Hidden::Sandboxes
        .at(&world.home.join(".lnk"))
        .join("tools");
    let tool = std::fs::read_dir(&tools)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.to_string_lossy().contains("namespace-tool-"))
        .unwrap();
    let defined = read(&tool);
    for (from, to) in [
        ("\"mcp-namespace\"", "\"mcp-other\""),
        ("\"env\":{", "\"env\":{\"LNK_ADDED\":\"1\","),
    ] {
        assert!(defined.contains(from), "{defined}");
        std::fs::write(&tool, defined.replacen(from, to, 1)).unwrap();
        let repaired = world.tool_commands(start);
        assert_eq!(count(&repaired, "add namespace-tool-"), 1, "{repaired:?}");
        assert_eq!(count(&repaired, "add"), 2, "{repaired:?}");
        assert_eq!(count(&repaired, "list"), 1, "{repaired:?}");
        assert_eq!(read(&tool), defined);
    }
}

/// A harness that says its program is all of it is never asked to install,
/// which takes a sandbox of its own; one that doesn't say is, each start.
#[test]
fn a_harness_with_nothing_to_install_is_never_asked_to() {
    for (says, asked) in [(r#","installed":true"#, false), ("", true)] {
        let world = World::new("whole");
        link_test_kit::write_program(
            &world.bin.join("lnk-fake"),
            ADAPTER.replacen(
                "case \"$1\" in\n",
                &format!(
                    "case \"$1\" in\n  contract) printf '{{\"version\":2{says}}}' ;;\n  install) echo asked >&2 ;;\n"
                ),
                1,
            ),
        )
        .unwrap();
        let said = ok(&world.start("main", &["create", "main", "--harness", "fake"]));
        assert_eq!(said.contains("asked"), asked, "{said}");
    }
}

/// The kill switch learns of an agent while its harness's sandbox is being
/// made, not before or after: here it waits until the wrap has begun.
#[test]
fn the_kill_switch_is_told_beside_the_harnesss_wrap() {
    let mut world = World::new("beside");
    ok(&world.start("main", &["create", "main", "--harness", "fake"]));
    let [waits, log, seen] = ["waits", "wrapping", "seen"].map(|name| world.bin.join(name));
    let beside = world.bin.join("beside-lnk");
    let script = format!(
        r#"#!/bin/sh
case "$1 $2" in
  "sandbox on-stop")
    : > '{waits}'; n=0
    while [ ! -e '{log}' ] && [ $n -lt 100 ]; do n=$((n + 1)); sleep 0.1; done
    [ ! -e '{log}' ] || : > '{seen}' ;;
  "sandbox wrap") [ ! -e '{waits}' ] || : > '{log}' ;;
esac
exec '{core}' "$@"
"#,
        waits = waits.display(),
        log = log.display(),
        seen = seen.display(),
        core = world.core.display()
    );
    link_test_kit::write_program(&beside, &script).unwrap();
    world.core = beside;
    ok(&world.start("main", &["start"]));
    assert!(seen.exists(), "the wrap waited for the kill switch");
}
