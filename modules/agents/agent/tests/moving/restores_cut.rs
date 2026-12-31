//! A restore cut short beside a move that hasn't ended: what's deleted,
//! gone on with and kept, with the agent whole elsewhere or only here.

use super::*;

const MOVE: &str = "0123456789abcdef0123456789abcdef";

fn said(output: &Output) -> String {
    text(output)
}

/// This computer's journal of main: `restoring`, and a move of it from here
/// to b1 cut at `step`, where one is given.
fn journal(world: &World, restoring: Option<&str>, step: Option<&str>) {
    let mut journal = "schema = 1\n".to_string();
    if let Some(restoring) = restoring {
        journal += &format!("restoring = \"{restoring}\"\n");
    }
    if let Some(step) = step {
        journal += &format!(
            "\n[[move]]\nname = \"main\"\nid = \"{ID}\"\nmove_id = \"{MOVE}\"\n\
             from = {{ kind = \"here\" }}\nto = {{ kind = \"box\", name = \"b1\" }}\n\
             step = \"{step}\"\n"
        );
    }
    let moving = world.here.join(".lnk/safe/agents/transfers/moving");
    link_files::create_private_dir(&moving).unwrap();
    link_files::write_private(&moving.join(format!("{ID}.toml")), journal.as_bytes()).unwrap();
}

/// A backup whose memory is `memory`, as `lnk storage pull` brings it.
fn backed_up(world: &World, memory: &str) -> Vec<u8> {
    let mut archive = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_gnu();
    header.set_size(memory.len() as u64);
    header.set_mode(0o600);
    header.set_cksum();
    archive
        .append_data(&mut header, ".fake/memory/first", memory.as_bytes())
        .unwrap();
    let archive = archive.into_inner().unwrap();
    std::fs::write(world.root.join("backup.tar"), &archive).unwrap();
    archive
}

fn memory(world: &World) -> String {
    std::fs::read_to_string(world.agent(&world.here).join("memory/first")).unwrap()
}

/// Deleting an agent whose restore was cut short finishes a move of it
/// first, as any delete does: one that answers on a box isn't forgotten.
#[test]
fn a_delete_over_a_cut_restore_finishes_the_move_first() {
    let world = World::new("cut-restore-move");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start", "--yes"]));
    // The same agent here, partly put back, its move never heard the end of.
    let note = world
        .here
        .join(format!(".lnk/safe/agents/transfers/moved/{ID}.toml"));
    std::fs::remove_file(&note).unwrap();
    an_agent_with_files(&world);
    journal(&world, Some("state"), Some("answered"));
    let text = said(&world.lnk_agent(&["delete", "main", "--yes"]));
    assert!(world.there_has_it(), "{text}");
    assert!(note.exists(), "{text}");
    assert!(text.contains("on your box b1"), "{text}");
}

/// A restore of its state asks what holds the agent before anything is
/// replaced: a move that hasn't ended keeps it.
#[test]
fn a_restore_waits_for_a_move_that_hasnt_ended() {
    let world = World::new("restore-holds");
    an_agent_with_files(&world);
    write(&world.agent(&world.here).join("memory/first"), "learned");
    backed_up(&world, "remembered");
    journal(&world, None, Some("switched"));
    let refused = world.lnk_agent(&["restore", "--yes", "--no-start"]);
    let text = said(&refused);
    assert!(!refused.status.success(), "{text}");
    assert!(text.contains("may run on your box b1"), "{text}");
    assert_eq!(memory(&world), "learned", "{text}");
}

/// A restore cut short of an agent that went to a box is given up alone:
/// what it put here goes, and the agent keeps its ID and this computer's
/// word of where it is.
#[test]
fn giving_up_a_restore_keeps_the_agent_elsewhere() {
    let world = World::new("cut-restore-away");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start", "--yes"]));
    let note = world
        .here
        .join(format!(".lnk/safe/agents/transfers/moved/{ID}.toml"));
    let noted = std::fs::read_to_string(&note).unwrap();
    std::fs::remove_file(&note).unwrap();
    an_agent_with_files(&world);
    write(&note, &noted);
    journal(&world, Some("agent"), None);
    let text = ok(&world.lnk_agent(&["delete", "main", "--yes"]));
    assert!(!world.here_has_it(), "{text}");
    assert!(world.there_has_it(), "{text}");
    assert!(note.exists(), "{text}");
    assert!(!world.journal().exists(), "{text}");
    // Its ID is still its own: it comes back by it.
    let back = ok(&world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start", "--yes"]));
    assert!(world.here_has_it(), "{back}");
}

/// A restore cut short goes on from the backup that came then, where none
/// comes now.
#[test]
fn a_cut_restore_goes_on_from_the_backup_that_came() {
    let world = World::new("restore-offline");
    an_agent_with_files(&world);
    write(&world.agent(&world.here).join("memory/first"), "half");
    let backup = backed_up(&world, "remembered");
    std::fs::remove_file(world.root.join("backup.tar")).unwrap();
    let held = world.files(&world.here).join("Backups");
    std::fs::create_dir_all(&held).unwrap();
    std::fs::write(held.join("fake.tar"), backup).unwrap();
    journal(&world, Some("state"), None);
    let text = ok(&world.lnk_agent(&["restore", "--yes", "--no-start"]));
    assert_eq!(memory(&world), "remembered", "{text}");
    assert!(!world.journal().exists(), "{text}");
}

/// A backup one of whose archives can't be read replaces nothing.
#[test]
fn a_restore_with_a_broken_archive_replaces_nothing() {
    let world = World::new("restore-broken");
    an_agent_with_files(&world);
    write(&world.agent(&world.here).join("memory/first"), "learned");
    backed_up(&world, "remembered");
    std::fs::create_dir_all(world.files(&world.here).join("Backups")).unwrap();
    std::fs::write(world.root.join("own.tar"), "not an archive").unwrap();
    let known = world.here.join(".lnk/safe/agents/main/sandboxed.toml");
    let never_ran = "schema = 1\nran = false\n";
    link_files::write_private(&known, never_ran.as_bytes()).unwrap();
    let failed = world.lnk_agent(&["restore", "--yes", "--no-start"]);
    let text = said(&failed);
    assert!(!failed.status.success(), "{text}");
    assert!(world.root.join("pulled").exists(), "{text}");
    assert_eq!(memory(&world), "learned", "{text}");
    // Nor is what's known of whose doing its files are forgotten.
    assert_eq!(
        std::fs::read_to_string(&known).unwrap(),
        never_ran,
        "{text}"
    );
    assert!(!world.journal().exists(), "{text}");
}

/// A restore cut off once its home is said to come from the backup, and
/// before anything of it is replaced, holds the agent until it's run again,
/// which brings it all back.
#[test]
fn a_restore_cut_before_it_replaces_anything_holds_the_agent() {
    let world = World::new("restore-cut-early");
    an_agent_with_files(&world);
    write(&world.agent(&world.here).join("memory/first"), "learned");
    backed_up(&world, "remembered");
    let known = world.here.join(".lnk/safe/agents/main/sandboxed.toml");
    link_files::write_private(&known, b"schema = 1\nran = false\n").unwrap();
    std::fs::create_dir_all(world.files(&world.here).join("Backups")).unwrap();
    // What it writes last before it replaces anything can't be written, so
    // it ends there.
    let record = std::fs::read(&known).unwrap();
    std::fs::remove_file(&known).unwrap();
    std::fs::create_dir(&known).unwrap();
    let cut = world.lnk_agent(&["restore", "--yes", "--no-start"]);
    let text = said(&cut);
    assert!(!cut.status.success(), "{text}");
    assert_eq!(memory(&world), "learned", "{text}");
    std::fs::remove_dir(&known).unwrap();
    std::fs::write(&known, record).unwrap();
    let started = world.lnk_agent(&["start"]);
    let text = said(&started);
    assert!(!started.status.success(), "{text}");
    assert!(text.contains("lnk agent restore main"), "{text}");
    let text = ok(&world.lnk_agent(&["restore", "--yes", "--no-start"]));
    assert_eq!(memory(&world), "remembered", "{text}");
    let now = std::fs::read_to_string(&known).unwrap();
    assert!(now.contains("ran = true"), "{now}");
    assert!(!world.journal().exists(), "{text}");
}
