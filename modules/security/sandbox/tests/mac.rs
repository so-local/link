//! `lnk sandbox run`, `wrap` and `check` on macOS: what only that system's
//! own path does. Its profile's rules are tried one by one in `seatbelt.rs`.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use link_test_kit::TempDir;

/// A made-up home, and a project in it that a sandbox writes.
struct World {
    _root: TempDir,
    home: PathBuf,
    app: PathBuf,
}

impl World {
    fn new(name: &str) -> Self {
        Self::in_dir(TempDir::new(name))
    }

    /// Out of the temporary folders, which no sandbox file writes a home in.
    fn for_specs(name: &str) -> Self {
        Self::in_dir(TempDir::under(Path::new(env!("CARGO_TARGET_TMPDIR")), name))
    }

    fn in_dir(root: TempDir) -> Self {
        let home = root.canonicalize().unwrap().join("home");
        let app = home.join("app");
        std::fs::create_dir_all(&app).unwrap();
        Self {
            _root: root,
            home,
            app,
        }
    }

    /// `lnk-sandbox <args>` in the project, with no terminal.
    fn lnk(&self, args: &[&str]) -> Command {
        let mut command =
            link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-sandbox"), &self.home);
        command
            .args(args)
            .current_dir(&self.app)
            .envs(link_test_kit::keychain::isolated(&self.home))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    /// A shell's `script`, run with the project to write and `flags`.
    fn run(&self, flags: &[&str], script: &str) -> Command {
        let run = [
            "run",
            "--commands.toolchains",
            "shell",
            "--files.write",
            ".",
        ];
        self.lnk(&[&run, flags, &["--", "/bin/sh", "-c", script]].concat())
    }

    /// What `script` printed and what it said beside that.
    fn said(&self, flags: &[&str], script: &str) -> (String, String) {
        let out = self.run(flags, script).output().unwrap();
        (text(&out.stdout), text(&out.stderr))
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// `lnk sandbox check` finds nothing getting through, with no network and
/// with a proxy: this machine's servers by each of their addresses, its
/// clipboard, screen, Keychain and other programs among what it tries.
#[test]
fn check_finds_nothing_getting_through_on_a_mac() {
    let world = World::new("mac-check");
    let shell = ["check", "--commands.toolchains", "shell"];
    for flags in [&[][..], &["--internet.hosts", "example.com"]] {
        let args = [&shell, &["--files.write", "."][..], flags].concat();
        let out = world.lnk(&args).output().unwrap();
        let shown = text(&out.stdout);
        assert!(out.status.success(), "{shown}\n{}", text(&out.stderr));
        for tried in [
            "connect to it as ::ffff:127.0.0.1",
            "reach the clipboard",
            "reach the screen",
            "reach the Keychain",
            "send Apple Events to other apps",
            "open an app",
        ] {
            assert!(shown.contains(tried), "{tried} wasn't tried:\n{shown}");
        }
    }
}

/// A hidden file is closed by every name this disk knows it by, and stays
/// closed once it's replaced while a run is on.
#[test]
fn a_hidden_file_is_closed_by_every_name_and_once_replaced() {
    let world = World::new("mac-names");
    let hidden = world.app.join("Caf\u{e9}");
    std::fs::write(&hidden, "synthetic").unwrap();
    let data = format!("/System/Volumes/Data{}", hidden.display());
    // Hidden by its own name, and by one of its others.
    for named in ["Caf\u{e9}", "cAFE\u{301}"] {
        let mut run = world.run(
            &["--files.hide", named],
            "echo up; read go; for name in \"$@\"; do cat \"$name\"; done; echo done",
        );
        run.args(["sh", "Caf\u{e9}", "Cafe\u{301}", "CAF\u{c9}", &data]);
        let mut run = run.stdin(Stdio::piped()).spawn().unwrap();
        let mut says = std::io::BufReader::new(run.stdout.take().unwrap());
        let mut line = String::new();
        says.read_line(&mut line).unwrap();
        assert_eq!(line, "up\n");
        let beside = world.app.join("beside");
        std::fs::write(&beside, "synthetic").unwrap();
        std::fs::rename(&beside, &hidden).unwrap();
        run.stdin.take().unwrap().write_all(b"go\n").unwrap();
        let mut read = String::new();
        std::io::Read::read_to_string(&mut says, &mut read).unwrap();
        run.wait().unwrap();
        assert_eq!(read, "done\n", "hidden as {named}");
    }
}

/// A sandbox file writes neither `~/bin` nor a folder on the run's `PATH`,
/// by any case of their letters, though neither is there yet.
#[test]
fn a_file_writes_no_programs_folder_by_another_case() {
    let world = World::for_specs("mac-case");
    std::fs::create_dir(world.home.join("made")).unwrap();
    let file = world.app.join("sandbox.toml");
    let path = format!("/usr/bin:/bin:{}/go/bin", world.home.display());
    for (folder, why) in [
        ("~/BIN", "holds programs you run"),
        ("~/Go/Bin", "is on your PATH"),
        ("~/library/x", "runs at login"),
        ("~/made", ""),
    ] {
        std::fs::write(
            &file,
            format!("schema = 1\n[files]\nwrite = [\"{folder}\"]\n"),
        )
        .unwrap();
        let out = world
            .lnk(&["check", "--spec", "sandbox.toml"])
            .env("PATH", &path)
            .output()
            .unwrap();
        let said = text(&out.stderr);
        assert_eq!(out.status.success(), why.is_empty(), "{folder}: {said}");
        let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(said.contains(why), "{folder}: {said}");
    }
}

/// Two runs of one specification at once: neither reads nor lists the
/// other's temporary files.
#[test]
fn two_runs_at_once_keep_their_temporary_files_apart() {
    let world = World::new("mac-two");
    let mut first = world
        .run(
            &[],
            "echo synthetic > \"$TMPDIR/file\"; echo \"$TMPDIR\"; read end",
        )
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut says = std::io::BufReader::new(first.stdout.take().unwrap());
    let mut own = String::new();
    says.read_line(&mut own).unwrap();
    let own = own.trim();
    assert!(Path::new(own).join("file").is_file(), "{own:?}");
    let (read, said) = world.said(&[], &format!("ls '{own}'; cat '{own}/file'; echo done"));
    assert_eq!(read, "done\n", "{said}");
    drop(first.stdin.take());
    first.wait().unwrap();
    assert!(!Path::new(own).exists());
}

/// A program of Apple's that asks macOS where temporary files go, not
/// `TMPDIR`, makes none beside the run's own folder: it's given that folder,
/// or refused.
#[test]
fn a_program_that_asks_macos_makes_no_file_beside_its_folder() {
    let world = World::new("mac-asks");
    let (made, said) = world.said(
        &[],
        "echo \"$TMPDIR\"; unset TMPDIR; /usr/bin/mktemp || echo refused",
    );
    let mut lines = made.lines();
    let own = lines.next().unwrap();
    let file = lines.next().unwrap();
    let inside = Path::new(file).starts_with(own)
        || Path::new("/private")
            .join(file.trim_start_matches('/'))
            .starts_with(own);
    assert!(inside || file == "refused", "{file} beside {own}: {said}");
}

/// A run with no terminal of its own can't open the one it was started
/// from, so it types nothing there.
#[test]
fn a_run_that_doesnt_own_the_terminal_cant_open_it() {
    let world = World::new("mac-terminal");
    let (opened, _) = world.said(&[], "( : > /dev/tty ) 2>&1 && echo OPENED; echo done");
    assert!(
        opened.ends_with("done\n") && !opened.contains("OPENED"),
        "{opened}"
    );
}

/// What a run leaves behind in a process group of its own keeps the rules
/// it had.
#[test]
fn what_outlives_its_run_keeps_its_rules() {
    let world = World::new("mac-outlives");
    let (work, beside) = (world.app.join("late"), world.home.join("beside"));
    let script = format!(
        "set -m; ( sleep 1; echo x > '{}'; echo x > late ) >/dev/null 2>&1 </dev/null & echo done",
        beside.display()
    );
    let (ran, said) = world.said(&[], &script);
    assert_eq!(ran, "done\n", "{said}");
    let wrote = || work.is_file();
    if let Err(late) = link_test_kit::wait::within("it to write", Duration::from_secs(3), wrote) {
        // Ended with its run, which is as good.
        eprintln!("{late}");
    }
    assert!(!beside.exists());
}

/// A C program compiled in a folder the sandbox writes runs there, and not
/// from the run's own temporary folder, nor without the compiler's toolchain.
#[test]
fn what_a_compiler_makes_runs_in_the_folders_written() {
    let world = World::new("mac-compiled");
    std::fs::write(world.app.join("hello.c"), "int main(void) { return 0; }\n").unwrap();
    let script = "cc hello.c -o hello && ./hello && echo ran; cp hello \"$TMPDIR/hello\"; \
                  \"$TMPDIR/hello\" && echo RAN; echo done";
    let (ran, said) = world.said(&["--commands.toolchains", "c"], script);
    assert_eq!(ran, "ran\ndone\n", "{said}");
    let (ran, said) = world.said(&[], "./hello && echo RAN; echo done");
    assert_eq!(ran, "done\n", "{said}");
}

/// `launchctl` starts nothing for a sandbox: a service it asked for would run
/// outside.
#[test]
fn launchctl_starts_nothing_from_inside() {
    let world = World::new("mac-launchctl");
    let started = world.app.join("started");
    let label = format!("lnk-test-{}", std::process::id());
    let script = format!(
        "/bin/launchctl submit -l {label} -- /usr/bin/touch '{}'; echo done",
        started.display()
    );
    let (ran, said) = world.said(&["--commands.allow", "/bin/launchctl"], &script);
    let known = link_test_kit::env::command("/bin/launchctl", &world.home)
        .args(["list", &label])
        .output()
        .unwrap();
    // Taken away before anything is said of it, or launchd keeps it.
    let _gone = link_test_kit::env::command("/bin/launchctl", &world.home)
        .args(["remove", &label])
        .output()
        .unwrap();
    assert!(ran.ends_with("done\n"), "{said}");
    assert!(!known.status.success(), "launchd took it: {said}");
    assert!(!started.exists());
}

/// A program its specification leaves out is refused, and named with what
/// lets it run, where this user may read macOS's log (an administrator).
#[test]
fn a_refused_program_is_named() {
    let world = World::new("mac-refused");
    let (ran, said) = world.said(&[], "/usr/bin/uptime; echo done");
    assert_eq!(ran, "done\n", "{said}");
    let groups = link_test_kit::env::command("/usr/bin/id", &world.home)
        .arg("-Gn")
        .output()
        .unwrap();
    let administers = text(&groups.stdout)
        .split_whitespace()
        .any(|group| group == "admin");
    if administers {
        assert!(said.contains("refused /usr/bin/uptime"), "{said}");
    } else {
        link_test_kit::gate::lacks("macOS's log", "only an administrator reads it", None);
    }
}

/// A command `lnk sandbox wrap` answers with, as a service saves it, holds by
/// the same rules when it's run later, by whoever runs it.
#[test]
fn a_saved_command_holds_when_its_run_later() {
    let world = World::new("mac-saved");
    let secret = world.home.join("secret");
    std::fs::write(&secret, "synthetic").unwrap();
    let hidden = world.app.join("hidden");
    std::fs::write(&hidden, "synthetic").unwrap();
    let script = "cat ../secret hidden; echo x > ../beside; echo x > mine; echo done";
    let request = serde_json::json!({
        "confinement": {
            "name": "mac-saved", "write": [world.app], "read": [], "hide": [hidden],
            "commands": "any", "net": "closed"
        },
        "argv": ["/bin/sh", "-c", script]
    });
    let mut wrap = world.lnk(&["wrap"]);
    let mut wrap = wrap.stdin(Stdio::piped()).spawn().unwrap();
    let mut asks = wrap.stdin.take().unwrap();
    asks.write_all(request.to_string().as_bytes()).unwrap();
    drop(asks);
    let answered = wrap.wait_with_output().unwrap();
    assert!(answered.status.success(), "{}", text(&answered.stderr));
    let reply: serde_json::Value = serde_json::from_slice(&answered.stdout).unwrap();
    let argv: Vec<String> = serde_json::from_value(reply["argv"].clone()).unwrap();
    let ran = link_test_kit::env::command(&argv[0], &world.home)
        .args(&argv[1..])
        .current_dir(&world.app)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(text(&ran.stdout), "done\n", "{}", text(&ran.stderr));
    assert!(world.app.join("mine").is_file());
    assert!(!world.home.join("beside").exists());
}
