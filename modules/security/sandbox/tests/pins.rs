//! Saved wrappers never follow a grant replaced with a symbolic link,
//! and mount-source descriptors cannot bypass read-only mounts.

use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

struct Running(std::process::Child);
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn terminal() -> (std::fs::File, std::fs::File) {
    let (mut master, mut slave) = (-1, -1);
    // SAFETY: valid descriptor outputs, with default terminal settings.
    assert_eq!(
        unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
            )
        },
        0
    );
    for fd in [master, slave] {
        // SAFETY: a flag on descriptors just opened by this test.
        assert_eq!(
            unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) },
            0
        );
    }
    // SAFETY: two fresh descriptors, each owned exactly once.
    unsafe {
        (
            std::fs::File::from_raw_fd(master),
            std::fs::File::from_raw_fd(slave),
        )
    }
}

fn receive(terminal: &mut std::fs::File, bytes: &mut Vec<u8>) {
    let mut poll = libc::pollfd {
        fd: terminal.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: a valid pollfd for this open terminal; a bounded wait.
    if unsafe { libc::poll(&mut poll, 1, 100) } > 0 {
        let mut buf = [0; 4096];
        if let Ok(n) = terminal.read(&mut buf) {
            bytes.extend_from_slice(&buf[..n]);
        }
    }
}

#[test]
fn a_specs_approved_grants_cannot_be_redirected_before_wrapping() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let root = link_test_kit::TempDir::under(
        Path::new(env!("CARGO_TARGET_TMPDIR")),
        "spec-grant-snapshot",
    );
    let home = root.join("home");
    let grant = home.join("grant");
    let outside = home.join("outside");
    std::fs::create_dir_all(&grant).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("sentinel"), "outside-grant").unwrap();
    let spec = root.join("run.toml");
    std::fs::write(
        &spec,
        format!(
            "schema = 1\nname = \"snapshot\"\nversion = 1\n[files]\nread = [{}]\n[commands]\ntoolchains = [\"shell\"]\n",
            serde_json::to_string(&grant.display().to_string()).unwrap()
        ),
    )
    .unwrap();
    let (mut master, slave) = terminal();
    let script = format!("echo target-started; cat '{}/sentinel'", outside.display());
    let mut child = Running(
        link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-sandbox"), &home)
            .args(["run", "--spec"])
            .arg(&spec)
            .args(["--", "/bin/sh", "-c", &script])
            .env_clear()
            .env("HOME", &home)
            .env("XDG_RUNTIME_DIR", link_test_kit::env::made_runtime(&home))
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::from(slave.try_clone().unwrap()))
            .stdout(Stdio::from(slave.try_clone().unwrap()))
            .stderr(Stdio::from(slave))
            .current_dir(&home)
            .spawn()
            .unwrap(),
    );
    let started = Instant::now();
    let mut output = Vec::new();
    while !String::from_utf8_lossy(&output).contains("Run it?") {
        receive(&mut master, &mut output);
        assert!(
            child.0.try_wait().unwrap().is_none(),
            "{}",
            String::from_utf8_lossy(&output)
        );
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "no permission question: {}",
            String::from_utf8_lossy(&output)
        );
    }
    // Authorization has captured the original grant. Change the name
    // before answering, while wrapping has not yet begun.
    std::fs::rename(&grant, home.join("moved")).unwrap();
    std::os::unix::fs::symlink(&outside, &grant).unwrap();
    master.write_all(b"y\n").unwrap();
    let status = loop {
        receive(&mut master, &mut output);
        if let Some(status) = child.0.try_wait().unwrap() {
            break status;
        }
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "sandbox did not end"
        );
    };
    receive(&mut master, &mut output);
    let text = String::from_utf8_lossy(&output);
    assert!(!status.success(), "{text}");
    assert!(
        !text.contains("target-started") && !text.contains("outside-grant"),
        "{text}"
    );
    assert!(
        text.contains("pinning sandbox source") && text.contains("target not started"),
        "{text}"
    );
}

/// What `lnk-sandbox wrap` answers for `confinement` run with `script`.
fn asked(home: &Path, confinement: &serde_json::Value, script: &str) -> std::process::Output {
    let mut child = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-sandbox"), home)
        .args(["wrap"])
        .env_clear()
        .env("HOME", home)
        .env("XDG_RUNTIME_DIR", link_test_kit::env::made_runtime(home))
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let request = serde_json::json!({
        "confinement": confinement,
        "argv": ["/bin/sh", "-c", script]
    });
    child
        .stdin
        .take()
        .unwrap()
        .write_all(request.to_string().as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn wrapped(home: &Path, grant: &Path, script: &str) -> Vec<String> {
    let output = asked(
        home,
        &serde_json::json!({
            "name": "pinned-grant", "write": [], "read": [grant],
            "commands": "any", "net": "closed"
        }),
        script,
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let reply: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    serde_json::from_value(reply["argv"].clone()).unwrap()
}

/// Run by root, a write of the home, or of a folder that holds what the
/// system runs, is refused by the wrap itself, whoever asks it; a project
/// beside them is given.
#[test]
fn root_is_refused_a_write_of_its_home_and_the_systems_folders() {
    if !link_test_kit::gate::root() || !link_test_kit::gate::bubblewrap() {
        return;
    }
    let temp = link_test_kit::TempDir::new("sandbox-root-writes");
    let home = temp.join("home");
    let project = home.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let wrap = |write: &Path| {
        let output = asked(
            &home,
            &serde_json::json!({
                "name": "root-writes", "write": [write], "read": [],
                "commands": "any", "net": "closed"
            }),
            "true",
        );
        let said = String::from_utf8_lossy(&output.stderr).into_owned();
        (output.status.success(), said)
    };
    let (given, said) = wrap(&home);
    assert!(!given, "root wrote its home: {said}");
    for folder in ["/opt", "/usr/local/bin", "/usr/share"] {
        let (given, said) = wrap(Path::new(folder));
        assert!(!given, "root wrote {folder}");
        assert!(said.contains("no sandbox run by root writes"), "{said}");
    }
    // The last is only named: a grant that isn't there is made by none.
    for folder in [project.as_path(), Path::new("/opt/lnk-test-no-such")] {
        let (given, said) = wrap(folder);
        assert!(given, "{said}");
    }
}

#[test]
fn a_saved_grant_replaced_with_a_link_never_starts_its_target() {
    if !link_test_kit::gate::bubblewrap() {
        return;
    }
    let temp = link_test_kit::TempDir::new("sandbox-saved-grant");
    let home = temp.join("home");
    let parent = home.join("shared");
    let grant = parent.join("grant");
    let outside = temp.join("outside");
    for dir in [&grant, &outside] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(outside.join("sentinel"), "outside-grant").unwrap();
    let argv = wrapped(
        &home,
        &grant,
        &format!("echo target-started; cat '{}/sentinel'", grant.display()),
    );
    std::fs::rename(&grant, parent.join("moved")).unwrap();
    std::os::unix::fs::symlink(&outside, &grant).unwrap();
    let output = link_test_kit::env::command(&argv[0], &home)
        .args(&argv[1..])
        .current_dir("/")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        output.stdout.is_empty(),
        "target started: {:?}",
        output.stdout
    );
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("pinning sandbox source") && error.contains("target not started"),
        "{error}"
    );
}

#[test]
fn mount_source_handles_are_closed_before_the_target_starts() {
    if !link_test_kit::gate::bubblewrap() {
        return;
    }
    let temp = link_test_kit::TempDir::new("sandbox-mount-handles");
    let home = temp.join("home");
    let grant = home.join("read-only");
    std::fs::create_dir_all(&grant).unwrap();
    let argv = wrapped(
        &home,
        &grant,
        "echo target-started; for fd in /proc/self/fd/*; do readlink \"$fd\" || :; done",
    );
    let output = link_test_kit::env::command(&argv[0], &home)
        .args(&argv[1..])
        .current_dir("/")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("target-started"), "{text}");
    assert!(
        !text.contains("read-only") && !text.lines().any(|line| line == "/usr" || line == "/etc"),
        "host mount handles were inherited: {text}"
    );
}

/// A sandbox started inside another, as a program starts its
/// installers and tools: the outer one shows the machine's `/etc/group`,
/// which the machine has since replaced (`useradd` writes a new one and
/// renames it over the old), so the file it shows has no name left. The
/// inner sandbox still starts, and its program reads what the outer one
/// shows.
#[test]
fn a_file_replaced_outside_an_outer_sandbox_still_starts_the_inner_one() {
    if !link_test_kit::gate::bubblewrap() {
        return;
    }
    let temp = link_test_kit::TempDir::new("sandbox-replaced-source");
    let home = temp.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let machine = temp.join("group");
    std::fs::write(&machine, "shown-before").unwrap();
    let argv = wrapped(&home, &home, "cat /etc/group");
    let replace = format!(
        "echo replaced > '{0}.new' && mv '{0}.new' '{0}' && exec \"$@\"",
        machine.display()
    );
    let output = link_test_kit::env::command("bwrap", &home)
        .args(["--dev-bind", "/", "/", "--ro-bind"])
        .arg(&machine)
        .args(["/etc/group", "--", "/bin/sh", "-c", &replace, "sh"])
        .args(&argv)
        .current_dir("/")
        .output()
        .unwrap();
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{error}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "shown-before",
        "{error}"
    );
}

/// A grant refused leaves nothing made: its build folder is made only once
/// the grant is one a sandbox may have.
#[test]
fn a_refused_grant_makes_nothing() {
    if !link_test_kit::gate::root() || !link_test_kit::gate::bubblewrap() {
        return;
    }
    let temp = link_test_kit::TempDir::new("sandbox-refused-makes");
    let home = temp.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let build = home.join("made/target");
    let output = asked(
        &home,
        &serde_json::json!({
            "name": "refused-makes", "write": [&home], "read": [], "builds": [&build],
            "commands": "any", "net": "closed"
        }),
        "true",
    );
    assert!(!output.status.success());
    assert!(!home.join("made").exists(), "made for a refused grant");
    // One refused for the link it's reached through, made where it leads.
    let (shared, elsewhere) = (home.join("shared"), home.join("elsewhere"));
    std::fs::create_dir(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &shared).unwrap();
    if std::os::unix::fs::lchown(&shared, Some(65534), None).is_err() {
        link_test_kit::gate::lacks("a link another user owns", "lchown is refused", None);
        return;
    }
    let output = asked(
        &home,
        &serde_json::json!({
            "name": "refused-link", "write": [&shared], "read": [],
            "builds": [shared.join("made/target")], "commands": "any", "net": "closed"
        }),
        "true",
    );
    assert!(!output.status.success());
    assert!(
        !elsewhere.join("made").exists(),
        "made through a refused link"
    );
}

/// Root's own home is closed to its sandboxes whatever `HOME` says.
#[test]
fn roots_own_home_is_never_written_under_another_home() {
    if !link_test_kit::gate::root() || !link_test_kit::gate::bubblewrap() {
        return;
    }
    let temp = link_test_kit::TempDir::new("sandbox-root-account");
    let home = temp.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let output = asked(
        &home,
        &serde_json::json!({
            "name": "root-account", "write": ["/root"], "read": [],
            "commands": "any", "net": "closed"
        }),
        "true",
    );
    assert!(!output.status.success(), "root's own home was given");
}

/// A system folder mounted inside a project isn't the project's to write.
#[test]
fn a_system_folder_mounted_in_a_project_is_never_written() {
    if !link_test_kit::gate::root() || !link_test_kit::gate::bubblewrap() {
        return;
    }
    let temp = link_test_kit::TempDir::new("sandbox-mounted-in");
    let home = temp.join("home");
    let mounted = home.join("project/system");
    std::fs::create_dir_all(&mounted).unwrap();
    let request = serde_json::json!({
        "confinement": {
            "name": "mounted-in", "write": [home.join("project")], "read": [],
            "commands": "any", "net": "closed"
        },
        "argv": ["/bin/true"]
    });
    std::fs::write(temp.join("request"), request.to_string()).unwrap();
    // In a mount namespace of its own, gone with it.
    let output = link_test_kit::env::command("/usr/bin/unshare", &home)
        .args(["-m", "/bin/sh", "-c"])
        .arg("mount --bind /usr/share \"$1\" && exec \"$2\" wrap <\"$3\"")
        .arg("sh")
        .arg(&mounted)
        .arg(env!("CARGO_BIN_EXE_lnk-sandbox"))
        .arg(temp.join("request"))
        .env("HOME", &home)
        .env("XDG_RUNTIME_DIR", link_test_kit::env::made_runtime(&home))
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "given with the project: {said}");
}

/// A packed box's slots are in a folder of `/run`, and each slot's sandbox
/// writes there; nothing beside them is given, nor followed through a link a
/// sandbox may have made in one.
#[cfg(target_os = "linux")]
#[test]
fn a_packed_boxs_sandboxes_write_in_its_slots_alone() {
    use std::os::unix::fs::PermissionsExt;
    if !link_test_kit::gate::root() || !link_test_kit::gate::bubblewrap() {
        return;
    }
    let temp = link_test_kit::TempDir::new("sandbox-packed");
    let run = link_test_kit::TempDir::under(Path::new("/run"), "sandbox-packed");
    let slots = run.join("slots");
    let slot = slots.join("0/home");
    let beside = run.join("keys");
    // One root's sandbox may write, so it's the link to it that's refused.
    let project = temp.canonicalize().unwrap().join("project");
    for folder in [&slot, &beside, &project] {
        std::fs::create_dir_all(folder).unwrap();
    }
    for folder in [&*run, &slots] {
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o711)).unwrap();
    }
    std::os::unix::fs::symlink(&project, slot.join("planted")).unwrap();
    let settings = temp.join("workers.json");
    let given = |write: &Path, packed: bool| {
        let request = serde_json::json!({
            "confinement": {
                "name": "packed", "write": [write], "read": [], "commands": "any", "net": "closed"
            },
            "argv": ["/bin/true"]
        });
        std::fs::write(temp.join("request"), request.to_string()).unwrap();
        let mut wrap = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-sandbox"), &temp);
        if packed {
            wrap.env(link_sandbox_contract::box_workers::TEST_SETTINGS, &settings);
        }
        let request = std::fs::File::open(temp.join("request")).unwrap();
        let output = wrap.arg("wrap").stdin(request).output().unwrap();
        let said = String::from_utf8_lossy(&output.stderr).into_owned();
        (output.status.success(), said)
    };
    let mark = |slots: &Path| {
        let packed = link_sandbox_contract::box_workers::Settings::Packed {
            slots: slots.to_owned(),
        };
        std::fs::write(&settings, link_files::saved::print_json(&packed).unwrap()).unwrap();
        std::fs::set_permissions(&settings, std::fs::Permissions::from_mode(0o644)).unwrap();
    };
    mark(&slots);
    let (wrapped, said) = given(&slot, true);
    assert!(wrapped, "{said}");
    assert!(given(&project, true).0);
    assert!(
        !given(&slot, false).0,
        "given on a machine that isn't packed"
    );
    for closed in [
        &slots,
        &beside,
        &*run,
        &slot.join("planted"),
        Path::new("/run/systemd"),
    ] {
        assert!(!given(closed, true).0, "{} was given", closed.display());
    }
    // One someone else could put another folder in, or the system's own.
    for (named, mode) in [(slots.as_path(), 0o777), (Path::new("/run/systemd"), 0o711)] {
        std::fs::set_permissions(&slots, std::fs::Permissions::from_mode(mode)).unwrap();
        mark(named);
        let (wrapped, said) = given(&slot, true);
        assert!(!wrapped, "{} was taken: {said}", named.display());
    }
}

/// The first program inside runs nothing where a mount isn't the folder
/// that was opened for it, and names the place.
#[cfg(target_os = "linux")]
#[test]
fn nothing_runs_where_another_folder_was_mounted() {
    let temp = link_test_kit::TempDir::new("sandbox-mounted-other");
    let other = temp.canonicalize().unwrap();
    let ran = other.join("ran");
    let output = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-sandbox"), &temp)
        .args(["confine", "--pinned", &format!("0:0:{}", other.display())])
        .args(["--", "/usr/bin/touch"])
        .arg(&ran)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success() && !ran.exists(), "{said}");
    assert!(said.contains(&other.display().to_string()), "{said}");
}

/// A command saved to run again, as a service's is, starts though its last
/// run closed the folders on the way to its hooks and to what it reads.
#[test]
fn a_saved_command_starts_past_what_its_last_run_closed() {
    if !link_test_kit::gate::ordinary() || !link_test_kit::gate::bubblewrap() {
        return;
    }
    let temp = link_test_kit::TempDir::new("sandbox-saved-closed");
    let home = temp.canonicalize().unwrap().join("home");
    let app = home.join("app");
    for folder in [".git", "scripts/hooks", "docs/read"] {
        std::fs::create_dir_all(app.join(folder)).unwrap();
    }
    let hooks = "[core]\n\thooksPath = scripts/hooks\n";
    std::fs::write(app.join(".git/config"), hooks).unwrap();
    let output = asked(
        &home,
        &serde_json::json!({
            "name": "saved-closed", "write": [app], "read": [app.join("docs/read")],
            "commands": "any", "net": "closed"
        }),
        &format!(
            "cd '{}' && chmod 000 scripts docs . && echo ran",
            app.display()
        ),
    );
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{error}");
    let reply: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let argv: Vec<String> = serde_json::from_value(reply["argv"].clone()).unwrap();
    for run in ["first", "second"] {
        let output = link_test_kit::env::command(&argv[0], &home)
            .args(&argv[1..])
            .current_dir("/")
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.stdout, b"ran\n", "{run}: {error}");
    }
}
