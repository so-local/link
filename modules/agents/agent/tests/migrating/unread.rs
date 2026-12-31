//! An install holding a file Link can't read still comes in: the file as
//! it is, named in the plan.
use crate::schedules::{World, begun_from, can_run, imported_with, ok};
use std::path::PathBuf;

/// Where Link keeps agent `name`'s copy of its harness `harness`'s `path`.
fn copy(world: &World, name: &str, harness: &str, path: &str) -> PathBuf {
    world
        .home
        .join(link_files::layout::Hidden::AgentData.relative_to_home())
        .join(format!("{name}/harnesses/{harness}/{path}"))
}

/// The plan in `said`: all before its first step starts (`[1/3] `).
fn plan(said: &str) -> &str {
    said.split("\n[").next().unwrap()
}

/// A file that starts as a SQLite database does and isn't one comes byte
/// for byte, its log beside it, and the install's other databases come as
/// SQLite copies them.
#[test]
fn a_database_sqlite_cant_read_comes_as_it_is() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let native = world.home.join(".openclaw");
    let mut broken = b"SQLite format 3\0".to_vec();
    broken.extend(std::iter::repeat_n(b'x', 5000));
    std::fs::write(native.join("notes.db"), &broken).unwrap();
    std::fs::write(native.join("notes.db-wal"), "its log").unwrap();
    let whole = rusqlite::Connection::open(native.join("whole.db")).unwrap();
    whole
        .execute_batch("CREATE TABLE t (v TEXT); INSERT INTO t VALUES ('kept');")
        .unwrap();
    drop(whole);
    let said = imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    assert!(plan(&said).contains("notes.db"), "{said}");
    assert!(!plan(&said).contains("whole.db"), "{said}");
    let at = |name: &str| copy(&world, "openclaw", "openclaw", &format!(".openclaw/{name}"));
    assert!(std::fs::read(at("notes.db")).unwrap() == broken);
    assert_eq!(
        std::fs::read_to_string(at("notes.db-wal")).unwrap(),
        "its log"
    );
    let kept: String = rusqlite::Connection::open(at("whole.db"))
        .unwrap()
        .query_row("SELECT v FROM t", [], |r| r.get(0))
        .unwrap();
    assert_eq!(kept, "kept");
    // Then the original goes as any other does.
    ok(world.run(&["migrate", "--clean", "--yes"]));
}

/// Settings of a harness's own that Link can't read come as they are, the
/// jobs beside them too.
#[test]
fn settings_that_cant_be_read_come_as_they_are() {
    if !can_run() {
        return;
    }
    let broken = "model: [unclosed\n";
    for (harness, file) in [
        ("hermes", ".hermes/config.yaml"),
        ("deepseek", ".dsh/profiles/web/cordis.patch.yml"),
    ] {
        let world = World::new();
        let at = world.home.join(file);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(&at, broken).unwrap();
        if harness == "hermes" {
            let jobs = serde_json::json!({"jobs": [{"id": "am", "name": "am", "enabled": true,
                "prompt": "Say good morning", "deliver": "local",
                "schedule": {"kind": "cron", "expr": "0 9 * * *"}}]});
            std::fs::create_dir_all(world.home.join(".hermes/cron")).unwrap();
            std::fs::write(world.home.join(".hermes/cron/jobs.json"), jobs.to_string()).unwrap();
        }
        begun_from(&world, harness);
        let said = ok(world.run(&["migrate", "--from", harness, "--yes"]));
        assert!(plan(&said).contains(file), "{said}");
        let kept = std::fs::read_to_string(copy(&world, harness, harness, file)).unwrap();
        assert_eq!(kept, broken);
        ok(world.run(&["migrate", "--clean", "--yes"]));
    }
}

/// Settings of a harness's own that it can't read, in an agent's home here,
/// don't stop its move out, done with the harness's real `configure`: they
/// are set aside whole and go along, and the agent runs without them there.
#[test]
fn settings_that_cant_be_read_never_stop_a_move_out() {
    if !can_run() {
        return;
    }
    let broken = "[unclosed: {\n";
    for (harness, file) in [
        ("hermes", ".hermes/config.yaml"),
        ("deepseek", ".dsh/cordis.patch.yml"),
        ("deepseek", ".dsh/profiles/acp/cordis.patch.yml"),
        ("openclaw", ".openclaw/openclaw.json"),
    ] {
        let (_world, landed, said) = moved_out(harness, file, broken);
        let mut aside = landed.into_os_string();
        aside.push(".unread");
        let kept = std::fs::read_to_string(aside);
        assert!(
            matches!(&kept, Ok(kept) if kept == broken),
            "{file}: {kept:?}: {said}"
        );
        assert!(said.contains(&format!("Set {file} in the agent's home aside")));
    }
}

/// An `openclaw.json` with comments, which OpenClaw reads, comes in, starts
/// and goes out by the real `configure`, its settings in force all the way
/// and nothing set aside.
#[test]
fn settings_with_comments_stay_in_force_all_the_way() {
    if !can_run() {
        return;
    }
    let text = "{\n  // Mine.\n  tools: {deny: ['exec',]},\n}\n";
    let denied = |path: &std::path::Path| {
        let config: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        config["tools"]["deny"][0] == "exec"
    };
    let world = World::new();
    configures(&world, "openclaw");
    let original = world.home.join(".openclaw");
    std::fs::write(original.join("openclaw.json"), text).unwrap();
    std::fs::write(original.join(".env"), "ANTHROPIC_API_KEY=sk-ant-test-out\n").unwrap();
    begun_from(&world, "openclaw");
    ok(world.run(&["migrate", "--from", "openclaw", "--yes"]));
    let held = copy(&world, "openclaw", "openclaw", ".openclaw/openclaw.json");
    assert_eq!(std::fs::read_to_string(&held).unwrap(), text);
    ok(world.run(&["start", "--agent", "openclaw", "--foreground"]));
    assert!(denied(&held));
    // Edited by hand again since, as its owner may.
    std::fs::write(&held, text).unwrap();
    let said = ok(world.run(&[
        "migrate", "--from", "link", "--to", "openclaw", "--agent", "openclaw", "--yes",
    ]));
    assert!(denied(&world.home.join(".openclaw-openclaw/openclaw.json")));
    assert!(!said.contains(".unread"), "{said}");
    let kept = std::fs::read_to_string(original.join("openclaw.json")).unwrap();
    assert_eq!(kept, text);
}

/// An agent of `harness` brought in, whose home here then holds `text` at
/// `file`, and moved out as `harness`'s own: where that file goes, and what
/// the move said.
fn moved_out(harness: &str, file: &str, text: &str) -> (World, PathBuf, String) {
    let world = World::new();
    configures(&world, harness);
    let (own, name) = file.split_once('/').unwrap();
    let original = world.home.join(own);
    std::fs::create_dir_all(&original).unwrap();
    std::fs::write(original.join(".env"), "ANTHROPIC_API_KEY=sk-ant-test-out\n").unwrap();
    begun_from(&world, harness);
    ok(world.run(&["migrate", "--from", harness, "--yes"]));
    // DeepSeek's goes out only where none is there, the others' beside it.
    if harness == "deepseek" {
        ok(world.run(&["migrate", "--clean", "--yes"]));
    }
    let at = copy(&world, harness, harness, file);
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(&at, text).unwrap();
    let said = ok(world.run(&[
        "migrate", "--from", "link", "--to", harness, "--agent", harness, "--yes",
    ]));
    let there = match harness {
        "hermes" => ".hermes/profiles/hermes-link",
        "openclaw" => ".openclaw-openclaw",
        _ => own,
    };
    let landed = world.home.join(there).join(name);
    (world, landed, said)
}

/// Has `harness`'s own `configure` and `native --check` answer in `world`,
/// where a program that does nothing stands for OpenClaw's.
fn configures(world: &World, harness: &str) {
    let path = world.bin.join(format!("lnk-{harness}"));
    let mut script = std::fs::read_to_string(&path).unwrap();
    let (_, real) = script.rsplit_once("  *) exec ").unwrap();
    let real = format!("exec {} \"$@\"\n", real.split(" \"$@\"").next().unwrap());
    let mut put = |before: &str, more: &str| {
        assert_eq!(script.matches(before).count(), 1, "{before}");
        script = script.replace(before, &format!("{before}{more}"));
    };
    put("  configure)\n", &real);
    if harness == "hermes" {
        put("      *\" --check \"*)\n", &real);
    }
    if harness == "openclaw" {
        put(
            "    root=\"${LNK_EXEC_DIR:?}\"\n",
            "    mkdir -p \"$root/bin\"; printf '#!/bin/sh\\nexit 0\\n' > \"$root/bin/openclaw\"; \
             chmod +x \"$root/bin/openclaw\"\n",
        );
    }
    link_test_kit::write_program(&path, script).unwrap();
}
