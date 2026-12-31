//! A box an unfinished move takes an agent to or from is never deleted
//! with the agent on it: `lnk box delete`'s question names each such
//! agent, with the start that ends its move, which works from there.

use super::made_on_a_box::held_on;
use super::teams_on_boxes::{MEMBERS, agent_here, company_here, journal as team_journal};
use super::*;

const TO_B1: [&str; 4] = ["move", "--on", "b1", "--no-start"];
const HOME: [&str; 5] = ["move", "--here", "--agent", "main", "--no-start"];

/// What lives only on box `on`, each named once with the start that ends
/// its move: `names`' agents, in any order.
fn held_by_moves(world: &World, on: &str, names: &[&str]) {
    let held = held_on(world, on);
    let lives = held["lives"].as_array().unwrap();
    assert_eq!(lives.len(), names.len(), "{held}");
    for name in names {
        let start = format!("lnk agent start --agent {name} ");
        assert!(
            lives.iter().any(|l| l.as_str().unwrap().contains(&start)),
            "{name}: {held}"
        );
    }
}

/// The start each of [`held_by_moves`] names, run: what it said, and
/// whether it succeeded.
fn start(world: &World, name: &str) -> (bool, String) {
    let started = world.lnk_agent(&["start", "--agent", name]);
    (started.status.success(), text(&started))
}

/// The step a cut move's journal at `path` says, made `to`.
fn step(path: &Path, from: &str, to: &str) {
    let noted = std::fs::read_to_string(path).unwrap();
    let step = |step: &str| format!("step = \"{step}\"");
    assert!(noted.contains(&step(from)), "{noted}");
    write(path, &noted.replace(&step(from), &step(to)));
}

/// Cut once it switched, before this computer heard: the agent may answer
/// on the box alone. The start finishes the move, and the agent then lives
/// there by this computer's note.
#[test]
fn a_box_a_cut_move_reached_holds_its_agent() {
    let world = World::new("held-to-switched");
    world.mark("starts-there");
    an_agent_with_files(&world);
    world.mark("kill-at-answer");
    assert!(!world.lnk_agent(&TO_B1).status.success());
    held_by_moves(&world, "b1", &["main"]);
    assert_eq!(held_on(&world, "b2"), serde_json::json!({"lives": []}));
    let (started, said) = start(&world, "main");
    assert!(started, "{said}");
    assert!(!world.journal().exists(), "{said}");
    let held = held_on(&world, "b1").to_string();
    assert!(held.contains("lnk agent move here --agent main"), "{held}");
}

/// The same once it answers there, its copy here not removed yet.
#[test]
fn a_box_an_agent_answers_on_holds_it_before_its_old_copy_goes() {
    let world = World::new("held-to-answered");
    world.mark("starts-there");
    an_agent_with_files(&world);
    world.mark("never-leaves-here");
    world.lnk_agent(&TO_B1);
    let noted = std::fs::read_to_string(world.journal()).unwrap();
    assert!(noted.contains("step = \"answered\""), "{noted}");
    held_by_moves(&world, "b1", &["main"]);
    std::fs::remove_file(world.root.join("never-leaves-here")).unwrap();
    let (started, said) = start(&world, "main");
    assert!(started, "{said}");
    assert!(!world.journal().exists(), "{said}");
}

/// Paused for its switch, both ends hold it; copying, or taken back with a
/// stopped copy left there, the box it was going to doesn't: the agent
/// answers where it was.
#[test]
fn a_box_a_move_never_switched_to_holds_nothing() {
    let world = World::new("held-to-steps");
    an_agent_with_files(&world);
    world.mark("kill-at-switch");
    assert!(!world.lnk_agent(&TO_B1).status.success());
    held_by_moves(&world, "b1", &["main"]);
    for (from, to) in [("paused", "copy"), ("copy", "back")] {
        step(&world.journal(), from, to);
        assert_eq!(
            held_on(&world, "b1"),
            serde_json::json!({"lives": []}),
            "{to}"
        );
    }
}

/// Between two boxes, this computer's note still names the old one: both
/// hold the agent, and the start finishes the move, saying where it runs.
#[test]
fn both_boxes_of_a_cut_move_between_them_hold_its_agent() {
    let world = World::new("held-between");
    world.mark("starts-there");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&TO_B1));
    world.mark("started");
    // The copy switched to on azure-1, a home of its own.
    let azure = world.root.join("azure-1");
    let copied = link_test_kit::env::command("cp", &world.root)
        .arg("-a")
        .args([&world.there, &azure])
        .status();
    assert!(copied.unwrap().success());
    write(
        &azure.join(".lnk/safe/link/installation.toml"),
        "schema = 1\nid = \"4zur30n30000\"\nname = \"azure-1\"\n",
    );
    write(
        &world.journal(),
        &format!(
            "schema = 1\n\n[[move]]\nname = \"main\"\nid = \"{ID}\"\n\
             move_id = \"0123456789abcdef0123456789abcdef\"\n\
             from = {{ kind = \"box\", name = \"b1\" }}\n\
             to = {{ kind = \"box\", name = \"azure-1\" }}\n\
             no_start = true\nstep = \"switched\"\n"
        ),
    );
    for on in ["b1", "azure-1"] {
        held_by_moves(&world, on, &["main"]);
    }
    let (started, said) = start(&world, "main");
    assert!(started, "{said}");
    assert!(said.contains("main runs on your box azure-1"), "{said}");
    assert!(!world.journal().exists());
    assert!(!agent_here(&world.there, "main") && agent_here(&azure, "main"));
    let note = world
        .here
        .join(format!(".lnk/safe/agents/transfers/moved/{ID}.toml"));
    let note = std::fs::read_to_string(note).unwrap();
    assert!(note.contains("name = \"azure-1\""), "{note}");
    assert_eq!(held_on(&world, "b1"), serde_json::json!({"lives": []}));
}

/// Main's move ended, it lives on box `on` alone by this computer's note,
/// said with the move home, which then leaves no box holding it.
fn comes_home_from(world: &World, on: &str) {
    assert!(!world.journal().exists());
    let held = held_on(world, on).to_string();
    assert!(held.contains("lnk agent move here --agent main"), "{held}");
    ok(&world.lnk_agent(&HOME));
    assert!(agent_here(&world.here, "main"));
    for on in ["b1", "azure-1"] {
        assert_eq!(held_on(world, on), serde_json::json!({"lives": []}));
    }
}

/// Home from a box, this computer's note ends as the agent lands, before
/// the move does: the box holds it until then, as it may be taken back.
#[test]
fn a_box_a_cut_move_home_left_holds_its_agent() {
    let world = World::new("held-home");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&TO_B1));
    world.mark("never-leaves-b1");
    world.lnk_agent(&HOME);
    held_by_moves(&world, "b1", &["main"]);
    step(&world.journal(), "answered", "switched");
    held_by_moves(&world, "b1", &["main"]);
    std::fs::remove_file(world.root.join("never-leaves-b1")).unwrap();
    let (_, said) = start(&world, "main");
    assert!(!world.journal().exists(), "{said}");
    assert_eq!(held_on(&world, "b1"), serde_json::json!({"lives": []}));
}

/// From a cloud account that hosted it, this computer's note names the
/// account: the box it reached holds it all the same.
#[test]
fn a_box_a_cut_move_from_an_account_reached_holds_its_agent() {
    let world = World::new("held-from-account");
    world.mark("starts-there");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&["move", "--cloud", "host", "--yes"]));
    world.mark("kill-at-answer");
    let cut = world.lnk_agent(&["move", "--on", "b1", "--agent", "main", "--no-start"]);
    assert!(!cut.status.success(), "{}", text(&cut));
    held_by_moves(&world, "b1", &["main"]);
    let (started, said) = start(&world, "main");
    assert!(started, "{said}");
    assert!(said.contains("main runs on your box b1"), "{said}");
    comes_home_from(&world, "b1");
}

/// Once a move from an account to a box finished, the box holds the agent,
/// whether it moved to the account from here or was made there.
#[test]
fn a_box_an_agent_came_to_from_an_account_holds_it() {
    let world = World::new("held-came-from-account");
    an_agent_with_files(&world);
    let note = world
        .here
        .join(format!(".lnk/safe/agents/transfers/moved/{ID}.toml"));
    let to_b1 = ["move", "--on", "b1", "--agent", "main", "--no-start"];
    ok(&world.lnk_agent(&["move", "--cloud", "host", "--yes"]));
    ok(&world.lnk_agent(&to_b1));
    comes_home_from(&world, "b1");
    ok(&world.lnk_agent(&["move", "--cloud", "host", "--yes"]));
    std::fs::remove_file(&note).unwrap();
    ok(&world.lnk_agent(&to_b1));
    comes_home_from(&world, "b1");
}

/// Paused on the box for its move home, it's there alone: the start takes
/// the move back, and it lives there by this computer's note again.
#[test]
fn a_box_a_move_home_paused_on_holds_its_agent() {
    let world = World::new("held-home-paused");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&TO_B1));
    world.mark("kill-at-pause");
    assert!(!world.lnk_agent(&HOME).status.success());
    std::fs::remove_file(world.root.join("kill-at-pause")).unwrap();
    held_by_moves(&world, "b1", &["main"]);
    let (_, said) = start(&world, "main");
    assert!(!world.journal().exists(), "{said}");
    let held = held_on(&world, "b1").to_string();
    assert!(held.contains("lnk agent move here --agent main"), "{held}");
}

/// A whole team's cut move holds every member, and one member's start
/// finishes it for them all.
#[test]
fn a_box_a_teams_cut_move_reached_holds_every_member() {
    let world = World::new("held-team");
    world.mark("starts-there");
    company_here(&world);
    world.mark("kill-at-answer");
    let to_b1 = ["team", "move", "company", "--on", "b1", "--no-start"];
    assert!(!world.lnk_agent(&to_b1).status.success());
    held_by_moves(&world, "b1", &MEMBERS);
    let (started, said) = start(&world, "cfo");
    assert!(started, "{said}");
    assert!(!team_journal(&world).exists(), "{said}");
    assert!(MEMBERS.iter().all(|m| !agent_here(&world.here, m)));
    let held = held_on(&world, "b1").to_string();
    assert!(held.contains("lnk agent move here --agent cfo"), "{held}");
}

/// So does the box a team's cut move home left.
#[test]
fn a_box_a_teams_cut_move_home_left_holds_every_member() {
    let world = World::new("held-team-home");
    company_here(&world);
    ok(&world.lnk_agent(&["team", "move", "company", "--on", "b1", "--no-start"]));
    world.mark("never-leaves-b1");
    world.lnk_agent(&["team", "move", "company", "--here", "--no-start"]);
    held_by_moves(&world, "b1", &MEMBERS);
    step(&team_journal(&world), "answered", "switched");
    held_by_moves(&world, "b1", &MEMBERS);
    std::fs::remove_file(world.root.join("never-leaves-b1")).unwrap();
    let (_, said) = start(&world, "cfo");
    assert!(!team_journal(&world).exists(), "{said}");
    assert_eq!(held_on(&world, "b1"), serde_json::json!({"lives": []}));
}

/// Main's journal of a move from `from` to `to` taken back, its stopped
/// copy still where it was going.
fn taken_back(world: &World, from: &str, to: &str) {
    write(
        &world.journal(),
        &format!(
            "schema = 1\n\n[[move]]\nname = \"main\"\nid = \"{ID}\"\n\
             move_id = \"0123456789abcdef0123456789abcdef\"\n\
             from = {{ kind = \"box\", name = \"{from}\" }}\n\
             to = {{ kind = \"box\", name = \"{to}\" }}\n\
             no_start = true\nstep = \"back\"\n"
        ),
    );
}

/// The stopped copy a move taken back left may be the last: its box goes
/// only while the box the agent is on answers with it.
#[test]
fn a_box_with_a_stopped_copy_is_kept_until_the_agent_answers_elsewhere() {
    let world = World::new("held-back-copy");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&TO_B1));
    world.mark("started");
    taken_back(&world, "b1", "azure-1");
    assert_eq!(held_on(&world, "azure-1"), serde_json::json!({"lives": []}));
    // On b1 itself it's as any agent there.
    let on_b1 = held_on(&world, "b1").to_string();
    assert!(
        on_b1.contains("lnk agent move here --agent main"),
        "{on_b1}"
    );
    for silent in ["dark-b1", "gone-b1"] {
        world.mark(silent);
        let held = held_on(&world, "azure-1").to_string();
        assert!(held.contains("may be the last"), "{silent}: {held}");
        let there = "lnk box run azure-1 -- agent start --agent main";
        assert!(held.contains(there), "{silent}: {held}");
        std::fs::remove_file(world.root.join(silent)).unwrap();
    }
}

/// Home since and whole here, running or not, an agent holds neither box of
/// a move taken back before. A copy here that's going isn't whole: a stopped
/// one on a box may be the last.
#[test]
fn a_box_an_agent_has_left_since_holds_nothing() {
    let world = World::new("held-back-left");
    an_agent_with_files(&world);
    world.mark("started");
    taken_back(&world, "azure-1", "b1");
    world.mark("dark-b1");
    let place = link_agent::moved::Place::of_box("old", None);
    let going = link_agent::moved::Note::new(Some(ID.into()), "main", place);
    let note = world
        .here
        .join(format!(".lnk/safe/agents/transfers/moved/{ID}.toml"));
    write(&note, &link_files::saved::print(&going).unwrap());
    let held = held_on(&world, "b1").to_string();
    assert!(held.contains("may be the last"), "{held}");
    std::fs::remove_file(&note).unwrap();
    for on in ["azure-1", "b1"] {
        assert_eq!(held_on(&world, on), serde_json::json!({"lives": []}));
    }
}

/// Another agent made here since under its name: the refusal names the
/// one that moved by its ID, whose start ends its move and leaves the
/// other as it was.
#[test]
fn a_cut_move_ends_by_the_agents_id_though_another_has_its_name() {
    let world = World::new("held-namesake");
    world.mark("starts-there");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&["move", "--cloud", "host", "--yes"]));
    world.mark("kill-at-answer");
    let cut = world.lnk_agent(&["move", "--on", "b1", "--agent", "main", "--no-start"]);
    assert!(!cut.status.success(), "{}", text(&cut));
    let other = format!(
        "id = \"agent:n4m3s4k30000\"\nharness = \"fake\"\nfiles = \"{}\"\n",
        world.files(&world.here).display()
    );
    crate::common::write_agent(&world.here, "main", &other);
    let id = format!("agent:{ID}");
    held_by_moves(&world, "b1", &[&id]);
    let (started, said) = start(&world, &id);
    assert!(started, "{said}");
    assert!(said.contains("main runs on your box b1"), "{said}");
    assert!(!world.journal().exists(), "{said}");
    assert!(agent_here(&world.here, "main"));
}

/// The lock a move to or from `on` shares and its deletion holds alone.
fn hold_of(world: &World, on: &str) -> std::fs::File {
    let holds = world.here.join(".lnk/safe/boxes/holds");
    std::fs::create_dir_all(&holds).unwrap();
    std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(holds.join(format!("{on}.lock")))
        .unwrap()
}

/// While its box is being deleted, nothing moves there or from there.
#[test]
fn nothing_moves_to_a_box_being_deleted() {
    let world = World::new("held-going");
    company_here(&world);
    let hold = hold_of(&world, "b1");
    hold.try_lock().unwrap();
    let team = ["team", "move", "company", "--on", "b1", "--no-start"];
    let refused = world.lnk_agent(&team);
    let said = text(&refused);
    assert!(!refused.status.success(), "{said}");
    assert!(
        said.contains("b1 is being deleted, so nothing goes there"),
        "{said}"
    );
    assert!(MEMBERS.iter().all(|m| agent_here(&world.here, m)));
    assert!(!team_journal(&world).exists());
    hold.unlock().unwrap();
    ok(&world.lnk_agent(&team));
    hold.try_lock().unwrap();
    let home = ["team", "move", "company", "--here", "--no-start"];
    let refused = text(&world.lnk_agent(&home));
    assert!(refused.contains("b1 is being deleted"), "{refused}");
    hold.unlock().unwrap();
    ok(&world.lnk_agent(&home));
}

/// A move of one agent or of a team holds its box from its first look until
/// it ends, and a deletion that has the box first stops it with the agent
/// as it was.
#[test]
fn a_move_holds_its_box_until_it_ends() {
    let holds = |test: &str, make: fn(&World), one: &str, to_b1: &[&str]| {
        let world = World::new(test);
        make(&world);
        let hold = hold_of(&world, "b1");
        hold.try_lock().unwrap();
        let said = text(&world.lnk_agent(to_b1));
        assert!(
            said.contains("b1 is being deleted, so nothing goes there"),
            "{said}"
        );
        assert!(agent_here(&world.here, one) && !world.journal().exists());
        hold.unlock().unwrap();
        let (at, go) = (world.root.join("at-switch"), world.root.join("go"));
        write(
            &world.root.join("before-switch"),
            &format!(
                ": > '{}'; while [ ! -e '{}' ]; do sleep 0.02; done",
                at.display(),
                go.display()
            ),
        );
        std::thread::scope(|scope| {
            let moving = scope.spawn(|| world.lnk_agent(to_b1));
            let second = std::time::Duration::from_secs(1);
            link_test_kit::wait::eventually("the switch", second * 20, || at.exists());
            let deletes = hold.try_lock();
            write(&go, "");
            ok(&moving.join().unwrap());
            assert!(deletes.is_err());
        });
        assert!(!agent_here(&world.here, one));
        hold.try_lock().unwrap();
    };
    holds("held-moving", an_agent_with_files, "main", &TO_B1);
    let team = ["team", "move", "company", "--on", "b1", "--no-start"];
    holds("held-moving-team", company_here, "cfo", &team);
}

/// A cut move picked up again takes the box before it touches anything:
/// while the box is being deleted, the move waits as it was.
#[test]
fn a_cut_move_waits_while_its_box_is_being_deleted() {
    let waits = |test: &str, make: fn(&World), one: &str, to_b1: &[&str]| {
        let world = World::new(test);
        world.mark("starts-there");
        make(&world);
        world.mark("kill-at-answer");
        assert!(!world.lnk_agent(to_b1).status.success());
        let journal = match one {
            "main" => world.journal(),
            _ => team_journal(&world),
        };
        let noted = std::fs::read_to_string(&journal).unwrap();
        let hold = hold_of(&world, "b1");
        hold.try_lock().unwrap();
        let (started, said) = start(&world, one);
        assert!(!started, "{said}");
        assert!(said.contains("b1 is being deleted"), "{said}");
        assert_eq!(std::fs::read_to_string(&journal).unwrap(), noted);
        hold.unlock().unwrap();
        let (started, said) = start(&world, one);
        assert!(started, "{said}");
        assert!(!journal.exists(), "{said}");
    };
    waits("held-resumed", an_agent_with_files, "main", &TO_B1);
    let team = ["team", "move", "company", "--on", "b1", "--no-start"];
    waits("held-resumed-team", company_here, "cfo", &team);
}

/// Taken back to its box with a copy here that wouldn't go, the agent
/// answers on the box alone: files here don't let the box go.
#[test]
fn a_box_holds_an_agent_taken_back_whose_copy_here_wont_go() {
    let world = World::new("held-back-here");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&TO_B1));
    world.mark("never-leaves-b1");
    world.lnk_agent(&HOME);
    assert!(agent_here(&world.here, "main") && agent_here(&world.there, "main"));
    step(&world.journal(), "answered", "back");
    held_by_moves(&world, "b1", &["main"]);
}

/// A deletion cut off after its cloud was asked holds the box as one that
/// runs does; another machine of its name since isn't the one it was for.
#[test]
fn nothing_goes_to_a_box_whose_deletion_was_cut_off() {
    let world = World::new("held-cut-deletion");
    an_agent_with_files(&world);
    drop(hold_of(&world, "b1"));
    let begun = world.here.join(".lnk/safe/boxes/holds/b1.lock");
    write(&begun, "m-b1");
    let create = ["create", "side", "--on", "b1", "--yes"];
    for command in [&TO_B1[..], &create] {
        let refused = world.lnk_agent(command);
        let said = text(&refused);
        assert!(!refused.status.success(), "{said}");
        assert!(said.contains("deletion of your box b1 was cut"), "{said}");
        assert!(said.contains("lnk box delete b1 finishes"), "{said}");
    }
    assert!(agent_here(&world.here, "main") && !world.journal().exists());
    write(&begun, "m-old");
    ok(&world.lnk_agent(&TO_B1));
}

/// No agent is made on a box as it's deleted.
#[test]
fn no_agent_is_made_on_a_box_being_deleted() {
    let world = World::new("held-create");
    an_agent_with_files(&world);
    let hold = hold_of(&world, "b1");
    hold.try_lock().unwrap();
    let made = world.lnk_agent(&["create", "side", "--on", "b1", "--yes"]);
    let said = text(&made);
    assert!(!made.status.success(), "{said}");
    assert!(said.contains("b1 is being deleted"), "{said}");
    assert!(!agent_here(&world.there, "side"));
}

/// Agent `name`'s VM box g1 on this computer, stopped: made there, so its
/// note here has no ID.
fn on_a_stopped_guest(world: &World, name: &str) {
    let binding = serde_json::json!({
        "name": "g1", "machine_id": "k3v9q2x7m1ab", "request_id": "r1",
        "inputs": {"vm": null, "environment": null}, "vm_source": "caller",
        "policy": {"revision": 1, "vm_required": false},
        "request": {}, "plan": {}, "handle": null,
        "lease": {"kind": "retained", "principal_expires_at": null},
        "lifetime": "borrowed", "manager_root": "/", "bootstrap": null,
        "readiness": {"vm": true, "ssh": true, "link": true, "sandbox": true, "environment": true},
        "state": "stopped", "intent": "stopped", "intent_revision": 1,
        "created_at": 1, "failure": null,
    });
    let there = link_agent::moved::Place::of_box("g1", Some("k3v9q2x7m1ab".into()));
    let note = link_agent::moved::Note::new(None, name, there);
    let notes = world.here.join(".lnk/safe/agents/transfers/moved");
    write(
        &notes.join(format!("{name}.toml")),
        &link_files::saved::print(&note).unwrap(),
    );
    let answer = serde_json::json!({"kind": "binding", "value": binding});
    write(
        &world.root.join("guest.json"),
        &serde_json::json!({"version": 1, "result": {"Ok": answer}}).to_string(),
    );
}

/// How many times g1 was started.
fn starts(world: &World) -> usize {
    std::fs::read_to_string(world.root.join("guest-asked"))
        .unwrap_or_default()
        .matches(r#""op":"start""#)
        .count()
}

/// A stopped VM box isn't started for its agent as it's deleted, and is
/// once the deletion is over.
#[test]
fn no_vm_box_starts_for_its_agent_as_its_deleted() {
    let world = World::new("held-guest");
    on_a_stopped_guest(&world, "side");
    let hold = hold_of(&world, "g1");
    hold.try_lock().unwrap();
    let refused = world.lnk_agent(&["show", "side"]);
    let said = text(&refused);
    assert!(!refused.status.success(), "{said}");
    assert!(said.contains("g1 is being deleted"), "{said}");
    assert_eq!(starts(&world), 0, "{said}");
    hold.unlock().unwrap();
    let said = text(&world.lnk_agent(&["show", "side"]));
    assert_eq!(starts(&world), 1, "{said}");
}

/// `--agent` reaches an agent whose VM box sleeps, waking it, as `lnk
/// agent show` does; a name on another machine wakes nothing.
#[test]
fn an_agent_in_a_stopped_vm_box_is_reached_by_its_name() {
    let world = World::new("guest-asleep");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&TO_B1));
    std::fs::remove_file(
        world
            .here
            .join(format!(".lnk/safe/agents/transfers/moved/{ID}.toml")),
    )
    .unwrap();
    // The guest has the agent, and b1 is no box of yours.
    // Its ID is the one its provider made it with, as a guest's is.
    write(
        &world.there.join(".lnk/safe/link/installation.toml"),
        "schema = 1\nid = \"k3v9q2x7m1ab\"\nname = \"g1\"\n",
    );
    world.mark("lost-b1");
    on_a_stopped_guest(&world, "main");
    let elsewhere = world.lnk_agent(&["skill", "list", "--agent", "main@old"]);
    assert!(!elsewhere.status.success(), "{}", text(&elsewhere));
    assert_eq!(starts(&world), 0);
    ok(&world.lnk_agent(&["skill", "list", "--agent", "main"]));
    assert_eq!(starts(&world), 1);
}

/// A move cut off as it switched, and taken back: main is here, and a
/// stopped copy of it on b1, which doesn't answer.
fn taken_back_from_b1(world: &World) {
    an_agent_with_files(world);
    world.mark("drop-after-switch");
    assert!(!world.lnk_agent(&TO_B1).status.success());
    let noted = std::fs::read_to_string(world.journal()).unwrap();
    assert!(noted.contains("step = \"back\""), "{noted}");
    assert!(agent_here(&world.here, "main") && agent_here(&world.there, "main"));
}

/// Gone on to another box since a move of it was taken back here, an agent
/// that doesn't answer there may be whole only in the copy that move left.
#[test]
fn a_copy_left_on_a_box_is_kept_once_its_agent_moved_on_and_is_silent() {
    let world = World::new("held-moved-on");
    taken_back_from_b1(&world);
    assert_eq!(held_on(&world, "b1"), serde_json::json!({"lives": []}));
    let azure = world.root.join("azure-1");
    std::fs::create_dir_all(&azure).unwrap();
    ok(&world.lnk_agent(&["move", "--cloud", "azure", "--no-start", "--yes"]));
    assert!(agent_here(&azure, "main") && !agent_here(&world.here, "main"));
    assert_eq!(held_on(&world, "b1"), serde_json::json!({"lives": []}));
    world.mark("dark-azure-1");
    let held = held_on(&world, "b1").to_string();
    assert!(held.contains("may be the last"), "{held}");
    std::fs::remove_file(world.root.join("started")).unwrap();
    let held = held_on(&world, "b1").to_string();
    assert!(held.contains("may be the last"), "{held}");
}

/// Started by hand on the box its move was taken back from, an agent holds
/// that box while it runs there, though it's whole here too; so does a member
/// of a team.
#[test]
fn a_box_where_a_copy_left_was_started_is_kept() {
    let world = World::new("held-back-runs");
    taken_back_from_b1(&world);
    std::fs::remove_file(world.root.join("dark-b1")).unwrap();
    let team = World::new("held-back-team-runs");
    company_here(&team);
    team.mark("kill-at-answer");
    let to_b1 = ["team", "move", "company", "--on", "b1", "--no-start"];
    assert!(!team.lnk_agent(&to_b1).status.success());
    step(&team_journal(&team), "switched", "back");
    for (world, name) in [(&world, "main"), (&team, "cfo")] {
        assert_eq!(held_on(world, "b1"), serde_json::json!({"lives": []}));
        world.mark("runs-on-b1");
        let held = held_on(world, "b1").to_string();
        assert!(held.contains(&format!("{name} runs on b1")), "{held}");
        let stop = format!("lnk box run b1 -- agent stop --agent {name}");
        assert!(held.contains(&stop), "{held}");
        std::fs::remove_file(world.root.join("runs-on-b1")).unwrap();
        assert_eq!(held_on(world, "b1"), serde_json::json!({"lives": []}));
    }
}

/// Notes a deletion of b1 its cloud was asked for, cut off.
fn deletion_cut_off(world: &World) {
    drop(hold_of(world, "b1"));
    write(&world.here.join(".lnk/safe/boxes/holds/b1.lock"), "m-b1");
}

/// Whole here, an agent starts though the deletion of the
/// box its copy is on was cut off: the box counts as one that doesn't
/// answer, even when it does.
#[test]
fn an_agent_whole_here_never_waits_for_a_box_whose_deletion_was_cut_off() {
    // The harness here is a stand-in, so a start ends as it's set up.
    let goes_on = |said: &str| {
        assert!(!said.contains("was cut off"), "{said}");
        assert!(said.contains("Setting up fake"), "{said}");
    };
    let world = World::new("cut-deletion-start");
    taken_back_from_b1(&world);
    std::fs::remove_file(world.root.join("dark-b1")).unwrap();
    deletion_cut_off(&world);
    let (_, said) = start(&world, "main");
    goes_on(&said);
    assert!(said.contains("main stays on this computer"), "{said}");
    assert!(agent_here(&world.here, "main") && agent_here(&world.there, "main"));
    // Deleted once word of its copy isn't lost with it.
    let delete = ["delete", "main", "--yes"];
    let kept = text(&world.lnk_agent(&delete));
    assert!(kept.contains("lnk box delete b1"), "{kept}");
    assert!(kept.contains("lnk box start b1"), "{kept}");
    write(&world.here.join(".lnk/safe/boxes/holds/b1.lock"), "");
    ok(&world.lnk_agent(&delete));
    assert!(!agent_here(&world.here, "main") && !agent_here(&world.there, "main"));
    // Home already, with only the box's copy left to remove.
    let world = World::new("cut-deletion-home");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&TO_B1));
    world.mark("never-leaves-b1");
    world.lnk_agent(&HOME);
    deletion_cut_off(&world);
    let (_, said) = start(&world, "main");
    goes_on(&said);
    assert!(agent_here(&world.here, "main") && world.journal().exists());
}

/// Its team too, taken back to this computer.
#[test]
fn a_team_whole_here_never_waits_for_a_box_whose_deletion_was_cut_off() {
    let world = World::new("cut-deletion-team");
    company_here(&world);
    world.mark("kill-at-answer");
    let to_b1 = ["team", "move", "company", "--on", "b1", "--no-start"];
    assert!(!world.lnk_agent(&to_b1).status.success());
    deletion_cut_off(&world);
    let (_, said) = start(&world, "cfo");
    assert!(!said.contains("was cut off"), "{said}");
    assert!(MEMBERS.iter().all(|m| agent_here(&world.here, m)));
    let noted = std::fs::read_to_string(team_journal(&world)).unwrap();
    assert!(noted.contains("step = \"back\""), "{noted}");
}

/// Answering on that box, an agent isn't settled there: its copy here stays
/// as it is until the deletion is over.
#[test]
fn an_agent_on_a_box_whose_deletion_was_cut_off_waits() {
    let world = World::new("cut-deletion-there");
    an_agent_with_files(&world);
    world.mark("never-leaves-here");
    world.lnk_agent(&TO_B1);
    std::fs::remove_file(world.root.join("never-leaves-here")).unwrap();
    let noted = std::fs::read_to_string(world.journal()).unwrap();
    assert!(noted.contains("step = \"answered\""), "{noted}");
    deletion_cut_off(&world);
    let (started, said) = start(&world, "main");
    assert!(!started, "{said}");
    assert!(said.contains("deletion of your box b1 was cut"), "{said}");
    assert!(agent_here(&world.here, "main"));
    assert_eq!(std::fs::read_to_string(world.journal()).unwrap(), noted);
}

/// A move between two boxes taken back before, its agent home since: the
/// start says it's here, never on the box that move began from.
#[test]
fn a_start_says_where_an_agent_taken_back_is_now() {
    let world = World::new("back-since");
    an_agent_with_files(&world);
    world.mark("started");
    taken_back(&world, "azure-1", "b1");
    let (_, said) = start(&world, "main");
    assert!(!said.contains("main answers on your box azure-1"), "{said}");
    assert!(said.contains("main stays on this computer"), "{said}");
}

/// A box's hold that can't be read is named, with what writes it again.
#[test]
fn an_unreadable_hold_is_named() {
    let world = World::new("hold-unreadable");
    an_agent_with_files(&world);
    drop(hold_of(&world, "b1"));
    let hold = world.here.join(".lnk/safe/boxes/holds/b1.lock");
    std::fs::write(&hold, [0xff, 0xfe]).unwrap();
    let said = text(&world.lnk_agent(&TO_B1));
    assert!(said.contains(".lnk/safe/boxes/holds/b1.lock"), "{said}");
    assert!(said.contains("lnk box start b1"), "{said}");
    assert!(agent_here(&world.here, "main"), "{said}");
}

/// Started by hand on the box whose deletion was cut off, an agent isn't
/// started here beside it: neither once its move was taken back, nor after
/// one cut as it had switched.
#[test]
fn an_agent_that_runs_on_a_box_whose_deletion_was_cut_off_isnt_started_here() {
    let back = World::new("cut-deletion-runs");
    taken_back_from_b1(&back);
    std::fs::remove_file(back.root.join("dark-b1")).unwrap();
    let switched = World::new("cut-deletion-switched");
    an_agent_with_files(&switched);
    switched.mark("kill-at-answer");
    assert!(!switched.lnk_agent(&TO_B1).status.success());
    for world in [&back, &switched] {
        world.mark("runs-on-b1");
        deletion_cut_off(world);
        let noted = std::fs::read_to_string(world.journal()).unwrap();
        let (_, said) = start(world, "main");
        assert!(said.contains("deletion of your box b1 was cut"), "{said}");
        // What keeps the copy that works comes first.
        let ways = ["lnk box start b1", "lnk box delete b1"].map(|way| said.find(way).unwrap());
        assert!(ways.is_sorted(), "{said}");
        assert!(!said.contains("Setting up fake"), "{said}");
        assert_eq!(std::fs::read_to_string(world.journal()).unwrap(), noted);
        assert!(agent_here(&world.here, "main") && agent_here(&world.there, "main"));
    }
}

/// Nor is a member of a team.
#[test]
fn a_member_that_runs_on_a_box_whose_deletion_was_cut_off_isnt_started_here() {
    let world = World::new("cut-deletion-team-runs");
    company_here(&world);
    world.mark("kill-at-answer");
    let to_b1 = ["team", "move", "company", "--on", "b1", "--no-start"];
    assert!(!world.lnk_agent(&to_b1).status.success());
    world.mark("runs-on-b1");
    deletion_cut_off(&world);
    let noted = std::fs::read_to_string(team_journal(&world)).unwrap();
    let (_, said) = start(&world, "cfo");
    assert!(said.contains("deletion of your box b1 was cut"), "{said}");
    assert_eq!(
        std::fs::read_to_string(team_journal(&world)).unwrap(),
        noted
    );
}

/// Home, with its copy still on a box whose deletion was cut off, an agent
/// is deleted only once that copy went too.
#[test]
fn a_deletion_of_an_agent_never_loses_its_copy_on_a_box() {
    let world = World::new("cut-deletion-delete");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&TO_B1));
    world.mark("never-leaves-b1");
    world.lnk_agent(&HOME);
    deletion_cut_off(&world);
    let delete = ["delete", "main", "--yes"];
    let kept = world.lnk_agent(&delete);
    assert!(!kept.status.success(), "{}", text(&kept));
    assert!(agent_here(&world.here, "main") && world.journal().exists());
    std::fs::remove_file(world.root.join("never-leaves-b1")).unwrap();
    ok(&world.lnk_agent(&delete));
    assert!(!agent_here(&world.here, "main") && !agent_here(&world.there, "main"));
}

/// Nor its team's: taken back, or home.
#[test]
fn a_deletion_of_a_member_never_loses_its_copy_on_a_box() {
    let delete = ["delete", "cfo", "--yes"];
    let world = World::new("cut-deletion-team-back");
    company_here(&world);
    world.mark("kill-at-answer");
    let to_b1 = ["team", "move", "company", "--on", "b1", "--no-start"];
    assert!(!world.lnk_agent(&to_b1).status.success());
    deletion_cut_off(&world);
    let kept = world.lnk_agent(&delete);
    assert!(!kept.status.success(), "{}", text(&kept));
    assert!(text(&kept).contains("lnk box delete b1"), "{}", text(&kept));
    assert!(agent_here(&world.here, "cfo") && team_journal(&world).exists());

    let world = World::new("cut-deletion-team-delete");
    company_here(&world);
    ok(&world.lnk_agent(&to_b1));
    world.mark("never-leaves-b1");
    world.lnk_agent(&["team", "move", "company", "--here", "--no-start"]);
    deletion_cut_off(&world);
    let kept = world.lnk_agent(&delete);
    assert!(!kept.status.success(), "{}", text(&kept));
    assert!(agent_here(&world.here, "cfo") && team_journal(&world).exists());
}

/// Whole here, an agent starts whatever box an old move of it came from.
#[test]
fn an_agent_whole_here_never_waits_for_the_box_an_old_move_left() {
    let world = World::new("cut-deletion-source");
    an_agent_with_files(&world);
    taken_back(&world, "b1", "azure-1");
    deletion_cut_off(&world);
    let (_, said) = start(&world, "main");
    assert!(!said.contains("was cut off"), "{said}");
    assert!(said.contains("Setting up fake"), "{said}");
}

/// A copy a move here left when it was taken back isn't where its agent is.
#[test]
fn a_start_never_says_an_agent_is_where_its_move_didnt_finish() {
    let world = World::new("back-here");
    an_agent_with_files(&world);
    world.mark("never-leaves-here");
    world.lnk_agent(&TO_B1);
    taken_back(&world, "b1", "here");
    let noted = std::fs::read_to_string(world.journal()).unwrap();
    let here = noted.replace("{ kind = \"box\", name = \"here\" }", "{ kind = \"here\" }");
    assert_ne!(noted, here);
    write(&world.journal(), &here);
    let (_, said) = start(&world, "main");
    assert!(!said.contains("main stays on this computer"), "{said}");
    assert!(said.contains("on your box b1; its copy"), "{said}");
}

/// A name on another machine never asks about a guest here.
#[test]
fn a_name_on_another_machine_asks_nothing_of_a_guest_here() {
    let world = World::new("guest-unrelated");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&TO_B1));
    let notes = world.here.join(".lnk/safe/agents/transfers/moved");
    std::fs::remove_file(notes.join(format!("{ID}.toml"))).unwrap();
    on_a_stopped_guest(&world, "main");
    // Made again since: it's another guest than the one noted.
    let guest = world.root.join("guest.json");
    let made = std::fs::read_to_string(&guest).unwrap();
    write(&guest, &made.replace("k3v9q2x7m1ab", "p8r2c4n6w0zt"));
    let home = ["move", "here", "--agent", "main@b1", "--no-start"];
    let said = text(&world.lnk_agent(&home));
    assert!(agent_here(&world.here, "main"), "{said}");
    assert!(!world.root.join("guest-asked").exists());
}
