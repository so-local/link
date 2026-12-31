use super::*;

fn otter() -> Vec<Trace> {
    vec![
        Trace::new(Kind::Home, "~/.otter"),
        Trace::new(Kind::Config, "~/.otter/otter.json"),
        Trace::new(Kind::Secrets, "~/.otter/.env"),
        Trace::new(Kind::Login, "~/.otter/auth.json"),
        Trace::new(Kind::Program, "~/.local/bin/otter"),
        Trace::new(Kind::Service, "~/.config/systemd/user/otter.service"),
        Trace::new(Kind::Lock, "/tmp/otter-{uid}"),
    ]
}

/// OpenClaw's shape: agents sharing a home, each with its folder and
/// its workspace.
fn claw() -> Vec<Trace> {
    let mut traces = otter();
    traces.push(Trace::new(Kind::Agent, "~/.otter/agents/{agent}"));
    traces.push(Trace::new(Kind::Agent, "~/.otter/workspace{-agent}"));
    traces
}

/// Hermes's shape: profiles, each a whole home of its own.
fn profiled() -> Vec<Trace> {
    let mut traces = otter();
    traces.push(Trace::new(Kind::Profile, "~/.otter/profiles/{agent}"));
    traces
}

fn install(home: &Path) {
    for dir in [".otter/state", ".local/bin", ".config/systemd/user"] {
        std::fs::create_dir_all(home.join(dir)).unwrap();
    }
    std::fs::write(home.join(".otter/otter.json"), "{}").unwrap();
    std::fs::write(
        home.join(".otter/.env"),
        "# keys\nexport OTTER_KEY=\"k-1\"\nBOT_TOKEN='t-2'\n\nnot a line\nTELEGRAM_BOT_TOKEN=1:b\n",
    )
    .unwrap();
    std::fs::write(home.join(".otter/auth.json"), "{}").unwrap();
    std::fs::write(home.join(".otter/state/memory.md"), "remember").unwrap();
    std::fs::write(home.join(".local/bin/otter"), "").unwrap();
    std::fs::write(home.join(".config/systemd/user/otter.service"), "").unwrap();
}

fn rel(p: &str) -> Relative {
    Relative::new(p).unwrap()
}

/// An install is found by its home, each of its places there with its
/// kind, relative to the home folder; the plan stops its service before
/// copying the home once (its settings inside it go with it), adds each
/// secret of its `.env`, a bot's token among them, and says what stays
/// behind.
#[test]
fn an_install_is_found_by_its_list_and_planned_step_by_step() {
    let home = link_test_kit::TempDir::new("migrating");
    assert_eq!(find("otter", &otter(), &home, "501"), None);
    install(&home);
    let found = find("otter", &otter(), &home, "501").unwrap();
    assert_eq!(found.agents.len(), 1);
    let own = found.own();
    assert_eq!(own.places.len(), 6);
    let steps = plan(own, &home, true, &[], &[]).unwrap();
    assert_eq!(
        steps,
        [
            Step::Agent,
            Step::Service {
                at: rel(".config/systemd/user/otter.service"),
            },
            Step::Copy {
                from: rel(".otter"),
                to: rel(".otter"),
                leaving: vec![],
            },
            Step::Secret {
                name: "OTTER_KEY".into(),
                kept: false,
            },
            Step::Secret {
                name: "BOT_TOKEN".into(),
                kept: false,
            },
            Step::Connection {
                name: "TELEGRAM_BOT_TOKEN".into(),
            },
        ]
    );
    let words = words(
        "otter",
        own,
        &steps,
        "main",
        &home.join("H"),
        &home,
        (&[], &[]),
    )
    .join("\n");
    for said in [
        "Making the agent main",
        "Leaving OTTER_KEY in the original's settings",
        "Stopping its own service",
        "Its telegram bot goes to Link's connection",
        "Taking TELEGRAM_BOT_TOKEN out of the copy's settings",
        "auth.json, can't move",
        ".local/bin/otter stays where it is",
    ] {
        assert!(words.contains(said), "{said}: {words}");
    }
    let values: Vec<String> = env_file(&home.join(".otter/.env"))
        .unwrap()
        .into_iter()
        .map(|(_, v)| v.expose_owned())
        .collect();
    assert_eq!(values, ["k-1", "t-2", "1:b"]);
    // The bot's token goes to its connection, never a variable of the harness's.
    assert_eq!(connections(own, &home, &[]), ["telegram"]);
    let tokens = tokens_for("telegram", own, &home, &[]);
    assert_eq!(tokens.len(), 1);
    assert_eq!(tokens[0].0, "LNK_TELEGRAM_TOKEN");
}

/// Stopping the original's service is said with the command that turns it
/// back on, the agent's delete, so a person who wants the original running
/// again isn't left guessing.
#[test]
fn stopping_the_original_service_names_the_command_that_turns_it_back_on() {
    let home = link_test_kit::TempDir::new("migrating");
    install(&home);
    let found = find("otter", &otter(), &home, "501").unwrap();
    let own = found.own();
    let steps = plan(own, &home, true, &[], &[]).unwrap();
    let words = words(
        "otter",
        own,
        &steps,
        "main",
        &home.join("H"),
        &home,
        (&[], &[]),
    );
    let said = words
        .iter()
        .find(|w| w.contains("otter.service"))
        .unwrap_or_else(|| panic!("no line says the service: {words:?}"));
    assert!(
        said.contains("the original no longer runs") && said.contains("lnk agent delete main"),
        "{said}"
    );
}

/// A line of the secrets file that assigns nothing is said by its number,
/// so no key of yours is lost unsaid, and never by what it holds.
#[test]
fn a_line_that_was_not_read_is_said_by_its_number() {
    let home = link_test_kit::TempDir::new("migrating-unread");
    install(&home);
    std::fs::write(
        home.join(".otter/.env"),
        "# mine\nOTTER_KEY=c2VjcmV0\nbW9yZQ==\n\n  privatewords\nB=2\n",
    )
    .unwrap();
    let found = find("otter", &otter(), &home, "501").unwrap();
    let own = found.own();
    let steps = plan(own, &home, true, &[], &[]).unwrap();
    let said = words(
        "otter",
        own,
        &steps,
        "main",
        &home.join("H"),
        &home,
        (&[], &[]),
    )
    .join("\n");
    assert!(said.contains("Lines 3 and 5 of "), "{said}");
    assert!(
        !said.contains("bW9yZQ") && !said.contains("privatewords"),
        "{said}"
    );
}

/// Agents sharing a home each become one of Link's: the install's own
/// copies the home without the others' folders; another copies it
/// without any agent's, then its own folders where the install's own
/// agent's are. Only one plan stops the service, and a secret two share
/// is added once.
#[test]
fn agents_sharing_a_home_are_each_planned() {
    let home = link_test_kit::TempDir::new("claw");
    install(&home);
    for dir in [
        "agents/main/sessions",
        "agents/work/sessions",
        "workspace",
        "workspace-work",
    ] {
        std::fs::create_dir_all(home.join(".otter").join(dir)).unwrap();
    }
    let found = find("otter", &claw(), &home, "501").unwrap();
    let names: Vec<_> = found.agents.iter().map(|a| a.name.as_deref()).collect();
    assert_eq!(names, [None, Some("work")]);
    let own = plan(&found.agents[0], &home, true, &[], &[]).unwrap();
    let work = plan(&found.agents[1], &home, false, &[], &[]).unwrap();
    assert!(matches!(&own[2], Step::Copy { leaving, .. }
        if *leaving == [rel(".otter/agents/work"), rel(".otter/workspace-work")]));
    assert_eq!(
        work[..4],
        [
            Step::Agent,
            Step::Copy {
                from: rel(".otter"),
                to: rel(".otter"),
                leaving: vec![
                    rel(".otter/agents/work"),
                    rel(".otter/workspace-work"),
                    rel(".otter/agents/main"),
                    rel(".otter/workspace"),
                ],
            },
            Step::Copy {
                from: rel(".otter/agents/work"),
                to: rel(".otter/agents/main"),
                leaving: vec![],
            },
            Step::Copy {
                from: rel(".otter/workspace-work"),
                to: rel(".otter/workspace"),
                leaving: vec![],
            },
        ]
    );
    assert!(!work.iter().any(|s| matches!(s, Step::Service { .. })));
    let said = words(
        "otter",
        &found.agents[1],
        &work,
        "work",
        &home.join("H"),
        &home,
        (&[], &[]),
    )
    .join("\n");
    assert!(
        said.contains("Leaving OTTER_KEY in the original's settings"),
        "{said}"
    );
    // Its folders counted as folders: two agents' worth, never four agents.
    assert!(said.contains("but 4 folders of its other agents"), "{said}");
}

/// A profile is a whole home of its own: copied as the agent's home, its
/// own secrets read from it; the install's own leaves it out.
#[test]
fn a_profile_is_an_agent_of_its_own() {
    let home = link_test_kit::TempDir::new("profiles");
    install(&home);
    let kit = home.join(".otter/profiles/kit");
    std::fs::create_dir_all(&kit).unwrap();
    std::fs::write(kit.join("otter.json"), "{}").unwrap();
    std::fs::write(kit.join(".env"), "KIT_KEY=k\n").unwrap();
    // Its own secrets are read even when the install's own has none.
    std::fs::remove_file(home.join(".otter/.env")).unwrap();
    let found = find("otter", &profiled(), &home, "501").unwrap();
    assert_eq!(found.agents[0].leaving, [rel(".otter/profiles/kit")]);
    let kit = &found.agents[1];
    assert_eq!(kit.name.as_deref(), Some("kit"));
    let steps = plan(kit, &home, false, &[], &[]).unwrap();
    assert_eq!(
        steps,
        [
            Step::Agent,
            Step::Copy {
                from: rel(".otter/profiles/kit"),
                to: rel(".otter"),
                leaving: vec![],
            },
            Step::Secret {
                name: "KIT_KEY".into(),
                kept: false,
            },
        ]
    );
}

/// A copy lands whole, links as links, each file checked, other agents'
/// folders left out; copied again, it replaces the first.
#[test]
fn a_copy_is_whole_and_checked() {
    let home = link_test_kit::TempDir::new("copied");
    install(&home);
    std::os::unix::fs::symlink("state/memory.md", home.join(".otter/latest")).unwrap();
    std::fs::create_dir_all(home.join(".otter/profiles/kit")).unwrap();
    let to = home.join(".lnk/data/agents/main/harnesses/otter/.otter");
    let leaving = [home.join(".otter/profiles/kit")];
    copy_checked(&home.join(".otter"), &to, &leaving).unwrap();
    std::fs::write(to.join("stale"), "").unwrap();
    copy_checked(&home.join(".otter"), &to, &leaving).unwrap();
    assert!(!to.join("stale").exists());
    assert!(to.join("profiles").is_dir() && !to.join("profiles/kit").exists());
    assert_eq!(
        std::fs::read_to_string(to.join("state/memory.md")).unwrap(),
        "remember"
    );
    assert_eq!(
        std::fs::read_link(to.join("latest")).unwrap(),
        Path::new("state/memory.md")
    );
    assert!(
        home.join(".otter/state/memory.md").exists(),
        "the original stays"
    );
}

/// A database is copied whole by SQLite, what's only in its write-ahead
/// log with it and the log itself never copied; every text file and
/// every database of the copy then names where it is, whole names only.
#[test]
fn a_copys_databases_and_sessions_name_where_they_are() {
    let home = link_test_kit::TempDir::new("sessions");
    install(&home);
    let was = home.join(".otter");
    let portable =
        link_files::state::path(&was, link_files::state::Area::Context).join("original.json");
    std::fs::create_dir_all(portable.parent().unwrap()).unwrap();
    let original = format!("{{\"evidence\":\"{}/state/memory.md\"}}", was.display());
    std::fs::write(&portable, &original).unwrap();
    std::fs::write(
        was.join("state/one.jsonl"),
        format!(
            "{{\"read\":\"{0}/state/memory.md\",\"old\":\"{0}-old\"}}\n",
            was.display()
        ),
    )
    .unwrap();
    let live = rusqlite::Connection::open(was.join("state.db")).unwrap();
    live.execute_batch(&format!(
        "PRAGMA journal_mode = WAL;
         CREATE TABLE messages (id INTEGER PRIMARY KEY, content TEXT);
         INSERT INTO messages (content) VALUES ('wrote {}/state/memory.md');",
        was.display()
    ))
    .unwrap();
    assert!(was.join("state.db-wal").exists());
    let to = home.join(".lnk/data/agents/main/harnesses/otter/.otter");
    copy_checked(&was, &to, &[]).unwrap();
    assert!(!to.join("state.db-wal").exists());
    assert_eq!(
        rewrite(&to, &[(was.clone(), to.clone())], &[], &[]).unwrap(),
        2
    );
    assert_eq!(
        std::fs::read_to_string(
            link_files::state::path(&to, link_files::state::Area::Context).join("original.json")
        )
        .unwrap(),
        original
    );
    let session = std::fs::read_to_string(to.join("state/one.jsonl")).unwrap();
    assert!(
        session.contains(&format!("\"{}/state/memory.md\"", to.display())),
        "{session}"
    );
    assert!(
        session.contains(&format!("\"{}-old\"", was.display())),
        "{session}"
    );
    let copied = rusqlite::Connection::open(to.join("state.db")).unwrap();
    let content: String = copied
        .query_row("SELECT content FROM messages", [], |r| r.get(0))
        .unwrap();
    assert_eq!(content, format!("wrote {}/state/memory.md", to.display()));
    drop(live);
}

/// A database nothing holds open is copied and left as it was: no log
/// or shared memory of SQLite's left beside it in the original.
#[test]
fn a_closed_database_is_left_with_nothing_beside_it() {
    let home = link_test_kit::TempDir::new("closed");
    install(&home);
    let was = home.join(".otter");
    rusqlite::Connection::open(was.join("state.db"))
        .unwrap()
        .execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE messages (id INTEGER PRIMARY KEY, content TEXT);
             INSERT INTO messages (content) VALUES ('kept');",
        )
        .unwrap();
    let before = std::fs::read(was.join("state.db")).unwrap();
    copy_checked(&was, &home.join("copy"), &[]).unwrap();
    assert!(!was.join("state.db-wal").exists());
    assert!(!was.join("state.db-shm").exists());
    assert_eq!(std::fs::read(was.join("state.db")).unwrap(), before);
}

/// A database whose log still holds writes, as a harness that stopped
/// without closing leaves it, is copied with them and left as it was:
/// its writes stay in its log, never folded into it.
#[test]
fn a_database_with_writes_in_its_log_is_left_as_it_was() {
    let home = link_test_kit::TempDir::new("crashed");
    install(&home);
    let was = home.join(".otter");
    // Written elsewhere and never closed, then the database and its log
    // put in place: a harness that stopped without closing, with nothing
    // of this process holding them.
    let elsewhere = home.join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    let live = rusqlite::Connection::open(elsewhere.join("state.db")).unwrap();
    live.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA wal_autocheckpoint = 0;
         CREATE TABLE messages (id INTEGER PRIMARY KEY, content TEXT);
         INSERT INTO messages (content) VALUES ('only in the log');",
    )
    .unwrap();
    for name in ["state.db", "state.db-wal"] {
        std::fs::copy(elsewhere.join(name), was.join(name)).unwrap();
    }
    let files = |name: &str| std::fs::read(was.join(name)).unwrap();
    let before = (files("state.db"), files("state.db-wal"));
    let to = home.join("copy");
    copy_checked(&was, &to, &[]).unwrap();
    assert_eq!((files("state.db"), files("state.db-wal")), before);
    let content: String = rusqlite::Connection::open(to.join("state.db"))
        .unwrap()
        .query_row("SELECT content FROM messages", [], |r| r.get(0))
        .unwrap();
    assert_eq!(content, "only in the log");
    drop(live);
}

/// A home kept elsewhere and linked into place is copied through its
/// link: the copy is its folder, whole, never a link left dangling, and
/// what it leaves is left by either name.
#[test]
fn a_linked_home_is_copied_through_its_link() {
    let home = link_test_kit::TempDir::new("linked");
    let real = home.join("dotfiles/otter");
    std::fs::create_dir_all(real.join("agents/work")).unwrap();
    std::fs::write(real.join("MEMORY.md"), "remember the whale").unwrap();
    std::fs::write(real.join("agents/work/one.jsonl"), "work's").unwrap();
    std::os::unix::fs::symlink("dotfiles/otter", home.join(".otter")).unwrap();
    let to = home.join("H/.otter");
    copy_checked(
        &home.join(".otter"),
        &to,
        &[home.join(".otter/agents/work")],
    )
    .unwrap();
    assert!(!to.symlink_metadata().unwrap().file_type().is_symlink());
    assert_eq!(
        std::fs::read_to_string(to.join("MEMORY.md")).unwrap(),
        "remember the whale"
    );
    assert!(!to.join("agents/work").exists());
}

/// A settings file its owner keeps in a dotfiles folder comes as a file of
/// the copy's own, so configuring the copy takes it and never writes the
/// original. A link to another file of the install stays one.
#[test]
fn a_linked_settings_file_comes_as_the_copys_own() {
    let home = link_test_kit::TempDir::new("linked-settings");
    let (from, to) = (home.join(".otter"), home.join("H/.otter"));
    std::fs::create_dir_all(from.join("state")).unwrap();
    std::fs::create_dir_all(home.join("dotfiles")).unwrap();
    std::fs::write(home.join("dotfiles/otter.json"), "{\"mine\": 1}").unwrap();
    std::fs::write(from.join("state/memory.md"), "remember").unwrap();
    for (target, link) in [
        ("../dotfiles/otter.json", "otter.json"),
        ("state/memory.md", "latest"),
        ("../dotfiles/gone", "gone"),
    ] {
        std::os::unix::fs::symlink(target, from.join(link)).unwrap();
    }
    copy_checked(&from, &to, &[]).unwrap();
    bring_linked_files(&from, &to).unwrap();
    let copied = to.join("otter.json");
    assert!(copied.symlink_metadata().unwrap().is_file());
    let settings =
        link_harness_contract::harness::home_files::Kept::in_home(&home.join("H"), &copied);
    settings.write(b"{}").unwrap();
    assert_eq!(
        std::fs::read_to_string(home.join("dotfiles/otter.json")).unwrap(),
        "{\"mine\": 1}"
    );
    for link in ["latest", "gone"] {
        assert!(to.join(link).symlink_metadata().unwrap().is_symlink());
    }
}

/// A hosted model's key is each agent's own model key, never a variable
/// of its harness's; any other secret is left in the original for its
/// owner to give sealed, out of every agent's copy.
#[test]
fn a_hosted_models_key_is_each_agents_model_key() {
    let home = link_test_kit::TempDir::new("keys");
    install(&home);
    std::fs::write(
        home.join(".otter/.env"),
        "ANTHROPIC_API_KEY=sk-ant-k1\nOPENAI_API_KEY=not-a-key\nSEARCH_KEY=s-1\n",
    )
    .unwrap();
    for dir in ["agents/main", "agents/work", "workspace", "workspace-work"] {
        std::fs::create_dir_all(home.join(".otter").join(dir)).unwrap();
    }
    let found = find("otter", &claw(), &home, "501").unwrap();
    let own = plan(&found.agents[0], &home, true, &[], &[]).unwrap();
    let work = plan(&found.agents[1], &home, false, &[], &[]).unwrap();
    let secrets = |steps: &[Step]| -> Vec<Step> {
        steps
            .iter()
            .filter(|s| matches!(s, Step::Secret { .. } | Step::Model { .. }))
            .cloned()
            .collect()
    };
    let model = Step::Model {
        name: "ANTHROPIC_API_KEY".into(),
    };
    // A provider's variable that holds no key of its is a secret like any.
    let named = |name: &str| Step::Secret {
        name: name.into(),
        kept: false,
    };
    assert_eq!(
        secrets(&own),
        [model.clone(), named("OPENAI_API_KEY"), named("SEARCH_KEY")]
    );
    assert_eq!(secrets(&work), secrets(&own));
    let said = words(
        "otter",
        &found.agents[0],
        &own,
        "main",
        &home.join("H"),
        &home,
        (&[], &[]),
    )
    .join("\n");
    for line in [
        "Making ANTHROPIC_API_KEY main's model key",
        "lnk secret create SEARCH_KEY --internet-host <its host>",
        "lnk secret add SEARCH_KEY --to agent:main",
        "taken out of the copy's settings",
    ] {
        assert!(said.contains(line), "{line}: {said}");
    }
}

/// A store of the harness's own holds keys alone: a stored key Link knows
/// no name of becomes the agent's model key where its value is a hosted
/// model's, a second is left as the first's, and what's no key is left
/// unknown, each after the `.env`'s.
#[test]
fn a_stored_key_is_a_model_key_by_its_value() {
    let secret = |v: &str| link_secretive::Secret::new(v.to_string());
    let env = [("SEARCH_KEY".to_string(), secret("s-1"))];
    let stored = [
        ("LNK_MODEL_CREDENTIAL".to_string(), secret("sk-ant-k1")),
        ("SECOND".to_string(), secret("sk-ant-k2")),
        ("TOKEN".to_string(), secret("plain")),
    ];
    let made = variables::made_with(&env, &stored, &[]);
    assert_eq!(
        made,
        [
            ("SEARCH_KEY".to_string(), Made::Left(Why::Unknown)),
            (
                "LNK_MODEL_CREDENTIAL".to_string(),
                Made::Model {
                    provider: "anthropic".into()
                }
            ),
            (
                "SECOND".to_string(),
                Made::Left(Why::SecondModel {
                    first: "LNK_MODEL_CREDENTIAL".into()
                })
            ),
            ("TOKEN".to_string(), Made::Left(Why::Unknown)),
        ]
    );
    // A .env's variable of no name Link knows stays unknown, key or not.
    let env = [("LNK_MODEL_CREDENTIAL".to_string(), secret("sk-ant-k1"))];
    assert_eq!(
        variables::made(&env),
        [("LNK_MODEL_CREDENTIAL".to_string(), Made::Left(Why::Unknown))]
    );
}

/// A running harness's lock and state files in its home are left out of
/// the home's copy, so a gateway writing them as it runs never stops the
/// migration (`migrate-through`), and the copy makes them again.
#[test]
fn a_running_harness_locks_in_its_home_are_left_out() {
    let home = link_test_kit::TempDir::new("migrating-locks");
    install(&home);
    std::fs::write(home.join(".otter/gateway_state.json"), "{}").unwrap();
    let mut traces = otter();
    traces.push(Trace::new(Kind::Lock, "~/.otter/gateway_state.json"));
    traces.push(Trace::new(Kind::Lock, "~/.otter/gateway.lock"));
    let found = find("otter", &traces, &home, "501").unwrap();
    let steps = plan(found.own(), &home, false, &[], &[]).unwrap();
    assert!(
        steps.contains(&Step::Copy {
            from: rel(".otter"),
            to: rel(".otter"),
            leaving: vec![rel(".otter/gateway_state.json")],
        }),
        "{steps:#?}"
    );
}

/// A folder other programs use too is copied into Link, said, and left
/// where it is for them.
#[test]
fn a_shared_folder_is_copied_and_never_removed() {
    let home = link_test_kit::TempDir::new("migrating-shared");
    install(&home);
    std::fs::create_dir_all(home.join(".agents/skills")).unwrap();
    let mut traces = otter();
    traces.push(Trace::new(Kind::Shared, "~/.agents"));
    let found = find("otter", &traces, &home, "501").unwrap();
    let steps = plan(found.own(), &home, true, &[], &[]).unwrap();
    assert!(
        steps.contains(&Step::Copy {
            from: rel(".agents"),
            to: rel(".agents"),
            leaving: vec![],
        }),
        "{steps:?}"
    );
    let words = words(
        "otter",
        found.own(),
        &steps,
        "main",
        &home.join("H"),
        &home,
        (&[], &[]),
    );
    let words = words.join("\n");
    assert!(words.contains(".agents is never removed"), "{words}");
}

/// A bot's token its harness's own store keeps is connected, as one in its
/// `.env` is.
#[test]
fn a_bot_token_in_a_harness_store_is_handed_to_its_connection() {
    let home = link_test_kit::TempDir::new("migrating-stored-bot");
    std::fs::create_dir_all(home.join(".otter")).unwrap();
    let found = find("otter", &otter(), &home, "501").unwrap();
    let stored = [(
        "TELEGRAM_BOT_TOKEN".to_string(),
        link_secretive::Secret::new("1:b".to_string()),
    )];
    assert_eq!(connections(found.own(), &home, &stored), ["telegram"]);
    assert_eq!(tokens_for("telegram", found.own(), &home, &stored).len(), 1);
}

/// A folder named like a profile, but with nothing the harness writes as
/// it runs, is a copy its owner kept: it's left alone.
#[test]
fn a_kept_copy_named_like_a_profile_is_no_agent() {
    let home = link_test_kit::TempDir::new("copies");
    install(&home);
    let mut traces = otter();
    traces.push(Trace::profile("~/.otter-{agent}", "sessions"));
    for folder in [".otter-backup", ".otter-side/sessions"] {
        std::fs::create_dir_all(home.join(folder)).unwrap();
    }
    let found = find("otter", &traces, &home, "501").unwrap();
    let names: Vec<_> = found.agents.iter().filter_map(|a| a.name.clone()).collect();
    assert_eq!(names, ["side"]);
}

/// A link in an install that names what it leads to in full leads to the
/// copy of that, so it works once the original is gone. One to what isn't
/// copied, or out of the install, leads where it did.
#[test]
fn a_copys_links_lead_to_the_copy() {
    let home = link_test_kit::TempDir::new("copied-links");
    let (real, was) = (home.join("dotfiles/otter"), home.join(".otter"));
    std::fs::create_dir_all(real.join("skills")).unwrap();
    std::fs::create_dir_all(real.join("agents/other")).unwrap();
    std::fs::write(home.join("mine.md"), "mine").unwrap();
    std::os::unix::fs::symlink(&real, &was).unwrap();
    let to = home.join("copy/.otter");
    let later = (home.join(".config/otter"), home.join("copy/.config/otter"));
    let links = [
        ("named", was.join("skills"), to.join("skills")),
        ("really", real.join("skills"), to.join("skills")),
        ("whole", was.clone(), to.clone()),
        ("beside", "skills".into(), "skills".into()),
        ("later", later.0.join("a"), later.1.join("a")),
        ("other", was.join("agents/other"), was.join("agents/other")),
        ("out", home.join("mine.md"), home.join("mine.md")),
        ("up", was.join("../mine.md"), was.join("../mine.md")),
    ];
    for (name, target, _) in &links {
        std::os::unix::fs::symlink(target, real.join(name)).unwrap();
    }
    copy_checked(&was, &to, &[was.join("agents/other")]).unwrap();
    assert_eq!(
        rewrite(&to, &[later, (was, to.clone())], &[], &[]).unwrap(),
        4
    );
    for (name, target, leads) in &links {
        assert_eq!(&std::fs::read_link(to.join(name)).unwrap(), leads, "{name}");
        assert_eq!(&std::fs::read_link(real.join(name)).unwrap(), target);
    }
}

/// OpenClaw's shape with profiles beside its home, each running its own
/// service.
fn claw_and_profiles() -> Vec<Trace> {
    let mut traces = claw();
    traces.push(Trace::profile("~/.otter-{agent}", "agents"));
    traces.push(Trace::new(
        Kind::Service,
        "~/.config/systemd/user/otter-{agent}.service",
    ));
    traces
}

fn put(home: &Path, path: &str, text: &str) {
    let path = home.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A profile and an agent of one name are two agents; a profile has its own
/// service, never the install's; its folder's name is made one Link takes;
/// and a whole copy of the home is no profile.
#[test]
fn profiles_beside_a_home_are_agents_of_their_own() {
    let home = link_test_kit::TempDir::new("profiles-beside");
    put(&home, ".otter/otter.json", "main");
    put(&home, ".otter/agents/work/SOUL.md", "in the home");
    put(&home, ".otter-work/otter.json", "work");
    put(&home, ".otter-work/agents/main/SOUL.md", "beside it");
    put(&home, ".otter-Side_2.0/agents/main/SOUL.md", "x");
    put(&home, ".otter-main/agents/main/SOUL.md", "x");
    put(&home, ".otter-backup/otter.json", "main");
    put(&home, ".otter-backup/agents/main/SOUL.md", "x");
    put(&home, ".config/systemd/user/otter.service", "[Service]");
    put(
        &home,
        ".config/systemd/user/otter-work.service",
        "[Service]",
    );
    let mut traces = claw_and_profiles();
    traces.push(Trace::new(Kind::Config, "~/.otter/otter.json"));
    let found = find("otter", &traces, &home, "501").unwrap();
    let services = |name: Option<&str>| -> Vec<String> {
        let agent = found.agents.iter().find(|a| a.name.as_deref() == name);
        let places = agent.unwrap().places.iter();
        places
            .filter(|p| p.kind == Kind::Service)
            .map(|p| p.at.as_str().rsplit('/').next().unwrap().to_string())
            .collect()
    };
    let names: Vec<_> = found.agents.iter().filter_map(|a| a.name.clone()).collect();
    assert_eq!(names, ["main-profile", "side-2-0", "work", "work-profile"]);
    assert_eq!(services(None), ["otter.service"]);
    assert_eq!(services(Some("work")), ["otter.service"]);
    assert_eq!(services(Some("work-profile")), ["otter-work.service"]);
    assert_eq!(services(Some("side-2-0")), Vec::<String>::new());
}

/// What an installer put down in the home is the harness's own program,
/// which Link installs itself: left out of the copy, and said as that, never
/// counted among other agents' folders.
#[test]
fn the_harnesss_own_program_stays_out_of_the_copy() {
    let home = link_test_kit::TempDir::new("migrating-package");
    install(&home);
    std::fs::create_dir_all(home.join(".otter/otter-code")).unwrap();
    std::fs::write(home.join(".otter/gateway.lock"), "").unwrap();
    let mut traces = otter();
    traces.push(Trace::new(Kind::Package, "~/.otter/otter-code"));
    traces.push(Trace::new(Kind::Lock, "~/.otter/gateway.lock"));
    let found = find("otter", &traces, &home, "501").unwrap();
    let steps = plan(found.own(), &home, true, &[], &[]).unwrap();
    let left = steps.iter().find_map(|step| match step {
        Step::Copy { leaving, .. } => Some(leaving.clone()),
        _ => None,
    });
    let mut left = left.expect("its home is copied");
    left.sort();
    assert_eq!(left, [rel(".otter/gateway.lock"), rel(".otter/otter-code")]);
    let said = words(
        "otter",
        found.own(),
        &steps,
        "main",
        &home.join("H"),
        &home,
        (&[], &[]),
    )
    .join("\n");
    assert!(
        said.contains("but its own program, which Link installs itself,"),
        "{said}"
    );
    assert!(!said.contains("other agents"), "{said}");
}
