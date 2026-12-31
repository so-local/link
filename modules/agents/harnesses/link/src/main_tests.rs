//! `lnk-harness`'s own tests, beside `main.rs`.

/// A chat that isn't there is the person's to name again: its report
/// offers no issue and leads to the agent's chats, never to a start.
#[test]
fn a_chat_that_isnt_there_leads_to_the_list_of_chats() {
    let report = super::unknown_chat(
        link_format::refused(anyhow::anyhow!("link-up has no conversation link:main")),
        super::failed,
    );
    assert!(!report.is_bug());
    let next = format!("{:?}", report.next);
    assert!(next.contains(r#"Fixed("chat"), Fixed("list")"#), "{next}");
    assert!(!next.contains(r#"Fixed("start")"#), "{next}");
    // Any other failure keeps the harness's own way on.
    let other = super::unknown_chat(anyhow::anyhow!("its folder is gone"), super::failed);
    assert!(format!("{:?}", other.next).contains(r#"Fixed("start")"#));
}

/// Its own port, outside Link, is `port.toml`'s: an unprivileged one
/// with room after it for the block an agent's harness takes.
#[test]
fn its_own_port_is_its_files() {
    let port = super::PORT.default;
    assert!(port >= 1024, "{port}");
    assert!(
        port <= u16::MAX - link_harness_contract::harness::PORT_BLOCK,
        "{port}"
    );
}

/// An idle agent's harness has its few workers, however many cores
/// the machine has.
#[test]
fn the_runtime_has_its_workers_whatever_the_cores() {
    let runtime = super::runtime().unwrap();
    assert_eq!(runtime.metrics().num_workers(), super::WORKERS);
}

/// Every agent runs the program as installed, read-only in its
/// sandbox, not a copy of its own.
#[test]
fn agents_run_the_one_program() {
    let program = std::path::PathBuf::from("/home/me/.lnk/exec/bin/lnk-harness");
    let launch = super::launch(program.clone());
    assert_eq!(launch.argv[0], program.display().to_string());
    assert_eq!(launch.read, std::slice::from_ref(&program));
}
