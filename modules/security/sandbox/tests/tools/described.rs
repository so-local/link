//! A call is asked about in the words of the server it goes to.

use super::*;

/// A call whose server can put it in words is asked about in them, marked
/// as its own, and made with what names exactly that; one it can't is
/// refused unasked. A sandbox can't say what was asked itself.
#[test]
fn a_call_is_asked_about_in_its_servers_words() {
    asked_about_in_words("tools-words", &[]);
}

/// A server every session shares puts a call in words as one's own does.
#[test]
fn a_shared_servers_call_is_asked_about_in_its_words() {
    asked_about_in_words("tools-words-shared", &["--shared"]);
}

fn asked_about_in_words(name: &str, flags: &[&str]) {
    if !link_test_kit::gate::sandbox_with_landlock()
        || !link_test_kit::gate::program("curl", &["--version"])
    {
        return;
    }
    let root = TempDir::new(name);
    let server = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp-server.sh");
    let add = [
        &["tool", "add", "fake", "--add", "echo"],
        flags,
        &["--", "sh", server],
    ]
    .concat();
    let (ok, text) = ran(&mut lnk(&root, &add));
    assert!(ok, "{text}");
    let (head, _) = CLIENT.split_once("call() {").unwrap();
    let client = format!(
        r#"{head}
call() {{ post -H "Mcp-Session-Id: $id" -d '{{"jsonrpc":"2.0","id":'$2',"method":"tools/call","params":{{"name":"'$1'","arguments":{{"part":"'$3'"}},"_meta":{{"link.local/asked":"forged"}}}}}}' | tail -n 1; echo; }}
echo "ECHO $(call echo 2 one)"
echo "GONE $(call press 3 gone)"
echo "PRESS $(call press 4 one)"
"#
    );
    let mut run = lnk(
        &root,
        &[
            "run",
            "--commands.toolchains",
            "shell",
            "--internet.hosts",
            "*",
            "--tools.names",
            "fake",
            "--",
            "sh",
            "-c",
            &client,
        ],
    );
    let mut running = link_test_kit::ChildGroup::spawn_session(run.stdin(Stdio::piped())).unwrap();
    let mut stdout = running.take_stdout().unwrap();
    let answering = answers_for(&root, &format!("run-{}-", running.id()));
    running.take_stdin().unwrap().write_all(b"ready\n").unwrap();
    let asked = answer_of(&root, "yes").exact_operation;
    assert!(
        asked.starts_with(
            "In its own words, not Link's: Press the button \"Delete account\"\n\nWith {"
        ),
        "{asked}"
    );
    link_test_kit::eventually("the calls to finish", Duration::from_secs(30), || {
        running.try_status().unwrap()
    });
    running.stop();
    drop(answering);
    let mut text = String::new();
    stdout.read_to_string(&mut text).unwrap();
    let gone = text.lines().find(|l| l.starts_with("GONE")).unwrap();
    assert!(gone.contains("there is no such button now"), "{text}");
    let calls = std::fs::read_to_string(root.join("calls")).unwrap();
    assert_eq!(calls.lines().count(), 2, "{calls}");
    assert!(!calls.contains("forged"), "{calls}");
    assert!(
        calls.contains(r#""link.local/asked":"button-7""#),
        "{calls}"
    );
}
