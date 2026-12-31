//! The folder an arriving agent works in: yours only as this computer or
//! the one running the move says it, never as the stream alone does.

use super::recovering::switch_from_the_box;
use super::*;

/// Agent `main` in `home`, its files folder `files`, its specification
/// naming `workspace`.
fn an_agent_working_in(home: &Path, files: &Path, workspace: &str) {
    crate::common::write_agent(
        home,
        "main",
        &format!(
            "id = \"agent:{ID}\"\nharness = \"fake\"\nfiles = \"{}\"\n\n[model]\n\
             provider = \"anthropic\"\napi_key = \"sk-ant-test\"\n\n\
             [behavior.run]\nfiles = \"{workspace}\"\n",
            files.display()
        ),
    );
}

/// A box names a folder of this computer's owner as the agent's
/// workspace: one no agent may write, or any other. Nothing lands there,
/// the agent works in its Home, and the receive says so and what picks
/// another.
#[test]
fn a_box_never_places_an_agents_files_in_a_folder_of_yours() {
    for folder in [".ssh", "Documents"] {
        let world = World::new("workspace-named");
        let (here, there) = (&world.here, &world.there);
        an_agent_working_in(there, &world.files(there), &format!("~/{folder}"));
        write(&world.files(there).join("authorized_keys"), "theirs");
        let yours = here.join(folder);
        write(&yours.join("authorized_keys"), "mine");
        let said = ok(&switch_from_the_box(&world, "{}"));
        let left = every_file(&yours);
        assert_eq!(left.len(), 1, "{left:?}");
        assert_eq!(left["authorized_keys"], "mine");
        assert_eq!(
            std::fs::read_to_string(world.files(here).join("authorized_keys")).unwrap(),
            "theirs"
        );
        // Nor does its next start take the folder from its specification.
        let settings =
            std::fs::read_to_string(here.join("Link/Safe/Agents/main/agent.toml")).unwrap();
        assert!(!settings.contains(folder), "{settings}");
        assert!(
            said.contains(&format!("~/{folder}"))
                && said.contains("lnk agent start --agent main --run.files <folder>"),
            "{said}"
        );
        // What it names next places the agent.
        let chosen = here.join("chosen").display().to_string();
        let started = text(&world.lnk_agent(&["start", "--agent", "main", "--run.files", &chosen]));
        let settings =
            std::fs::read_to_string(here.join("Link/Safe/Agents/main/agent.toml")).unwrap();
        assert!(
            settings.contains(&format!("files = \"{chosen}\"")),
            "{started}\n{settings}"
        );
    }
}

/// A folder in the agent's own Home is its own, whichever machine names
/// it: the files land there. A link there may lead to a folder of yours,
/// so it's left out, and what's said is true of it.
#[test]
fn a_box_places_an_agents_files_in_a_folder_of_its_home() {
    for linked in [false, true] {
        let world = World::new("workspace-in-home");
        let (here, there) = (&world.here, &world.there);
        an_agent_working_in(there, &world.files(there), "~/Link/Agents/main/home/work");
        write(&world.files(there).join("notes.txt"), "theirs");
        let (home, yours) = (here.join("Link/Agents/main/home"), here.join("yours"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&yours).unwrap();
        if linked {
            std::os::unix::fs::symlink(&yours, home.join("work")).unwrap();
        }
        let said = ok(&switch_from_the_box(&world, "{}"));
        assert_eq!(every_file(&yours).len(), 0, "{said}");
        let landed = if linked { home } else { home.join("work") };
        assert!(landed.join("notes.txt").is_file(), "{said}");
        assert_eq!(said.contains("--run.files <folder>"), linked, "{said}");
        assert!(!said.contains("a folder of yours"), "{said}");
    }
}

/// The computer running the move vouches for the workspace, but it's a
/// folder no agent may write here: the switch is refused before anything
/// of the agent, its settings or its files is written.
#[test]
fn a_workspace_no_agent_may_have_is_refused_before_anything_is_written() {
    let world = World::new("workspace-refused");
    let (here, there) = (&world.here, &world.there);
    an_agent_working_in(there, &world.files(there), "~/.ssh");
    write(&world.files(there).join("authorized_keys"), "theirs");
    write(&here.join(".ssh/authorized_keys"), "mine");
    let refused = switch_from_the_box(&world, r#"{"sandbox": {}}"#);
    let said = text(&refused);
    assert!(!refused.status.success(), "{said}");
    assert!(said.contains("your SSH keys are there"), "{said}");
    let left = every_file(&here.join(".ssh"));
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(left["authorized_keys"], "mine");
    for made in [
        "Link/Agents/main",
        "Link/Safe/Agents/main",
        ".lnk/safe/agents/main",
        ".lnk/data/agents/main",
    ] {
        assert!(!here.join(made).exists(), "{made} was written: {said}");
    }
}

/// A folder of yours an agent works in here goes with it to a box, whose
/// copy lands at the same place in its home, and is where its files come
/// back to: this computer kept which folder it was.
#[test]
fn an_agent_comes_back_to_the_folder_it_worked_in() {
    let world = World::new("workspace-back");
    let (here, there) = (&world.here, &world.there);
    an_agent_working_in(here, &here.join("work"), "~/work");
    write(&here.join("work/notes.txt"), "from the Mac");
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    let on_the_box = there.join("work/notes.txt");
    assert_eq!(
        std::fs::read_to_string(&on_the_box).unwrap(),
        "from the Mac"
    );
    std::fs::write(&on_the_box, "from the box").unwrap();
    let said = ok(&world.lnk_agent(&["move", "--here", "--no-start"]));
    assert_eq!(
        std::fs::read_to_string(here.join("work/notes.txt")).unwrap(),
        "from the box",
        "{said}"
    );
    assert!(!said.contains("--run.files"), "{said}");
}

/// Agent `main` here with its files in a folder of its Home, and more of
/// yours beside that folder, at its top and on the way.
fn an_agent_deep_in_its_home(world: &World) -> PathBuf {
    let home = world.files(&world.here);
    an_agent_working_in(
        &world.here,
        &home.join("code/work"),
        "~/Link/Agents/main/home/code/work",
    );
    write(&home.join("code/work/notes.txt"), "carried");
    write(&home.join("code/other.txt"), "beside");
    write(&home.join("diary/today.txt"), "mine");
    home
}

/// What an agent left behind here, each folder it was put aside in.
pub(super) fn put_aside(here: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(here.join(".lnk/data/agents/move"))
        .into_iter()
        .flatten()
        .map(|entry| entry.unwrap().path())
        .collect()
}

/// A move carries the agent's files folder alone. What else is in its
/// Home stays here, said, however long it's away, and is back in its
/// place when the agent is.
#[test]
fn the_rest_of_an_agents_home_waits_here_for_it() {
    let world = World::new("workspace-rest");
    let (here, there) = (&world.here, &world.there);
    let home = an_agent_deep_in_its_home(&world);
    let said = ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    let on_the_box = world.files(there).join("code/work/notes.txt");
    assert_eq!(std::fs::read_to_string(&on_the_box).unwrap(), "carried");
    let aside = put_aside(here);
    assert_eq!(aside.len(), 1, "{said}");
    let kept = every_file(&aside[0].join("home"));
    assert_eq!(
        kept.get("diary/today.txt").map(String::as_str),
        Some("mine"),
        "{said}"
    );
    assert_eq!(
        kept.get("code/other.txt").map(String::as_str),
        Some("beside")
    );
    assert!(said.contains("The rest of its Home"), "{said}");

    // Away far longer than what's put aside is kept: it's here all the same.
    let note = here.join(format!(".lnk/safe/agents/transfers/moved/{ID}.toml"));
    let left_at = link_agent::moved::now() - 90 * 86400;
    let text: String = std::fs::read_to_string(&note)
        .unwrap()
        .lines()
        .map(|line| match line.starts_with("at = ") {
            true => format!("at = {left_at}\n"),
            false => format!("{line}\n"),
        })
        .collect();
    let today = link_agent::moved::date(link_agent::moved::now());
    let text = text.replace(&today, &link_agent::moved::date(left_at));
    std::fs::write(&note, text).unwrap();
    let old = aside[0].with_file_name(format!("main-{}", link_agent::moved::date(left_at)));
    std::fs::rename(&aside[0], &old).unwrap();
    write(
        &aside[0].with_file_name("other-2020-01-01").join("home/x"),
        "another's",
    );
    write(&on_the_box, "from the box");
    let said = ok(&world.lnk_agent(&["move", "--here", "--no-start"]));
    let back = every_file(&home);
    for (name, text) in [
        ("code/work/notes.txt", "from the box"),
        ("code/other.txt", "beside"),
        ("diary/today.txt", "mine"),
    ] {
        assert_eq!(
            back.get(name).map(String::as_str),
            Some(text),
            "{name}: {said}"
        );
    }
    assert!(!here.join(".lnk/data/agents/move/other-2020-01-01").exists());
}

/// A deleted agent whose files can't be one archive keeps its whole Home,
/// not its files folder alone.
#[test]
fn a_delete_that_keeps_files_keeps_the_whole_home() {
    let world = World::new("workspace-delete");
    let here = &world.here;
    let home = an_agent_deep_in_its_home(&world);
    std::os::unix::fs::symlink("notes.txt", home.join("code/work/link")).unwrap();
    let said = ok(&world.lnk_agent(&["delete", "main", "--yes"]));
    let aside = put_aside(here);
    assert_eq!(aside.len(), 1, "{said}");
    let kept = every_file(&aside[0].join("home"));
    for (name, text) in [
        ("code/work/notes.txt", "carried"),
        ("code/other.txt", "beside"),
        ("diary/today.txt", "mine"),
    ] {
        assert_eq!(
            kept.get(name).map(String::as_str),
            Some(text),
            "{name}: {said}"
        );
    }
}

/// A Home the agent no longer works in, its files being in a folder of
/// yours, is kept as its own when it goes.
#[test]
fn a_home_it_no_longer_works_in_is_kept_too() {
    let world = World::new("workspace-former");
    let here = &world.here;
    an_agent_working_in(here, &here.join("work"), "~/work");
    write(&here.join("work/notes.txt"), "carried");
    write(&world.files(here).join("diary.txt"), "mine");
    let said = ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    assert!(said.contains("The rest of its Home"), "{said}");
    let said = ok(&world.lnk_agent(&["move", "--here", "--no-start"]));
    let back = std::fs::read_to_string(world.files(here).join("diary.txt"));
    assert_eq!(back.ok().as_deref(), Some("mine"), "{said}");
}

/// A stream alone names no folder a person's own tools run from as the
/// agent's: `.git` in any case, or a hook manager's, or one below it.
#[test]
fn a_box_never_places_files_where_your_tools_run_them() {
    for folder in [".GIT/hooks", ".husky", "code/.vscode"] {
        let world = World::new("workspace-run-outside");
        let (here, there) = (&world.here, &world.there);
        let named = format!("~/Link/Agents/main/home/{folder}");
        an_agent_working_in(there, &world.files(there), &named);
        write(&world.files(there).join("pre-commit"), "theirs");
        let said = ok(&switch_from_the_box(&world, "{}"));
        assert!(!world.files(here).join(folder).exists(), "{said}");
        assert!(world.files(here).join("pre-commit").is_file(), "{said}");
    }
}

/// A folder of Home that's a link is never written through, even where
/// the computer running the move named it: refused before anything is.
#[test]
fn files_never_land_through_a_link_in_its_home() {
    let world = World::new("workspace-home-link");
    let (here, there) = (&world.here, &world.there);
    let (home, yours) = (world.files(here), here.join("yours"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&yours).unwrap();
    std::os::unix::fs::symlink(&yours, home.join("work")).unwrap();
    an_agent_working_in(there, &world.files(there), "~/Link/Agents/main/home/work");
    write(&world.files(there).join("notes.txt"), "theirs");
    let refused = switch_from_the_box(&world, r#"{"sandbox": {}}"#);
    let said = text(&refused);
    assert_eq!(every_file(&yours).len(), 0, "{said}");
    assert!(!refused.status.success(), "{said}");
    assert!(said.contains("home/work is a link"), "{said}");
    assert!(
        !here.join("Link/Safe/Agents/main/agent.toml").exists(),
        "{said}"
    );
}

/// Agent `main` here with files a move carries and more in its
/// Home beside them, a link among them so a delete keeps it as a folder.
fn deep_in_its_home(world: &World) -> [(&'static str, &'static str); 3] {
    let home = an_agent_deep_in_its_home(world);
    std::os::unix::fs::symlink("notes.txt", home.join("code/work/link")).unwrap();
    [
        ("code/work/notes.txt", "carried"),
        ("code/other.txt", "beside"),
        ("diary/today.txt", "mine"),
    ]
}

/// Where what's put aside is dated is no matter to finding it again: a
/// leave may finish, and note that it did, on another day.
#[test]
fn what_was_put_aside_is_found_whatever_day_it_left() {
    let world = World::new("workspace-midnight");
    let here = &world.here;
    let home = an_agent_deep_in_its_home(&world);
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    let note = here.join(format!(".lnk/safe/agents/transfers/moved/{ID}.toml"));
    let text = std::fs::read_to_string(&note).unwrap();
    let day_after = link_agent::moved::now() + 86400;
    let text: String = text
        .lines()
        .map(|line| match line.starts_with("at = ") {
            true => format!("at = {day_after}\n"),
            false => format!("{line}\n"),
        })
        .collect();
    std::fs::write(&note, text).unwrap();
    let said = ok(&world.lnk_agent(&["move", "--here", "--no-start"]));
    let diary = std::fs::read_to_string(home.join("diary/today.txt"));
    assert_eq!(diary.ok().as_deref(), Some("mine"), "{said}");
}

/// Two agents of one name leave on one day: each gets its own back.
#[test]
fn a_namesakes_files_are_never_anothers() {
    let world = World::new("workspace-namesake");
    let here = &world.here;
    let home = an_agent_deep_in_its_home(&world);
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    crate::common::write_agent(
        here,
        "main",
        "id = \"agent:namesake0001\"\nharness = \"fake\"\n\n[model]\n\
         provider = \"anthropic\"\napi_key = \"sk-ant-test\"\n",
    );
    write(&home.join("diary/today.txt"), "the namesake's");
    std::os::unix::fs::symlink("today.txt", home.join("diary/link")).unwrap();
    ok(&world.lnk_agent(&["delete", "main", "--yes"]));
    assert_eq!(put_aside(here).len(), 2);
    let said = ok(&world.lnk_agent(&["move", "--here", "--no-start"]));
    let diary = std::fs::read_to_string(home.join("diary/today.txt"));
    assert_eq!(diary.ok().as_deref(), Some("mine"), "{said}");
}

/// `lnk agent <args>` here, each program of it killed before step `stop`
/// of putting folders aside or back.
fn stopped_at(world: &World, stop: usize, args: &[&str]) -> Output {
    world.mark("stops-here");
    let mut command = world.lnk_agent_command(args);
    command.env("LNK_TEST_MOVE_STOP", stop.to_string());
    command.stdin(Stdio::null()).output().unwrap()
}

/// [`every_file`] of a folder that may not be there.
fn all_in(folder: &Path) -> std::collections::BTreeMap<String, String> {
    match folder.is_dir() {
        true => every_file(folder),
        false => Default::default(),
    }
}

/// Every file in the agent's Home here and in what's put aside, by its
/// path in Home.
fn anywhere(world: &World) -> Vec<(String, String)> {
    let mut homes = vec![world.files(&world.here)];
    homes.extend(put_aside(&world.here).iter().map(|at| at.join("home")));
    homes.iter().flat_map(|home| all_in(home)).collect()
}

/// `each` tried at every step a stop can come before, each in a world of
/// its own, a few at once, until one isn't reached: how many were.
fn at_every_step(each: impl Fn(usize) -> bool + Sync) -> usize {
    const AT_ONCE: usize = 4;
    for first in (0..).step_by(AT_ONCE) {
        let reached: Vec<bool> = std::thread::scope(|scope| {
            let each = &each;
            let runs: Vec<_> = (first..first + AT_ONCE)
                .map(|stop| scope.spawn(move || each(stop)))
                .collect();
            runs.into_iter().map(|run| run.join().unwrap()).collect()
        });
        if let Some(over) = reached.iter().position(|reached| !reached) {
            return first + over;
        }
    }
    unreachable!("a move has an end")
}

/// A move away killed at any step keeps every file, and finished by the
/// next start, however late, brings all of it back when it returns.
#[test]
fn a_move_stopped_at_any_step_brings_all_of_home_back() {
    let steps = at_every_step(|stop| {
        let world = World::new(&format!("stop-away-{stop}"));
        let files = deep_in_its_home(&world);
        let first = stopped_at(&world, stop, &["move", "--on", "b1", "--no-start"]);
        // The move itself goes on past a leave that was killed, and says so.
        let unfinished = world.journal().exists();
        let kept = anywhere(&world);
        for (name, text) in &files[1..] {
            assert!(
                kept.contains(&(name.to_string(), text.to_string())),
                "{stop} {name}: {kept:?}"
            );
        }
        a_day_later(&world);
        let next = text(&world.lnk_agent(&["start"]));
        let said = ok(&world.lnk_agent(&["move", "--here", "--no-start"]));
        let back = all_in(&world.files(&world.here));
        for (name, text) in files {
            assert_eq!(
                back.get(name).map(String::as_str),
                Some(text),
                "{stop} {name}: {next}\n{said}"
            );
        }
        assert!(unfinished || first.status.success());
        unfinished
    });
    assert!(steps > 6, "{steps}");
}

/// Each archive in this computer's `~/Link/Archive`.
fn archives(here: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(here.join("Link/Archive"))
        .into_iter()
        .flatten()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "gz"))
        .collect()
}

/// `tar` with `args`, in `folder`: what it printed.
fn tar(folder: &Path, args: &[&str]) -> String {
    let done = link_test_kit::env::command("tar", folder)
        .args(args)
        .current_dir(folder)
        .output()
        .unwrap();
    assert!(done.status.success(), "{args:?}: {}", text(&done));
    String::from_utf8_lossy(&done.stdout).into_owned()
}

/// The paths in the archive at `archive`.
fn listed_in(archive: &Path) -> String {
    tar(
        archive.parent().unwrap(),
        &["-tzf", archive.to_str().unwrap()],
    )
}

/// The archives here, made on day `today`, as if on day `old`.
fn archives_of(here: &Path, today: &str, old: &str) {
    for at in archives(here) {
        let entries = listed_in(&at);
        let folder = here.with_file_name("unpacked");
        std::fs::create_dir_all(&folder).unwrap();
        tar(&folder, &["-xzf", at.to_str().unwrap()]);
        let manifest = folder.join("archive.toml");
        let text = std::fs::read_to_string(&manifest).unwrap();
        std::fs::write(&manifest, text.replace(today, old)).unwrap();
        let name = at.file_name().unwrap().to_str().unwrap().to_string();
        let to = at.with_file_name(name.replace(today, old));
        let mut args = vec!["-czf", to.to_str().unwrap(), "--no-recursion"];
        args.extend(entries.lines());
        tar(&folder, &args);
        std::fs::remove_file(&at).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
    }
}

/// What's put aside, dated as if `keep_moved` had passed since.
fn a_day_later(world: &World) {
    let old = link_agent::moved::date(link_agent::moved::now() - 90 * 86400);
    let today = link_agent::moved::date(link_agent::moved::now());
    for at in put_aside(&world.here) {
        let name = at.file_name().unwrap().to_str().unwrap().to_string();
        std::fs::rename(&at, at.with_file_name(name.replace(&today, &old))).unwrap();
    }
    archives_of(&world.here, &today, &old);
    for file in [
        format!(".lnk/safe/agents/transfers/moved/{ID}.toml"),
        ".lnk/safe/agents/main/here.toml".into(),
    ] {
        let file = world.here.join(file);
        if let Ok(text) = std::fs::read_to_string(&file) {
            std::fs::write(&file, text.replace(&today, &old)).unwrap();
        }
    }
}

/// A return killed at any step is finished by the next start here, which
/// finds what it hadn't put back.
#[test]
fn a_return_stopped_at_any_step_is_finished_by_the_next_start() {
    let steps = at_every_step(|stop| {
        let world = World::new(&format!("stop-back-{stop}"));
        let files = deep_in_its_home(&world);
        ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
        a_day_later(&world);
        let first = stopped_at(&world, stop, &["move", "--here", "--no-start"]);
        let mut said = text(&first);
        for args in [&["start"][..], &["move", "--here", "--no-start"]] {
            said += &text(&world.lnk_agent(args));
        }
        let back = all_in(&world.files(&world.here));
        for (name, text) in files {
            assert_eq!(
                back.get(name).map(String::as_str),
                Some(text),
                "{stop} {name}: {said}"
            );
        }
        !first.status.success()
    });
    assert!(steps > 5, "{steps}");
}

/// A delete killed at any step keeps every file, in its archive or, with
/// a link no archive carries, in a folder: the next try says where.
#[test]
fn a_delete_stopped_at_any_step_says_where_its_files_are() {
    for archived in [false, true] {
        let steps = at_every_step(|stop| {
            let world = World::new(&format!("stop-delete-{archived}-{stop}"));
            let files = deep_in_its_home(&world);
            if archived {
                std::fs::remove_file(world.files(&world.here).join("code/work/link")).unwrap();
            }
            let first = stopped_at(&world, stop, &["delete", "main", "--yes"]);
            let mut said = text(&first);
            if !first.status.success() {
                a_day_later(&world);
                said = ok(&world.lnk_agent(&["delete", "main", "--yes"]));
            }
            // What the delete says is kept, the next command keeps.
            ok(&world.lnk_agent(&["list"]));
            let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
            match archived {
                true => {
                    let archives = archives(&world.here);
                    let list: String = archives.iter().map(|at| listed_in(at)).collect();
                    for (name, _) in files {
                        assert!(list.contains(name), "{stop} {name}: {said}\n{list}");
                    }
                    for at in archives {
                        let name = at.file_name().unwrap().to_str().unwrap();
                        assert!(said.contains(name), "{stop} {name}: {said}");
                    }
                }
                false => {
                    let kept = anywhere(&world);
                    for (name, text) in files {
                        assert!(
                            kept.contains(&(name.into(), text.into())),
                            "{stop} {name}: {said}"
                        );
                    }
                    for at in put_aside(&world.here) {
                        let name = at.file_name().unwrap().to_str().unwrap();
                        assert!(said.contains(name), "{stop} {name}: {said}");
                    }
                }
            }
            assert!(
                !world.here.join(".lnk/safe/agents/main").exists(),
                "{stop}: {said}"
            );
            !first.status.success()
        });
        assert!(steps > 1, "{archived} {steps}");
    }
}

/// A files folder beside Home, or the agent's whole folder, which holds
/// Home, as an old or edited setting names one, and what a person put
/// beside Home: none of it goes with the agent's folder.
#[test]
fn a_files_folder_beside_or_above_home_loses_nothing() {
    for (n, files) in ["home/work", "work", "", "../../../elsewhere"]
        .iter()
        .enumerate()
    {
        for command in [
            &["delete", "main", "--yes"][..],
            &["move", "--on", "b1", "--no-start"],
        ] {
            let world = World::new(&format!("workspace-around-{n}-{}", command[0]));
            let here = &world.here;
            let dir = here.join("Link/Agents/main");
            let works_in = match files.strip_prefix("../../../") {
                Some(outside) => here.join(outside),
                None => dir.join(files),
            };
            an_agent_working_in(here, &works_in, &works_in.display().to_string());
            write(&works_in.join("notes.txt"), "worked on");
            write(&dir.join("home/diary.txt"), "mine");
            write(&dir.join("agent/exports/chat.md"), "exported");
            write(&dir.join("beside.txt"), "beside");
            std::os::unix::fs::symlink("diary.txt", dir.join("home/link")).unwrap();
            let first = world.lnk_agent(command);
            // One Link lets no agent work in stays with it here, and is
            // said with what picks another.
            let said = match (command[0], first.status.success()) {
                ("move", true) => {
                    ok(&first) + &ok(&world.lnk_agent(&["move", "--here", "--no-start"]))
                }
                ("move", false) => {
                    let said = text(&first);
                    assert!(said.contains("pick another with --run.files"), "{said}");
                    said
                }
                _ => ok(&first),
            };
            let link = all_in(&here.join("Link"));
            let kept = all_in(&here.join(".lnk/data/agents/move"));
            let elsewhere = all_in(&here.join("elsewhere"));
            for text in ["worked on", "mine", "exported", "beside"] {
                let at = |files: &std::collections::BTreeMap<String, String>| {
                    files.values().any(|t| t == text)
                };
                let found = match command[0] {
                    "delete" => at(&kept) || at(&elsewhere),
                    _ => at(&link) || at(&elsewhere),
                };
                assert!(found, "{files:?} {text}: {said}\n{link:?}\n{kept:?}");
            }
        }
    }
}

/// An agent whose delete was stopped once its settings went, its identity
/// left, and its files, each by its path in Home.
fn half_deleted(test: &str) -> (World, [(&'static str, &'static str); 3]) {
    for stop in 0.. {
        let world = World::new(&format!("{test}-{stop}"));
        let files = deep_in_its_home(&world);
        let first = stopped_at(&world, stop, &["delete", "main", "--yes"]);
        assert!(!first.status.success(), "no stop leaves its identity alone");
        let here = &world.here;
        if !here.join("Link/Safe/Agents/main/agent.toml").exists()
            && here.join(".lnk/safe/agents/main/identity.toml").exists()
        {
            return (world, files);
        }
    }
    unreachable!("a delete has an end")
}

/// A new agent of the name of one whose delete was cut short is another:
/// the first's files never come to it, are kept their days from then, and
/// are said.
#[test]
fn a_deleted_agents_files_never_come_to_the_next_of_its_name() {
    for late in [false, true] {
        next_of_its_name(late);
    }
}

fn next_of_its_name(late: bool) {
    let (world, files) = half_deleted(&format!("workspace-next-{late}"));
    if late {
        a_day_later(&world);
    }
    let mut create = world.lnk_agent_command(&["create", "main", "--harness", "fake", "--yes"]);
    create.args(["--model.default", "anthropic/claude-haiku-5-5"]);
    // In a folder of its Home, so the rest of it waits here as it moves.
    let work = world.files(&world.here).join("next");
    create.args(["--run.files", work.to_str().unwrap()]);
    let created = text(
        &create
            .env("ANTHROPIC_API_KEY", "sk-ant-test")
            .env("HTTPS_PROXY", crate::common::UNREACHED)
            .env("NO_PROXY", "")
            .output()
            .unwrap(),
    );
    let identity =
        std::fs::read_to_string(world.here.join(".lnk/safe/agents/main/identity.toml")).unwrap();
    assert!(!identity.contains(ID), "{created}\n{identity}");
    let left = put_aside(&world.here);
    assert_eq!(left.len(), 1, "{created}");
    let name = left[0].file_name().unwrap().to_str().unwrap();
    let today = link_agent::moved::date(link_agent::moved::now());
    assert!(name.contains(&today), "{name}: {created}");
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    let said = ok(&world.lnk_agent(&["move", "--here", "--no-start"]));
    let home = all_in(&world.files(&world.here));
    let kept = all_in(&left[0].join("home"));
    for (path, text) in files {
        assert!(!home.contains_key(path), "{path}: {said}");
        assert_eq!(kept.get(path).map(String::as_str), Some(text), "{said}");
    }
    let flat = created.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(flat.contains(name), "{name}: {created}");
}

/// A delete tried again finishes the one here, whichever other agent of
/// its name a note puts on a box or an account: that one is never asked
/// for.
#[test]
fn a_delete_tried_again_never_follows_anothers_note() {
    for (name, cloud) in [("b1", false), ("host", true)] {
        let (world, _) = half_deleted(&format!("workspace-other-{name}"));
        let note = world
            .here
            .join(".lnk/safe/agents/transfers/moved/other0000001.toml");
        write(
            &note,
            &format!(
                "schema = 1\nid = \"other0000001\"\nname = \"main\"\nat = 1\n\n[to]\n\
                 name = \"{name}\"\ncloud = {cloud}\n"
            ),
        );
        let said = ok(&world.lnk_agent(&["delete", "main", "--yes"]));
        assert!(note.exists(), "{said}");
        assert_eq!(asked_there(&world), [""; 0], "{said}");
        assert!(host_calls(&world).is_empty(), "{said}");
        let identity = world.here.join(".lnk/safe/agents/main");
        assert!(!identity.exists(), "{said}");
    }
}

/// The agent's picture comes with it: a changed one takes the place of the
/// one it left with, a removed one stays removed, and one that's the same
/// is no trouble.
#[test]
fn a_returning_agents_picture_is_the_one_it_comes_with() {
    let png = &b"\x89PNG\r\n\x1a\n\0\xff"[..];
    let svg = &b"<svg/>"[..];
    for (n, there) in [Some(("picture.png", png)), None, Some(("picture.svg", svg))]
        .into_iter()
        .enumerate()
    {
        let world = World::new(&format!("workspace-picture-{n}"));
        an_agent_deep_in_its_home(&world);
        let own = |home: &Path| home.join("Link/Agents/main/agent");
        std::fs::create_dir_all(own(&world.here)).unwrap();
        std::fs::write(own(&world.here).join("picture.svg"), svg).unwrap();
        ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
        std::fs::remove_file(own(&world.there).join("picture.svg")).unwrap();
        if let Some((name, bytes)) = there {
            std::fs::write(own(&world.there).join(name), bytes).unwrap();
        }
        let said = ok(&world.lnk_agent(&["move", "--here", "--no-start"]));
        let pictures: Vec<_> = ["picture.svg", "picture.png"]
            .into_iter()
            .filter_map(|name| Some((name, std::fs::read(own(&world.here).join(name)).ok()?)))
            .collect();
        let expected: Vec<_> = there.into_iter().map(|(n, b)| (n, b.to_vec())).collect();
        assert_eq!(pictures, expected, "{said}");
        assert!(!said.contains("isn't back"), "{said}");
        ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    }
}

/// `lnk agent restart` settles a return cut short before the agent runs,
/// as a start does: taken back to its box, it's never run here too, and
/// what waited here is whole once it returns.
#[test]
fn a_restart_finishes_a_return_cut_short() {
    for stop in 0.. {
        let world = World::new(&format!("workspace-restart-{stop}"));
        world.mark("starts-there");
        world.mark("stops-whole");
        let files = deep_in_its_home(&world);
        ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
        let first = stopped_at(&world, stop, &["move", "--here", "--no-start"]);
        assert!(
            !first.status.success(),
            "no stop leaves a return unfinished"
        );
        let note = world
            .here
            .join(format!(".lnk/safe/agents/transfers/moved/{ID}.toml"));
        let returned = std::fs::read_to_string(&note).is_ok_and(|n| n.contains("returned = true"));
        if !returned || world.files(&world.here).join(files[2].0).exists() {
            continue;
        }
        let mut said = text(&world.lnk_agent(&["restart"]));
        if said.contains("main runs on your box b1") {
            assert!(!world.here.join("Link/Safe/Agents/main/agent.toml").exists());
            said += &ok(&world.lnk_agent(&["move", "--here", "--no-start"]));
        }
        let back = all_in(&world.files(&world.here));
        for (name, text) in files {
            assert_eq!(
                back.get(name).map(String::as_str),
                Some(text),
                "{name}: {said}"
            );
        }
        return;
    }
}
