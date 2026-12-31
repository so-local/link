//! A person's first day, through `lnk` and every program it starts, under
//! the umask their shell has: Ubuntu's and Debian's 0002 lets a group
//! write, and a private 077. Nothing Link keeps may end up writable by
//! others, or Link's own trust check refuses it at the next start.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Output;

use crate::common;
use link_test_kit::{TempDir, env};

const PROGRAMS: [&str; 9] = [
    "lnk",
    "lnk-agent",
    "lnk-harness",
    "lnk-manual",
    "lnk-mcp",
    "lnk-measure",
    "lnk-model",
    "lnk-sandbox",
    "lnk-telegram",
];

struct Day {
    root: TempDir,
    home: PathBuf,
    umask: &'static str,
}

impl Day {
    /// `lnk words`, from a shell whose umask is the person's.
    fn run(&self, words: &str) -> Output {
        let script = format!("umask {} && exec \"$0\" \"$@\"", self.umask);
        env::command("/bin/sh", &self.home)
            .args(["-c", &script])
            .arg(self.root.join("bin/lnk"))
            .args(words.split(' '))
            .current_dir(&self.home)
            .output()
            .unwrap()
    }

    fn ok(&self, words: &str) -> String {
        let output = self.run(words);
        let said = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.status.success(),
            "umask {}: lnk {words}: {said}",
            self.umask
        );
        said
    }

    fn chat(&self) {
        let said = self.ok("agent chat send -m hi --agent link-up");
        assert!(said.contains("hello there"), "{said}");
    }
}

impl Drop for Day {
    fn drop(&mut self) {
        // Its agents run apart from this test, so a failure stops them.
        for agent in ["link-up", "other"] {
            let stopped = self.run(&format!("agent stop --agent {agent}"));
            if std::thread::panicking() {
                eprintln!("{}", String::from_utf8_lossy(&stopped.stderr));
            }
        }
    }
}

/// What under `folder` a group or anyone may write, links aside.
fn loose(folder: &Path, found: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries {
        let path = entry.unwrap().path();
        let meta = std::fs::symlink_metadata(&path).unwrap();
        let kind = meta.file_type();
        if !(kind.is_dir() || kind.is_file()) {
            continue;
        }
        let mode = meta.permissions().mode() & 0o7777;
        if mode & 0o022 != 0 {
            found.push(format!("{mode:o} {}", path.display()));
        }
        if kind.is_dir() {
            loose(&path, found);
        }
    }
}

fn nothing_loose(day: &Day) {
    let mut found = Vec::new();
    for folder in [".lnk", "Link"] {
        loose(&day.home.join(folder), &mut found);
    }
    assert!(found.is_empty(), "umask {}: {found:#?}", day.umask);
}

fn first_day(umask: &'static str) {
    let programs = link_test_kit::programs();
    let needed: Vec<PathBuf> = PROGRAMS.iter().map(|name| programs.join(name)).collect();
    let needed: Vec<&Path> = needed.iter().map(PathBuf::as_path).collect();
    if !common::sandboxed(&needed) {
        return;
    }
    let root = TempDir::new("first-day");
    let (bin, home) = (root.join("bin"), root.join("home"));
    for folder in [&bin, &home] {
        std::fs::create_dir(folder).unwrap();
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    for name in PROGRAMS {
        link_test_kit::link_program(&programs.join(name), &bin.join(name)).unwrap();
    }
    let say = serde_json::json!({"say": "hello there"});
    let model = common::model(
        serde_json::from_value(serde_json::json!({"answers": vec![say; 20]})).unwrap(),
    );
    let day = Day { root, home, umask };

    day.ok(&format!(
        "model runtime add http://127.0.0.1:{} --name standin",
        model.port()
    ));
    day.ok("agent create link-up --harness link --model.default local/stand-in --yes");
    day.ok("agent start --agent link-up --yes");
    day.chat();
    // A connection that fails says nothing of boxes, which nobody asked for.
    let refused = day.run("agent connect telegram --agent link-up");
    let said = String::from_utf8_lossy(&refused.stderr);
    assert!(!refused.status.success(), "{said}");
    assert!(!said.contains("box"), "{said}");
    day.ok("agent stop --agent link-up");
    day.ok("agent start --agent link-up --yes");
    day.chat();
    day.ok("agent restart --agent link-up");
    day.chat();
    day.ok("agent create other --harness link --model.default local/stand-in --yes");
    nothing_loose(&day);

    // A home an earlier release left open to the person's own group heals.
    let measures = day
        .home
        .join(".lnk/data/agents/link-up/harnesses/link/.lnk/data/measures");
    day.ok("agent stop --agent link-up");
    std::fs::create_dir_all(&measures).unwrap();
    std::fs::set_permissions(&measures, std::fs::Permissions::from_mode(0o775)).unwrap();
    day.ok("agent start --agent link-up --yes");
    nothing_loose(&day);

    day.ok("agent stop --agent link-up");
    day.ok("agent stop --agent other");

    // A program the person runs through Link has their own umask.
    let theirs = day.ok("sandbox run --yes --commands.toolchains shell -- sh -c umask");
    assert!(theirs.contains(&format!("0{umask}")), "{theirs}");
    nothing_loose(&day);
    day.ok("uninstall --yes");
    nothing_loose(&day);
}

#[test]
fn a_first_day_works_under_a_umask_that_lets_a_group_write() {
    first_day("002");
}

#[test]
fn a_first_day_works_under_a_private_umask() {
    first_day("077");
}
