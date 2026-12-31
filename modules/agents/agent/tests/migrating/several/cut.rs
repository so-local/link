//! An install of several whose migration was cut between its agents: which is
//! whose, and what's copied again.
use super::*;

/// What the record of agent `name` keeps.
fn record(world: &World, name: &str) -> String {
    let records = world.home.join(".lnk/safe/agents/migrations");
    std::fs::read_to_string(records.join(format!("{name}-from-openclaw.toml"))).unwrap()
}

/// One of an install's agents begun and not finished is never taken for the
/// install's own: that one comes in too, each once, each with its own record,
/// whatever name it's given.
#[test]
fn one_begun_alone_is_never_taken_for_the_installs_own() {
    if !can_run() {
        return;
    }
    let only = ["migrate", "--from", "openclaw", "--agent", "ops", "--yes"];
    let spare = ["migrate", "--from", "openclaw", "--agent", "spare", "--yes"];
    let plain = ["migrate", "--from", "openclaw", "--yes"];
    let steps = steps_of(&ok(world().run(&only)));
    for (rest, own) in [(&plain[..], "openclaw"), (&spare[..], "spare")] {
        for stop in 0..steps {
            let world = world();
            cut(&world, &only, stop);
            // The install's own alone where it's named, then the rest.
            if rest.contains(&"--agent") {
                ok(world.run(rest));
            }
            let said = ok(world.run(&plain));
            let named = format!("It holds 2 agents, each one of Link's: {own} and ops.");
            assert!(said.contains(&named), "cut before step {stop}: {said}");
            if !rest.contains(&"--agent") {
                assert!(said.contains("2 agents are under Link"), "{said}");
            }
            assert_eq!(here(&world), both(own), "cut before step {stop}: {said}");
            let (main, ops) = (record(&world, own), record(&world, "ops"));
            assert!(main.contains("\".openclaw\""), "{main}");
            assert!(!ops.contains("\".openclaw\""), "{ops}");
            assert!(ops.contains("\".openclaw/agents/ops\""), "{ops}");
        }
    }
}

/// The next command names an agent by what it's called here, and one no agent
/// has is said to be nobody's.
#[test]
fn whats_kept_is_cleaned_by_the_name_it_has_here() {
    if !can_run() {
        return;
    }
    let world = world();
    ok(world.run(&["migrate", "--from", "openclaw", "--yes"]));
    let spare = ["migrate", "--from", "openclaw", "--agent", "spare", "--yes"];
    let said = ok(world.run(&spare));
    assert!(said.contains("No agent of it is called spare"), "{said}");
    assert!(!said.contains("--clean --agent spare"), "{said}");
    for here in ["openclaw", "ops"] {
        let next = format!("lnk agent migrate --clean --agent {here}");
        assert!(said.contains(&next), "{said}");
    }
}

/// What an install did while its service was on again is in what comes in:
/// wherever the migration was cut, and whichever comes in first, a copy made
/// before is made again.
#[test]
fn a_copy_made_before_the_service_came_back_on_is_made_again() {
    if !can_run() {
        return;
    }
    let plain = ["migrate", "--from", "openclaw", "--yes"];
    let only = ["migrate", "--from", "openclaw", "--agent", "ops", "--yes"];
    // Its own alone, then the other: whose service went off again by then.
    let own = ["migrate", "--from", "openclaw", "--agent", "openclaw"];
    // One left there, a model's key and a service's.
    let secrets = [
        ("OTHER_TOKEN", "sk-other-0123456789"),
        ("ANTHROPIC_API_KEY", "sk-ant-0123456789"),
        ("TAVILY_API_KEY", "tvly-0123456789"),
    ];
    let with_secret = || {
        let world = world();
        let env = world.home.join(".openclaw/.env");
        std::fs::write(
            env,
            secrets
                .map(|(name, value)| format!("{name}={value}\n"))
                .concat(),
        )
        .unwrap();
        world
    };
    let steps = steps_of(&ok(with_secret().run(&plain)));
    let mut again = 0;
    // The second half is ops's; each way to go on, from the last cut.
    for stop in steps / 2..steps {
        for (first, alone) in [(&only[..], true), (&plain[..], false), (&own[..], false)] {
            if !alone && stop + 1 < steps {
                continue;
            }
            let world = with_secret();
            cut(&world, &plain, stop);
            // Only where some of ops's was copied: the other test cuts the rest.
            let journal = world.home.join(".lnk/safe/agents/journal/ops.toml");
            if !std::fs::read_to_string(journal).is_ok_and(|j| j.contains("copied")) {
                break;
            }
            ok(world.run(&["delete", "openclaw", "--yes"]));
            assert!(world.home.join(SERVICE).exists());
            let whose = world.home.join(".openclaw/agents/ops/agent/whose.md");
            std::fs::write(whose, "ops's, since").unwrap();
            let said = match first == own {
                // Answered: its own comes, the other waits.
                true => {
                    world
                        .typed(
                            world.command(first),
                            &["yes", "no", "yes", "no", "no", "no"],
                        )
                        .1
                }
                false => ok(world.run(first)),
            };
            again += usize::from(said.contains("ran again since"));
            ok(world.run(&plain));
            let mut all = vec![
                ("openclaw".to_string(), "main's".to_string()),
                ("ops".into(), "ops's, since".into()),
            ];
            all.sort();
            assert_eq!(
                here(&world),
                all,
                "{first:?}, cut before step {stop}: {said}"
            );
            assert!(!alone || said.contains("1 agent is under Link"), "{said}");
            let copy = world
                .home
                .join(".lnk/data/agents/ops/harnesses/openclaw/.openclaw/.env");
            let copy = std::fs::read_to_string(copy).unwrap_or_default();
            for (name, value) in secrets {
                assert!(!copy.contains(value), "{name} stays in the copy");
            }
        }
    }
    assert!(again > 0, "nothing was ever copied again");
}
