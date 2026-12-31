//! One place runs an agent: what starts, moves out or deletes one here
//! waits its turn, and looks again before it acts.

use std::path::PathBuf;
use std::time::Duration;

use link_agent::journal::{Journal, Step};

use crate::schedules::{World, can_run, imported_with, ok};

mod starting;

const HERMES_SERVICE: &str = ".config/systemd/user/hermes-made-up.service";

const MOVE_OUT: [&str; 8] = [
    "migrate", "--from", "link", "--to", "hermes", "--agent", "openclaw", "--yes",
];

/// Hermes's own service there, on, as its adapter names it from now on.
fn service_on(world: &World) -> PathBuf {
    service_at(world, HERMES_SERVICE)
}

/// [`service_on`], at `at` in the home folder.
fn service_at(world: &World, at: &str) -> PathBuf {
    let service = world.home.join(at);
    std::fs::create_dir_all(service.parent().unwrap()).unwrap();
    std::fs::write(&service, "[Service]\n").unwrap();
    let hermes = world.bin.join("lnk-hermes");
    let script = std::fs::read_to_string(&hermes).unwrap();
    let says = format!("\"service\":\"{}\"", service.display());
    link_test_kit::write_program(&hermes, script.replace("\"service\":null", &says)).unwrap();
    service
}

/// OpenClaw's agent brought in.
fn brought_in() -> World {
    let world = World::new();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    world
}

fn said(output: &std::process::Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// The lock a move of the agent holds.
fn lock_of(world: &World) -> std::fs::File {
    let safe = world.home.join(".lnk/safe/agents");
    let identity = std::fs::read_to_string(safe.join("openclaw/identity.toml")).unwrap();
    let identity: toml::Table = identity.parse().unwrap();
    let locks = safe.join("transfers/moving");
    std::fs::create_dir_all(&locks).unwrap();
    std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(locks.join(format!("{}.lock", identity["id"].as_str().unwrap())))
        .unwrap()
}

fn journal_of(world: &World) -> PathBuf {
    world.home.join(".lnk/safe/agents/journal/openclaw.toml")
}

/// A place in a stand-in adapter where it stops until it's let go on.
struct Hold(PathBuf);

impl Hold {
    /// `lnk-<name>` holds where its script says `at`.
    fn new(world: &World, name: &str, at: &str) -> Self {
        let program = world.bin.join(format!("lnk-{name}"));
        let script = std::fs::read_to_string(&program).unwrap();
        assert!(script.contains(at));
        let hold = world.bin.join("hold");
        std::fs::write(&hold, "").unwrap();
        let holds = format!(
            "{at}\n    if [ -e '{0}' ]; then : > '{0}.reached'; while [ -e '{0}' ]; do sleep 0.02; done; fi\n",
            hold.display()
        );
        link_test_kit::write_program(&program, script.replacen(at, &holds, 1)).unwrap();
        Self(hold)
    }

    fn reached(&self) {
        let reached = self.0.with_extension("reached");
        link_test_kit::wait::appears("the hold", &reached, Duration::from_secs(60));
    }

    fn let_go(&self) {
        if self.0.exists() {
            std::fs::remove_file(&self.0).unwrap();
        }
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.let_go();
    }
}

/// What `args` say, with `meanwhile` run while they're held at `hold`.
fn held_while(
    world: &World,
    hold: &Hold,
    args: &[&str],
    meanwhile: impl FnOnce(),
) -> std::process::Output {
    std::thread::scope(|scope| {
        let running = scope.spawn(|| world.run(args));
        hold.reached();
        meanwhile();
        hold.let_go();
        running.join().unwrap()
    })
}

/// A move that began while a start was still setting up holds the agent:
/// the start ends there.
#[test]
fn a_start_ends_where_a_move_began_meanwhile() {
    if !can_run() {
        return;
    }
    let world = brought_in();
    let hold = Hold::new(&world, "openclaw", "  install)");
    let lock = lock_of(&world);
    let start = ["start", "--agent", "openclaw", "--foreground"];
    let started = held_while(&world, &hold, &start, || lock.lock().unwrap());
    let said = said(&started);
    assert!(!started.status.success(), "{said}");
    assert!(said.contains("being moved"), "{said}");
}

/// Moved out whole while a start was still setting up, it runs there: the
/// start ends, and the one after it brings the agent back.
#[test]
fn a_start_ends_where_the_agent_moved_out_meanwhile() {
    if !can_run() {
        return;
    }
    let world = brought_in();
    let start = ["start", "--agent", "openclaw", "--foreground", "--yes"];
    ok(world.run(&MOVE_OUT));
    // What a move out finished leaves, put back once the start is past
    // its own look: a start holds what a switch's start would need.
    let records = world.home.join(".lnk/safe/agents/migrations");
    let finished = records.join("openclaw-from-link.toml");
    let record = std::fs::read(&finished).unwrap();
    ok(world.run(&start));
    assert!(!finished.exists());
    let hold = Hold::new(&world, "hermes", "  configure)");
    let started = held_while(&world, &hold, &start, || {
        std::fs::write(&finished, &record).unwrap();
    });
    let text = said(&started);
    assert!(!started.status.success(), "{text}");
    assert!(text.contains("lnk agent start --agent openclaw"), "{text}");
    assert!(finished.is_file(), "{text}");
    ok(world.run(&start));
    assert!(records.join("openclaw-from-hermes.toml").is_file());
}

/// While a move out switches the agent's harness, only that switch starts
/// it: a person's own restart or switch waits.
#[test]
fn only_the_moves_own_switch_starts_the_agent() {
    if !can_run() {
        return;
    }
    let world = brought_in();
    let steps = vec![
        Step::Switch {
            to: "hermes".into(),
        },
        Step::Stop,
    ];
    let journal = Journal::plan("openclaw", "hermes", steps);
    link_files::saved::write(&journal_of(&world), &journal).unwrap();
    let lock = lock_of(&world);
    lock.lock().unwrap();
    for args in [
        &["restart", "--agent", "openclaw"][..],
        &["start", "--agent", "openclaw", "--foreground"],
        &["harness", "set", "hermes", "--yes", "--foreground"],
    ] {
        let done = world.run(args);
        let said = said(&done);
        assert!(!done.status.success(), "{args:?}: {said}");
        assert!(said.contains("being moved"), "{args:?}: {said}");
    }
}

/// An agent isn't deleted from under its move.
#[test]
fn an_agent_isnt_deleted_while_its_move_runs() {
    if !can_run() {
        return;
    }
    let world = brought_in();
    let lock = lock_of(&world);
    lock.lock().unwrap();
    let deleted = world.run(&["delete", "openclaw", "--yes"]);
    let text = said(&deleted);
    assert!(!deleted.status.success(), "{text}");
    assert!(text.contains("being moved"), "{text}");
    let settings = world.home.join("Link/Safe/Agents/openclaw/agent.toml");
    assert!(settings.is_file(), "{text}");
    lock.unlock().unwrap();
    ok(world.run(&["delete", "openclaw", "--yes"]));
    assert!(!settings.exists());
}

/// Deleted once its move out had turned the other install's service on,
/// that service is off, and nothing runs that nobody owns.
#[test]
fn a_delete_ends_a_move_out_whose_service_was_on() {
    if !can_run() {
        return;
    }
    let world = brought_in();
    let fails = world.bin.join("lnk-hermes.fails");
    std::fs::write(&fails, "").unwrap();
    assert!(!world.run(&MOVE_OUT).status.success());
    let service = service_on(&world);
    // What ran answered someone.
    std::fs::write(world.home.join(".hermes/answered.md"), "Yes.").unwrap();
    let text = ok(world.run(&["delete", "openclaw", "--yes"]));
    assert!(!service.exists(), "it runs on: {text}");
    // Kept aside, and said.
    assert!(!world.home.join(".hermes").exists(), "{text}");
    let kept = crate::schedules::put_aside(&world);
    assert_eq!(kept.len(), 1, "{text}");
    assert!(kept[0].join("answered.md").is_file(), "{text}");
    let name = kept[0].file_name().unwrap().to_str().unwrap();
    assert!(text.contains(name), "{text}");
    assert!(!journal_of(&world).exists(), "{text}");
    let settings = world.home.join("Link/Safe/Agents/openclaw/agent.toml");
    assert!(settings.is_file(), "{text}");
}

/// A move out planned while another began never takes its journal's place.
#[test]
fn a_plan_never_replaces_another_moves_journal() {
    if !can_run() {
        return;
    }
    let world = brought_in();
    let hold = Hold::new(&world, "hermes", "  native)");
    let other = Journal::plan("openclaw", "deepseek", vec![Step::Stop]);
    let moved = held_while(&world, &hold, &MOVE_OUT, || {
        link_files::saved::write(&journal_of(&world), &other).unwrap()
    });
    let text = said(&moved);
    assert!(!moved.status.success(), "{text}");
    let kept = std::fs::read_to_string(journal_of(&world)).unwrap();
    assert!(kept.contains("deepseek"), "{kept}");
    assert!(
        text.contains("lnk agent migrate --from link --to deepseek --agent openclaw"),
        "{text}"
    );
    assert!(!world.home.join(".hermes").exists(), "{text}");
}

/// The other install's installer ends with the `lnk` that ran it: left
/// behind, it would turn its service on beside a start.
#[test]
fn an_installer_ends_with_the_move_that_ran_it() {
    if !can_run() {
        return;
    }
    let world = brought_in();
    let hermes = world.bin.join("lnk-hermes");
    let pid = world.bin.join("installer.pid");
    let script = std::fs::read_to_string(&hermes).unwrap();
    let installs = format!(
        "*) echo $$ > '{0}.new'; mv '{0}.new' '{0}'; exec sleep 300 ;;\n    esac\n    exit 0 ;;\n  *) exec",
        pid.display()
    );
    let was = "*) cat >/dev/null ;;\n    esac\n    exit 0 ;;\n  *) exec";
    assert!(script.contains(was));
    link_test_kit::write_program(&hermes, script.replace(was, &installs)).unwrap();
    let mut command = world.command(&MOVE_OUT);
    let mut moving = command
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    link_test_kit::wait::appears("the installer", &pid, Duration::from_secs(60));
    let installer: i32 = std::fs::read_to_string(&pid)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    moving.kill().unwrap();
    moving.wait().unwrap();
    let ended = link_test_kit::within("the installer to end", Duration::from_secs(10), || {
        // Gone, or a zombie nobody reaped yet.
        let state = std::fs::read_to_string(format!("/proc/{installer}/stat"));
        state
            .map_or(true, |stat| {
                stat.rsplit(')')
                    .next()
                    .is_some_and(|rest| rest.trim_start().starts_with('Z'))
            })
            .then_some(())
    });
    if ended.is_err() {
        // SAFETY: the stand-in installer this test started, left behind.
        unsafe { libc::kill(installer, libc::SIGKILL) };
    }
    ended.unwrap();
}

/// A switch that fails keeps what its start noted: the service it turned
/// off comes back on as the agent is deleted.
#[test]
fn a_failed_switch_keeps_what_its_start_noted() {
    if !can_run() {
        return;
    }
    let world = brought_in();
    let service = service_on(&world);
    ok(world.run(&MOVE_OUT));
    let link = world.bin.join("lnk-harness");
    let script = std::fs::read_to_string(&link).unwrap();
    let fails = script.replacen("  configure)", "  configure) exit 1 ;;\n  configures)", 1);
    assert_ne!(fails, script);
    link_test_kit::write_program(&link, fails).unwrap();
    let switched = world.run(&["harness", "set", "link", "--yes", "--foreground"]);
    let text = said(&switched);
    assert!(!switched.status.success(), "{text}");
    assert!(!service.exists(), "{text}");
    ok(world.run(&["delete", "openclaw", "--yes"]));
    assert!(service.exists(), "{text}");
}

/// The way through Link, from OpenClaw to Hermes.
const THROUGH: [&str; 8] = [
    "migrate", "--from", "openclaw", "--to", "hermes", "--agent", "openclaw", "--yes",
];

/// `world`, whose own delete of an agent that passed through Link runs
/// `delete` first while the file it gives is there; and its service on.
fn passing_through(world: &World, delete: &str) -> (PathBuf, PathBuf) {
    crate::schedules::begun(world);
    let service = service_on(world);
    let fails = world.bin.join("delete.fails");
    std::fs::write(&fails, "").unwrap();
    let core = world.bin.join("lnk");
    let script = std::fs::read_to_string(&core).unwrap();
    let agent = "  agent) shift; exec";
    assert!(script.contains(agent));
    let failing = format!(
        "  agent) shift\n    case \"$*\" in delete*--during-migration*) if [ -e '{}' ]; then\n      \
         {delete}\n      exit 3; fi ;; esac\n    exec",
        fails.display()
    );
    link_test_kit::write_core(&core, script.replacen(agent, &failing, 1)).unwrap();
    (fails, service)
}

/// An agent written out on its way through Link, its Hermes's service on,
/// whose copy under Link couldn't be deleted: the file that makes it fail,
/// and the service.
fn stuck_passing_through(world: &World) -> (PathBuf, PathBuf) {
    let (fails, service) = passing_through(world, ":");
    let text = said(&world.run(&THROUGH));
    assert!(
        text.contains("Couldn't delete openclaw under Link"),
        "{text}"
    );
    let again = "lnk agent migrate --from openclaw --to hermes --agent openclaw";
    assert!(text.contains(again), "{text}");
    assert!(service.exists(), "{text}");
    (fails, service)
}

/// That it's out as Hermes's, and nothing of it is left under Link.
#[track_caller]
fn is_out(world: &World, service: &std::path::Path, text: &str) {
    assert!(service.exists(), "{text}");
    assert!(!settings_of(world).exists(), "{text}");
    assert!(!journal_of(world).exists(), "{text}");
    let records = world.home.join(".lnk/safe/agents/migrations");
    let record = std::fs::read_to_string(records.join("openclaw-from-openclaw.toml")).unwrap();
    assert!(record.contains("to = \"hermes\""), "{record}");
}

fn settings_of(world: &World) -> PathBuf {
    world.home.join("Link/Safe/Agents/openclaw/agent.toml")
}

/// Started before its copy under Link is gone, an agent that passed
/// through runs in one place: the other's service is off first.
#[test]
fn an_agent_that_passed_through_runs_in_one_place() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let (fails, service) = stuck_passing_through(&world);
    let text = ok(world.run(&["start", "--agent", "openclaw", "--foreground"]));
    assert!(!service.exists(), "it runs there too: {text}");
    // Carried on, it's written out as it is now, and goes from here.
    std::fs::remove_file(&fails).unwrap();
    let text = ok(world.run(&THROUGH));
    assert!(!settings_of(&world).exists(), "{text}");
    assert!(!journal_of(&world).exists(), "{text}");
}

/// Run again, a move through Link only takes the copy under Link away:
/// what the agent did where it went is left alone.
#[test]
fn a_move_through_link_is_finished_by_running_it_again() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let (fails, service) = stuck_passing_through(&world);
    assert!(settings_of(&world).exists());
    let since = world.home.join(".hermes/since.md");
    std::fs::write(&since, "done there").unwrap();
    std::fs::remove_file(&fails).unwrap();
    let text = ok(world.run(&THROUGH));
    assert!(since.is_file(), "{text}");
    is_out(&world, &service, &text);
}

/// Killed once the copy under Link went, the move is over: nothing of it
/// is left for another agent of that name to find.
#[test]
fn a_move_through_link_killed_at_its_end_is_over() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let agent = link_test_kit::programs().join("lnk-agent");
    let kills = format!("'{}' \"$@\" && kill -9 $PPID", agent.display());
    let (_, service) = passing_through(&world, &kills);
    let moved = world.run(&THROUGH);
    let text = said(&moved);
    assert_eq!(moved.status.code(), None, "{text}");
    is_out(&world, &service, &text);
}

/// Killed partway through deleting the copy under Link, wherever it was, the
/// move only ends: the agent stays where it runs, nothing starts what's
/// left, and a delete or the move run again finishes it.
#[test]
fn a_move_through_link_whose_copy_began_to_go_only_ends() {
    if !can_run() {
        return;
    }
    let agent = link_test_kit::programs().join("lnk-agent");
    for (stop, by_delete) in [("1", true), ("2", true), ("1", false), ("2", false)] {
        let world = World::new();
        let stops = format!("LNK_TEST_MOVE_STOP={stop} '{}' \"$@\"", agent.display());
        let (fails, service) = passing_through(&world, &stops);
        let text = said(&world.run(&THROUGH));
        assert!(text.contains("Couldn't delete openclaw"), "{stop}: {text}");
        std::fs::remove_file(&fails).unwrap();
        for args in [
            &["start", "--agent", "openclaw", "--foreground"][..],
            &["restart", "--agent", "openclaw"],
            &[
                "harness",
                "set",
                "hermes",
                "--agent",
                "openclaw",
                "--yes",
                "--foreground",
            ],
            &[
                "migrate", "--from", "openclaw", "--to", "deepseek", "--agent", "openclaw", "--yes",
            ],
        ] {
            let refused = world.run(args);
            let text = said(&refused);
            assert!(!refused.status.success(), "{stop} {args:?}: {text}");
            // While there are settings to act on, it says what's left to do.
            let again = "lnk agent migrate --from openclaw --to hermes --agent openclaw";
            assert!(stop == "2" || text.contains(again), "{args:?}: {text}");
            assert!(service.exists(), "{stop} {args:?}: {text}");
            assert!(
                world.home.join(".hermes").exists(),
                "{stop} {args:?}: {text}"
            );
        }
        let text = match by_delete {
            true => ok(world.run(&["delete", "openclaw", "--yes"])),
            false => ok(world.run(&THROUGH)),
        };
        assert!(world.home.join(".hermes/config.yaml").is_file(), "{text}");
        is_out(&world, &service, &text);
    }
}

/// Deleted instead, the move is cleared, and the agent stays under Link as
/// one brought in: its record names no other install as its own.
#[test]
fn a_move_through_link_is_cleared_by_a_delete() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let (_, service) = stuck_passing_through(&world);
    let text = ok(world.run(&["delete", "openclaw", "--yes"]));
    assert!(!service.exists(), "{text}");
    assert!(settings_of(&world).is_file(), "{text}");
    assert!(!world.home.join(".hermes").exists(), "{text}");
    let records = world.home.join(".lnk/safe/agents/migrations");
    let record = std::fs::read_to_string(records.join("openclaw-from-openclaw.toml")).unwrap();
    assert!(record.contains("to = \"link\""), "{record}");
    assert!(!record.contains("[written]"), "{record}");
}

/// A yes to a question asked before the agent came back deletes nothing:
/// not the agent, which is no longer what the move left.
#[test]
fn cleaning_deletes_nothing_that_changed_while_it_asked() {
    if !can_run() {
        return;
    }
    let world = brought_in();
    ok(world.run(&MOVE_OUT));
    let mut terminal = link_test_kit::terminal::Terminal::open().unwrap();
    let mut cleaning = world
        .command(&["migrate", "--clean", "--agent", "openclaw"])
        .stdin(terminal.stdio().unwrap())
        .stdout(terminal.stdio().unwrap())
        .stderr(terminal.stdio().unwrap())
        .spawn()
        .unwrap();
    // The first question is of the agent kept under Link.
    terminal.shows("Remove them for good?", Duration::from_secs(60));
    ok(world.run(&["start", "--agent", "openclaw", "--foreground", "--yes"]));
    terminal.types(&["yes", "no", "no"]).unwrap();
    let ended = cleaning.wait().unwrap();
    let text = terminal.said(Duration::from_secs(30));
    assert!(ended.success(), "{text}");
    assert!(settings_of(&world).is_file(), "{text}");
    assert!(world.home.join(".hermes/config.yaml").is_file(), "{text}");
    assert!(text.contains("changed"), "{text}");
}

/// What the agent could have changed in a folder its person chose is asked
/// about before a move out does anything, and `--yes` doesn't answer it:
/// with nobody to ask, the move names both answers and changes nothing.
#[test]
fn a_move_out_nobody_can_answer_for_changes_nothing() {
    if !can_run() {
        return;
    }
    let world = brought_in();
    let project = world.home.join("project");
    let plugin = project.join(".hermes/plugins/its-own.py");
    std::fs::create_dir_all(plugin.parent().unwrap()).unwrap();
    std::fs::write(&plugin, "the agent's").unwrap();
    let was = std::fs::read_to_string(settings_of(&world)).unwrap();
    let mut settings: toml::Table = was.parse().unwrap();
    settings.insert("files".into(), project.display().to_string().into());
    let settings = toml::to_string(&settings).unwrap();
    std::fs::write(settings_of(&world), &settings).unwrap();
    // It ran in its sandbox, which nothing here does.
    let safe = world.home.join(".lnk/safe/agents/openclaw");
    link_files::write_private(&safe.join("sandboxed.toml"), b"schema = 1\nran = true\n").unwrap();
    let moved = world.run(&MOVE_OUT);
    let text = said(&moved);
    assert!(!moved.status.success(), "{text}");
    for answer in ["set-aside", "keep"] {
        assert!(text.contains(&format!("--found {answer}")), "{text}");
    }
    assert!(!journal_of(&world).exists(), "{text}");
    assert!(!world.home.join(".hermes").exists(), "{text}");
    let now = std::fs::read_to_string(settings_of(&world)).unwrap();
    assert_eq!(now, settings, "{text}");
    let mut answered = MOVE_OUT.to_vec();
    answered.extend(["--found", "keep"]);
    ok(world.run(&answered));
    assert!(plugin.is_file());
}

/// Where the agent's own files folder is, with a file its new install
/// writes there once it's out.
fn works_on(world: &World) -> PathBuf {
    let files = world.home.join("Link/Agents/openclaw/home");
    assert!(files.is_dir());
    std::fs::write(files.join("since.md"), "after\n").unwrap();
    files
}

/// Out of Link, an agent's files are its new install's to work in: what
/// deletes the copy under Link leaves them where they are, and the name
/// they're under is no agent's, nor free for another.
#[test]
fn what_an_install_works_in_stays_when_the_agent_goes() {
    if !can_run() {
        return;
    }
    let deletes: [&dyn Fn(&World) -> String; 2] = [
        &|world| {
            let clean = ["migrate", "--clean", "--agent", "openclaw"];
            crate::migrating::typed(world, &clean, "yes\nno\nno")
        },
        &|world| ok(world.run(&["delete", "openclaw", "--yes"])),
    ];
    for deletes in deletes {
        let world = brought_in();
        ok(world.run(&MOVE_OUT));
        let files = works_on(&world);
        let text = deletes(&world);
        assert!(!settings_of(&world).exists(), "{text}");
        assert!(text.contains("keeps working in it"), "{text}");
        let since = std::fs::read_to_string(files.join("since.md"));
        assert_eq!(since.expect(&text), "after\n");
        let left = std::fs::read_dir(files.parent().unwrap()).unwrap();
        assert_eq!(left.count(), 1, "{text}");
        let listed = said(&world.run(&["list"]));
        assert!(!listed.contains("openclaw"), "{listed}");
        assert!(!settings_of(&world).exists(), "{listed}");
        for again in [
            &["delete", "openclaw", "--yes"][..],
            &["create", "openclaw"],
            &["migrate", "--from", "openclaw", "--yes"],
            &["restore", "openclaw"],
        ] {
            let refused = world.run(again);
            assert!(!refused.status.success(), "{}", said(&refused));
            assert!(files.join("since.md").is_file(), "{}", said(&refused));
        }
        let team = world.home.join("team.toml");
        let member = "[member.openclaw.agent.turns]\nrounds = 12\n";
        let defined = format!("schema = 1\nname = \"crew\"\nlead = \"openclaw\"\n{member}");
        link_files::write_private(&team, defined.as_bytes()).unwrap();
        let refused = said(&world.run(&["team", "create", "--spec", team.to_str().unwrap()]));
        assert!(refused.contains("pick another name"), "{refused}");
        assert!(!settings_of(&world).exists(), "{refused}");
        // The install gone, the folder is an agent's again, to delete.
        std::fs::remove_dir_all(world.home.join(".hermes")).unwrap();
        let text = ok(world.run(&["delete", "openclaw", "--yes"]));
        assert!(!files.exists(), "{text}");
    }
}

/// So does a move that only passes through Link.
#[test]
fn a_move_through_link_leaves_the_files_where_the_install_works() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let (fails, service) = stuck_passing_through(&world);
    let files = works_on(&world);
    let journal = std::fs::read_to_string(journal_of(&world)).unwrap();
    let mut journal: toml::Table = journal.parse().unwrap();
    journal.insert("going".into(), true.into());
    let journal = toml::to_string(&journal).unwrap();
    std::fs::remove_file(&fails).unwrap();
    let text = ok(world.run(&THROUGH));
    is_out(&world, &service, &text);
    assert!(files.join("since.md").is_file(), "{text}");
    // Stopped once all was gone but its journal, it only ends.
    for args in [&["delete", "openclaw", "--yes"][..], &THROUGH] {
        std::fs::write(journal_of(&world), &journal).unwrap();
        let text = ok(world.run(args));
        is_out(&world, &service, &text);
        assert!(files.join("since.md").is_file(), "{text}");
    }
}

/// Nor does the way back end that: deleted after it ran under Link again,
/// the agent leaves the files to the install, which is on again.
#[test]
fn an_install_come_back_from_keeps_the_files_it_works_in() {
    if !can_run() {
        return;
    }
    let world = brought_in();
    let service = service_on(&world);
    ok(world.run(&MOVE_OUT));
    let files = works_on(&world);
    ok(world.run(&["start", "--agent", "openclaw", "--foreground"]));
    assert!(!service.exists());
    let text = ok(world.run(&["delete", "openclaw", "--yes"]));
    assert!(service.exists(), "{text}");
    assert!(text.contains("keeps working in it"), "{text}");
    assert!(files.join("since.md").is_file(), "{text}");
}

/// An install an agent was only brought in from has files of its own, so
/// the agent's go with it.
#[test]
fn an_agent_only_brought_in_takes_its_files_with_it() {
    if !can_run() {
        return;
    }
    let world = brought_in();
    let files = works_on(&world);
    let text = ok(world.run(&["delete", "openclaw", "--yes"]));
    assert!(!files.exists(), "{text}");
}

/// Uninstalled, `agents` told to go, the files an install works in are a
/// part of their own, which goes only when it's told to.
#[test]
fn an_uninstall_leaves_what_an_install_works_in() {
    if !can_run() {
        return;
    }
    let world = brought_in();
    ok(world.run(&MOVE_OUT));
    let files = works_on(&world);
    let parts = ok(world.run(&["uninstall", "--parts", "--json"]));
    let parts: serde_json::Value = serde_json::from_str(&parts).unwrap();
    let part = |name: &str| {
        let parts = parts["parts"].as_array().unwrap();
        let part = parts.iter().find(|part| part["name"] == name).unwrap();
        part.clone()
    };
    let agents = part("agents")["paths"].to_string();
    assert!(!agents.contains("Agents/openclaw/home"), "{agents}");
    let in_use = part("files-in-use");
    assert_eq!(in_use["in_use"], true);
    assert!(in_use["paths"].to_string().contains("openclaw/home"));
    assert!(in_use["about"].as_str().unwrap().contains("Hermes"));
    let text = ok(world.run(&["uninstall", "--delete", "agents"]));
    assert!(files.join("since.md").is_file(), "{text}");
    assert!(!settings_of(&world).exists(), "{text}");
    // Nor does the install itself.
    let install = world.home.join(".hermes/config.yaml");
    assert!(install.is_file(), "{text}");
    let listed = said(&world.run(&["list"]));
    assert!(!listed.contains("openclaw"), "{listed}");
    let text = ok(world.run(&["uninstall", "--delete", "files-in-use"]));
    assert!(!files.exists(), "{text}");
}

/// Told that the files go too, a delete takes them from under the install.
#[test]
fn a_delete_told_to_takes_the_files_an_install_works_in() {
    if !can_run() {
        return;
    }
    let world = brought_in();
    ok(world.run(&MOVE_OUT));
    let files = works_on(&world);
    let text = ok(world.run(&["delete", "openclaw", "--yes", "--delete-files"]));
    assert!(!files.exists(), "{text}");
}

/// An install whose service a delete couldn't turn back on is named still,
/// for a cleaning to find.
#[test]
fn a_delete_that_leaves_a_service_off_keeps_the_record_of_its_install() {
    if !can_run() {
        return;
    }
    let world = brought_in();
    let service = service_at(&world, ".config/made-up/hermes.service");
    ok(world.run(&MOVE_OUT));
    ok(world.run(&["start", "--agent", "openclaw", "--foreground"]));
    let folder = service.parent().unwrap();
    std::fs::remove_dir_all(folder).unwrap();
    std::fs::write(folder, "in the way").unwrap();
    let text = said(&world.run(&["delete", "openclaw", "--yes"]));
    assert!(text.contains("still off"), "{text}");
    let records = world.home.join(".lnk/safe/agents/migrations");
    assert!(
        records.join("openclaw-from-hermes.toml").is_file(),
        "{text}"
    );
    assert!(
        !records.join("openclaw-from-openclaw.toml").exists(),
        "{text}"
    );
}

/// What a person installed themselves is theirs: an uninstall and a plain
/// delete leave it whole, whatever harness it is and whether or not an agent
/// here ran it, and turn its service back on where Link had turned it off.
/// Taking a harness from an agent with --yes leaves it too, and names it.
#[test]
fn a_persons_own_installs_stay() {
    if !can_run() {
        return;
    }
    for way in [
        &["uninstall", "--delete", "agents"][..],
        &["delete", "openclaw", "--yes"],
        &["harness", "delete", "--harness", "openclaw", "--yes"],
    ] {
        let world = World::new();
        for own in [
            ".hermes/config.yaml",
            ".claude/settings.json",
            "openclaw/README.md",
        ] {
            link_files::write_private(&world.home.join(own), b"mine").unwrap();
        }
        let service = service_at(&world, ".config/systemd/user/openclaw-gateway.service");
        imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
        assert!(!service.exists(), "{way:?}");
        let parts = ok(world.run(&["uninstall", "--parts", "--json", "--stays"]));
        let text = said(&world.run(way));
        for own in [
            ".openclaw/cron/jobs.json",
            ".hermes/config.yaml",
            ".claude/settings.json",
            "openclaw/README.md",
        ] {
            assert!(world.home.join(own).is_file(), "{way:?} took {own}: {text}");
        }
        match way[0] {
            "harness" => assert!(text.contains("~/.openclaw"), "{text}"),
            _ => assert!(service.is_file(), "{way:?}: {text}"),
        }
        let parts: serde_json::Value = serde_json::from_str(&parts).unwrap();
        let stays = parts["stays"].as_str().unwrap_or_default();
        for named in ["OpenClaw", "~/.openclaw", "Hermes", "~/.hermes"] {
            assert!(stays.contains(named), "{named}: {stays}");
        }
    }
}

/// Asked about by themselves, what's outside Link's folders goes only with
/// a yes of its own.
#[test]
fn a_harness_removed_takes_a_persons_install_only_when_told() {
    if !can_run() {
        return;
    }
    let world = brought_in();
    let own = world.home.join(".openclaw/cron/jobs.json");
    let remove = ["harness", "delete", "--harness", "openclaw"];
    let text = world.answered(&remove, &["yes", "no"]);
    assert!(text.contains("outside Link's folders too?"), "{text}");
    assert!(own.is_file(), "{text}");
    let text = world.answered(&remove, &["yes", "yes"]);
    assert!(!own.exists(), "{text}");
}

/// An agent another move holds, as one to a box cut short does, isn't moved
/// out of Link until that ends: it may run there by then.
#[test]
fn an_agent_a_move_holds_isnt_moved_out() {
    if !can_run() {
        return;
    }
    let world = brought_in();
    let claim = "0123456789abcdef0123456789abcdef";
    ok(world.run(&["pause", "--agent", "openclaw", "--move", claim]));
    let refused = world.run(&MOVE_OUT);
    let text = said(&refused);
    assert!(!refused.status.success(), "{text}");
    assert!(text.contains("lnk agent start"), "{text}");
    assert!(!world.home.join(".hermes").exists(), "{text}");
}

/// A move out that stopped partway is cleared as its agent leaves for
/// another machine: nothing here could carry it on, and what it wrote never
/// runs beside the agent there.
#[test]
fn a_move_out_cut_short_is_cleared_as_its_agent_leaves() {
    if !can_run() {
        return;
    }
    let world = brought_in();
    let fails = world.bin.join("lnk-hermes.fails");
    std::fs::write(&fails, "").unwrap();
    let stopped = world.run(&MOVE_OUT);
    assert!(!stopped.status.success(), "{}", said(&stopped));
    assert!(journal_of(&world).exists());
    assert!(world.home.join(".hermes").exists());
    let service = service_on(&world);
    let claim = "0123456789abcdef0123456789abcdef";
    let text = ok(world.run(&["pause", "--agent", "openclaw", "--move", claim]));
    assert!(!journal_of(&world).exists(), "{text}");
    assert!(!world.home.join(".hermes").exists(), "{text}");
    assert!(!service.exists(), "{text}");
    assert!(settings_of(&world).exists(), "{text}");
}
