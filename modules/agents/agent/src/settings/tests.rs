use super::*;
use ports::coprime;
use providers::{key_for_provider_in, key_in, keys_in};
mod addresses;
mod arriving;
mod handing;
mod keys;
mod places;
mod unread_map;

/// A provider a module adds, declared for this test process as a fixture
/// under the name only a module provides (`link`), the module's answer
/// never asked.
pub(crate) fn example_models() -> &'static link_model_contract::providers::Declared {
    use link_model_contract::providers::{Declared, Providers, declare, declared};
    declare(Providers {
        provider: std::collections::BTreeMap::from([(
            "link".into(),
            Declared {
                title: "Example Models".into(),
                base_url: "https://models.gw.example/v1".into(),
                speaks: "openai".into(),
                key_prefix: "ex_key_".into(),
                account_url: None,
            },
        )]),
    });
    declared("link").expect("the example provider is declared")
}

/// A blank agent `name`, its ID reserved here as `lnk agent create`
/// reserves one: every agent saved has an ID.
pub(crate) fn blank(name: &str) -> Settings {
    let mut agent = Settings::new(name);
    agent.id = Some(ids::workload(&ids::reserve().unwrap()).unwrap());
    agent
}

/// Run each settings scenario in a dedicated process with a kit-owned home.
/// No test changes the process home or removes another scenario's settings.
pub(crate) fn own_config() -> bool {
    const FIXTURE: &str = "LNK_TEST_AGENT_SETTINGS_FIXTURE";
    if std::env::var_os(FIXTURE).is_some() {
        return true;
    }
    let home = link_test_kit::TempDir::short_out_of_tmp("settings");
    if !link_test_kit::gate::settings(&home.join("Safe/Agents/main/agent.toml")) {
        return false;
    }
    let thread = std::thread::current();
    let test = thread.name().expect("libtest names its scenario thread");
    let log = home.join("fixture.log");
    let mut command = link_test_kit::process::rerun(test, &home, &log).unwrap();
    command.env(FIXTURE, "1");
    let process = link_test_kit::ChildGroup::spawn(&mut command).unwrap();
    let status = link_test_kit::eventually(
        "the isolated agent settings scenario",
        std::time::Duration::from_secs(30),
        || process.try_status().unwrap(),
    );
    assert!(
        status.success(),
        "settings fixture failed: {status}\n{}",
        link_test_kit::process::rerun_said(&log)
    );
    false
}

/// A new agent or team can't take a name the layout keeps in its owner's
/// folders for itself, where it would collide with Link's own files.
#[test]
fn a_new_agent_or_team_refuses_the_names_its_folders_keep() {
    for (owner, name) in [
        ("agents", "journal"),
        ("agents", "context"),
        ("agents", "memory"),
    ] {
        assert!(check_new_name(owner, name).is_err(), "{owner} {name}");
    }
    check_new_name("agents", "main").unwrap();
    check_new_name("teams", "journal").unwrap();
    assert!(check_new_name("agents", "here").is_err());
}

#[test]
fn model_naming_preserves_the_builtin_fallback_and_unknown_provider_absence() {
    let spec = link_agent_spec::Resolved {
        spec: Default::default(),
        from: Default::default(),
    };
    let mut model = Model {
        provider: "anthropic".into(),
        ..Default::default()
    };
    assert_eq!(Settings::model_name(&model, &spec), model.named());
    model.provider = "unknown-provider".into();
    assert_eq!(Settings::model_name(&model, &spec), None);
    model.name = Some("an-explicit-id".into());
    assert_eq!(
        Settings::model_name(&model, &spec).as_deref(),
        Some("an-explicit-id")
    );
}

/// The spec an agent runs reads its settings file's behavior and parses
/// it once.
#[test]
fn its_spec_parses_its_own_once() {
    if !own_config() {
        return;
    }
    let mut agent = blank("main");
    agent.save().unwrap();
    let parses = || configuration::PARSES.with(std::cell::Cell::get);
    let before = parses();
    agent.spec().unwrap();
    assert_eq!(parses() - before, 1);
}

/// An agent that names no model shows its provider's default by name, in
/// `--json` as in the text, never only the provider's name: Dec 5's
/// first-agent journey read `"model": "anthropic"`.
#[test]
fn a_model_named_by_no_one_is_shown_by_its_default_name() {
    let spec = link_agent_spec::Resolved {
        spec: Default::default(),
        from: Default::default(),
    };
    let mut agent = blank("main");
    assert_eq!(agent.model_shown(Some(&spec)), None);
    agent.model = Some(Model {
        provider: "anthropic".into(),
        ..Default::default()
    });
    let shown = agent.model_shown(Some(&spec)).unwrap();
    assert!(shown.starts_with("claude-"), "{shown}");
    assert_eq!(agent.model_shown(None).as_deref(), Some("anthropic"));
    agent.model.as_mut().unwrap().name = Some("an-explicit-id".into());
    assert_eq!(agent.model_shown(None).as_deref(), Some("an-explicit-id"));
}

/// Several agents here and none named is the person's question to
/// answer, never Link's fault: a usage error with no issue offered, as
/// Format's decisions say a refusal ends.
#[test]
fn several_agents_and_none_named_is_no_bug() {
    if !own_config() {
        return;
    }
    blank("cdo").save().unwrap();
    blank("ceo").save().unwrap();
    let err = Settings::here().unwrap_err();
    let report = link_format::Report::from(err);
    assert!(!report.is_bug(), "{}", report.headline);
    assert_eq!(report.exit, link_format::Exit::Usage);
    assert!(report.headline.to_string().contains("--agent <name>"));

    // Its Next is the command typed, with the flag that names one.
    let typed = link_format::Command::typed(["lnk", "agent", "stop"].map(str::to_string));
    let report = super::Several::report(Settings::here().unwrap_err(), typed);
    assert_eq!(report.exit, link_format::Exit::Usage);
    let shown = link_format::render::block(
        &link_format::Block::from(report),
        &link_format::render::Ctx::plain(),
    );
    assert!(shown.contains("cdo and ceo"), "{shown}");
    assert!(shown.contains("lnk agent stop --agent <name> "), "{shown}");
}

/// An agent none of whose files can be read is still stopped, by its name.
#[test]
fn an_agent_with_torn_records_is_stopped_by_its_name() {
    if !own_config() {
        return;
    }
    let agent = blank("main");
    configuration::write_behavior(&agent, "schema = 1\n").unwrap();
    for torn in [
        Settings::path_of("main"),
        records::identity_path("main"),
        records::here_path("main"),
    ] {
        link_files::write_private(&torn, b"[[[torn").unwrap();
        assert_eq!(Settings::load_to_stop("main").name, "main");
    }
}

/// An agent left with an identity but no service, as a move that failed
/// before its first save left one, is still resolved for its delete:
/// with no service it was given no secrets, so none is read, and
/// `lnk agent delete` removes what's left of it.
#[test]
fn an_agent_with_no_service_is_resolved_for_its_removal() {
    if !own_config() {
        return;
    }
    let agent = blank("main");
    configuration::write_behavior(&agent, "schema = 1\n").unwrap();
    assert!(agent.service.is_none());
    let removed = Settings::resolve_for_removal("main").unwrap();
    assert_eq!(removed.id, agent.id);
}

/// Settings loaded before a disconnect are never saved over it, though
/// the save begins before the disconnect is written: a save waits for a
/// change that holds the agent, then looks for what it took.
#[test]
fn a_save_waits_for_what_is_being_taken() {
    if !own_config() {
        return;
    }
    let mut agent = blank("main");
    agent.save().unwrap();
    let mut older = Settings::load("main").unwrap();
    let mut changing = crate::losses::Changing::of("main").unwrap();
    let (saved, ended) = std::sync::mpsc::channel();
    let saving = std::thread::spawn(move || {
        older.awake = false;
        saved.send(older.save()).unwrap();
    });
    // Long enough for a save that waits for nothing to end.
    let early = ended.recv_timeout(std::time::Duration::from_millis(300));
    assert!(early.is_err(), "saved while the agent was held");
    changing.takes(&mut agent).unwrap();
    agent.save_held().unwrap();
    changing.saved(&mut agent);
    let refused = ended.recv().unwrap().unwrap_err().to_string();
    assert!(refused.contains("something was taken"), "{refused}");
    saving.join().unwrap();
    assert!(Settings::load("main").unwrap().awake);
    // Loaded again, it's saved.
    let mut newer = Settings::load("main").unwrap();
    newer.awake = false;
    newer.save().unwrap();
    assert!(!Settings::load("main").unwrap().awake);
}

/// Where its chats were kept is this machine's to remember, whatever is
/// saved of the agent since, and never another agent's of its name.
#[test]
fn a_save_keeps_where_the_chats_were_kept() {
    if !own_config() {
        return;
    }
    let mut agent = blank("main");
    agent.save().unwrap();
    for place in ["file", "sqlite", "bucket", "bucket"] {
        records::note_chats_at("main", place).unwrap();
    }
    agent.awake = false;
    agent.save().unwrap();
    assert_eq!(records::chats_at("main").unwrap(), ["bucket"]);
    let mut another = blank("main");
    another.id = Some(ids::workload("b1b2c3d4e5f6").unwrap());
    records::keep(&another).unwrap();
    assert!(records::chats_at("main").unwrap().is_empty());
}

/// Commands that note a place at once each keep the others' too.
#[test]
fn places_noted_at_once_are_all_kept() {
    if !own_config() {
        return;
    }
    blank("main").save().unwrap();
    std::thread::scope(|threads| {
        for n in 0..16 {
            threads.spawn(move || records::note_chats_at("main", &format!("place{n}")).unwrap());
        }
    });
    assert_eq!(records::chats_at("main").unwrap().len(), 16);
    records::note_chats_known("main", "place3", 2).unwrap();
    assert_eq!(records::chats_known("main", "place3").unwrap(), Some(2));
    records::forget_chats_at("main", "place3").unwrap();
    assert_eq!(records::chats_at("main").unwrap().len(), 15);
    assert_eq!(records::chats_known("main", "place3").unwrap(), None);
}
