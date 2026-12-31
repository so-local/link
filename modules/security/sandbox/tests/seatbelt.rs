//! The sandbox's rules, run for real: Seatbelt on macOS (this file), and
//! `lnk sandbox run` and `check` under bubblewrap on Linux (`run.rs`).

use std::path::Path;

use link_test_kit::TempDir;

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// The Seatbelt profile: a harness writes its files folder but can't read
/// anything else in the home folder, such as `~/.ssh`.
#[test]
fn the_seatbelt_profile_keeps_the_harness_out_of_ssh_keys() {
    use link_sandbox_confine::macos::seatbelt::profile as seatbelt_profile;
    use link_sandbox_confine::{Rules, resolve};

    let root = TempDir::new("seatbelt");
    let home = root.join("home");
    std::fs::create_dir_all(home.join(".ssh")).unwrap();
    std::fs::create_dir_all(home.join("Documents")).unwrap();
    std::fs::write(home.join(".ssh/id_test"), "SECRET KEY").unwrap();
    std::fs::write(home.join("Documents/taxes.txt"), "PRIVATE").unwrap();
    let files = home.join("Link/Agents/main/home");
    std::fs::create_dir_all(&files).unwrap();
    // A folder under /tmp the harness creates itself, as a harness may its
    // lock folder: allowed through /tmp's real path, /private/tmp.
    let locks = std::path::PathBuf::from(format!("/tmp/lnk-test-locks-{}", std::process::id()));
    let mut policy = Rules::default();
    policy.common.write = vec![resolve(&files), resolve(&locks)];
    policy.common.home = resolve(&home);
    let profile = root.join("p.sb");
    std::fs::write(&profile, seatbelt_profile(&policy.common, &policy.macos)).unwrap();
    let files = files.canonicalize().unwrap();
    let home = home.canonicalize().unwrap();

    let run = |script: String| {
        link_test_kit::env::command("/usr/bin/sandbox-exec", &home)
            .arg("-f")
            .arg(&profile)
            .args(["/bin/sh", "-c", &script])
            .output()
            .unwrap()
    };
    let wrote = run(format!("echo working > '{}/out'", files.display()));
    assert!(
        wrote.status.success(),
        "{}",
        String::from_utf8_lossy(&wrote.stderr)
    );
    assert_eq!(read(&files.join("out")), "working\n");
    let locked = run(format!(
        "mkdir -p '{0}' && touch '{0}/a.lock'",
        locks.display()
    ));
    assert!(
        locked.status.success(),
        "{}",
        String::from_utf8_lossy(&locked.stderr)
    );
    let _ = std::fs::remove_dir_all(&locks);
    for secret in [".ssh/id_test", "Documents/taxes.txt"] {
        let stolen = run(format!("cat '{}/{secret}'", home.display()));
        assert!(
            !stolen.status.success(),
            "the sandbox let the harness read ~/{secret}"
        );
        assert!(stolen.stdout.is_empty());
    }
}

/// A project's dot files that run outside: read only at the top of a
/// folder it writes, there or not, in any case of their letters, and not
/// through a hard link; the rest of the project written.
#[test]
fn a_projects_dot_files_are_read_only() {
    use link_sandbox_client::{Confinement, Net, Programs};
    use link_sandbox_confine::macos::seatbelt::profile as seatbelt_profile;
    use link_sandbox_confine::{Rules, resolve};

    let root = TempDir::new("seatbelt-dots");
    let app = root.join("app");
    std::fs::create_dir_all(app.join(".git/hooks")).unwrap();
    std::fs::write(app.join(".git/config"), "[core]\n").unwrap();
    let app = resolve(&app);
    let rules = Rules::of(&Confinement {
        name: "dots".into(),
        write: vec![app.clone()],
        write_dot_files: Vec::new(),
        keep: Vec::new(),
        read: Vec::new(),
        read_home: false,
        hide: Vec::new(),
        tmp_prefix: None,
        terminal: false,
        commands: Programs::Any,
        developer_tools: false,
        builds: Vec::new(),
        variables: Default::default(),
        values: Default::default(),
        net: Net::Closed,
    })
    .unwrap();
    let profile = root.join("p.sb");
    let mut rules = rules;
    rules.common.home = resolve(&root);
    std::fs::write(&profile, seatbelt_profile(&rules.common, &rules.macos)).unwrap();
    let run = |script: &str| {
        link_test_kit::env::command("/usr/bin/sandbox-exec", &root)
            .arg("-f")
            .arg(&profile)
            .args(["/bin/sh", "-c", script])
            .current_dir(&app)
            .output()
            .unwrap()
    };
    for (what, script) in [
        ("its settings", "echo x >> .git/config"),
        ("a hook", "echo x > .git/hooks/pre-commit"),
        ("a file git reads", "echo x > .git/commondir"),
        ("its .git, moved aside", "mv .git moved"),
        (
            "its settings, through a hard link",
            "ln .git/config linked && echo x >> linked",
        ),
        (".envrc", "echo x > .envrc"),
        (".envrc, in another case", "echo x > .ENVRC"),
        (".vscode", "mkdir .vscode"),
        (".vscode, in another case", "mkdir .VSCode"),
        (".idea", "mkdir .idea"),
    ] {
        let out = run(script);
        assert!(!out.status.success(), "the sandbox wrote {what}");
    }
    assert!(!read(&app.join(".git/config")).contains('x'));
    assert!(app.join(".git/config").is_file());
    let wrote = run("echo x > file");
    assert!(
        wrote.status.success(),
        "{}",
        String::from_utf8_lossy(&wrote.stderr)
    );
}

/// What a program writes stays where it is: it can't rename, remove or
/// replace its grant, or a folder on the way to one inside another, so no
/// link of its own is there for the next start to follow. What's inside is
/// written as ever, and a grant that isn't there yet is made, used and
/// removed, though never as a link.
#[test]
fn a_program_never_replaces_its_grants_with_a_link() {
    use link_sandbox_confine::macos::seatbelt::profile as seatbelt_profile;
    use link_sandbox_confine::{Rules, resolve};

    let temp = TempDir::new("seatbelt-grants");
    let root = resolve(&temp);
    let (home, caches) = (root.join("home"), root.join("home/.cache/tool"));
    std::fs::create_dir_all(&caches).unwrap();
    for folder in ["other", "secret"] {
        std::fs::create_dir(root.join(folder)).unwrap();
    }
    std::fs::write(root.join("state.json"), "{}").unwrap();
    let mut rules = Rules::default();
    rules.common.home = root.clone();
    rules.common.write = vec![
        home.clone(),
        caches,
        root.join("other"),
        root.join("state.json"),
        root.join("lock"),
    ];
    let profile = root.join("p.sb");
    std::fs::write(&profile, seatbelt_profile(&rules.common, &rules.macos)).unwrap();
    let run = |script: &str| {
        link_test_kit::env::command("/usr/bin/sandbox-exec", &root)
            .arg("-f")
            .arg(&profile)
            .args(["/bin/sh", "-c", script])
            .current_dir(&root)
            .output()
            .unwrap()
    };
    for (what, script) in [
        ("moved its grant into another", "mv home other/home"),
        (
            "moved its grant into another",
            "mv home/.cache/tool home/tool",
        ),
        ("moved a folder above a grant", "mv home/.cache home/cache"),
        ("removed an empty grant", "rmdir home/.cache/tool"),
        ("removed its file", "rm -f state.json"),
        ("moved its file away", "mv state.json home/state.json"),
        (
            "renamed a link over its file",
            "ln -s ../secret home/link && mv -f home/link state.json",
        ),
        ("made its missing grant a link", "ln -s secret lock"),
        (
            "renamed a link to its missing grant",
            "ln -s ../secret home/late && mv home/late lock",
        ),
    ] {
        let out = run(script);
        assert!(!out.status.success(), "the program {what}");
    }
    for folder in ["home", "home/.cache", "home/.cache/tool"] {
        let at = root.join(folder);
        assert!(std::fs::symlink_metadata(&at).unwrap().is_dir(), "{folder}");
    }
    assert!(std::fs::symlink_metadata(root.join("lock")).is_err());
    for (what, script) in [
        ("its file's contents", "echo written > state.json"),
        ("its own mode and times", "chmod 700 home && touch home"),
        (
            "all inside",
            "cd home && mkdir -p a/b && echo x > a/b/f && mv a c && ln -s c/b d && rm -r c d",
        ),
        ("in the inner grant", "echo x > home/.cache/tool/f"),
        (
            "a grant it makes",
            "mkdir lock && echo x > lock/pid && rm -r lock",
        ),
    ] {
        let out = run(script);
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{what}: {said}");
    }
    assert_eq!(read(&root.join("state.json")), "written\n");
}

/// A run with no folder granted for temporary files has one of its own, so a
/// C compiler works, and nothing in the shared one beside it is opened.
#[test]
fn a_run_makes_temporary_files_only_in_a_folder_of_its_own() {
    let root = TempDir::new("scratch-run");
    let home = root.join("home");
    let work = home.join("work");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("hello.c"), "int main(void) { return 0; }\n").unwrap();
    let run = |script: String| {
        let out = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-sandbox"), &home)
            .current_dir(&work)
            .args(["run", "--files.write", "."])
            .args(["--commands.toolchains", "c"])
            .args(["--commands.toolchains", "shell"])
            .args(["--", "sh", "-c", &script])
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        (
            out.status.success(),
            String::from_utf8(out.stdout).unwrap(),
            said,
        )
    };
    let (worked, own, said) = run("printf %s \"$TMPDIR\" && touch \"$TMPDIR/file\"".into());
    assert!(worked, "{said}");
    let own = std::path::PathBuf::from(own);
    let shared = own.parent().unwrap();
    assert!(shared.starts_with("/private/var/folders"), "{own:?}");
    assert!(!own.exists(), "{own:?} outlived its run");
    let (worked, _, said) = run("cc hello.c -o hello".into());
    assert!(worked && work.join("hello").is_file(), "{said}");
    // The real one, with its SDK: Apple's launcher of it asks xcrun, which
    // says it can't write its cache here.
    assert_eq!(said, "");
    let word = format!("lnk-test-{}", std::process::id());
    let (other, beside) = (shared.join(&word), shared.join(word + "-beside"));
    std::fs::write(&other, "synthetic").unwrap();
    for script in [
        format!("cat '{}'", other.display()),
        format!("ls '{}'", shared.display()),
        format!("touch '{}'", beside.display()),
        "ls \"$TMPDIR/..\"".to_string(),
    ] {
        let (worked, read, _) = run(script.clone());
        assert!(!worked && read.is_empty(), "{script}: {read}");
    }
    std::fs::remove_file(&other).unwrap();
    assert!(!beside.exists());
}

/// With the developer tools open, a program syncs its own preferences, as
/// Codex does before it reads its settings, and still reads no other
/// program's: the login window's, which a program outside does read.
#[test]
fn a_program_with_developer_tools_syncs_its_preferences() {
    use link_sandbox_confine::macos::seatbelt::profile as seatbelt_profile;
    use link_sandbox_confine::{Rules, resolve};

    let root = TempDir::new("preferences");
    let home = resolve(&root);
    let mut policy = Rules::default();
    policy.common.home = home.clone();
    policy.common.write = vec![home.clone()];
    policy.macos.developer_tools = true;
    let profile = home.join("p.sb");
    std::fs::write(&profile, seatbelt_profile(&policy.common, &policy.macos)).unwrap();
    let ask = |program: &str, before: &[&str], script: &str| {
        let out = link_test_kit::env::command(program, &home)
            .args(before)
            .args(["-l", "JavaScript", "-e", script])
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(out.status.success(), "{said}");
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    };
    let osascript = "/usr/bin/osascript";
    let inside = ["-f", profile.to_str().unwrap(), osascript];
    let inside = |script| ask("/usr/bin/sandbox-exec", &inside, script);
    let sync = "ObjC.import('CoreFoundation'); \
                $.CFPreferencesAppSynchronize($('com.example.lnk-test'))";
    assert_eq!(inside(sync), "true");
    let hidden = "ObjC.import('Foundation'); \
                  $.NSUserDefaults.alloc.initWithSuiteName('com.apple.loginwindow')\
                  .objectForKey('lastUserName').isNil()";
    assert_eq!(ask(osascript, &[], hidden), "false");
    assert_eq!(inside(hidden), "true");
}
