//! One agent served as its own process (`bridge`): answered over its
//! input and output, its index written back beside Home when its input
//! ends; or, once, made current and written back with nothing served.

use super::*;

fn bound(client: &files::Client) -> Bound {
    Bound {
        index: link_memory_tool_contract::IndexAt::Home,
        owner: client.binding.identity.owner.clone(),
        service: client.binding.identity.service.clone(),
        key: client.binding.key.duplicate(),
        files: Some(client.socket.clone()),
        storage: None,
    }
}

fn one(client: &files::Client, cache: &Path, once: bool) -> service::One {
    service::One {
        agent: AGENT.into(),
        bound: bound(client),
        team: None,
        cache: cache.to_path_buf(),
        once,
    }
}

/// What `one` answers to a search for `query` once its Home is indexed,
/// in the background, its input then ended.
fn searched(one: service::One, query: &str) -> Vec<String> {
    let (ours, theirs) = UnixStream::pair().unwrap();
    let serving = std::thread::spawn(move || {
        let output = theirs.try_clone().unwrap();
        service::serve_one(one, BufReader::new(theirs), output)
    });
    let mut session = BufReader::new(ours);
    let answer = search(&mut session, query);
    session
        .get_ref()
        .shutdown(std::net::Shutdown::Write)
        .unwrap();
    serving.join().unwrap().unwrap();
    found(&answer)
}

/// Served from its Home, its index is written back beside it when its
/// input ends, so the next wake fetches it.
#[test]
fn an_agent_served_alone_writes_its_index_back_when_its_input_ends() {
    let dir = TempDir::short("one-served");
    let (client, _) = files_bridge(&dir);
    client
        .write(
            "memory/boat.md",
            b"The boat needs new sails.\n",
            Expect::Absent,
        )
        .unwrap();
    assert!(cache::manifest(&client).unwrap().is_none());
    let found = searched(one(&client, &dir.join("cache"), false), "sails");
    assert_eq!(found, ["memory/boat.md"]);
    assert!(cache::manifest(&client).unwrap().is_some(), "written back");
}

/// A file put in its Home while it slept is found by its first search:
/// the first call waits until what changed is listed and indexed.
#[test]
fn a_wakes_first_search_finds_what_was_pushed_while_it_slept() {
    let dir = TempDir::short("one-pushed");
    let (client, _) = files_bridge(&dir);
    let write = |name: &str, text: &str| {
        client.write(name, text.as_bytes(), Expect::Absent).unwrap();
    };
    for n in 0..100 {
        write(
            &format!("memory/kept-{n}.md"),
            "The boat needs new sails.\n",
        );
    }
    let mut output = Vec::new();
    let pass = one(&client, &dir.join("pass"), true);
    service::serve_one(pass, &b""[..], &mut output).unwrap();
    write("memory/pushed.md", "The kite needs a new tail.\n");
    let (ours, theirs) = UnixStream::pair().unwrap();
    let served = one(&client, &dir.join("wake"), false);
    let serving = std::thread::spawn(move || {
        let output = theirs.try_clone().unwrap();
        service::serve_one(served, BufReader::new(theirs), output)
    });
    let mut session = BufReader::new(ours);
    let answer = search_once(&mut session, "tail");
    session
        .get_ref()
        .shutdown(std::net::Shutdown::Write)
        .unwrap();
    serving.join().unwrap().unwrap();
    assert_eq!(found(&answer), ["memory/pushed.md"], "{answer}");
}

/// A note written while it's served is found by the next search, with
/// nothing telling it of the write, as its file tool writes one on Link
/// Cloud; and one removed is found no more (Scratch, Dec 29 2026: found
/// only after its next sleep).
#[test]
fn a_note_written_while_its_served_is_found_by_the_next_search() {
    let dir = TempDir::short("one-written");
    let (client, _) = files_bridge(&dir);
    let write =
        |name: &str, text: &str| client.write(name, text.as_bytes(), Expect::Absent).unwrap();
    write("memory/boat.md", "The boat needs new sails.\n");
    let (ours, theirs) = UnixStream::pair().unwrap();
    let served = one(&client, &dir.join("wake"), false);
    let serving = std::thread::spawn(move || {
        let output = theirs.try_clone().unwrap();
        service::serve_one(served, BufReader::new(theirs), output)
    });
    let mut session = BufReader::new(ours);
    let answer = search_once(&mut session, "sails");
    assert_eq!(found(&answer), ["memory/boat.md"], "{answer}");
    write("memory/brass.md", "The brass telescope is polished.\n");
    let answer = search_once(&mut session, "telescope");
    assert_eq!(found(&answer), ["memory/brass.md"], "{answer}");
    session
        .get_ref()
        .shutdown(std::net::Shutdown::Write)
        .unwrap();
    serving.join().unwrap().unwrap();
}

/// Once, it lists what changed in its Home, writes the index back and
/// removes its cache, serving nothing; a later start finds what it
/// indexed.
#[test]
fn once_it_writes_a_current_index_back_and_leaves_no_cache() {
    let dir = TempDir::short("one-once");
    let (client, _) = files_bridge(&dir);
    client
        .write(
            "memory/kite.md",
            b"The kite needs a new tail.\n",
            Expect::Absent,
        )
        .unwrap();
    let cache = dir.join("pass");
    let mut output = Vec::new();
    service::serve_one(one(&client, &cache, true), &b""[..], &mut output).unwrap();
    assert!(output.is_empty(), "nothing served");
    assert!(!cache.exists(), "its cache removed");
    let (manifest, _) = cache::manifest(&client).unwrap().unwrap();
    assert!(!manifest.segments.is_empty(), "{manifest:?}");
    let found = searched(one(&client, &dir.join("wake"), false), "tail");
    assert_eq!(found, ["memory/kite.md"]);
}

/// A key the bridge doesn't take is refused before anything is served.
#[test]
fn a_key_the_bridge_refuses_serves_nothing() {
    let dir = TempDir::short("one-refused");
    let (client, _) = files_bridge(&dir);
    let mut wrong = one(&client, &dir.join("cache"), false);
    wrong.bound.key = link_secretive::Secret::from("not the key".to_string());
    let mut output = Vec::new();
    assert!(service::serve_one(wrong, &b""[..], &mut output).is_err());
    assert!(output.is_empty());
}

/// Its index is still being fetched, and it says what it offers at once,
/// so an agent's first words never wait for a large index; a call waits
/// for it, and is answered from it.
#[test]
fn what_it_offers_never_waits_for_its_index() {
    let dir = TempDir::short("one-opening");
    let (client, store) = files_bridge(&dir);
    client
        .write("memory/oar.md", b"The oar is spare.\n", Expect::Absent)
        .unwrap();
    service::serve_one(
        one(&client, &dir.join("pass"), true),
        &b""[..],
        &mut Vec::new(),
    )
    .unwrap();
    let (ours, theirs) = UnixStream::pair().unwrap();
    // Every read of its bucket waits while this is held.
    let held = store.read.lock().unwrap();
    let served = one(&client, &dir.join("wake"), false);
    let serving = std::thread::spawn(move || {
        let output = theirs.try_clone().unwrap();
        service::serve_one(served, BufReader::new(theirs), output)
    });
    let limit = link_test_kit::wait::scaled(Duration::from_secs(10));
    ours.set_read_timeout(Some(limit)).unwrap();
    let mut session = BufReader::new(ours);
    for (method, says) in [("initialize", "serverInfo"), ("tools/list", "tools")] {
        let asked = json!({"jsonrpc": "2.0", "id": 1, "method": method});
        writeln!(session.get_mut(), "{asked}").unwrap();
        let mut answer = String::new();
        session.read_line(&mut answer).unwrap();
        let answer: Value = serde_json::from_str(&answer).unwrap();
        assert!(!answer["result"][says].is_null(), "{answer}");
    }
    drop(held);
    assert_eq!(found(&search(&mut session, "oar")), ["memory/oar.md"]);
    drop(session);
    serving.join().unwrap().unwrap();
}

/// A call of one whose index couldn't be opened is told why, and it ends,
/// so its next start tries again.
#[test]
fn a_call_is_told_why_its_index_didnt_open() {
    let dir = TempDir::short("one-unopened");
    let (client, _) = files_bridge(&dir);
    let mut wrong = one(&client, &dir.join("cache"), false);
    wrong.bound.key = link_secretive::Secret::from("not the key".to_string());
    let call = json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call",
        "params": {"name": "search", "arguments": {"query": "sails"}}});
    let mut output = Vec::new();
    assert!(service::serve_one(wrong, format!("{call}\n").as_bytes(), &mut output).is_err());
    let answer: Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(answer["id"], 7);
    assert_eq!(answer["result"]["isError"], true);
}
