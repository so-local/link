//! What a turn reads of its conversation: only what was added since the
//! turn before, however long the conversation is.

use crate::common;
use crate::turns::keep_config;

use std::sync::Arc;

use link_harness::{
    agent::{Agent, Agents, Thread},
    config::Config,
    store::Files,
    turn::Harness,
};
use link_harness_contract::harness::Model;
use link_test_kit::TempDir;

/// A long conversation, its window holding all of it: each model request
/// writes a record listing every message before it, so the log grows
/// with the square of its turns. A turn parses only the lines added
/// since the store last read the log, never the whole log again, so
/// every line is parsed about once however many turns there are.
#[tokio::test]
async fn a_turn_parses_only_what_was_added() {
    let root = TempDir::new("reads-added");
    let _asked = common::model(common::Script {
        otherwise: "Answer {n}".into(),
        usage: common::Usage {
            input: Some(12),
            output: Some(2),
            ..common::Usage::default()
        },
        ..common::Script::default()
    });
    let port = _asked.port();
    let (home, files) = (root.join("home"), root.join("files"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&files).unwrap();
    keep_config(
        &home,
        &files,
        Config {
            model: Model {
                provider: "local".into(),
                name: Some("fake".into()),
                base_url: Some(format!("http://127.0.0.1:{port}")),
                ..Model::default()
            },
            ..Config::default()
        },
    );
    let agent = Agent::new("main").unwrap();
    let mut agents = Agents::default();
    agents.add(agent.clone(), home, common::flat(files.clone()));
    let store = Arc::new(Files::new(agents.clone()));
    let harness = Harness::new(agents, store.clone()).unwrap();
    let thread = Thread::new("telegram:42").unwrap();
    let log = files.join("chats/telegram-42/events.jsonl");
    let length = || std::fs::metadata(&log).map_or(0, |meta| meta.len());
    let turns = 20;
    let (mut before, mut parsed) = (0, Vec::new());
    for n in 1..=turns {
        let text = format!("Message {n}: {}", "words ".repeat(20));
        let (pieces, _) = tokio::sync::mpsc::channel(64);
        let at = store.parsed();
        harness.turn(&agent, &thread, &text, pieces).await.unwrap();
        let added = length() - before;
        before = length();
        parsed.push((store.parsed() - at, added));
    }
    // A turn's reads parse what it wrote and what the turn before it
    // wrote after its last read: never more than those two added.
    for (n, pair) in parsed.windows(2).enumerate() {
        let [(_, earlier), (read, added)] = pair else {
            unreachable!()
        };
        assert!(
            *read <= earlier + added,
            "turn {}: parsed {read} bytes, {added} added by it and {earlier} by the one before",
            n + 2,
        );
    }
    // All told, each line once, give or take the last turn's.
    let all: u64 = parsed.iter().map(|(read, _)| read).sum();
    assert!(
        all <= length(),
        "parsed {all} bytes of a {}-byte log",
        length()
    );
}

/// Each model request records only what changed since the one before,
/// so what a turn adds to the log stays the same as the window fills,
/// and the index makes every request whole again: exactly what was sent.
#[tokio::test]
async fn a_turn_adds_the_same_however_full_its_window() {
    use link_harness_wire::evidence::{
        Record,
        index::{Located, index},
    };
    let root = TempDir::new("reads-same");
    let asked = common::model(common::Script {
        otherwise: "Answer {n}".into(),
        usage: common::Usage {
            input: Some(12),
            output: Some(2),
            ..common::Usage::default()
        },
        ..common::Script::default()
    });
    let port = asked.port();
    let (home, files) = (root.join("home"), root.join("files"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&files).unwrap();
    keep_config(
        &home,
        &files,
        Config {
            model: Model {
                provider: "local".into(),
                name: Some("fake".into()),
                base_url: Some(format!("http://127.0.0.1:{port}")),
                ..Model::default()
            },
            ..Config::default()
        },
    );
    let agent = Agent::new("main").unwrap();
    let mut agents = Agents::default();
    agents.add(agent.clone(), home, common::flat(files.clone()));
    let store = Arc::new(Files::new(agents.clone()));
    let harness = Harness::new(agents, store.clone()).unwrap();
    let thread = Thread::new("telegram:42").unwrap();
    let log = files.join("chats/telegram-42/events.jsonl");
    let length = || std::fs::metadata(&log).map_or(0, |meta| meta.len());
    let mut added = Vec::new();
    for n in 1..=60 {
        let before = length();
        let (pieces, _) = tokio::sync::mpsc::channel(64);
        let text = format!("Message {n}: {}", "words ".repeat(20));
        harness.turn(&agent, &thread, &text, pieces).await.unwrap();
        added.push(length() - before);
    }
    // The window holds every turn: a request listing it whole would add
    // ten times as much at turn 60 as at turn 6.
    let (early, late) = (added[5], added[59]);
    assert!(
        late <= 2 * early,
        "turn 6 added {early} bytes, turn 60 {late}"
    );
    let events = common::events(&files.join("chats/telegram-42"));
    let records: Vec<(u64, link_harness_wire::evidence::Evidence)> = events
        .iter()
        .filter(|e| e["role"] == link_harness::event::EVIDENCE)
        .map(|e| {
            (
                e["seq"].as_u64().unwrap(),
                serde_json::from_value(e["evidence"].clone()).unwrap(),
            )
        })
        .collect();
    let trace = index(records.iter().map(|(seq, evidence)| Located {
        seq: *seq,
        evidence,
    }))
    .unwrap();
    let requests: Vec<u64> = records
        .iter()
        .filter(|(_, e)| matches!(e.record, Record::ModelRequested { .. }))
        .map(|(seq, _)| *seq)
        .collect();
    assert_eq!(requests.len(), 60);
    let last = trace.projection(*requests.last().unwrap()).unwrap();
    let sent = asked.asked().last().unwrap()["messages"]
        .as_array()
        .unwrap()
        .clone();
    let said: Vec<&serde_json::Value> = sent.iter().filter(|m| m["role"] != "system").collect();
    assert_eq!(last.messages.len(), said.len());
    let text = |m: &serde_json::Value| m["content"].as_str().unwrap_or_default().to_string();
    assert!(
        last.messages
            .iter()
            .zip(said)
            .all(|(kept, sent)| kept.text.matches(text(sent).as_bytes())),
        "the last request made whole isn't what was sent"
    );
}

/// A long chat kept compact, or by a store driver, over ACP as a bridge
/// asks it, its window a few turns long: each turn, and the goal looked
/// for after its answer, reads only what was added since, never the chat
/// again, so what a turn reads stays the same however long the chat is.
/// Read whole after every answer, the turns 31 to 40 would read about
/// three times what turns 6 to 15 did.
#[tokio::test]
async fn a_turn_reads_only_what_was_added_however_kept() {
    use link_harness::server::{self, Server};
    crate::storage::with_sqlite();
    for way in ["compact", "sqlite"] {
        let root = TempDir::new(&format!("reads-kept-{way}"));
        let _asked = common::model(common::Script {
            otherwise: "Answer {n}".into(),
            usage: common::Usage {
                input: Some(12),
                output: Some(2),
                ..common::Usage::default()
            },
            ..common::Script::default()
        });
        let port = _asked.port();
        let (home, files) = (root.join("home"), root.join("files"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&files).unwrap();
        let mut spec = link_agent_spec::link();
        spec.storage = Some(link_agent_spec::Storage {
            conversations: Some(way.into()),
            ..Default::default()
        });
        keep_config(
            &home,
            &files,
            Config {
                model: Model {
                    provider: "local".into(),
                    name: Some("fake".into()),
                    base_url: Some(format!("http://127.0.0.1:{port}")),
                    ..Model::default()
                },
                endpoint_key: Some("the-key".to_string().into()),
                spec: Some(spec),
                ..Config::default()
            },
        );
        let agent = Agent::new("main").unwrap();
        let mut agents = Agents::default();
        agents.add(agent.clone(), home, common::flat(files));
        let store = Arc::new(Files::new(agents.clone()));
        let harness = Harness::new(agents, store.clone())
            .unwrap()
            .with_budget(2_000);
        let server = Arc::new(Server::new(harness, agent.clone()));
        let at = common::serve(server::router(server)).await;
        let asking = common::Asking {
            key: "the-key",
            ..Default::default()
        };
        let mut fetched = vec![store.fetched()];
        for n in 1..=40 {
            // About 400 tokens: the window holds a few turns.
            let text = format!("Message {n}: {}", "words ".repeat(250));
            common::ask_as(at, "long", &text, asking).await.unwrap();
            fetched.push(store.fetched());
        }
        let early = fetched[15] - fetched[5];
        let late = fetched[40] - fetched[30];
        // Its window read again once, such as by a slow machine's store, is
        // about 40 events; the chat read whole each turn is over a thousand.
        assert!(
            late <= 2 * early.max(50),
            "{way}: turns 6 to 15 read {early} events, turns 31 to 40 {late}"
        );
        let thread = Thread::new("long").unwrap();
        let events = link_harness::store::Store::read(&*store, &agent, &thread).unwrap();
        assert!(events.len() > 100, "{way}: {} events", events.len());
    }
}

/// A turn of many calls writes more events after its window's mark than
/// a turn looks through for one. A message that comes then, or a harness
/// started then, looks further back for the mark, and never reads the
/// whole log.
#[test]
fn a_mark_far_back_is_found_without_reading_the_whole_log() {
    use link_harness::{
        event::{self, Event},
        store::{MARK_EVENTS, Store as _},
        window::Mark,
    };
    let root = TempDir::new("reads-far-mark");
    let (home, files) = (root.join("home"), root.join("files"));
    let agent = Agent::new("main").unwrap();
    let mut agents = Agents::default();
    agents.add(agent.clone(), home, common::flat(files.clone()));
    let thread = Thread::new("telegram:42").unwrap();
    let writer = Files::new(agents.clone());
    let marked = 20 * MARK_EVENTS;
    let mut events: Vec<Event> = Vec::new();
    for seq in 1..=marked + 2 * MARK_EVENTS {
        let event = Event {
            seq,
            at: event::now(),
            window: (seq == marked).then(|| Mark::at(&events[0], 1000)),
            ..Event::user("words words words")
        };
        writer.append(&agent, &thread, &event, &events).unwrap();
        events.push(event);
    }
    let log = std::fs::metadata(files.join("chats/telegram-42/events.jsonl"))
        .unwrap()
        .len();
    let reader = Files::new(agents);
    let mark = reader.mark(&agent, &thread);
    assert_eq!(mark, events[marked as usize - 1].window);
    assert!(
        reader.parsed() < log / 2,
        "parsed {} bytes of a {log}-byte log",
        reader.parsed()
    );
}

/// Writes `count` of its owner's messages as `agent`'s conversation with
/// no window mark, as one brought from elsewhere is, kept at `files`: its
/// log's length.
fn unmarked(agents: &Agents, agent: &Agent, files: &std::path::Path, count: u64) -> u64 {
    use link_harness::{
        event::{self, Event},
        store::Store as _,
    };
    use std::io::Write as _;
    let thread = Thread::new("telegram:42").unwrap();
    let said = |seq| Event {
        seq,
        at: event::now(),
        ..Event::user("words words words")
    };
    Files::new(agents.clone())
        .append(agent, &thread, &said(1), &[])
        .unwrap();
    let path = files.join("chats/telegram-42/events.jsonl");
    let first: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let schema = first["schema"].clone();
    let mut lines = Vec::new();
    for seq in 2..=count {
        let mut line = serde_json::to_value(said(seq)).unwrap();
        line["schema"] = schema.clone();
        serde_json::to_writer(&mut lines, &line).unwrap();
        lines.push(b'\n');
    }
    std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(&lines)
        .unwrap();
    std::fs::metadata(&path).unwrap().len()
}

/// A long log no answer of which kept a mark is read about once to find
/// that out, never again and again, each time further back.
#[test]
fn a_log_with_no_mark_is_looked_through_about_once() {
    use link_harness::store::Store as _;
    let root = TempDir::new("reads-no-mark");
    let (home, files) = (root.join("home"), root.join("files"));
    let agent = Agent::new("main").unwrap();
    let mut agents = Agents::default();
    agents.add(agent.clone(), home, common::flat(files.clone()));
    let thread = Thread::new("telegram:42").unwrap();
    let log = unmarked(&agents, &agent, &files, 20_000);
    let reader = Files::new(agents);
    let last = reader.last_events(&agent, &thread, 1).unwrap();
    assert_eq!(last[0].seq, 20_000);
    assert_eq!(reader.mark(&agent, &thread), None);
    assert!(
        reader.parsed() < log + log / 5,
        "parsed {} bytes of a {log}-byte log",
        reader.parsed()
    );
}

/// Two that read one conversation at once, as a turn and what shows its
/// settings do, parse its log once between them.
#[test]
fn two_readers_at_once_parse_a_log_once() {
    use link_harness::store::Store as _;
    let root = TempDir::new("reads-at-once");
    let (home, files) = (root.join("home"), root.join("files"));
    let agent = Agent::new("main").unwrap();
    let mut agents = Agents::default();
    agents.add(agent.clone(), home, common::flat(files.clone()));
    let thread = Thread::new("telegram:42").unwrap();
    let log = unmarked(&agents, &agent, &files, 20_000);
    let reader = Files::new(agents);
    let start = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| {
                start.wait();
                assert_eq!(reader.read_from(&agent, &thread, 1).unwrap().len(), 20_000);
            });
        }
    });
    assert_eq!(reader.parsed(), log);
}
