//! A prompt's files read at once from where they're kept.

use super::*;

/// A prompt's files are read at once: each is a call to a store that may
/// be a network away, and a turn begins once all of them are answered.
/// Here none is answered until all have been asked for.
#[test]
fn a_prompts_files_are_read_at_once() {
    use link_store_contract::store::{Driver, Request, Store as _};
    use std::sync::{Arc, Condvar, Mutex};
    let root = TempDir::new("storage-at-once");
    let agent = Agent::with_identity("main", "aaaaaaaaaaaa", "me@box").unwrap();
    let (home, files) = (root.join("home"), root.join("files"));
    for folder in [&home, &files] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let mut agents = Agents::default();
    agents.add(agent.clone(), home, common::flat(files));
    let folder = agents.paths(&agent).unwrap().folder();
    let store = Files::new(agents);
    let machine: link_store_contract::storage::Supported = serde_json::from_str(
        r#"{"instructions": ["sqlite"], "skills": ["sqlite"], "memory": ["sqlite"]}"#,
    )
    .unwrap();
    let places = machine.resolve(&Storage::default());
    let sqlite = Driver::at("sqlite", common::sqlite(), &root.join("kept"));
    let whose = link_store_contract::store::Agent {
        id: agent.id().into(),
        owner: "me@box".into(),
    };
    sqlite
        .file_write(&whose, "instructions/instruction.md", b"Mind the oars.", 0)
        .unwrap();
    let keys = root.join("keys");
    link_store_contract::testing::bound(&keys, agent.id());
    let socket = root.join("storage.sock");
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    // Its instructions, its notes and its skills.
    const READS: usize = 3;
    let asked = Arc::new((Mutex::new(0), Condvar::new()));
    let (asking, limit) = (
        asked.clone(),
        link_test_kit::wait::scaled(std::time::Duration::from_secs(10)),
    );
    std::thread::spawn(move || {
        link_store_contract::store::serve_storage(
            listener,
            Arc::new(link_sandbox_binding::Keyring::at(&keys)),
            Arc::new(
                move |_: &link_sandbox_binding::Identity, _, _: Option<&str>, _: &Request| {
                    let (count, all) = &*asking;
                    let mut count = count.lock().unwrap();
                    *count += 1;
                    all.notify_all();
                    let (count, waited) = all
                        .wait_timeout_while(count, limit, |count| *count < READS)
                        .unwrap();
                    drop(count);
                    anyhow::ensure!(!waited.timed_out(), "the rest weren't asked for");
                    Ok(sqlite.clone())
                },
            ),
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
        )
    });
    let config = Config {
        spec: Some(link_agent_spec::link()),
        endpoint_key: Some(link_store_contract::testing::TEST_KEY.to_string().into()),
        storage: Some(link_store_contract::storage::StorageAt {
            chats: Vec::new(),
            places,
            socket: Some(socket),
        }),
        ..Config::default()
    };
    store.set_config(&agent, &config).unwrap();
    let given = link_harness::prompt::Given::default();
    let prompt = link_harness::prompt::compose(&store, &agent, &config, &folder, given).unwrap();
    assert!(
        prompt.system.contains("Mind the oars."),
        "{}",
        prompt.system
    );
    assert!(*asked.0.lock().unwrap() >= READS);
}
