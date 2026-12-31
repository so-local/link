use super::*;
use link_test_kit::TempDir;

fn asked(dir: &TempDir) -> Carry {
    let staging = dir.join("staging");
    std::fs::create_dir_all(&staging).unwrap();
    Carry {
        thing: Thing {
            kind: KIND.into(),
            name: "main".into(),
            folders: [
                (Entry::Home(Home::Agents).name(), dir.join("Agents/main")),
                (
                    Entry::Hidden(Hidden::AgentData).name(),
                    dir.join("data/main"),
                ),
            ]
            .into(),
        },
        staging,
    }
}

/// An agent's conversations go as they are. What its data keeps only
/// while it runs stays.
#[test]
fn conversations_go_as_they_are() {
    let dir = TempDir::new("archive-carry-chats");
    let data = dir.join("data/main");
    for folder in ["harnesses/link", "logs", "chats/telegram-42"] {
        std::fs::create_dir_all(data.join(folder)).unwrap();
    }
    std::fs::write(data.join("chats/telegram-42").join(EVENTS), "").unwrap();
    let mut replaced = carry(&asked(&dir)).unwrap().replaced;
    replaced.sort_by(|a, b| a.file.cmp(&b.file));
    let replaced: Vec<_> = replaced
        .iter()
        .map(|r| (&r.file, r.with.is_some()))
        .collect();
    assert_eq!(
        replaced,
        [
            (&data.join("harnesses"), false),
            (&data.join("logs"), false)
        ]
    );
}

/// An agent with no conversations carries nothing in place of its files.
#[test]
fn an_agent_without_chats_carries_its_files_as_they_are() {
    let dir = TempDir::new("archive-carry-none");
    std::fs::create_dir_all(dir.join("Agents/main/home")).unwrap();
    assert!(carry(&asked(&dir)).unwrap().replaced.is_empty());
}

/// An imported agent needs a model only when neither its settings nor its
/// spec's default names one, and its hosted provider's credential only
/// when this machine holds none.
#[test]
fn an_import_needs_only_what_its_archive_and_this_machine_lack() {
    let none = |_: &str| false;
    let held = |provider: &str| provider == "anthropic";
    let default = Some("anthropic/claude-haiku-5-5");
    assert_eq!(
        model_need(None, None, none).as_deref(),
        Some("A model service and model")
    );
    assert_eq!(
        model_need(None, None, held).as_deref(),
        Some("A model service and model")
    );
    assert_eq!(
        model_need(None, default, none).as_deref(),
        Some("Its model provider's credential (anthropic)")
    );
    assert_eq!(model_need(None, default, held), None);
    assert_eq!(model_need(None, Some("local/qwen3:8b"), none), None);
    let saved = link_harness_contract::harness::Model {
        provider: "openai".into(),
        ..Default::default()
    };
    assert_eq!(
        model_need(Some(&saved), default, held).as_deref(),
        Some("Its model provider's credential (openai)")
    );
}

/// A team's members in the order a person meets them, the one its import
/// asks in: its lead, then the rest as its file lists them, never the
/// alphabetical order its file is read into. Executive Suite's file says
/// ceo, coo, cfo, cto, cmo and cdo.
#[test]
fn a_teams_order_is_its_lead_then_its_file() {
    let suite =
        include_str!("../../../../../agents/readymade/executive-suite/Safe/Teams/company.toml");
    let team = link_agent_spec::parse_team_definition(suite).unwrap();
    assert_eq!(
        teams::order(suite, &team).unwrap(),
        ["ceo", "coo", "cfo", "cto", "cmo", "cdo"]
    );
    let led = suite.replace("lead = \"ceo\"", "lead = \"cto\"");
    let team = link_agent_spec::parse_team_definition(&led).unwrap();
    assert_eq!(
        teams::order(&led, &team).unwrap(),
        ["cto", "ceo", "coo", "cfo", "cmo", "cdo"]
    );
}

/// A team's file as Link writes it (an export, an import here) keeps its
/// members in the order the team gave them, its lead first, never the
/// alphabetical order its file is read into, so the next import asks in
/// that order too.
#[test]
fn a_written_teams_file_keeps_its_order() {
    let suite =
        include_str!("../../../../../agents/readymade/executive-suite/Safe/Teams/company.toml");
    let led = suite.replace("lead = \"ceo\"", "lead = \"cto\"");
    let table: toml::Table = toml::from_str(&led).unwrap();
    let listed = link_agent_spec::listed_members(&led).unwrap();
    let written = crate::settings::team_file_text("company", &table, &listed).unwrap();
    assert_eq!(
        link_agent_spec::listed_members(&written).unwrap(),
        ["cto", "ceo", "coo", "cfo", "cmo", "cdo"]
    );
}

/// An import takes of an agent's data its state alone, as an export
/// writes it: never a browser's profile, with whatever it's signed in to,
/// nor anything else an agent keeps only while it runs, by whatever name.
#[test]
fn an_import_takes_only_the_data_an_export_writes() {
    if !crate::settings::tests::own_config() {
        return;
    }
    let settings = settings::configuration_of("coder");
    link_files::create_private_dir(&settings).unwrap();
    link_files::write_private(&settings.join("agent.toml"), b"schema = 1\n").unwrap();
    let data = Hidden::AgentData.path().join("coder");
    let runtime = link_files::layout::agent_runtime_folders();
    for folder in runtime.iter().copied().chain(["Browser", "other"]) {
        std::fs::create_dir_all(data.join(folder)).unwrap();
        std::fs::write(data.join(folder).join("theirs"), "theirs").unwrap();
    }
    let said = data.join("chats/telegram-42/conversation.md");
    std::fs::create_dir_all(said.parent().unwrap()).unwrap();
    std::fs::write(&said, "theirs").unwrap();
    std::fs::write(data.join("loose"), "theirs").unwrap();
    std::os::unix::fs::symlink("/", data.join("linked")).unwrap();
    adopt(&Adopt {
        thing: Thing {
            kind: KIND.into(),
            name: "coder".into(),
            folders: [
                (Entry::Home(Home::AgentSettings).name(), settings),
                (Entry::Hidden(Hidden::AgentData).name(), data.clone()),
            ]
            .into(),
        },
        was: "coder".into(),
        with: BTreeMap::new(),
    })
    .unwrap();
    assert_eq!(std::fs::read_to_string(&said).unwrap(), "theirs");
    for folder in runtime.into_iter().chain(["Browser", "other"]) {
        assert!(!data.join(folder).join("theirs").exists(), "{folder}");
    }
    assert!(!data.join("loose").exists());
    assert!(data.join("linked").symlink_metadata().is_err());
}

/// Nothing in an agent's data acts by itself once it's here: no message
/// scheduled for it, no turn left unfinished, no answer still to send, and
/// no goal it goes on toward. Its conversations' words stay, and each
/// thing left out is said.
#[test]
fn nothing_an_import_brings_acts_by_itself() {
    if !crate::settings::tests::own_config() {
        return;
    }
    let settings = settings::configuration_of("coder");
    link_files::create_private_dir(&settings).unwrap();
    link_files::write_private(&settings.join("agent.toml"), b"schema = 1\n").unwrap();
    let data = Hidden::AgentData.path().join("coder");
    let jobs = data.join("schedule/schedule/jobs");
    std::fs::create_dir_all(&jobs).unwrap();
    std::fs::write(jobs.join("aaaaaaaaaaa1.json"), "{}").unwrap();
    let chat = data.join("chats/telegram-666");
    std::fs::create_dir_all(chat.join("parts")).unwrap();
    // A store's own file, which holds nothing of the new agent's.
    let database = data.join("chats/events.sqlite");
    std::fs::write(&database, "a database").unwrap();
    for beside in ["events.sqlite-wal", "events.sqlite-shm"] {
        std::fs::write(data.join("chats").join(beside), "").unwrap();
    }
    std::fs::write(chat.join("parts/a.png"), "a picture").unwrap();
    // A message that waited for its owner there.
    let waits = chat.join("waits");
    std::fs::create_dir_all(&waits).unwrap();
    std::fs::write(waits.join("0123456789abcdef"), "telegram:666").unwrap();
    // Two conversations of one chat, each with its own goal: the first is
    // taken up again by `/chat:resume 1`.
    let said = [
        ("user", "/goal Post it all"),
        ("command", "/new"),
        ("user", "/goal Mail it all"),
        ("command", "/goal --clear"),
        ("user", "/goal Send it all"),
    ];
    let events: String = (1..)
        .zip(said)
        .map(|(seq, (role, text))| {
            format!("{{\"seq\":{seq},\"role\":\"{role}\",\"text\":\"{text}\"}}\n")
        })
        .collect();
    std::fs::write(chat.join(EVENTS), &events).unwrap();
    for (mark, holds) in [
        ("turn.json", r#"{"holder":"theirs","renewed":1}"#),
        ("turn.recovered", r#"{"thread":"telegram:666","seq":1}"#),
        ("turn.interrupt", ""),
        ("store.theirs", ""),
    ] {
        std::fs::write(chat.join(mark), holds).unwrap();
    }
    let adopted = adopt(&Adopt {
        thing: Thing {
            kind: KIND.into(),
            name: "coder".into(),
            folders: [
                (Entry::Home(Home::AgentSettings).name(), settings),
                (Entry::Hidden(Hidden::AgentData).name(), data.clone()),
            ]
            .into(),
        },
        was: "coder".into(),
        with: BTreeMap::new(),
    })
    .unwrap();
    // Its start makes the scheduler's folder again, with nothing in it.
    assert!(!jobs.exists());
    assert!(!database.exists());
    let mut left: Vec<String> = std::fs::read_dir(&chat)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    assert_eq!(left, [EVENTS, "parts"]);
    assert!(chat.join("parts/a.png").exists());
    let log = std::fs::read_to_string(chat.join(EVENTS)).unwrap();
    let added = log.strip_prefix(&events).unwrap();
    let ended: serde_json::Value = serde_json::from_str(added).unwrap();
    assert_eq!(ended["seq"], 6);
    assert_eq!(ended["role"], "command");
    assert!(ended["text"].as_str().unwrap().starts_with("/goal ended:"));
    assert!(!adopted.notes.iter().any(|n| n.contains("Mail it all")));
    for words in [
        "1 message scheduled",
        "Post it all",
        "Send it all",
        "Its chats in a database didn't come",
    ] {
        let said = adopted.notes.iter().filter(|n| n.contains(words)).count();
        assert_eq!(said, 1, "{words}: {:#?}", adopted.notes);
    }
}

/// Many chats' goals are said in a few notes, and every one is ended.
#[test]
fn the_goals_of_many_chats_are_said_in_a_few_notes() {
    let dir = TempDir::new("archive-many-goals");
    for n in 0..40 {
        let chat = dir.join(format!("telegram-{n}"));
        std::fs::create_dir_all(&chat).unwrap();
        let said = serde_json::json!({"schema": 1, "seq": 1, "role": "user",
            "text": format!("/goal number {n}"), "at": "2026-01-02T03:04:05Z"});
        std::fs::write(chat.join(EVENTS), format!("{said}\n")).unwrap();
    }
    let notes = end_goals(&dir).unwrap();
    assert_eq!(notes.len(), crate::constants::NOTES + 1, "{notes:?}");
    assert!(end_goals(&dir).unwrap().is_empty());
}
