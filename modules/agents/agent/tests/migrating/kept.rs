//! What `lnk agent migrate` changes and what it leaves: a secret another
//! agent uses, an agent of the install that stays, and what `--clean`
//! removes. The native state commands are the real adapters'.

use super::{BACK, typed, writes_one_install};
use crate::common::{keep_secret, kept_secret};
use crate::schedules::{World, begun, can_run, imported_with, ok};

/// Another agent here, given the secret kept before the migration.
const OTHER: (&str, &str) = ("aaaaaaaaaaz9", "alpha");

/// Clearing a migration takes its agent off a secret another agent uses,
/// and leaves the secret and its other grant as they were.
#[test]
fn clearing_a_migration_leaves_a_secret_others_use() {
    if !can_run() {
        return;
    }
    let world = World::new();
    keep_secret(
        &world.home,
        "GITHUB_TOKEN",
        "made-up-one",
        "api.github.com",
        OTHER,
    );
    std::fs::write(
        world.home.join(".openclaw/.env"),
        "GITHUB_TOKEN=made-up-one\nDEPLOY_KEY=made-up-two\n",
    )
    .unwrap();
    // Stopped once the secret's step is done, before the next secret's.
    begun(&world);
    let stopped = world
        .command(&["migrate", "--from", "openclaw", "--yes"])
        .env("LNK_TEST_MIGRATE_STOP", "2")
        .output()
        .unwrap();
    assert!(!stopped.status.success());
    let (value, to) = kept_secret(&world.home, "GITHUB_TOKEN").unwrap();
    assert_eq!(
        (value.as_str(), to),
        ("made-up-one", vec!["alpha".into(), "openclaw".into()])
    );
    ok(world.run(&["delete", "openclaw", "--yes"]));
    let kept = kept_secret(&world.home, "GITHUB_TOKEN");
    assert_eq!(kept, Some(("made-up-one".into(), vec!["alpha".into()])));
}

/// A secret Link keeps already isn't replaced unasked by an install's of
/// the same name: the plan says so, and the install's stays there.
#[test]
fn a_migration_replaces_no_kept_secret_unasked() {
    if !can_run() {
        return;
    }
    let world = World::new();
    keep_secret(
        &world.home,
        "GITHUB_TOKEN",
        "made-up-one",
        "api.github.com",
        OTHER,
    );
    std::fs::write(
        world.home.join(".openclaw/.env"),
        "GITHUB_TOKEN=made-up-two\n",
    )
    .unwrap();
    let said = imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    let kept = kept_secret(&world.home, "GITHUB_TOKEN");
    assert_eq!(
        kept,
        Some(("made-up-one".into(), vec!["alpha".into()])),
        "{said}"
    );
    assert!(
        said.contains("GITHUB_TOKEN") && said.contains("another value"),
        "{said}"
    );
}

/// A secret only the migration kept goes when it's cleared.
#[test]
fn clearing_a_migration_removes_the_secret_it_kept() {
    if !can_run() {
        return;
    }
    let world = World::new();
    std::fs::write(
        world.home.join(".openclaw/.env"),
        "GITHUB_TOKEN=made-up-one\nDEPLOY_KEY=made-up-two\n",
    )
    .unwrap();
    begun(&world);
    let stopped = world
        .command(&["migrate", "--from", "openclaw", "--yes"])
        .env("LNK_TEST_MIGRATE_STOP", "2")
        .output()
        .unwrap();
    assert!(!stopped.status.success());
    let said = String::from_utf8_lossy(&stopped.stderr);
    assert!(kept_secret(&world.home, "GITHUB_TOKEN").is_some(), "{said}");
    ok(world.run(&["delete", "openclaw", "--yes"]));
    assert_eq!(kept_secret(&world.home, "GITHUB_TOKEN"), None);
}

/// Cut off as a secret was given, before its step was marked done: clearing
/// takes it back all the same.
#[test]
fn clearing_takes_back_a_secret_given_as_it_was_cut_off() {
    if !can_run() {
        return;
    }
    let world = World::new();
    std::fs::write(
        world.home.join(".openclaw/.env"),
        "GITHUB_TOKEN=made-up-one\nDEPLOY_KEY=made-up-two\n",
    )
    .unwrap();
    begun(&world);
    let stopped = world
        .command(&["migrate", "--from", "openclaw", "--yes"])
        .env("LNK_TEST_MIGRATE_STOP", "2")
        .output()
        .unwrap();
    assert!(!stopped.status.success());
    assert!(kept_secret(&world.home, "GITHUB_TOKEN").is_some());
    let path = world.home.join(".lnk/safe/agents/journal/openclaw.toml");
    let mut journal: toml::Table = std::fs::read_to_string(&path).unwrap().parse().unwrap();
    for step in journal["steps"].as_array_mut().unwrap() {
        let step = step.as_table_mut().unwrap();
        if step.values().any(|v| v.as_str() == Some("GITHUB_TOKEN"))
            || step
                .values()
                .any(|v| v.to_string().contains("GITHUB_TOKEN"))
        {
            step.insert("done".into(), false.into());
        }
    }
    std::fs::write(&path, toml::to_string(&journal).unwrap()).unwrap();
    ok(world.run(&["delete", "openclaw", "--yes"]));
    assert_eq!(kept_secret(&world.home, "GITHUB_TOKEN"), None);
}

/// A secret kept by that name since the plan was made is asked about when
/// the migration is carried on, never a reason to stop: unasked, it stays
/// as it is and the install's is left in the original.
#[test]
fn a_secret_kept_since_the_plan_is_asked_about_again() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let env = world.home.join(".openclaw/.env");
    std::fs::write(&env, "GITHUB_TOKEN=made-up-one\n").unwrap();
    begun(&world);
    keep_secret(
        &world.home,
        "GITHUB_TOKEN",
        "made-up-other",
        "api.github.com",
        OTHER,
    );
    let said = ok(world.run(&["migrate", "--from", "openclaw", "--yes"]));
    assert!(said.contains("GITHUB_TOKEN"), "{said}");
    assert_eq!(
        kept_secret(&world.home, "GITHUB_TOKEN"),
        Some(("made-up-other".into(), vec![OTHER.1.into()]))
    );
}

/// The same value kept for another host isn't the install's secret: giving
/// it would send it where the plan didn't say.
#[test]
fn a_secret_sealed_for_another_host_isnt_shared() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let env = world.home.join(".openclaw/.env");
    std::fs::write(&env, "GITHUB_TOKEN=made-up-one\n").unwrap();
    keep_secret(
        &world.home,
        "GITHUB_TOKEN",
        "made-up-one",
        "git.example.com",
        OTHER,
    );
    let said = ok({
        begun(&world);
        world.run(&["migrate", "--from", "openclaw", "--yes"])
    });
    assert_eq!(
        kept_secret(&world.home, "GITHUB_TOKEN"),
        Some(("made-up-one".into(), vec![OTHER.1.into()])),
        "{said}"
    );
}

/// A source gone by its owner's hand leaves nothing to ask about: its
/// record goes.
#[test]
fn a_record_whose_source_is_gone_goes_unasked() {
    if !can_run() {
        return;
    }
    let world = World::new();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    std::fs::remove_dir_all(world.home.join(".openclaw")).unwrap();
    let said = ok(world.run(&["migrate", "--clean"]));
    assert!(said.contains("openclaw"), "{said}");
    let records = world.home.join(".lnk/safe/agents/migrations");
    assert_eq!(std::fs::read_dir(records).unwrap().count(), 0, "{said}");
}

/// Cleaning removes what was brought in. Another agent of the install,
/// left out, keeps its folders and the home it runs from, each named.
#[test]
fn cleaning_leaves_an_agent_that_wasnt_brought_in() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let native = world.home.join(".openclaw");
    for (file, text) in [
        ("openclaw.json", "{}"),
        ("agents/main/agent/one.txt", "{}"),
        ("agents/work/agent/two.txt", "{}"),
        ("workspace/MEMORY.md", "main's"),
        ("workspace-work/MEMORY.md", "work's"),
    ] {
        std::fs::create_dir_all(native.join(file).parent().unwrap()).unwrap();
        std::fs::write(native.join(file), text).unwrap();
    }
    // Passing between two harnesses, only the install's own agent moves.
    imported_with(
        &world,
        &["migrate", "--from", "openclaw", "--to", "hermes", "--yes"],
    );
    let said = ok(world.run(&["migrate", "--clean", "--yes"]));
    for stays in [
        "openclaw.json",
        "agents/work/agent/two.txt",
        "workspace-work/MEMORY.md",
    ] {
        assert!(native.join(stays).is_file(), "{stays} is gone: {said}");
    }
    assert!(said.contains("work"), "{said}");
    for goes in ["agents/main", "workspace"] {
        assert!(!native.join(goes).exists(), "{goes} is there: {said}");
    }
    // Cleaned again, nothing more of it goes, and what stays is said.
    let said = ok(world.run(&["migrate", "--clean", "--yes"]));
    assert!(said.contains("work"), "{said}");
    assert!(native.join("openclaw.json").is_file(), "{said}");
}

/// A secret only in the original goes with it into Link's keeping, as
/// private as it was and recoverable there, named by no value of it.
#[test]
fn cleaning_sets_aside_a_secret_that_is_only_in_the_original() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let env = world.home.join(".openclaw/.env");
    std::fs::write(&env, "DEPLOY_KEY=made-up-value\n").unwrap();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    // The secret's only copy is in the original: `--yes` names it by no
    // value and won't answer, so the original stays.
    let said = ok(world.run(&["migrate", "--clean", "--yes"]));
    assert!(said.contains("DEPLOY_KEY"), "{said}");
    assert!(!said.contains("made-up-value"), "{said}");
    assert!(env.is_file(), "{said}");
    // A yes typed sets it aside whole, where the secret is kept, recoverable.
    let said = typed(&world, &["migrate", "--clean"], "yes");
    assert!(said.contains("set aside"), "{said}");
    assert!(!said.contains("made-up-value"), "{said}");
    assert!(!env.is_file(), "{said}");
    let kept = world
        .home
        .join(link_files::layout::Hidden::AgentMove.relative_to_home());
    let found = std::fs::read_dir(&kept).unwrap().flatten().any(|entry| {
        std::fs::read_to_string(entry.path().join(".openclaw/.env"))
            .is_ok_and(|env| env.contains("made-up-value"))
    });
    assert!(found, "the secret is kept whole: {said}");
}

/// Stopped as a file of its copy still holds a key, a migration isn't
/// over: it's not started, and clearing it takes back the key it kept.
#[test]
fn a_copy_still_holding_a_key_leaves_the_migration_unfinished() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let native = world.home.join(".openclaw");
    std::fs::write(native.join(".env"), "GITHUB_TOKEN=ghp_made0up0one0000\n").unwrap();
    std::fs::write(
        native.join("cache.bin"),
        b"\0\xff ghp_made0up0one0000 \xfe\0",
    )
    .unwrap();
    begun(&world);
    let stopped = world.run(&["migrate", "--from", "openclaw", "--yes"]);
    let said = String::from_utf8_lossy(&stopped.stderr);
    assert!(
        !stopped.status.success() && said.contains("cache.bin"),
        "{said}"
    );
    let started = world.run(&["start", "--agent", "openclaw", "--foreground"]);
    let said = String::from_utf8_lossy(&started.stderr);
    assert!(
        !started.status.success() && said.contains("isn't finished"),
        "{said}"
    );
    ok(world.run(&["delete", "openclaw", "--yes"]));
    assert_eq!(kept_secret(&world.home, "GITHUB_TOKEN"), None);
}

/// OpenClaw's agent brought in, then moved out to Hermes.
fn moved_out(world: &World) -> String {
    imported_with(world, &["migrate", "--from", "openclaw", "--yes"]);
    ok(world.run(&[
        "migrate", "--from", "link", "--to", "hermes", "--agent", "openclaw", "--yes",
    ]))
}

/// The install the agent moved out to runs as service file `service`, in
/// the home folder: where it is.
pub(super) fn runs_as(world: &World, service: &str) -> std::path::PathBuf {
    runs_as_of(world, "openclaw", service)
}

/// As [`runs_as`], of agent `agent`.
pub(super) fn runs_as_of(world: &World, agent: &str, service: &str) -> std::path::PathBuf {
    let path = world.home.join(service);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "[Service]\n").unwrap();
    let record = world.home.join(format!(
        ".lnk/safe/agents/migrations/{agent}-from-link.toml"
    ));
    let mut kept: toml::Table = std::fs::read_to_string(&record).unwrap().parse().unwrap();
    kept["written"]
        .as_table_mut()
        .unwrap()
        .insert("service".into(), service.into());
    std::fs::write(&record, toml::to_string(&kept).unwrap()).unwrap();
    path
}

/// Whatever starts an agent that moved out turns its other install off
/// first, and deleting the agent then turns it on again.
#[test]
fn a_restart_turns_the_other_install_off_too() {
    if !can_run() {
        return;
    }
    let world = World::new();
    moved_out(&world);
    let path = runs_as(&world, ".config/systemd/user/hermes-made-up.service");
    ok(world.run(&["restart", "--agent", "openclaw"]));
    assert!(!path.exists(), "two of it run");
    ok(world.run(&["delete", "openclaw", "--yes"]));
    assert!(path.is_file(), "its other install stays off");
}

/// An install outside Link that no service runs may have been started by
/// hand: the agent starts here only once its person says it's stopped.
#[test]
fn an_agent_doesnt_start_beside_an_install_started_by_hand() {
    if !can_run() {
        return;
    }
    let world = World::new();
    moved_out(&world);
    let start = ["start", "--agent", "openclaw", "--foreground"];
    let said = super::failed(world.run(&start));
    assert!(said.contains("Is Hermes stopped?"), "{said}");
    assert!(said.contains("--yes"), "{said}");
    // Its tools are asked about first, as many as this machine can run.
    let (status, said) = world.typed(world.command(&start), &["no"; 12]);
    assert!(!status.success(), "{said}");
    assert!(said.contains("isn't started under Link"), "{said}");
    // Still out: nothing was turned around.
    let record = world.home.join(".lnk/safe/agents/migrations");
    assert!(record.join("openclaw-from-link.toml").is_file());
    ok(world.run(&[&start[..], &["--yes"]].concat()));
    assert!(!record.join("openclaw-from-link.toml").exists());
}

/// One agent that can't start keeps none of the others from it, and is
/// named with what to do.
#[test]
fn starting_every_agent_goes_on_past_one_not_brought_in_yet() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let safe = world.home.join("Link/Safe/Agents");
    begun(&world);
    let journal = world.home.join(".lnk/safe/agents/journal");
    let begun = std::fs::read_to_string(journal.join("openclaw.toml")).unwrap();
    ok(world.run(&["migrate", "--from", "openclaw", "--yes"]));
    // Another, before it by name, whose move in stopped partway.
    std::fs::create_dir_all(safe.join("alpha")).unwrap();
    let mut other: toml::Table = std::fs::read_to_string(safe.join("openclaw/agent.toml"))
        .unwrap()
        .parse()
        .unwrap();
    other.remove("schedules");
    std::fs::write(
        safe.join("alpha/agent.toml"),
        toml::to_string(&other).unwrap(),
    )
    .unwrap();
    let own = world.home.join(".lnk/safe/agents");
    std::fs::create_dir_all(own.join("alpha")).unwrap();
    std::fs::copy(
        own.join("openclaw/identity.toml"),
        own.join("alpha/identity.toml"),
    )
    .unwrap();
    std::fs::create_dir_all(&journal).unwrap();
    std::fs::write(
        journal.join("alpha.toml"),
        begun.replace("agent = \"openclaw\"", "agent = \"alpha\""),
    )
    .unwrap();
    let started = world.run(&["start", "--all"]);
    let said = String::from_utf8_lossy(&started.stdout).into_owned()
        + &String::from_utf8_lossy(&started.stderr);
    assert!(said.contains("migration of alpha"), "{said}");
    assert!(said.contains("openclaw"), "never got to openclaw: {said}");
    assert!(!started.status.success(), "{said}");
    // The end says which didn't start, and why.
    let end = &said[said.find("agents didn't start").expect(&said)..];
    assert!(end.contains("alpha: "), "{said}");
}

/// The other install's service must be off before the agent runs under
/// Link: while it can't be turned off, no start of the agent goes on.
#[test]
fn an_agent_doesnt_start_while_its_other_install_cant_be_turned_off() {
    if !can_run() {
        return;
    }
    let world = World::new();
    moved_out(&world);
    let service = ".config/systemd/user/hermes-made-up.service";
    let path = runs_as(&world, service);
    // A file where the service files that are off are kept: none can be.
    let off = world.home.join(".lnk/safe/agents/stopped-services");
    std::fs::write(&off, "").unwrap();
    for _ in 0..2 {
        let started = world.run(&["start", "--agent", "openclaw", "--foreground"]);
        assert!(!started.status.success(), "started beside {service}");
        assert!(path.is_file());
    }
    std::fs::remove_file(&off).unwrap();
    ok(world.run(&["start", "--agent", "openclaw", "--foreground"]));
    assert!(!path.exists());
}

/// A move out cut off once its last step was done, before its record:
/// starting the agent under Link finds it, so carried on it does that step
/// again.
#[test]
fn a_move_out_cut_off_at_its_end_is_still_known() {
    use link_agent::journal::{Journal, Step};
    if !can_run() {
        return;
    }
    let world = World::new();
    moved_out(&world);
    let records = world.home.join(".lnk/safe/agents/migrations");
    std::fs::remove_file(records.join("openclaw-from-link.toml")).unwrap();
    let home = link_files::Relative::new(".hermes").unwrap();
    let mut journal = Journal::plan(
        "openclaw",
        "hermes",
        vec![Step::Native {
            home,
            profile: None,
        }],
    );
    journal.entries[0].done = true;
    let path = world.home.join(".lnk/safe/agents/journal/openclaw.toml");
    link_files::saved::write(&path, &journal).unwrap();
    ok(world.run(&["start", "--agent", "openclaw", "--foreground"]));
    let text = std::fs::read_to_string(&path).unwrap();
    let left: Journal = link_files::saved::parse(&text).unwrap();
    assert!(!left.finished(), "{text}");
}

/// An agent that couldn't be stopped isn't written out: two copies of it
/// would run.
#[test]
fn an_agent_that_couldnt_be_stopped_isnt_moved_out() {
    if !can_run() {
        return;
    }
    let world = World::new();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    // OpenClaw's own install aside, so it can be written again.
    std::fs::rename(world.home.join(".openclaw"), world.home.join("aside")).unwrap();
    let core = world.bin.join("lnk");
    let script = std::fs::read_to_string(&core).unwrap();
    let failing =
        "#!/bin/sh\ncase \" $* \" in *\" stop \"*) echo 'no stop today' >&2; exit 3 ;; esac\n";
    link_test_kit::write_core(&core, script.replacen("#!/bin/sh\n", failing, 1)).unwrap();
    let moved = world.run(&[
        "migrate", "--from", "link", "--to", "openclaw", "--agent", "openclaw", "--yes",
    ]);
    let said = String::from_utf8_lossy(&moved.stderr);
    assert!(!moved.status.success(), "{said}");
    assert!(said.contains("couldn't be stopped"), "{said}");
    assert!(!world.home.join(".openclaw").exists(), "{said}");
}

/// Brought in with a key, then moved out to a harness that doesn't take
/// it: the key's last copy is in the original, so `--clean --yes` names it
/// by no value and leaves the original, rather than set it aside unasked.
#[test]
fn cleaning_a_way_through_names_a_secrets_last_copy_before_it_goes() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let env = world.home.join(".openclaw/.env");
    std::fs::write(&env, "GITHUB_TOKEN=made-up-one\n").unwrap();
    moved_out(&world);
    let said = ok(world.run(&["migrate", "--clean", "--yes"]));
    assert!(said.contains("GITHUB_TOKEN"), "{said}");
    assert!(!said.contains("made-up-one"), "{said}");
    assert!(said.contains("--yes doesn't"), "{said}");
    // The original, holding the key's last copy, stays rather than go unasked.
    assert!(env.is_file(), "{said}");
}

/// With the original cleaned already, the agent under Link holds the last
/// copy: `--yes` never deletes it, and what would go is named.
#[test]
fn a_yes_to_everything_never_deletes_a_secrets_last_copy() {
    if !can_run() {
        return;
    }
    let world = World::new();
    std::fs::write(
        world.home.join(".openclaw/.env"),
        "GITHUB_TOKEN=made-up-one\n",
    )
    .unwrap();
    // No schedule, which `--yes` never brings and so would be only there.
    std::fs::remove_file(world.home.join(".openclaw/cron/jobs.json")).unwrap();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    ok(world.run(&["migrate", "--clean", "--yes"]));
    assert!(!world.home.join(".openclaw").exists());
    ok(world.run(&[
        "migrate", "--from", "link", "--to", "hermes", "--agent", "openclaw", "--yes",
    ]));
    for given in [
        &["migrate", "--clean", "--yes"][..],
        &["migrate", "--clean"],
    ] {
        let done = world.run(given);
        let said = String::from_utf8_lossy(&done.stdout).into_owned()
            + &String::from_utf8_lossy(&done.stderr);
        assert!(kept_secret(&world.home, "GITHUB_TOKEN").is_some(), "{said}");
        assert!(said.contains("GITHUB_TOKEN"), "{said}");
    }
}

/// A move out that stops says the command that carries it on, which does,
/// from Link or through it from an install.
#[test]
fn a_move_out_that_stopped_is_carried_on_as_it_says() {
    if !can_run() {
        return;
    }
    for from in ["link", "openclaw"] {
        let world = World::new();
        if from == "link" {
            imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
        } else {
            begun(&world);
        }
        let fails = world.bin.join("lnk-hermes.fails");
        std::fs::write(&fails, "").unwrap();
        let given = [
            "migrate", "--from", from, "--to", "hermes", "--agent", "openclaw",
        ];
        let moved = |given: &[&str]| world.run(&[given, &["--yes"]].concat());
        let stopped = moved(&given);
        let said = String::from_utf8_lossy(&stopped.stderr);
        assert!(!stopped.status.success(), "{said}");
        assert!(
            said.contains(&format!("lnk agent {}", given.join(" "))),
            "{said}"
        );
        std::fs::remove_file(&fails).unwrap();
        let said = ok(moved(&given));
        assert!(world.home.join(".hermes/config.yaml").is_file(), "{said}");
        let kept = world.home.join("Link/Safe/Agents/openclaw/agent.toml");
        assert_eq!(kept.is_file(), from == "link", "{said}");
    }
}

/// A move out refused for a home already there names another agent by a
/// command that still moves one out.
#[test]
fn a_move_out_refused_for_a_home_there_already_names_a_move_out() {
    if !can_run() {
        return;
    }
    let world = World::new();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    std::fs::create_dir_all(world.home.join(".hermes/profiles/openclaw")).unwrap();
    let refused = world.run(&[
        "migrate", "--from", "link", "--to", "hermes", "--agent", "openclaw", "--yes",
    ]);
    let said = String::from_utf8_lossy(&refused.stderr);
    assert!(!refused.status.success(), "{said}");
    assert!(said.contains("--from link --to hermes"), "{said}");
}

/// A profile brought in beside the home's own agent has its own service
/// stopped too.
#[test]
fn each_agent_brought_in_has_its_own_service_stopped() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let services = world.home.join(".config/systemd/user");
    std::fs::create_dir_all(&services).unwrap();
    for name in ["openclaw-gateway", "openclaw-gateway-side"] {
        std::fs::write(services.join(format!("{name}.service")), "[Service]\n").unwrap();
    }
    std::fs::create_dir_all(world.home.join(".openclaw-side/agents/main")).unwrap();
    let planned = world
        .command(&["migrate", "--from", "openclaw", "--yes"])
        .env("LNK_TEST_MIGRATE_STOP", "1")
        .output()
        .unwrap();
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&planned.stdout),
        String::from_utf8_lossy(&planned.stderr)
    );
    for name in ["openclaw-gateway.service", "openclaw-gateway-side.service"] {
        assert!(said.contains(name), "{name}: {said}");
    }
}

/// Each agent's schedules are asked for by the harness's own id for it,
/// whatever Link calls it: a renamed agent's, and a profile's.
#[test]
fn a_renamed_agent_and_a_profile_are_offered_their_own_schedules() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let job = |id: &str, name: &str, agent: &str| {
        format!(
            r#"{{"id":"{id}","name":"{name}","enabled":true,"agentId":"{agent}","wakeMode":"now",
            "sessionTarget":"isolated","schedule":{{"kind":"cron","expr":"0 9 1 * *","tz":"Europe/Lisbon"}},
            "payload":{{"kind":"agentTurn","message":"{name}"}},"delivery":{{"mode":"announce","channel":"telegram"}}}}"#
        )
    };
    for (folder, jobs) in [
        (".openclaw", job("bot", "Count the stock", "my_bot")),
        (".openclaw-side", job("side", "Water the plants", "main")),
    ] {
        let home = world.home.join(folder);
        std::fs::create_dir_all(home.join("agents/main/agent")).unwrap();
        std::fs::create_dir_all(home.join("cron")).unwrap();
        std::fs::write(
            home.join("cron/jobs.json"),
            format!(r#"{{"version":1,"jobs":[{jobs}]}}"#),
        )
        .unwrap();
    }
    std::fs::create_dir_all(world.home.join(".openclaw/agents/my_bot/agent")).unwrap();
    let services = world.home.join(".config/systemd/user");
    std::fs::create_dir_all(&services).unwrap();
    std::fs::write(
        services.join("openclaw-gateway-side.service"),
        "[Service]\n",
    )
    .unwrap();
    let planned = world
        .command(&["migrate", "--from", "openclaw", "--yes"])
        .env("LNK_TEST_MIGRATE_STOP", "1")
        .output()
        .unwrap();
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&planned.stdout),
        String::from_utf8_lossy(&planned.stderr)
    );
    for name in ["Count the stock", "Water the plants"] {
        assert!(said.contains(name), "{name}: {said}");
    }
}

/// A key its settings send anywhere but its maker's host is never taken
/// for the maker's, wherever the key itself is written.
#[test]
fn a_key_sent_to_another_server_is_never_the_maker_s() {
    if !can_run() {
        return;
    }
    let gateway = "https://openai.example.test/v1";
    for settings in [
        format!(
            r#"{{"models":{{"providers":{{"openai":{{"baseUrl":"{gateway}","apiKey":"${{OPENAI_API_KEY}}"}}}}}}}}"#
        ),
        format!(
            r#"{{"models":{{"providers":{{"litellm":{{"baseUrl":"{gateway}","apiKey":"${{OPENAI_API_KEY}}"}}}}}}}}"#
        ),
        format!(r#"{{"env":{{"vars":{{"OPENAI_BASE_URL":"{gateway}"}}}}}}"#),
    ] {
        let world = World::new();
        let home = world.home.join(".openclaw");
        std::fs::write(
            home.join(".env"),
            "OPENAI_API_KEY=sk-proj-gateway0000tail\n",
        )
        .unwrap();
        std::fs::write(home.join("openclaw.json"), &settings).unwrap();
        let planned = world
            .command(&["migrate", "--from", "openclaw", "--yes"])
            .env("LNK_TEST_MIGRATE_STOP", "1")
            .output()
            .unwrap();
        let said = format!(
            "{}{}",
            String::from_utf8_lossy(&planned.stdout),
            String::from_utf8_lossy(&planned.stderr)
        );
        assert!(said.contains("openai.example.test"), "{settings}: {said}");
        assert!(
            !said.contains("model key, sent to openai"),
            "{settings}: {said}"
        );
    }
}

/// A folder beside the home with no service of its own may be a copy
/// someone kept: `--yes` doesn't bring it in, and says so.
#[test]
fn a_folder_that_may_be_a_copy_is_never_taken_by_a_yes() {
    if !can_run() {
        return;
    }
    let world = World::new();
    std::fs::create_dir_all(world.home.join(".openclaw-old/agents/main")).unwrap();
    let said = imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    assert!(said.contains("Not brought in: old"), "{said}");
    assert!(!world.home.join("Link/Safe/Agents/old").exists(), "{said}");
}

/// A profile inside the install's home has no service of its own where
/// the install's runs it: `--yes` brings it in.
#[test]
fn a_profile_the_installs_service_runs_is_brought_in_by_a_yes() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let ops = world.home.join(".hermes/profiles/ops");
    std::fs::create_dir_all(&ops).unwrap();
    std::fs::write(world.home.join(".hermes/.env"), "A_NAME=made-up\n").unwrap();
    std::fs::write(ops.join("SOUL.md"), "Ops.\n").unwrap();
    let said = ok(world.run(&["migrate", "--from", "hermes", "--yes"]));
    assert!(!said.contains("Not brought in"), "{said}");
    assert!(world.home.join("Link/Safe/Agents/ops").exists(), "{said}");
}

/// A profile named by `--agent` is that one alone, never also the new name
/// of the install's own, which comes in when it's asked for.
#[test]
fn a_profile_named_is_never_copied_with_the_installs_own() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let ops = world.home.join(".hermes/profiles/ops");
    std::fs::create_dir_all(&ops).unwrap();
    std::fs::write(world.home.join(".hermes/.env"), "A_NAME=made-up\n").unwrap();
    std::fs::write(ops.join("SOUL.md"), "Ops.\n").unwrap();
    let named = ["migrate", "--from", "hermes", "--agent", "ops", "--yes"];
    for _ in 0..2 {
        let said = ok(world.run(&named));
        assert!(!said.contains("ops and ops"), "{said}");
        assert!(!world.home.join("Link/Safe/Agents/hermes").exists());
    }
    ok(world.run(&["migrate", "--from", "hermes", "--yes"]));
    for agent in ["hermes", "ops"] {
        let settings = world.home.join("Link/Safe/Agents").join(agent);
        assert!(settings.join("agent.toml").is_file(), "{agent}");
    }
}

/// OpenClaw's agent brought in, then its move out to Hermes stopped once
/// its files were written, as Hermes couldn't be set up to run there; it
/// runs under service file `service` where that one was turned on first.
fn stopped_once_written(world: &World, service: Option<&str>) {
    imported_with(world, &["migrate", "--from", "openclaw", "--yes"]);
    let hermes = world.bin.join("lnk-hermes");
    std::fs::write(world.bin.join("lnk-hermes.fails"), "").unwrap();
    let moved = world.run(&[
        "migrate", "--from", "link", "--to", "hermes", "--agent", "openclaw", "--yes",
    ]);
    assert!(!moved.status.success());
    assert!(world.home.join(".hermes/config.yaml").is_file());
    let Some(service) = service else { return };
    let path = world.home.join(service);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "[Service]\n").unwrap();
    // Hermes says the service it runs as.
    let script = std::fs::read_to_string(&hermes).unwrap();
    let says = format!("\"service\":\"{}\"", path.display());
    link_test_kit::write_program(&hermes, script.replace("\"service\":null", &says)).unwrap();
}

const HERMES_SERVICE: &str = ".config/systemd/user/hermes-made-up.service";

/// Cut off as its other install's service was turned on, before that was
/// noted, a move out leaves nothing running as the agent is started, and
/// clearing it leaves nothing of it.
#[test]
fn a_start_turns_off_a_service_its_unfinished_move_out_turned_on() {
    if !can_run() {
        return;
    }
    let world = World::new();
    stopped_once_written(&world, Some(HERMES_SERVICE));
    ok(world.run(&["start", "--agent", "openclaw", "--foreground"]));
    assert!(!world.home.join(HERMES_SERVICE).exists(), "two of it run");
    assert!(world.home.join(".hermes/config.yaml").is_file());
    ok(world.run(&["delete", "openclaw", "--yes"]));
    let settings = world.home.join("Link/Safe/Agents/openclaw/agent.toml");
    assert!(settings.is_file(), "the agent went with its move");
    assert!(!world.home.join(HERMES_SERVICE).exists());
    assert!(!world.home.join(".hermes").exists());
}

/// Started once its move out had written it, an agent has more than was
/// written: carrying on writes it again, as it is now.
#[test]
fn a_move_out_carried_on_after_a_start_writes_the_agent_as_it_is_now() {
    if !can_run() {
        return;
    }
    let world = World::new();
    stopped_once_written(&world, None);
    ok(world.run(&["start", "--agent", "openclaw", "--foreground"]));
    // What it learned since.
    let own = world
        .home
        .join(".lnk/data/agents/openclaw/harnesses/hermes/.hermes");
    std::fs::write(own.join("learned.md"), "learned since").unwrap();
    std::fs::remove_file(world.bin.join("lnk-hermes.fails")).unwrap();
    let said = ok(world.run(&[
        "migrate", "--from", "link", "--to", "hermes", "--agent", "openclaw", "--yes",
    ]));
    assert!(said.contains("Done: Stopping openclaw"), "{said}");
    let learned = std::fs::read_to_string(world.home.join(".hermes/learned.md"));
    assert_eq!(learned.unwrap_or_default(), "learned since");
}

/// While its move out runs, nothing starts the agent beside it.
#[test]
fn an_agent_doesnt_start_while_its_move_out_runs() {
    if !can_run() {
        return;
    }
    let world = World::new();
    stopped_once_written(&world, None);
    let safe = world.home.join(".lnk/safe/agents");
    let identity = std::fs::read_to_string(safe.join("openclaw/identity.toml")).unwrap();
    let identity: toml::Table = identity.parse().unwrap();
    let id = identity["id"].as_str().unwrap();
    let locks = safe.join("transfers/moving");
    std::fs::create_dir_all(&locks).unwrap();
    let lock = std::fs::File::create(locks.join(format!("{id}.lock"))).unwrap();
    lock.lock().unwrap();
    for start in ["start", "restart"] {
        let started = world.run(&[start, "--agent", "openclaw"]);
        let said = String::from_utf8_lossy(&started.stderr);
        assert!(!started.status.success(), "{said}");
        assert!(said.contains("being moved"), "{said}");
    }
    assert!(world.home.join(".hermes/config.yaml").is_file());
}

/// A home that was a link its owner removed since: the folder it led to is
/// still there, so what the agent left is never said to be gone.
#[test]
fn a_removed_link_is_never_said_to_be_all_there_was() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let (link, folder) = (world.home.join(".openclaw"), world.home.join("dotfiles"));
    std::fs::rename(&link, &folder).unwrap();
    std::os::unix::fs::symlink(&folder, &link).unwrap();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    std::fs::remove_file(&link).unwrap();
    let said = ok(world.run(&["migrate", "--clean", "--yes"]));
    assert!(folder.join("cron/jobs.json").is_file(), "{said}");
    assert!(!said.contains("Nothing is left"), "{said}");
    assert!(said.contains("left the folder it led to alone"), "{said}");
}

/// With the install's home gone, nothing says who else runs its program, such
/// as an agent left out behind a link since removed: it stays, and is said.
#[test]
fn a_clean_with_the_home_gone_leaves_the_program() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let (link, folder) = (world.home.join(".openclaw"), world.home.join("dotfiles"));
    std::fs::rename(&link, &folder).unwrap();
    std::os::unix::fs::symlink(&folder, &link).unwrap();
    let program = world.home.join(".local/bin/openclaw");
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    std::fs::write(&program, "").unwrap();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    std::fs::remove_file(&link).unwrap();
    let said = ok(world.run(&["migrate", "--clean", "--yes"]));
    assert!(program.is_file(), "{said}");
    assert!(
        said.contains("~/.local/bin/openclaw") && said.contains("delete it yourself"),
        "{said}"
    );
    // Said to stay, so never among what's gone.
    assert_eq!(said.matches("~/.local/bin/openclaw").count(), 1, "{said}");
}

/// The program the original ran runs the install written in its place, so
/// the clean its move back names next never takes it.
#[test]
fn a_clean_after_a_move_back_leaves_the_program_in_use() {
    if !can_run() {
        return;
    }
    let world = World::new();
    std::fs::remove_file(world.home.join(".openclaw/cron/jobs.json")).unwrap();
    let program = world.home.join(".local/bin/openclaw");
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    std::fs::write(&program, "").unwrap();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    writes_one_install(&world);
    let openclaw = world.bin.join("lnk-openclaw");
    let script = std::fs::read_to_string(&openclaw).unwrap();
    let script = ["/stand-in/openclaw", "/stand-in/hermes"]
        .iter()
        .fold(script, |script, stands| {
            script.replace(stands, program.to_str().unwrap())
        });
    link_test_kit::write_program(&openclaw, script).unwrap();
    let said = ok(world.run(&BACK));
    assert!(said.contains("The original is kept at"), "{said}");
    let cleaned = world.run(&["migrate", "--clean", "--yes"]);
    let cleaned = String::from_utf8_lossy(&cleaned.stderr).into_owned();
    assert!(program.is_file(), "{cleaned}");
    assert!(!cleaned.contains(".local/bin/openclaw"), "{cleaned}");
}
