//! The marks of messages that wait, kept as the harness's sandbox lets it.

use super::*;

/// A message that waits is marked where the sandbox opens the agent's
/// conversations and not the folder of its data they're in: a Mac's
/// Seatbelt refuses to list that one, though the way through it is open.
/// The test runs itself again in that sandbox.
#[test]
fn a_waiting_message_is_marked_without_reading_the_agents_data() {
    const ROOT: &str = "LNK_TEST_WAITING_ROOT";
    let agents_in = |root: &Path| {
        let mut agents = Agents::default();
        let main = Agent::new("main").unwrap();
        let folder = Folder {
            home: root.join("files"),
            agent: root.join("own"),
            data: root.join("data"),
        };
        agents.add(main.clone(), root.join("home"), folder);
        (main, agents)
    };
    if let Some(root) = std::env::var_os(ROOT).map(PathBuf::from) {
        let refused = std::fs::File::open(root.join("data")).unwrap_err();
        assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied);
        let (main, agents) = agents_in(&root);
        let store = Files::new(agents);
        let thread = Thread::new("telegram:42").unwrap();
        store.mark_waiting(&main, &thread, "message:aa").unwrap();
        assert_eq!(store.marked(&main), [(thread, vec!["message:aa".into()])]);
        return;
    }
    let confined = ["-p", "(version 1)(allow default)", "/usr/bin/true"];
    if !link_test_kit::gate::program("/usr/bin/sandbox-exec", &confined) {
        return;
    }
    let temp = link_test_kit::TempDir::new("harness-waiting");
    let root = temp.canonicalize().unwrap();
    std::fs::create_dir_all(root.join("data").join(CHATS)).unwrap();
    let profile = format!(
        "(version 1)(allow default)(deny file-read-data (literal \"{}\"))",
        root.join("data").display()
    );
    let output = link_test_kit::env::command("/usr/bin/sandbox-exec", &temp)
        .args(["-p", &profile])
        .arg(link_secretive::process::program().unwrap())
        .args(["--exact", "--nocapture"])
        .arg("store::tests::lasting::a_waiting_message_is_marked_without_reading_the_agents_data")
        .env(ROOT, &root)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}
