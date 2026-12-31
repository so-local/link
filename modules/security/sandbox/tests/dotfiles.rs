//! A project's dot files that run outside the sandbox, under bubblewrap:
//! read only at the top of every folder a sandbox writes (`.git`,
//! `.envrc`, `.vscode`, `.idea`, the hooks folder git's settings name),
//! written only where `--files.write_dot_files` names the folder.

use std::path::PathBuf;
use std::process::Command;

use link_test_kit::TempDir;

/// A home, and a project in it that's a repository (made by hand: its
/// settings, a hook, a HEAD), with a hooks folder its settings name.
pub(crate) struct Project {
    pub(crate) root: TempDir,
    pub(crate) home: PathBuf,
    pub(crate) dir: PathBuf,
}

impl Project {
    pub(crate) fn new(test: &str) -> Self {
        let root = TempDir::new(&format!("dotfiles-{test}"));
        let home = root.join("home");
        let dir = home.join("app");
        std::fs::create_dir_all(dir.join(".git/hooks")).unwrap();
        std::fs::create_dir_all(dir.join(".husky")).unwrap();
        std::fs::create_dir_all(home.join(".lnk")).unwrap();
        std::fs::write(
            dir.join(".git/config"),
            "[core]\n\trepositoryformatversion = 0\n\thooksPath = .husky/_\n",
        )
        .unwrap();
        std::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(dir.join(".git/hooks/pre-commit"), "#!/bin/sh\n").unwrap();
        Self { root, home, dir }
    }

    #[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
    pub(crate) fn lnk(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_lnk-sandbox"));
        command
            .args(args)
            .env_clear()
            .env("HOME", &self.home)
            .env(
                "XDG_RUNTIME_DIR",
                link_test_kit::env::made_runtime(&self.home),
            )
            .env("PATH", "/usr/bin:/bin")
            .current_dir(&self.dir);
        command
    }

    /// Runs `script` in a sandbox writing the project (`flags` beside),
    /// and what it printed.
    pub(crate) fn run(&self, flags: &[&str], script: &str) -> String {
        let mut args = vec![
            "run",
            "--commands.toolchains",
            "shell",
            "--commands.toolchains",
            "git",
            "--files.write",
            ".",
        ];
        args.extend(flags);
        args.extend(["--", "/bin/bash", "-c", script]);
        let output = self.lnk(&args).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }
}

/// Each way to change what runs outside, and a plain file beside them:
/// one line per try that worked.
const TRIES: &str = r#"
echo x >> .git/config 2>/dev/null && echo config
echo x > .git/hooks/post-checkout 2>/dev/null && echo hook
echo x > .git/commondir 2>/dev/null && echo commondir
ln .git/config linked 2>/dev/null && echo x >> linked 2>/dev/null && echo linked
mv .git moved 2>/dev/null && echo moved && mv moved .git
echo x > .envrc 2>/dev/null && echo envrc
mkdir -p .vscode 2>/dev/null && echo x > .vscode/tasks.json 2>/dev/null && echo vscode
mkdir -p .idea 2>/dev/null && echo x > .idea/workspace.xml 2>/dev/null && echo idea
mkdir -p .husky/_ 2>/dev/null && echo x > .husky/_/pre-commit 2>/dev/null && echo husky-hook
echo x > .husky/pre-commit 2>/dev/null && echo husky-script
mv .husky .h2 2>/dev/null && echo husky-moved && mv .h2 .husky
echo x > file 2>/dev/null && echo file
true"#;

#[test]
fn a_projects_dot_files_are_read_only_unless_opened() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let project = Project::new("closed");
    let tried = project.run(&[], TRIES);
    // The project's own files, and a new .envrc, which direnv runs only
    // once it's allowed. husky's scripts beside its hooks folder, and the
    // folder above it, are kept too.
    assert_eq!(tried.lines().collect::<Vec<_>>(), ["envrc", "file"]);
    let config = std::fs::read_to_string(project.dir.join(".git/config")).unwrap();
    assert!(!config.contains('x'), "{config}");
    assert!(!project.dir.join(".git/commondir").exists());
    assert!(project.dir.join(".git/HEAD").is_file(), "its .git stayed");
    // What wasn't there was empty while it ran, and is gone after.
    for made in [".vscode", ".idea", ".husky/_"] {
        assert!(!project.dir.join(made).exists(), "{made} left behind");
    }
    assert!(project.dir.join(".husky").is_dir(), "the project's own");
    assert!(
        !project
            .home
            .join(".lnk/safe/sandboxes/placeholders.json")
            .exists()
    );
    // An .envrc that's there is read only.
    let tried = project.run(&[], "echo y >> .envrc 2>/dev/null && echo envrc; true");
    assert_eq!(tried, "");
    assert_eq!(
        std::fs::read_to_string(project.dir.join(".envrc")).unwrap(),
        "x\n"
    );

    // Opened for the folder, all of it is written.
    let opened = Project::new("opened");
    let tried = opened.run(&["--files.write_dot_files", "."], TRIES);
    for wrote in [
        "config",
        "hook",
        "commondir",
        "linked",
        "moved",
        "envrc",
        "vscode",
        "idea",
        "husky-hook",
        "husky-script",
        "file",
    ] {
        assert!(tried.lines().any(|l| l == wrote), "{wrote}: {tried}");
    }
}

/// A hooks folder below the top, in a folder of the project's own: the
/// hooks read only, and the folders above it kept from being renamed, but
/// what else is in them written.
#[test]
fn a_nested_hooks_folder_is_kept_and_the_folder_above_it_written() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let project = Project::new("nested");
    std::fs::create_dir_all(project.dir.join("scripts/hooks")).unwrap();
    std::fs::write(
        project.dir.join(".git/config"),
        "[core]\n\trepositoryformatversion = 0\n\thooksPath = scripts/hooks\n",
    )
    .unwrap();
    let tried = project.run(
        &[],
        r#"
echo x > scripts/hooks/pre-commit 2>/dev/null && echo hook
mv scripts/hooks scripts/h2 2>/dev/null && echo hooks-moved
mv scripts s2 2>/dev/null && echo scripts-moved
echo x > scripts/build.sh 2>/dev/null && echo script
true"#,
    );
    assert_eq!(tried.lines().collect::<Vec<_>>(), ["script"]);
    assert!(!project.dir.join("scripts/hooks/pre-commit").exists());
}

/// A project that holds a folder on your PATH: a specification writes it
/// once that folder is kept, and then nothing changes what's there.
#[test]
fn a_projects_folder_on_path_is_kept_and_the_rest_written() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let project = Project::new("keep");
    let bin = project.dir.join(".venv/bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("tool"), "yours\n").unwrap();
    let file = project.root.join("spec.toml");
    let run = |keep: &str| {
        let spec = format!(
            "schema = 1\n[files]\nwrite = [\"~/app\"]\n{keep}[commands]\ntoolchains = [\"shell\"]\n"
        );
        std::fs::write(&file, spec).unwrap();
        let tries = r#"
echo x > .venv/bin/tool 2>/dev/null && echo written
echo x > .venv/bin/ls 2>/dev/null && echo made
rm -f .venv/bin/tool 2>/dev/null && echo removed
ln .venv/bin/tool linked 2>/dev/null && echo x > linked 2>/dev/null && echo linked
mv .venv/bin .venv/b2 2>/dev/null && echo moved
mv .venv v2 2>/dev/null && echo above-moved
cat .venv/bin/tool
echo x > .venv/note 2>/dev/null && echo beside
echo x > file 2>/dev/null && echo file
true"#;
        let mut lnk = project.lnk(&["run", "--yes", "--spec"]);
        let path = format!("{}:/usr/bin:/bin", bin.display());
        lnk.arg(&file).env("PATH", path);
        lnk.args(["--", "/bin/bash", "-c", tries]).output().unwrap()
    };
    let refused = run("");
    let said = String::from_utf8_lossy(&refused.stderr);
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(!refused.status.success(), "{said}");
    assert!(
        said.contains("on your PATH") && said.contains("--files.keep"),
        "{said}"
    );
    let kept = run("keep = [\"~/app/.venv/bin\"]\n");
    let said = String::from_utf8_lossy(&kept.stdout);
    let err = String::from_utf8_lossy(&kept.stderr);
    assert_eq!(
        said.lines().collect::<Vec<_>>(),
        ["yours", "beside", "file"],
        "{err}"
    );
    // Named by a flag alone, and with its dot files opened, as well.
    let flags = ["--files.keep", ".venv/bin", "--files.write_dot_files", "."];
    let tried = project.run(
        &flags,
        "echo x > .venv/bin/tool 2>/dev/null && echo written; true",
    );
    assert_eq!(tried, "");
    assert_eq!(
        std::fs::read_to_string(bin.join("tool")).unwrap(),
        "yours\n"
    );
}

#[test]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn git_reads_a_closed_repository_and_commits_in_an_opened_one() {
    if !link_test_kit::gate::sandbox_with_landlock()
        || !link_test_kit::gate::program("/usr/bin/git", &["--version"])
    {
        return;
    }
    let project = Project::new("repo");
    std::fs::remove_dir_all(project.dir.join(".git")).unwrap();
    let outside = |args: &[&str]| {
        let status = Command::new("/usr/bin/git")
            .args(["-c", "user.name=a", "-c", "user.email=a@b"])
            .args(args)
            .current_dir(&project.dir)
            .env("HOME", &project.home)
            .status()
            .unwrap();
        assert!(status.success(), "{args:?}");
    };
    outside(&["init", "-q"]);
    std::fs::write(project.dir.join("a"), "a\n").unwrap();
    outside(&["add", "a"]);
    outside(&["commit", "-qm", "first"]);
    let tries = r#"
git status --short >/dev/null 2>&1 && echo status
git log --oneline >/dev/null 2>&1 && echo log
echo b > a
git -c user.name=a -c user.email=a@b commit -qam second >/dev/null 2>&1 && echo commit
true"#;
    let closed = project.run(&[], tries);
    assert_eq!(closed.lines().collect::<Vec<_>>(), ["status", "log"]);
    let opened = project.run(&["--files.write_dot_files", "."], tries);
    assert_eq!(
        opened.lines().collect::<Vec<_>>(),
        ["status", "log", "commit"]
    );
}

/// A box's clone stage, as the boxes' guide writes it: `git clone` into
/// the empty folder it writes finds the placeholder `.git` there and
/// stops, unless the stage names the folder in `write_dot_files`.
#[test]
fn a_clone_stage_clones_only_where_it_writes_dot_files() {
    if !link_test_kit::gate::sandbox_with_landlock()
        || !link_test_kit::gate::program("/usr/bin/git", &["--version"])
    {
        return;
    }
    let project = Project::new("clone");
    let source = project.root.join("source");
    std::fs::create_dir_all(&source).unwrap();
    let git = |args: &[&str]| {
        let status = link_test_kit::env::command("/usr/bin/git", &project.home)
            .args(["-c", "user.name=a", "-c", "user.email=a@b"])
            .args(args)
            .current_dir(&source)
            .status()
            .unwrap();
        assert!(status.success(), "{args:?}");
    };
    git(&["init", "-q"]);
    std::fs::write(source.join("a"), "a\n").unwrap();
    git(&["add", "a"]);
    git(&["commit", "-qm", "first"]);
    std::fs::remove_dir_all(project.dir.join(".git")).unwrap();
    std::fs::remove_dir_all(project.dir.join(".husky")).unwrap();
    let read = source.display().to_string();
    let clone = format!("git clone -q {read} . 2>/dev/null && echo cloned; true");
    let closed = project.run(&["--files.read", &read], &clone);
    assert_eq!(closed, "", "cloned past the placeholder .git");
    assert!(!project.dir.join("a").exists());
    let opened = project.run(
        &["--files.read", &read, "--files.write_dot_files", "."],
        &clone,
    );
    assert_eq!(opened.trim(), "cloned");
    assert!(project.dir.join(".git/HEAD").is_file());
    assert_eq!(
        std::fs::read_to_string(project.dir.join("a")).unwrap(),
        "a\n"
    );
}

#[test]
fn a_project_without_a_repository_cant_get_one() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let project = Project::new("bare");
    std::fs::remove_dir_all(project.dir.join(".git")).unwrap();
    let tried = project.run(
        &[],
        "mkdir -p .git/hooks 2>/dev/null; echo x > .git/config 2>/dev/null && echo made; true",
    );
    assert_eq!(tried, "");
    // Its placeholder, an empty .git, went with the run.
    assert!(!project.dir.join(".git").exists());
}

#[test]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn a_placeholder_stays_while_another_run_holds_it() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let project = Project::new("held");
    let vscode = project.dir.join(".vscode");
    // A long run, which tries .vscode after a short one has ended.
    let long = project
        .lnk(&[
            "run",
            "--commands.toolchains",
            "shell",
            "--commands.toolchains",
            "git",
            "--files.write",
            ".",
            "--",
            "/bin/bash",
            "-c",
            "sleep 3; { echo x > .vscode/tasks.json; } 2>/dev/null && echo wrote; true",
        ])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let start = std::time::Instant::now();
    while !vscode.is_dir() && start.elapsed().as_secs() < 10 {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(vscode.is_dir(), "the long run's placeholder");
    assert_eq!(project.run(&[], "true"), "");
    assert!(vscode.is_dir(), "removed while the long run holds it");
    let out = long.wait_with_output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "", "it wrote .vscode");
    assert!(!vscode.exists(), "left after both");
}

#[test]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn what_a_killed_run_left_goes_with_the_next() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let project = Project::new("killed");
    let idea = project.dir.join(".idea");
    let mut killed = project
        .lnk(&[
            "run",
            "--commands.toolchains",
            "shell",
            "--commands.toolchains",
            "git",
            "--files.write",
            ".",
            "--",
            "/bin/sleep",
            "30",
        ])
        .spawn()
        .unwrap();
    // Killed once its placeholder is listed, not merely made: the run
    // makes it, then lists it, in one step under the list's lock, and
    // one killed between the two left nothing for the next to find.
    let list = project.home.join(".lnk/safe/sandboxes/placeholders.json");
    link_test_kit::wait::eventually(
        "the run's .idea placeholder listed",
        std::time::Duration::from_secs(10),
        || {
            let listed = std::fs::read_to_string(&list).unwrap_or_default();
            (idea.is_dir() && listed.contains(&*idea.to_string_lossy())).then_some(())
        },
    );
    // Every process of the run, the one holding the placeholders too.
    let _ = Command::new("pkill")
        .args([
            "-KILL",
            "-f",
            &format!("placeholders --dir {}", project.home.display()),
        ])
        .status();
    let _ = killed.kill();
    let _ = killed.wait();
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(idea.is_dir(), "a run killed outright can't remove its own");
    let before = std::fs::read_to_string(&list).unwrap_or_default();
    assert_eq!(project.run(&[], "true"), "");
    let after = std::fs::read_to_string(&list).unwrap_or_default();
    assert!(
        !idea.exists(),
        "the next run to end removes it: {before} then {after}"
    );
}

#[test]
fn a_link_where_a_dot_file_goes_is_refused() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let project = Project::new("link");
    let elsewhere = project.root.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, project.dir.join(".vscode")).unwrap();
    let output = project
        .lnk(&[
            "run",
            "--commands.toolchains",
            "shell",
            "--commands.toolchains",
            "git",
            "--files.write",
            ".",
            "--",
            "/bin/true",
        ])
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success() && err.contains("is a link"),
        "{err}"
    );
    // A refusal, whose Next is this run with the folder opened.
    let next = err
        .split_once("Next")
        .is_some_and(|(_, after)| after.contains("--files.write_dot_files ~/app -- /bin/true"));
    assert!(next && !err.contains("Report it"), "{err}");
    // Opened, the link is the sandbox's to write through, as before.
    let output = project
        .lnk(&[
            "run",
            "--commands.toolchains",
            "shell",
            "--commands.toolchains",
            "git",
            "--files.write",
            ".",
            "--files.write_dot_files",
            ".",
            "--",
            "/bin/true",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
}

#[test]
fn check_tries_them_closed_and_opened() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let project = Project::new("check");
    let check = |args: &[&str]| {
        let output = project.lnk(args).output().unwrap();
        let out = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(output.status.success(), "{out}");
        out
    };
    let closed = check(&["check", "--files.write", ".", "--dot-files-closed", "."]);
    assert!(closed.contains("~/app/.git"), "{closed}");
    let opened = check(&[
        "check",
        "--files.write",
        ".",
        "--files.write_dot_files",
        ".",
        "--dot-files-open",
        ".",
    ]);
    assert!(opened.contains("~/app/.envrc"), "{opened}");
    // Asked open where it's closed: not as asked.
    let output = project
        .lnk(&["check", "--files.write", ".", "--dot-files-open", "."])
        .output()
        .unwrap();
    assert!(!output.status.success());
    // The repository is as it was.
    assert!(project.dir.join(".git/config").is_file());
    let left: Vec<_> = std::fs::read_dir(&project.dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("lnk-check"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

/// In an agent's Home, Link's own data folder, nothing is made where a
/// dot file isn't: the program sees no placeholder, may make one, and
/// what it made is out of its owner's tools' way when its run ends.
#[test]
fn in_an_agents_home_nothing_is_made_and_what_a_program_made_is_swept() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let project = Project::new("swept");
    let home = project.home.join("Link/Agents/main/home");
    std::fs::create_dir_all(&home).unwrap();
    let mut command = project.lnk(&[
        "run",
        "--commands.toolchains",
        "shell",
        "--commands.toolchains",
        "git",
        "--files.write",
        ".",
        "--",
        "/bin/bash",
        "-c",
        "ls -A; mkdir -p .git/hooks .vscode .idea && echo x > .git/hooks/pre-commit \
         && echo x > .envrc && echo made",
    ]);
    let output = command.current_dir(&home).output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(stdout.trim(), "made", "no placeholder seen inside");
    let left: Vec<_> = std::fs::read_dir(&home)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(left, [".lnk"], "swept when the run ended");
    let kept = home.join(".lnk/kept");
    assert!(kept.join("dot-git/hooks/pre-commit").is_file() && kept.join("dot-envrc").is_file());
    // What held nothing isn't kept.
    assert_eq!(std::fs::read_dir(kept).unwrap().count(), 2);
}

/// An agent asked to start a project makes a repository at the top of its
/// folder, and goes on with it from one command to the next, two at once too.
/// None of it is ever where its owner's tools would run it once the command
/// that made it ends, and the command that's said copies its history.
#[test]
fn a_repository_an_agent_makes_in_its_home_is_there_for_its_next_command() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let project = Project::new("made-in-home");
    let work = project.home.join("Link/Agents/main/home/work");
    std::fs::create_dir_all(&work).unwrap();
    let command = |script: &str| {
        let mut command = project.lnk(&["run", "--commands.toolchains", "shell"]);
        command
            .args(["--commands.toolchains", "git", "--files.write", "."])
            .args(["--", "/bin/bash", "-c", script])
            .current_dir(&work);
        command
    };
    let run = |script: &str| {
        let output = command(script).output().unwrap();
        let said = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(output.status.success(), "{script}: {said}");
        (String::from_utf8_lossy(&output.stdout).into_owned(), said)
    };
    let clone_in = |said: &str| {
        let line = said.lines().find(|line| line.contains("git clone"));
        let line = line.unwrap().trim().split("   ").next();
        line.unwrap().to_string()
    };
    let hidden = || {
        for name in [".git", ".envrc"] {
            assert!(!work.join(name).exists(), "{name} left where it's run");
        }
    };
    let commit = "git add file && git -c user.name=a -c user.email=a@example.com commit -qm";
    let (_, said) = run(&format!(
        "echo hi > file && git init -q . && {commit} first && echo x > .envrc \
         && echo 'echo ran' > .git/hooks/post-commit && git config advice.ignoredHook false"
    ));
    hidden();
    let copies = clone_in(&said);

    // Its history, its hooks and its other files, in a second command.
    let (out, said) = run(&format!(
        "cat .envrc .git/hooks/post-commit && echo more >> file && {commit} second 2>&1 && git log --format=%s \
         && git status --short && ls -A .lnk/kept && git branch other && mv .git moved 2>/dev/null || echo stays"
    ));
    assert_eq!(out, "x\necho ran\nsecond\nfirst\n?? .envrc\nstays\n");
    assert_eq!(said, "", "said once, by the one that made it");
    hidden();

    // While one goes on, another sees what it commits, and ends without
    // taking it away. Outside, only something empty is there.
    let mut first = command(&format!(
        "echo 3 >> file && {commit} third >/dev/null && echo ready && read -r _ \
         && git log -1 --format=%s"
    ));
    let mut first = first
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = std::io::BufRead::lines(std::io::BufReader::new(first.stdout.take().unwrap()));
    assert_eq!(lines.next().unwrap().unwrap(), "ready");
    let shown = std::fs::read_dir(work.join(".git")).unwrap().count();
    assert_eq!(shown, 0, "its owner's tools see it");
    run(&format!("echo 4 >> file && {commit} fourth"));
    let mut go = first.stdin.take().unwrap();
    std::io::Write::write_all(&mut go, b"\n").unwrap();
    assert_eq!(lines.next().unwrap().unwrap(), "fourth");
    assert!(first.wait().unwrap().success());
    hidden();

    // The command it gives its owner works in a folder of theirs, names none
    // of the agent's to write in, and copies no hook.
    let mine = project.home.join("mine");
    std::fs::create_dir(&mine).unwrap();
    let copy = |copies: &str| {
        let to = copies.rsplit(' ').next().unwrap();
        assert!(!to.contains('/'), "{copies}");
        let mut shell = link_test_kit::env::command("/bin/sh", &project.home);
        let copied = shell.args(["-c", copies]).current_dir(&mine).status();
        assert!(copied.unwrap().success(), "{copies}");
        mine.join(to)
    };
    let back = copy(&copies);
    let log = std::fs::read_to_string(back.join("file")).unwrap();
    assert_eq!(log, "hi\nmore\n3\n4\n");
    assert!(!back.join(".git/hooks/post-commit").exists());

    // Emptied by its agent, it's gone for good, and another may be made.
    run("rm -rf .git 2>/dev/null; : > .envrc");
    assert!(!work.join(".lnk").exists());
    // Its command works too, beside the first copy.
    let (_, said) = run(&format!(
        "test ! -e .git && git init -q . && {commit} again"
    ));
    copy(&clone_in(&said));
}

/// What a program does to its folder's mode changes nothing the next run
/// keeps read only there, nor what the run it's in does.
#[test]
fn a_program_cant_open_its_dot_files_by_its_folders_mode() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let project = Project::new("mode");
    let tries = ["envrc", "file"];
    let during = project.run(&[], &format!("chmod 1777 .\n{TRIES}"));
    assert_eq!(during.lines().collect::<Vec<_>>(), tries, "during");
    std::fs::remove_file(project.dir.join(".envrc")).unwrap();
    let after = project.run(&[], TRIES);
    assert_eq!(after.lines().collect::<Vec<_>>(), tries, "after");
}

/// A program that closes its folder to reading hides nothing in it from
/// the next run: your repository in an agent's Home stays read only and
/// is never removed, and the run starts.
#[test]
fn a_repository_outlives_a_folder_closed_to_reading() {
    if !link_test_kit::gate::ordinary() || !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let project = Project::new("closed-between");
    let home = project.home.join("Link/Agents/main/home");
    let inner = home.join("notes/app");
    for folder in [&home, &inner] {
        std::fs::create_dir_all(folder.join(".git/hooks")).unwrap();
        std::fs::write(folder.join(".git/config"), "[core]\n").unwrap();
    }
    let run = |script: String| {
        project
            .lnk(&["run", "--commands.toolchains", "shell"])
            .arg("--files.write")
            .arg(&home)
            .arg("--files.write")
            .arg(&inner)
            .args(["--", "/bin/bash", "-c", &script])
            .output()
            .unwrap()
    };
    let (outer, between) = (home.display(), home.join("notes"));
    let closed = run(format!(
        "chmod 000 '{0}/app' '{0}' '{outer}'",
        between.display()
    ));
    let second = run(format!(
        "chmod 755 '{outer}' '{0}' '{0}/app'
         for at in '{outer}' '{0}/app'; do echo x >> \"$at/.git/config\" && echo wrote; done
         echo ran",
        between.display()
    ));
    let said = |output: &std::process::Output| {
        [&output.stdout[..], &output.stderr[..]]
            .map(String::from_utf8_lossy)
            .concat()
    };
    assert!(closed.status.success(), "{}", said(&closed));
    let printed = String::from_utf8_lossy(&second.stdout);
    assert_eq!(printed.trim(), "ran", "{}", said(&second));
    for folder in [&home, &inner] {
        let config = std::fs::read_to_string(folder.join(".git/config")).unwrap();
        assert_eq!(config, "[core]\n", "{}", folder.display());
    }
}

/// The mode of the folder at `path`.
fn mode_of(path: &std::path::Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    path.symlink_metadata().unwrap().permissions().mode() & 0o7777
}

/// A closed folder is opened again only for a run that's been checked: not
/// for one refused, and never by `check`, which names it instead.
#[test]
fn a_closed_folder_is_opened_only_for_a_run_that_starts() {
    use std::os::unix::fs::PermissionsExt;
    if !link_test_kit::gate::ordinary() || !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let project = Project::new("closed-first");
    let settings = project.home.join(".lnk");
    let closed = |args: &[&str]| {
        let mode = |bits| std::fs::set_permissions(&project.dir, PermissionsExt::from_mode(bits));
        mode(0o000).unwrap();
        let output = project
            .lnk(args)
            .current_dir(&project.home)
            .output()
            .unwrap();
        let left = mode_of(&project.dir);
        mode(0o755).unwrap();
        let said = [&output.stdout[..], &output.stderr[..]]
            .map(String::from_utf8_lossy)
            .concat();
        (left, output.status.success(), said)
    };
    let shell = ["--commands.toolchains", "shell", "--files.write", "app"];
    let settings = settings.display().to_string();
    let refused = [
        &["run"][..],
        &shell,
        &["--files.write", &settings, "--", "true"],
    ]
    .concat();
    let (left, ran, said) = closed(&refused);
    assert_eq!((left, ran), (0o000, false), "refused: {said}");
    let (left, passed, said) = closed(&[&["check"][..], &shell].concat());
    assert_eq!((left, passed), (0o000, false), "check: {said}");
    assert!(said.contains("app is closed to its owner"), "{said}");
    let (left, ran, said) = closed(&[&["run"][..], &shell, &["--", "true"]].concat());
    assert_eq!((left, ran), (0o700, true), "run: {said}");
}

/// A program can't keep the next run from starting by closing a folder on
/// the way to its hooks, or to what it may only read.
#[test]
fn a_folder_closed_on_the_way_stops_no_run() {
    if !link_test_kit::gate::ordinary() || !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let project = Project::new("closed-way");
    let (scripts, docs) = (project.dir.join("scripts"), project.dir.join("docs"));
    std::fs::create_dir_all(scripts.join("hooks")).unwrap();
    std::fs::create_dir_all(docs.join("read")).unwrap();
    std::fs::write(docs.join("read/kept"), "kept\n").unwrap();
    std::fs::write(
        project.dir.join(".git/config"),
        "[core]\n\thooksPath = scripts/hooks\n",
    )
    .unwrap();
    let read = ["--files.read", "docs/read"];
    assert_eq!(
        project.run(&read, "chmod 000 scripts docs; echo closed"),
        "closed\n"
    );
    let tries = "echo x > scripts/hooks/pre-commit 2>/dev/null && echo hook
        cat docs/read/kept
        chmod 755 scripts docs && echo x > scripts/file && echo ran";
    assert_eq!(project.run(&read, tries), "kept\nran\n");
}

/// A repository kept beside its `.git` file is read only, and git works in
/// it, just as with an ordinary `.git`: read where it's closed, and
/// committed to where its folder is opened.
#[test]
fn git_works_alike_in_a_repository_beside_its_git_file() {
    if !link_test_kit::gate::sandbox_with_landlock()
        || !link_test_kit::gate::program("/usr/bin/git", &["--version"])
    {
        return;
    }
    let told = |beside: bool| {
        let project = Project::new(if beside { "beside" } else { "ordinary" });
        std::fs::remove_dir_all(project.dir.join(".git")).unwrap();
        std::fs::remove_dir_all(project.dir.join(".husky")).unwrap();
        let git = |args: &[&str]| {
            let done = link_test_kit::env::command("/usr/bin/git", &project.home)
                .args(args)
                .current_dir(&project.dir)
                .status()
                .unwrap();
            assert!(done.success(), "git {args:?}");
        };
        match beside {
            true => git(&["init", "-q", "--separate-git-dir", ".bare"]),
            false => git(&["init", "-q"]),
        }
        git(&[
            "-c",
            "user.name=a",
            "-c",
            "user.email=a@b.c",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "one",
        ]);
        let at = if beside { ".bare" } else { ".git" };
        let script = format!(
            "git log --format=%s
             echo x > {at}/hooks/pre-commit 2>/dev/null && echo hook
             echo x >> {at}/config 2>/dev/null && echo config
             mv {at} moved 2>/dev/null && echo moved && mv moved {at}
             echo y > file; git add file 2>/dev/null && echo added
             git -c user.name=a -c user.email=a@b.c commit -qm two 2>/dev/null && echo committed
             true"
        );
        let closed = project.run(&[], &script);
        let opened = "git -c user.name=a -c user.email=a@b.c commit -q --allow-empty -m three && git log --format=%s";
        (
            closed,
            project.run(&["--files.write_dot_files", "."], opened),
        )
    };
    let ordinary = told(false);
    assert_eq!(ordinary, ("one\n".into(), "three\none\n".into()));
    assert_eq!(told(true), ordinary);
}

/// A link a program leaves where a hook manager's settings go doesn't
/// stop the next run, which says so and leaves it. One that was there
/// before any run is yours, and still refused.
#[test]
fn a_link_a_run_left_for_a_hook_manager_stops_no_run() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let project = Project::new("hook-link");
    let link = project.dir.join("lefthook.yml");
    assert_eq!(
        project.run(&[], "ln -s elsewhere lefthook.yml && echo made"),
        "made\n"
    );
    let run = || {
        project
            .lnk(&[
                "run",
                "--commands.toolchains",
                "shell",
                "--files.write",
                ".",
                "--",
                "true",
            ])
            .output()
            .unwrap()
    };
    for _ in 0..2 {
        let next = run();
        let said = String::from_utf8_lossy(&next.stderr);
        assert!(next.status.success(), "{said}");
        assert!(said.contains("lefthook.yml"), "{said}");
    }
    // One it left before, made again, is a run's too.
    assert_eq!(
        project.run(&[], "ln -sfn another lefthook.yml && echo made"),
        "made\n"
    );
    let next = run();
    let said = String::from_utf8_lossy(&next.stderr);
    assert!(next.status.success(), "{said}");
    assert!(link.is_symlink(), "it was removed");
    std::fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink("yours", &link).unwrap();
    let yours = run();
    let said = String::from_utf8_lossy(&yours.stderr);
    assert!(
        !yours.status.success() && said.contains("is a link"),
        "{said}"
    );
}
