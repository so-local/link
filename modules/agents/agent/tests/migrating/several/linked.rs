//! An install of several whose folder of agents is a link, as one kept in a
//! dotfiles folder is.
use super::*;

const CHAT: &str = "main/sessions/chat.jsonl";

/// [`world`], its agents in a dotfiles folder, linked by its full path or a
/// relative one, and a chat of main's.
fn linked(full: bool) -> World {
    let world = world();
    let real = world.home.join("dotfiles/agents");
    std::fs::create_dir_all(world.home.join("dotfiles")).unwrap();
    let agents = world.home.join(".openclaw/agents");
    std::fs::rename(&agents, &real).unwrap();
    std::fs::create_dir_all(real.join("main/sessions")).unwrap();
    std::fs::write(real.join(CHAT), "{\"said\":\"hello\"}\n").unwrap();
    let target = match full {
        true => real,
        false => "../dotfiles/agents".into(),
    };
    std::os::unix::fs::symlink(target, agents).unwrap();
    world
}

/// Each file in the original's folder of agents, and what it holds.
fn originals(world: &World) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    let mut files = Vec::new();
    let mut left = vec![world.home.join("dotfiles/agents")];
    while let Some(dir) = left.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let at = entry.unwrap().path();
            match at.is_dir() {
                true => left.push(at),
                false => {
                    let holds = std::fs::read(&at).unwrap();
                    files.push((at.strip_prefix(&world.home).unwrap().into(), holds));
                }
            }
        }
    }
    files.sort();
    files
}

/// Each agent comes in with its own files and the originals stay as they
/// were, to the byte, wherever it's cut, and after what it did is undone.
#[test]
fn a_linked_folder_of_agents_comes_in_and_is_never_written_to() {
    if !can_run() {
        return;
    }
    let plain = ["migrate", "--from", "openclaw", "--yes"];
    let was = originals(&linked(true));
    let steps = steps_of(&ok(linked(true).run(&plain)));
    for full in [true, false] {
        // Whole, then cut before each step.
        for stop in std::iter::once(None).chain((0..steps).map(Some)) {
            let world = linked(full);
            if let Some(stop) = stop {
                cut(&world, &plain, stop);
                assert_eq!(originals(&world), was, "{full}, {stop}");
            }
            let said = ok(world.run(&plain));
            assert_eq!(here(&world), both("openclaw"), "{full}, {stop:?}: {said}");
            let chat = world
                .home
                .join(".lnk/data/agents/openclaw/harnesses/openclaw/.openclaw/agents")
                .join(CHAT);
            assert!(
                chat.is_file(),
                "{full}, {stop:?}: main came without its chat"
            );
            assert_eq!(originals(&world), was, "{full}, {stop:?}");
            if stop.is_none() {
                for agent in ["ops", "openclaw"] {
                    ok(world.run(&["delete", agent, "--yes"]));
                }
                assert_eq!(originals(&world), was, "{full}: deleted");
            }
        }
        // Cut, then taken back.
        for stop in 1..steps {
            let world = linked(full);
            cut(&world, &plain, stop);
            for agent in ["ops", "openclaw"] {
                if world.home.join("Link/Safe/Agents").join(agent).exists() {
                    ok(world.run(&["delete", agent, "--yes"]));
                }
            }
            assert_eq!(originals(&world), was, "{full}, {stop}: taken back");
        }
    }
}
