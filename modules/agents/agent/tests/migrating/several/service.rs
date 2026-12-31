//! The one service of an install of several, and who came from it, as its
//! agents come in and are deleted.
use super::*;

/// A world whose Hermes holds its own agent and a profile `ops`, each run by
/// a service of its own.
fn hermes() -> World {
    let world = World::new();
    for (file, holds) in [
        (".hermes/config.yaml", "{}\n"),
        (".hermes/profiles/ops/config.yaml", "{}\n"),
        (".hermes/profiles/ops/whose.md", "ops's"),
        (HERMES, ""),
        (PROFILE, ""),
    ] {
        let at = world.home.join(file);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, holds).unwrap();
    }
    world
}

const HERMES: &str = ".config/systemd/user/hermes-gateway.service";
const PROFILE: &str = ".config/systemd/user/hermes-gateway-ops.service";

/// Wherever it's cut, the install's own agent deleted between turns its
/// service back on, and carrying the other on turns it off again: no agent
/// runs both under Link and outside it, one with a service of its own too.
#[test]
fn a_service_turned_back_on_goes_off_as_the_rest_comes_in() {
    if !can_run() {
        return;
    }
    let services = [("openclaw", SERVICE, SERVICE), ("hermes", HERMES, PROFILE)];
    for (harness, service, of_ops) in services {
        let world = || match harness {
            "hermes" => hermes(),
            _ => world(),
        };
        let plain = ["migrate", "--from", harness, "--yes"];
        let steps = steps_of(&ok(world().run(&plain)));
        assert!(steps >= 4, "{harness}: {steps}");
        let mut back = 0;
        for stop in 0..steps {
            let world = world();
            cut(&world, &plain, stop);
            let own = world
                .home
                .join(format!("Link/Safe/Agents/{harness}/agent.toml"));
            if own.exists() {
                ok(world.run(&["delete", harness, "--yes"]));
            }
            let on = world.home.join(service).exists();
            back += usize::from(on);
            ok(world.run(&["migrate", "--from", harness, "--agent", "ops", "--yes"]));
            assert!(
                !world.home.join(of_ops).exists(),
                "{harness}, cut before step {stop}: its service still runs"
            );
            assert!(
                !world.home.join(service).exists(),
                "{harness}, cut before step {stop}: the install's service runs it too"
            );
            assert!(world.home.join("Link/Safe/Agents/ops/agent.toml").exists());
            // The last of them deleted, it runs as before.
            ok(world.run(&["delete", "ops", "--yes"]));
            assert!(world.home.join(of_ops).exists(), "{harness}, {stop}");
            let records = world.home.join(".lnk/safe/agents/migrations");
            let left = std::fs::read_dir(records).map_or(0, Iterator::count);
            assert_eq!(left, 0, "{harness}, {stop}: a record outlived its agents");
        }
        assert!(back > 0, "{harness}: its service never came back on");
    }
}

/// A gateway turned back on by hand after its install came in makes the
/// install live: `--clean` leaves it, even on `--yes`, rather than set a
/// running service aside, and says its service is on. A `--yes` alone,
/// before the gateway writes anything, would set it aside.
#[test]
fn clean_leaves_an_install_whose_service_came_back_on() {
    if !can_run() {
        return;
    }
    let world = world();
    let original = world.home.join(".openclaw");
    ok(world.run(&["migrate", "--from", "openclaw", "--yes"]));
    assert!(
        !world.home.join(SERVICE).exists(),
        "brought in, the install's service is off"
    );
    // The owner turns the gateway back on by hand: its service file is back
    // at its own place, not kept off in Link's safe.
    let service = world.home.join(SERVICE);
    std::fs::create_dir_all(service.parent().unwrap()).unwrap();
    std::fs::write(&service, "[Service]\n").unwrap();
    let said = ok(world.run(&["migrate", "--clean", "--agent", "openclaw", "--yes"]));
    assert!(said.contains("on again"), "{said}");
    assert!(original.is_dir(), "the live install was set aside");
}

/// A profile brought in alone has its own service stopped, and the
/// install's, which would take it up: the plan says who else stops. It
/// comes back on once none it runs is under Link. A profile with a gateway
/// of its own alone leaves the install's on.
#[test]
fn a_profile_brought_in_stops_each_service_that_runs_it() {
    if !can_run() {
        return;
    }
    let world = hermes();
    let on = |world: &World, service: &str| world.home.join(service).exists();
    let named = ["migrate", "--from", "hermes", "--agent", "ops", "--yes"];
    let said = ok(world.run(&named));
    assert!(!on(&world, HERMES) && !on(&world, PROFILE), "{said}");
    assert!(said.contains("the agents left in it stop too"), "{said}");
    ok(world.run(&["migrate", "--from", "hermes", "--yes"]));
    ok(world.run(&["delete", "hermes", "--yes"]));
    assert!(!on(&world, HERMES), "it would run ops, which is under Link");
    ok(world.run(&["delete", "ops", "--yes"]));
    assert!(on(&world, HERMES) && on(&world, PROFILE));

    let world = hermes();
    let config = world.home.join(".hermes/profiles/ops/config.yaml");
    std::fs::write(&config, "gateway:\n  standalone: true\n").unwrap();
    let said = ok(world.run(&named));
    assert!(on(&world, HERMES) && !on(&world, PROFILE), "{said}");
    assert!(!said.contains("the agents left in it stop too"), "{said}");
    ok(world.run(&["delete", "ops", "--yes"]));
    assert!(on(&world, PROFILE));
}

/// A profile whose gateway runs it alone is cleaned while the install's own
/// agent, never brought in, runs on by its own.
#[test]
fn a_profile_that_ran_alone_is_cleaned_beside_a_running_install() {
    if !can_run() {
        return;
    }
    let world = hermes();
    let profile = world.home.join(".hermes/profiles/ops");
    std::fs::write(
        profile.join("config.yaml"),
        "gateway:\n  standalone: true\n",
    )
    .unwrap();
    ok(world.run(&["migrate", "--from", "hermes", "--agent", "ops", "--yes"]));
    let said = ok(world.run(&["migrate", "--clean", "--agent", "ops", "--yes"]));
    assert!(!profile.exists(), "{said}");
    assert!(world.home.join(HERMES).exists());
}

/// An agent moved out to a profile of an install that's there comes back
/// with that install's service off, which runs the profile too.
#[test]
fn an_agent_back_from_a_profile_stops_the_service_that_runs_it() {
    if !can_run() {
        return;
    }
    let world = hermes();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    ok(world.run(&[
        "migrate", "--from", "link", "--to", "hermes", "--agent", "openclaw", "--yes",
    ]));
    let profile = world.home.join(".hermes/profiles/openclaw");
    assert!(profile.is_dir() && world.home.join(HERMES).exists());
    let said = ok(world.run(&["start", "--agent", "openclaw", "--foreground"]));
    assert!(!world.home.join(HERMES).exists(), "{said}");
    assert!(said.contains("the agents left in it stop"), "{said}");
    ok(world.run(&["delete", "openclaw", "--yes"]));
    assert!(world.home.join(HERMES).exists());
}

/// An agent brought in once its service is off already still counts as one it
/// ran: the service stays off until the last of them is deleted.
#[test]
fn an_agent_brought_in_later_keeps_its_service_off() {
    if !can_run() {
        return;
    }
    let world = world();
    let on = || world.home.join(SERVICE).exists();
    for name in ["ops", "openclaw"] {
        ok(world.run(&["migrate", "--from", "openclaw", "--agent", name, "--yes"]));
    }
    assert_eq!(here(&world), both("openclaw"));
    ok(world.run(&["delete", "ops", "--yes"]));
    assert!(!on(), "openclaw runs under Link and outside it");
    ok(world.run(&["delete", "openclaw", "--yes"]));
    assert!(on());
}

/// One service that ran two agents is kept until the last of them is cleaned.
#[test]
fn a_service_goes_with_the_last_agent_it_ran_to_be_cleaned() {
    if !can_run() {
        return;
    }
    let world = world();
    ok(world.run(&["migrate", "--from", "openclaw", "--yes"]));
    let kept = world.home.join(".lnk/safe/agents/stopped-services");
    let kept = kept.join(SERVICE);
    ok(world.run(&["migrate", "--clean", "--agent", "ops", "--yes"]));
    assert!(kept.exists());
    ok(world.run(&["migrate", "--clean", "--yes"]));
    assert!(!kept.exists() && !world.home.join(SERVICE).exists());
}

/// An agent made under a deleted one's name isn't the one that came from the
/// install, which comes in again.
#[test]
fn an_agent_made_under_a_deleted_ones_name_isnt_the_installs() {
    if !can_run() {
        return;
    }
    let world = world();
    let plain = ["migrate", "--from", "openclaw", "--yes"];
    ok(world.run(&plain));
    ok(world.run(&["delete", "openclaw", "--yes"]));
    assert!(!world.home.join(SERVICE).exists(), "ops came from it too");
    let toml = world.home.join("Link/Safe/Agents/openclaw/agent.toml");
    std::fs::create_dir_all(toml.parent().unwrap()).unwrap();
    std::fs::write(&toml, "schema = 1\n").unwrap();
    let refused = failed(world.run(&plain));
    assert!(
        refused.contains("There is an agent named openclaw here already"),
        "{refused}"
    );
    ok(world.run(&["migrate", "--from", "openclaw", "--agent", "spare", "--yes"]));
    let mut brought = here(&world);
    brought.retain(|(name, _)| name != "openclaw");
    assert_eq!(brought, both("spare"));
    // One record of each, and the service is still known to be the install's.
    let records = world.home.join(".lnk/safe/agents/migrations");
    assert!(!records.join("openclaw-from-openclaw.toml").exists());
    let spare = std::fs::read_to_string(records.join("spare-from-openclaw.toml")).unwrap();
    assert!(spare.contains(SERVICE), "{spare}");
}

/// The one agent brought in left Link again and was cleaned, in either
/// order: the service that ran it beside the main agent, which stayed out,
/// is back on, and only then. What was cleaned is never cleaned again.
#[test]
fn a_service_comes_back_on_once_the_one_brought_in_is_cleaned() {
    if !can_run() {
        return;
    }
    for (harness, service) in [("hermes", HERMES), ("openclaw", SERVICE)] {
        for agent_first in [true, false] {
            let world = match harness {
                "hermes" => hermes(),
                _ => world(),
            };
            let on = || world.home.join(service).exists();
            let to = match harness {
                "hermes" => "deepseek",
                _ => "hermes",
            };
            let named = ["migrate", "--from", harness, "--agent", "ops", "--yes"];
            cut(&world, &named, 1);
            runs_stand_ins(&world, "ops");
            ok(world.run(&named));
            let out = [
                "migrate", "--from", "link", "--to", to, "--agent", "ops", "--yes",
            ];
            ok(world.run(&out));
            assert!(!on(), "{harness}: the original of ops is there still");
            let records = world.home.join(".lnk/safe/agents/migrations");
            let kept = records.join("ops-from-link.toml");
            if agent_first {
                ok(world.run(&["migrate", "--clean", "--agent", "ops", "--yes"]));
            } else {
                // The original alone, the agent's record held out of its way.
                let aside = world.home.join("kept.toml");
                std::fs::rename(&kept, &aside).unwrap();
                ok(world.run(&["migrate", "--clean", "--agent", "ops", "--yes"]));
                assert!(!on(), "{harness}: ops is under Link still");
                std::fs::rename(&aside, &kept).unwrap();
                ok(world.run(&["migrate", "--clean", "--agent", "ops", "--yes"]));
            }
            assert!(on(), "{harness}, the agent first: {agent_first}");
            assert_eq!(std::fs::read_dir(&records).unwrap().count(), 0, "{harness}");
        }
    }
}

/// Out and back again, then deleted here, it answers from the one install it
/// was in last, whether or not a service ran that. The first stays off, and
/// once the last is gone by hand, the first is on again.
#[test]
fn a_delete_after_a_move_out_and_back_turns_one_install_on() {
    if !can_run() {
        return;
    }
    let native = ".config/systemd/user/hermes-made-up.service";
    for (gone, by_service) in [(false, true), (true, true), (false, false)] {
        let world = world();
        imported_with(
            &world,
            &[
                "migrate", "--from", "openclaw", "--agent", "openclaw", "--yes",
            ],
        );
        ok(world.run(&[
            "migrate", "--from", "link", "--to", "hermes", "--agent", "openclaw", "--yes",
        ]));
        let on = |service: &str| world.home.join(service).exists();
        if by_service {
            super::super::kept::runs_as(&world, native);
        }
        ok(world.run(&["start", "--agent", "openclaw", "--foreground", "--yes"]));
        assert!(!on(SERVICE) && !on(native), "it runs here");
        if gone {
            std::fs::remove_dir_all(world.home.join(".hermes")).unwrap();
        }
        let said = ok(world.run(&["delete", "openclaw", "--yes"]));
        assert_eq!(on(SERVICE), gone, "{said}");
        assert_eq!(on(native), by_service && !gone, "{said}");
        let first_off = format!("stays off, ~/{SERVICE}");
        assert_eq!(said.contains(&first_off), !gone, "{said}");
    }
}

/// An install's own agent, back out as a profile beside its original, runs
/// as that profile alone once it's deleted here, whether or not it came back
/// here first: the install's service runs both.
#[test]
fn a_delete_after_a_move_back_out_beside_its_original_leaves_that_off() {
    if !can_run() {
        return;
    }
    let native = ".config/systemd/user/hermes-made-up.service";
    for back in [false, true] {
        let world = hermes();
        let named = ["migrate", "--from", "hermes", "--agent", "hermes", "--yes"];
        cut(&world, &named, 1);
        runs_stand_ins(&world, "hermes");
        ok(world.run(&named));
        let moved = ok(world.run(&[
            "migrate", "--from", "link", "--to", "hermes", "--agent", "hermes", "--yes",
        ]));
        let profile = world.home.join(".hermes/profiles/hermes-link");
        assert!(profile.is_dir(), "{moved}");
        if back {
            super::super::kept::runs_as_of(&world, "hermes", native);
            ok(world.run(&["start", "--agent", "hermes", "--foreground"]));
        }
        let said = ok(world.run(&["delete", "hermes", "--yes"]));
        let on = |service: &str| world.home.join(service).exists();
        assert!(!on(HERMES), "back {back}, both answer: {said}");
        let clean = "lnk agent migrate --clean --agent hermes";
        assert!(said.contains(clean), "{said}");
    }
}

/// A first install that was cleaned already is nothing to warn of.
#[test]
fn a_delete_says_nothing_of_an_install_cleaned_before() {
    if !can_run() {
        return;
    }
    let world = World::new();
    std::fs::create_dir_all(world.home.join(SERVICE).parent().unwrap()).unwrap();
    std::fs::write(world.home.join(SERVICE), "").unwrap();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    ok(world.run(&["migrate", "--clean", "--agent", "openclaw", "--yes"]));
    ok(world.run(&[
        "migrate", "--from", "link", "--to", "hermes", "--agent", "openclaw", "--yes",
    ]));
    let said = ok(world.run(&["delete", "openclaw", "--yes"]));
    assert!(!said.contains("stays off"), "{said}");
    assert!(!world.home.join(SERVICE).exists(), "{said}");
}

/// An agent that went on to another harness and is then deleted under Link
/// runs there alone: the install it first came from stays off, which is
/// said. Cleaned, it's back on for the agent left out that it runs too.
#[test]
fn a_delete_after_a_move_out_leaves_its_first_install_off() {
    if !can_run() {
        return;
    }
    let world = world();
    let named = [
        "migrate", "--from", "openclaw", "--agent", "openclaw", "--yes",
    ];
    imported_with(&world, &named);
    ok(world.run(&[
        "migrate", "--from", "link", "--to", "hermes", "--agent", "openclaw", "--yes",
    ]));
    let on = || world.home.join(SERVICE).exists();
    assert!(!on(), "its original is off once it's in");
    let said = ok(world.run(&["delete", "openclaw", "--yes"]));
    assert!(
        !on(),
        "it answers from its original and from Hermes: {said}"
    );
    assert!(said.contains("stays off"), "{said}");
    let said = ok(world.run(&["migrate", "--clean", "--agent", "openclaw", "--yes"]));
    assert!(on() && said.contains("its agent ops runs by it"), "{said}");
}

/// The install's own agent came in once its service was off for another,
/// which left Link and was cleaned since: deleting it turns the service on.
#[test]
fn an_agent_brought_in_after_its_service_went_off_turns_it_back_on() {
    if !can_run() {
        return;
    }
    let world = hermes();
    let ops = ["migrate", "--from", "hermes", "--agent", "ops", "--yes"];
    cut(&world, &ops, 1);
    runs_stand_ins(&world, "ops");
    for args in [
        &ops[..],
        &["migrate", "--from", "hermes", "--yes"],
        &[
            "migrate", "--from", "link", "--to", "deepseek", "--agent", "ops", "--yes",
        ],
        &["migrate", "--clean", "--agent", "ops", "--yes"],
    ] {
        ok(world.run(args));
    }
    assert!(
        !world.home.join(HERMES).exists(),
        "it runs under Link still"
    );
    ok(world.run(&["delete", "hermes", "--yes"]));
    assert!(world.home.join(HERMES).exists());
}

/// A move out to where the agent's own original is kept names the clean
/// that makes way for it, and then it works.
#[test]
fn a_move_out_to_its_original_names_the_clean_first() {
    if !can_run() {
        return;
    }
    let world = hermes();
    let ops = ["migrate", "--from", "hermes", "--agent", "ops", "--yes"];
    cut(&world, &ops, 1);
    runs_stand_ins(&world, "ops");
    ok(world.run(&ops));
    let out = [
        "migrate", "--from", "link", "--to", "hermes", "--agent", "ops", "--yes",
    ];
    let refused = failed(world.run(&out));
    let clean = "lnk agent migrate --clean --agent ops";
    assert!(refused.contains(clean), "{refused}");
    ok(world.run(&["migrate", "--clean", "--agent", "ops", "--yes"]));
    ok(world.run(&out));
    let native = world.home.join(".hermes/profiles/ops/config.yaml");
    // The home it runs in now is no original to clean.
    ok(world.run(&["migrate", "--clean", "--agent", "ops", "--yes"]));
    assert!(native.is_file());
}

/// The one brought in went out again to where its original was, moved away
/// by hand: that place is let go, and the service it shared is still known
/// to be off, so cleaning it turns that back on.
#[test]
fn a_shared_service_comes_back_on_after_a_move_out_to_the_same_place() {
    if !can_run() {
        return;
    }
    let world = hermes();
    let ops = ["migrate", "--from", "hermes", "--agent", "ops", "--yes"];
    cut(&world, &ops, 1);
    runs_stand_ins(&world, "ops");
    ok(world.run(&ops));
    let profile = world.home.join(".hermes/profiles/ops");
    std::fs::rename(&profile, world.home.join("away")).unwrap();
    ok(world.run(&[
        "migrate", "--from", "link", "--to", "hermes", "--agent", "ops", "--yes",
    ]));
    assert!(!world.home.join(HERMES).exists(), "ops is under Link still");
    let said = ok(world.run(&["migrate", "--clean", "--agent", "ops", "--yes"]));
    assert!(world.home.join(HERMES).exists(), "{said}");
    assert!(profile.join("config.yaml").is_file(), "{said}");
}

/// One agent moved out to where another's original was, moved away by hand:
/// it runs there now, so cleaning the other never takes it.
#[test]
fn clean_leaves_an_install_another_agent_moved_out_to() {
    if !can_run() {
        return;
    }
    let world = world();
    let ops = ["migrate", "--from", "openclaw", "--agent", "ops", "--yes"];
    cut(&world, &ops, 1);
    runs_stand_ins(&world, "ops");
    ok(world.run(&ops));
    ok(world.run(&["migrate", "--from", "openclaw", "--yes"]));
    let home = world.home.join(".openclaw");
    std::fs::rename(&home, world.home.join("away")).unwrap();
    ok(world.run(&[
        "migrate", "--from", "link", "--to", "openclaw", "--agent", "ops", "--yes",
    ]));
    assert!(home.is_dir());
    // Run by hand, with no service.
    if world.home.join(SERVICE).exists() {
        std::fs::remove_file(world.home.join(SERVICE)).unwrap();
    }
    let said = world.answered(&["migrate", "--clean"], &["yes"; 6]);
    assert!(home.join("agents").is_dir(), "{said:?}");
}
