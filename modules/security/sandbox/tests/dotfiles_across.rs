//! What git reads and runs from a folder that holds more than a project's
//! own `.git`: a folder that is a repository itself, one that another
//! folder's settings lead to, and folders given inside each other.

use std::path::Path;

use crate::dotfiles::Project;

/// What git run outside, in `folder`, prints; None where it fails.
fn git(project: &Project, folder: &Path, args: &[&str]) -> Option<String> {
    let output = link_test_kit::env::command("/usr/bin/git", &project.home)
        .args(["-c", "user.name=a", "-c", "user.email=a@example.invalid"])
        .args(args)
        .current_dir(folder)
        .output()
        .unwrap();
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Skips where no sandbox runs here, or there's no git.
pub(crate) fn skips() -> bool {
    !link_test_kit::gate::sandbox_with_landlock()
        || !link_test_kit::gate::program("/usr/bin/git", &["--version"])
}

/// A folder with no repository stays none to git, which would take one
/// from the folder's own top, and from any folder below it.
#[test]
fn a_folder_with_no_repository_is_made_none() {
    if skips() {
        return;
    }
    let project = Project::new("made-bare");
    for gone in [".git", ".husky"] {
        std::fs::remove_dir_all(project.dir.join(gone)).unwrap();
    }
    let below = project.dir.join("notes");
    std::fs::create_dir(&below).unwrap();
    let tries = "mkdir objects refs
        rmdir HEAD 2>/dev/null; mv HEAD moved 2>/dev/null
        echo 'ref: refs/heads/main' > HEAD 2>/dev/null && echo head
        echo '[core]' > config && echo ran";
    assert_eq!(project.run(&[], tries), "ran\n");
    for folder in [&project.dir, &below] {
        assert_eq!(git(&project, folder, &["rev-parse", "--git-dir"]), None);
    }
    assert!(!project.dir.join("HEAD").exists(), "left behind");
}

/// A folder that is a repository itself keeps what git reads and runs, and
/// is still pushed to. What wasn't there is gone after.
#[test]
fn a_folder_that_is_a_repository_keeps_what_git_runs() {
    if skips() {
        return;
    }
    let project = Project::new("bare");
    for gone in [".git", ".husky"] {
        std::fs::remove_dir_all(project.dir.join(gone)).unwrap();
    }
    git(&project, &project.dir, &["init", "-q", "--bare", "."]).unwrap();
    let work = project.home.join("work");
    git(&project, &project.home, &["init", "-q", "work"]).unwrap();
    git(
        &project,
        &work,
        &["commit", "-q", "--allow-empty", "-m", "one"],
    )
    .unwrap();
    let tries = "for at in HEAD config config.worktree commondir hooks/pre-receive; do
            echo x >> $at 2>/dev/null && echo $at
            mv $at moved 2>/dev/null && echo moved $at
        done
        mv hooks moved 2>/dev/null && echo moved hooks
        git push -q . HEAD:refs/heads/other 2>/dev/null
        git rev-parse --is-bare-repository
        echo x > description && echo ran";
    let before = std::fs::read_to_string(project.dir.join("config")).unwrap();
    assert_eq!(project.run(&[], tries), "true\nran\n");
    let after = std::fs::read_to_string(project.dir.join("config")).unwrap();
    assert_eq!(after, before);
    for made in ["commondir", "config.worktree"] {
        assert!(!project.dir.join(made).exists(), "{made} left behind");
    }
    let into = project.dir.display().to_string();
    git(
        &project,
        &work,
        &["push", "-q", &into, "HEAD:refs/heads/main"],
    )
    .unwrap();
}

/// What one folder's settings name in another it writes is kept there: a
/// hooks folder, a file they include, and the repository a `.git` file
/// leads to.
#[test]
fn what_one_folder_names_in_another_is_kept() {
    if skips() {
        return;
    }
    let project = Project::new("named-across");
    let tools = project.home.join("tools");
    for folder in ["hooks", "store/hooks"] {
        std::fs::create_dir_all(tools.join(folder)).unwrap();
    }
    std::fs::write(tools.join("more"), "").unwrap();
    std::fs::write(
        project.dir.join(".git/config"),
        "[core]\n\thooksPath = ../tools/hooks\n[include]\n\tpath = ../../tools/more\n",
    )
    .unwrap();
    let write = ["--files.write", "../tools"];
    let tries = "echo x > ../tools/hooks/pre-commit 2>/dev/null && echo hook
        mv ../tools/hooks ../tools/moved 2>/dev/null && echo moved
        echo x > ../tools/more 2>/dev/null && echo include
        echo x > ../tools/store/hooks/pre-commit 2>/dev/null && echo store
        echo x > ../tools/file && echo ran";
    assert_eq!(project.run(&write, tries), "store\nran\n");
    std::fs::remove_file(tools.join("store/hooks/pre-commit")).unwrap();
    std::fs::rename(project.dir.join(".git"), project.dir.join("was")).unwrap();
    std::fs::write(tools.join("store/HEAD"), "ref: refs/heads/main\n").unwrap();
    std::fs::write(project.dir.join(".git"), "gitdir: ../tools/store\n").unwrap();
    assert_eq!(
        project.run(&write, tries),
        "hook\nmoved\ninclude\nran\n",
        "as its .git file leads"
    );
}

/// What's hidden, and what's kept in a folder given inside another, stays
/// so where a folder above it is mounted for something else too.
#[test]
fn no_mount_opens_what_another_closed() {
    if skips() {
        return;
    }
    let project = Project::new("mounted-over");
    let names = |hooks: &str| {
        let text = format!("[core]\n\thooksPath = {hooks}\n");
        std::fs::write(project.dir.join(".git/config"), text).unwrap();
    };
    for folder in ["scripts/hooks", "scripts/private", "sub/hooks", "sub/.git"] {
        std::fs::create_dir_all(project.dir.join(folder)).unwrap();
    }
    std::fs::write(project.dir.join("scripts/private/held"), "held\n").unwrap();
    names("scripts/hooks");
    let hide = ["--files.hide", "scripts/private"];
    let tries = "cat scripts/private/held 2>/dev/null
        echo x > scripts/file && echo ran";
    assert_eq!(project.run(&hide, tries), "ran\n");
    names("sub/hooks");
    let tries = "echo x > sub/.git/config 2>/dev/null && echo config
        echo x > sub/hooks/pre-commit 2>/dev/null && echo hook
        echo x > sub/file && echo ran";
    // Whichever comes first.
    let inner = project.run(&["--files.write", "sub"], tries);
    assert_eq!(inner, "ran\n");
    let mut args = vec!["run", "--commands.toolchains", "shell"];
    args.extend(["--files.write", "sub", "--files.write", ".", "--"]);
    args.extend(["/bin/bash", "-c", tries]);
    let output = project.lnk(&args).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout), "ran\n");
}

/// The settings a variable names are read as git reads them, and a folder
/// that is where git finds its hooks, given by name, is written and said.
#[test]
fn settings_a_variable_names_are_read_and_a_given_hooks_folder_is_said() {
    if skips() {
        return;
    }
    let project = Project::new("named-by-variable");
    let hooks = project.dir.join("scripts");
    std::fs::create_dir(&hooks).unwrap();
    let settings = project.home.join("other");
    let text = format!("[core]\n\thooksPath = {}\n", hooks.display());
    std::fs::write(&settings, text).unwrap();
    std::fs::write(project.dir.join(".git/config"), "").unwrap();
    let tries = "echo x > scripts/pre-commit 2>/dev/null && echo hook; echo ran";
    let run = |flags: &[&str]| {
        let mut args = vec!["run", "--commands.toolchains", "shell"];
        args.extend(["--files.write", "."]);
        args.extend(flags);
        args.extend(["--", "/bin/bash", "-c", tries]);
        let mut command = project.lnk(&args);
        let output = command
            .env("GIT_CONFIG_GLOBAL", &settings)
            .output()
            .unwrap();
        [output.stdout, output.stderr].map(|out| String::from_utf8_lossy(&out).into_owned())
    };
    let [ran, said] = run(&[]);
    assert_eq!(ran, "ran\n", "{said}");
    let [ran, said] = run(&["--files.write", "scripts"]);
    assert_eq!(ran, "hook\nran\n", "{said}");
    assert!(said.contains("Git finds its hooks") && said.contains("scripts"));
}

/// A folder above one given inside another can't be moved aside, and made
/// again with a repository of the program's own.
#[test]
fn a_folder_given_inside_another_keeps_its_repository() {
    if skips() {
        return;
    }
    let project = Project::new("given-inside");
    std::fs::create_dir_all(project.dir.join("packages/web/.git/hooks")).unwrap();
    std::fs::write(project.dir.join(".git/config"), "").unwrap();
    let tries = "mv packages moved 2>/dev/null && mkdir -p packages/web/.git && echo made
        echo x > packages/web/file && echo x > packages/file && echo ran";
    let write = ["--files.write", "packages/web"];
    assert_eq!(project.run(&write, tries), "ran\n");
}

/// A sandbox writing `project` and still running: it ends once its input
/// does, and is killed outright where it's dropped.
pub(crate) struct Held(link_test_kit::ChildGroup);

impl Held {
    fn start(project: &Project) -> Self {
        Self::running(project, "echo up; cat")
    }

    /// One running `script`, which says `up` once it's to be waited for.
    pub(crate) fn running(project: &Project, script: &str) -> Self {
        use std::io::BufRead;
        let mut command = project.lnk(&[
            "run",
            "--commands.toolchains",
            "shell",
            "--files.write",
            ".",
            "--",
            "/bin/bash",
            "-c",
            script,
        ]);
        let pipe = std::process::Stdio::piped;
        let mut run =
            link_test_kit::ChildGroup::spawn(command.stdin(pipe()).stdout(pipe())).unwrap();
        let mut said = String::new();
        let out = run.take_stdout().unwrap();
        std::io::BufReader::new(out).read_line(&mut said).unwrap();
        assert_eq!(said, "up\n");
        Self(run)
    }

    pub(crate) fn end(mut self) {
        drop(self.0.take_stdin());
        let limit = std::time::Duration::from_secs(20);
        let status = link_test_kit::wait::eventually("the held sandbox to end", limit, || {
            self.0.try_status().unwrap()
        });
        assert!(status.success(), "{status}");
    }
}

/// A folder two sandboxes write stays no repository until both are done,
/// whichever ends first, and after one that was killed.
#[test]
fn a_folder_two_write_is_no_repository_while_either_runs() {
    if skips() {
        return;
    }
    let project = Project::new("two-write");
    for gone in [".git", ".husky"] {
        std::fs::remove_dir_all(project.dir.join(gone)).unwrap();
    }
    let head = project.dir.join("HEAD");
    for first_ends_first in [true, false] {
        let (first, second) = (Held::start(&project), Held::start(&project));
        let (ends, stays) = match first_ends_first {
            true => (first, second),
            false => (second, first),
        };
        ends.end();
        assert!(head.is_dir(), "gone under the other: {first_ends_first}");
        stays.end();
        assert!(!head.exists(), "left behind: {first_ends_first}");
    }
    // One killed leaves it, and the next to end takes it away.
    drop(Held::start(&project));
    assert!(head.is_dir(), "a killed run cleans nothing up");
    let next = Held::start(&project);
    assert!(head.is_dir());
    next.end();
    assert!(!head.exists(), "left by a killed run");
}

/// What's hidden in a folder it writes stays hidden from the next run too,
/// whatever this one does to the folders above it.
#[test]
fn what_is_hidden_stays_so_in_the_next_run() {
    if skips() {
        return;
    }
    let project = Project::new("hidden-next");
    let private = project.dir.join("scripts/private");
    std::fs::create_dir_all(&private).unwrap();
    std::fs::write(private.join("held"), "held\n").unwrap();
    std::fs::write(project.dir.join(".git/config"), "").unwrap();
    let hide = ["--files.hide", "scripts/private"];
    let moves = "mv scripts moved 2>/dev/null && mkdir -p scripts/private && echo moved
        chmod 000 scripts && echo closed";
    assert_eq!(project.run(&hide, moves), "closed\n");
    let looks = "chmod 755 scripts moved 2>/dev/null
        cat scripts/private/held moved/private/held 2>/dev/null
        echo x > scripts/file && echo ran";
    assert_eq!(project.run(&hide, looks), "ran\n");
    assert_eq!(
        std::fs::read_to_string(private.join("held")).unwrap(),
        "held\n"
    );
}

/// A second lefthook file in your own project is never thrown away: it's
/// put aside, with the command that brings it back.
#[test]
fn a_file_set_aside_is_named_and_comes_back() {
    if skips() {
        return;
    }
    let project = Project::new("set-aside");
    let local = project.dir.join("lefthook-local.yml");
    std::fs::write(project.dir.join("lefthook.yml"), "").unwrap();
    std::fs::write(project.dir.join(".lefthook-local.json"), "{}").unwrap();
    let output = project
        .lnk(&[
            "run",
            "--commands.toolchains",
            "shell",
            "--files.write",
            ".",
            "--",
            "/bin/bash",
            "-c",
            "echo mine > lefthook-local.yml",
        ])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    assert!(!local.exists(), "left for lefthook to read");
    let aside = project
        .home
        .join(".lnk/safe/sandboxes/set-aside/1/lefthook-local.yml");
    assert_eq!(std::fs::read_to_string(&aside).unwrap(), "mine\n");
    let back = format!("mv -n {} {}", aside.display(), local.display());
    assert!(
        said.lines().any(|line| line.contains(&back)),
        "{back} in {said}"
    );
}

/// The command `lnk-sandbox wrap` answers with, as a service's is saved: a
/// sandbox writing `project`, with `hide` hidden, running `script`.
pub(crate) fn saved(project: &Project, hide: &[&Path], script: &str) -> std::process::Command {
    saved_reading(project, hide, &[], script)
}

/// [`saved`], for a sandbox that reads `read` too.
pub(crate) fn saved_reading(
    project: &Project,
    hide: &[&Path],
    read: &[&Path],
    script: &str,
) -> std::process::Command {
    use std::io::Write;
    use std::process::Stdio;
    let mut wrap = project
        .lnk(&["wrap"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let request = serde_json::json!({
        "confinement": {
            "name": "saved", "write": [project.dir], "read": read, "hide": hide,
            "commands": "any", "net": "closed"
        },
        "argv": ["/bin/bash", "-c", script]
    });
    let mut asked = wrap.stdin.take().unwrap();
    asked.write_all(request.to_string().as_bytes()).unwrap();
    drop(asked);
    let answer = wrap.wait_with_output().unwrap();
    assert!(answer.status.success());
    let answer: serde_json::Value = serde_json::from_slice(&answer.stdout).unwrap();
    let argv: Vec<String> = serde_json::from_value(answer["argv"].clone()).unwrap();
    let mut command = link_test_kit::env::command(&argv[0], &project.home);
    command.args(&argv[1..]).current_dir(&project.dir);
    command
}

/// What a saved command printed, which had to start.
pub(crate) fn printed(command: &mut std::process::Command) -> String {
    let output = command.output().unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// A command saved while another sandbox ran starts once that one is done,
/// each time, and holds its folder as that one did; what it hides stays
/// hidden though it closes the folder above.
#[test]
fn a_saved_command_starts_and_holds_each_time() {
    if skips() {
        return;
    }
    let project = Project::new("saved-beside");
    for gone in [".git", ".husky"] {
        std::fs::remove_dir_all(project.dir.join(gone)).unwrap();
    }
    let private = project.dir.join("scripts/private");
    std::fs::create_dir_all(&private).unwrap();
    std::fs::write(private.join("held"), "held\n").unwrap();
    let other = Held::start(&project);
    let tries = "rmdir HEAD 2>/dev/null && echo removed
        chmod 755 scripts; cat scripts/private/held 2>/dev/null
        chmod 000 scripts; echo ran";
    let mut command = saved(&project, &[&private], tries);
    other.end();
    for _ in 0..2 {
        assert_eq!(printed(&mut command), "ran\n");
        assert!(!project.dir.join("HEAD").exists(), "left behind");
    }
}

/// A link a run leaves where a hook manager's settings go frees no folder
/// above what's hidden, or above one given inside, for the next to move.
#[test]
fn a_link_a_run_leaves_frees_nothing_for_the_next() {
    if skips() {
        return;
    }
    let project = Project::new("link-frees");
    let private = project.dir.join("scripts/a/private");
    std::fs::create_dir_all(&private).unwrap();
    std::fs::create_dir_all(project.dir.join("packages/web")).unwrap();
    std::fs::write(private.join("held"), "held\n").unwrap();
    std::fs::write(project.dir.join(".git/config"), "").unwrap();
    let flags = [
        "--files.hide",
        "scripts/a/private",
        "--files.write",
        "packages/web",
    ];
    for leads in ["scripts", "packages"] {
        let link = format!("ln -s {leads} lefthook.yml && echo linked");
        assert_eq!(project.run(&flags, &link), "linked\n");
        let moves = "mv scripts moved 2>/dev/null && mkdir -p scripts/a/private && echo moved
            mv packages others 2>/dev/null && mkdir -p packages/web && echo moved; true";
        assert_eq!(project.run(&flags, moves), "", "{leads}");
        let looks = "cat scripts/a/private/held moved/a/private/held 2>/dev/null; echo ran";
        assert_eq!(project.run(&flags, looks), "ran\n");
        std::fs::remove_file(project.dir.join("lefthook.yml")).unwrap();
    }
}

/// A command saved before what it hides is there hides it from the first
/// start that finds it, and holds the folders above it then.
#[test]
fn a_saved_command_hides_what_is_made_since() {
    if skips() {
        return;
    }
    let project = Project::new("saved-before");
    let private = project.dir.join("scripts/private");
    std::fs::create_dir(project.dir.join("scripts")).unwrap();
    let tries = "cat scripts/private/held 2>/dev/null
        mv scripts moved 2>/dev/null && mv moved scripts && echo moved; echo ran";
    let mut command = saved(&project, &[&private], tries);
    assert_eq!(printed(&mut command), "ran\n");
    assert!(!private.exists(), "made where nothing was");
    std::fs::create_dir(&private).unwrap();
    std::fs::write(private.join("held"), "held\n").unwrap();
    assert_eq!(printed(&mut command), "ran\n");
}

/// A file is hidden as a folder is, and one a program makes where a hidden
/// folder would be never stops the next start.
#[test]
fn a_file_is_hidden_as_a_folder_is() {
    if skips() {
        return;
    }
    let project = Project::new("hidden-file");
    std::fs::write(project.dir.join("secret"), "held\n").unwrap();
    let hide = ["--files.hide", "secret", "--files.hide", "later"];
    let tries = "cat secret 2>/dev/null; echo x > secret 2>/dev/null
        rm -f secret 2>/dev/null; mv secret moved 2>/dev/null
        cat later 2>/dev/null; echo made > later 2>/dev/null; echo ran";
    assert_eq!(project.run(&hide, tries), "ran\n");
    assert_eq!(project.run(&hide, tries), "ran\n");
    let made = std::fs::read_to_string(project.dir.join("later")).unwrap();
    assert_eq!(made, "made\n");
    let held = std::fs::read_to_string(project.dir.join("secret")).unwrap();
    assert_eq!(held, "held\n");
}

/// Nothing a program makes is left for lefthook to read once the run ends,
/// by any of its names, those it would read before yours among them.
#[test]
fn no_lefthook_file_is_left_by_a_run() {
    if skips() {
        return;
    }
    let project = Project::new("second-names");
    std::fs::write(project.dir.join("lefthook.toml"), "").unwrap();
    let made = "echo x > lefthook.yml; echo x > lefthook-local.json; echo x > .lefthook-local.toml
        mkdir -p .lefthook-local/pre-commit; echo x > lefthook-local.yml 2>/dev/null; echo ran";
    assert_eq!(project.run(&[], made), "ran\n");
    let left = std::fs::read_dir(&project.dir).unwrap();
    let left = left.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let left: Vec<_> = left.filter(|name| name.contains("lefthook")).collect();
    assert_eq!(left, ["lefthook.toml"]);
}
