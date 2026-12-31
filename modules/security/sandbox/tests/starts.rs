//! What a sandbox's start finds, and what it makes of it: decided anew each
//! time, a saved command's too, whatever was there as it was saved.

use crate::dotfiles::Project;
use crate::dotfiles_across::{Held, printed, saved, skips};

/// What runs outside is never made where it's hidden and isn't there: a dot
/// file, a hooks folder git's settings name, and a folder above that.
#[test]
fn a_hidden_path_that_isnt_there_is_never_made_to_run_outside() {
    if skips() {
        return;
    }
    let project = Project::new("hidden-gone");
    let named = "[core]\n\thooksPath = tools/hooks\n";
    std::fs::write(project.dir.join(".git/config"), named).unwrap();
    for (hidden, at) in [
        (".vscode", ".vscode"),
        (".idea", ".idea"),
        ("tools", "tools/hooks"),
        ("tools/hooks", "tools/hooks"),
        (".git", ".git"),
    ] {
        if hidden == ".git" {
            std::fs::rename(project.dir.join(".git"), project.home.join("was")).unwrap();
        }
        let tries = format!("mkdir -p {at} 2>/dev/null; echo x > {at}/made 2>/dev/null; echo ran");
        assert_eq!(project.run(&["--files.hide", hidden], &tries), "ran\n");
        assert!(!project.dir.join(hidden).exists(), "{hidden} left behind");
        let mut command = saved(&project, &[&project.dir.join(hidden)], &tries);
        assert_eq!(printed(&mut command), "ran\n");
        assert!(!project.dir.join(hidden).exists(), "{hidden}, saved");
    }
}

/// What a killed run left is taken away before the next one's start looks,
/// and nothing that ends beside that one takes a mount from it.
#[test]
fn what_a_killed_run_left_is_gone_before_the_next_is_on() {
    if skips() {
        return;
    }
    let project = Project::new("killed-under");
    std::fs::write(project.dir.join("lefthook.toml"), "").unwrap();
    let made = project.dir.join("lefthook.yml");
    drop(Held::running(
        &project,
        "echo x > lefthook.yml; echo up; cat",
    ));
    assert!(made.exists(), "a run killed outright can't put it aside");
    let tries = "test -e lefthook.yml && echo there; echo up; cat; echo y > lefthook.yml";
    let on = Held::running(&project, tries);
    let other = Project::new("killed-beside");
    let other = Project {
        home: project.home.clone(),
        ..other
    };
    assert_eq!(other.run(&[], "echo ran"), "ran\n");
    on.end();
    assert!(!made.exists(), "left for lefthook to read");
}

/// A link a killed run left where one of an agent's dot files goes stops no
/// start after.
#[test]
fn a_link_a_killed_run_left_in_an_agents_home_is_gone() {
    if skips() {
        return;
    }
    let mut project = Project::new("killed-link");
    project.dir = project.home.join("Link/Agents/main/home");
    std::fs::create_dir_all(&project.dir).unwrap();
    drop(Held::running(&project, "ln -s / .git; echo up; cat"));
    let git = project.dir.join(".git");
    assert!(git.is_symlink());
    assert_eq!(project.run(&[], "echo ran"), "ran\n");
    assert!(!git.is_symlink());
}

/// What a person adds once a command is saved is theirs: it's read only to
/// each start after, and stays where it is.
#[test]
fn what_you_add_once_a_command_is_saved_is_yours() {
    if skips() {
        return;
    }
    let project = Project::new("saved-added");
    std::fs::write(project.dir.join("lefthook.toml"), "").unwrap();
    std::fs::create_dir(project.dir.join("own")).unwrap();
    let added = [
        "lefthook-local.toml",
        ".lefthook/pre-commit/a.sh",
        ".pre-commit-config.yaml",
        ".vscode/tasks.json",
        "own/hooks/pre-commit",
    ];
    let mut tries = String::new();
    for at in added {
        tries.push_str(&format!("echo x >> {at} && echo {at}\n"));
    }
    let tries = format!("exec 2>/dev/null\n{tries}echo ran");
    let mut command = saved(&project, &[], &tries);
    for at in added {
        let at = project.dir.join(at);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, "mine\n").unwrap();
    }
    let named = "[core]\n\thooksPath = own/hooks\n";
    std::fs::write(project.dir.join(".git/config"), named).unwrap();
    for _ in 0..2 {
        assert_eq!(printed(&mut command), "ran\n");
        for at in added {
            let held = std::fs::read_to_string(project.dir.join(at));
            assert_eq!(held.unwrap(), "mine\n", "{at}");
        }
    }
}

/// A link a program leaves where a hidden path isn't yet never hides what
/// the next run is given: it's refused by its name where it leads
/// somewhere, and stops nothing where it leads nowhere.
#[test]
fn a_link_left_at_a_hidden_path_is_never_followed_over_the_project() {
    if skips() {
        return;
    }
    let project = Project::new("hidden-link");
    let later = project.dir.join("later");
    let hide = ["--files.hide", "later"];
    let mut command = saved(&project, &[&later], "echo work > file && echo ran");
    for leads in [".", "..", "file"] {
        std::fs::write(project.dir.join("file"), "").unwrap();
        let link = format!("ln -s {leads} later && echo linked");
        assert_eq!(project.run(&hide, &link), "linked\n");
        let away = format!("rm {}", later.display());
        let mut run = project.lnk(&["run", "--commands.toolchains", "shell", "--files.write"]);
        run.args([".", "--files.hide", "later", "--", "/bin/bash", "-c"]);
        run.arg("echo work > file; echo ran");
        for start in [&mut run, &mut command] {
            let output = start.output().unwrap();
            assert!(!output.status.success() && output.stdout.is_empty());
            let said = String::from_utf8_lossy(&output.stderr);
            let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(said.contains(&away), "{leads}: {said}");
        }
        std::fs::remove_file(&later).unwrap();
    }
    let link = "ln -s nowhere later && echo linked";
    assert_eq!(project.run(&hide, link), "linked\n");
    assert_eq!(project.run(&hide, "echo work > file && echo ran"), "ran\n");
    assert_eq!(printed(&mut command), "ran\n");
    let held = std::fs::read_to_string(project.dir.join("file")).unwrap();
    assert_eq!(held, "work\n");
}

/// A command's own words are its own, though they're bubblewrap's too.
#[test]
fn a_commands_words_are_passed_on_as_they_are() {
    if skips() {
        return;
    }
    let project = Project::new("own-words");
    let hidden = project.dir.join("hidden").display().to_string();
    let args = ["run", "--commands.toolchains", "shell", "--files.write"];
    let mut command = project.lnk(&args);
    command.args([".", "--files.hide", "hidden", "--", "/bin/echo", "one"]);
    command.args(["--tmpfs", &hidden, "--closed", &hidden, "two"]);
    let said = printed(&mut command);
    assert_eq!(
        said,
        format!("one --tmpfs {hidden} --closed {hidden} two\n")
    );
}
