//! Two sessions of one specification, at once: each its own caller, with
//! its own tool sessions and questions, on one wire.

use std::io::BufRead;

use super::*;

/// What a session runs: each line it's told, whose answer is a line.
const TOLD: &str = r#"u=$LNK_TOOL_FAKE
post() { curl -s --noproxy '*' -D - -H 'Content-Type: application/json' "$@" "$u"; }
open() { id=$(post -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}' | tr -d '\r' | grep -i '^Mcp-Session-Id: ' | cut -d' ' -f2-); echo "open ${#id}"; }
call() { echo "$(post -H "Mcp-Session-Id: $id" -d '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"'$1'","arguments":{}}}' | tr -d '\r\n')"; }
echo up
while read -r line; do eval "$line"; done"#;

struct Session {
    _run: link_test_kit::ChildGroup,
    says: std::io::BufReader<std::process::ChildStdout>,
    to: std::process::ChildStdin,
}

impl Session {
    /// A session of `spec`, as a key let into it starts one.
    fn start(root: &Path, spec: &Path) -> Self {
        let (spec, folder) = (spec.display().to_string(), root.join("work"));
        let folder = folder.display().to_string();
        let mut enter = lnk(
            root,
            &["enter", "--spec", &spec, "--folder", &folder, "--", TOLD],
        );
        let run = enter.stdin(Stdio::piped()).stderr(Stdio::inherit());
        let mut run = link_test_kit::ChildGroup::spawn_session(run).unwrap();
        let says = std::io::BufReader::new(run.take_stdout().unwrap());
        let to = run.take_stdin().unwrap();
        let mut session = Self {
            _run: run,
            says,
            to,
        };
        assert_eq!(session.line(), "up");
        session
    }

    fn line(&mut self) -> String {
        let mut line = String::new();
        self.says.read_line(&mut line).unwrap();
        line.trim_end().to_string()
    }

    fn tell(&mut self, script: &str) {
        writeln!(self.to, "{script}").unwrap();
    }

    fn ask(&mut self, script: &str) -> String {
        self.tell(script);
        self.line()
    }
}

/// The names of the sandboxes whose questions `lnk sandbox question list`
/// shows, each once it's there.
fn questions(root: &Path, many: usize) -> Vec<(String, String)> {
    link_test_kit::eventually("the questions", Duration::from_secs(30), || {
        let (_, text) = ran(&mut lnk(root, &["question", "list", "--json"]));
        let asked: Vec<link_interactions::delivery::DeliveryEnvelope> = text
            .lines()
            .filter(|line| line.starts_with('{'))
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let asked: Vec<_> = asked
            .into_iter()
            .map(|ask| {
                let review = ask.question.review.unwrap();
                (review.targets.concat(), ask.response_code)
            })
            .collect();
        (asked.len() == many).then_some(asked).ok_or(text)
    })
}

/// Two sessions of one specification each keep their own tool session, and
/// each one's question is its own, while one stop holds for both.
#[test]
fn two_sessions_of_one_specification_are_told_apart() {
    if !link_test_kit::gate::sandbox_with_landlock()
        || !link_test_kit::gate::program("curl", &["--version"])
    {
        return;
    }
    let root = TempDir::new("tools-sessions");
    let server = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp-server.sh");
    let add = ["tool", "add", "fake", "--add", "echo", "--", "sh", server];
    let (ok, text) = ran(&mut lnk(&root, &add));
    assert!(ok, "{text}");
    let spec = root.join("dev.toml");
    let written = "schema = 1\n[commands]\ntoolchains = [\"shell\"]\n[internet]\nhosts = [\"*\"]\n\
                   [tools]\nnames = [\"fake\"]\n";
    std::fs::write(&spec, written).unwrap();
    let mut one = Session::start(&root, &spec);
    let first = asking(&root).concat();
    let mut two = Session::start(&root, &spec);
    for session in [&mut one, &mut two] {
        assert_eq!(session.ask("open"), "open 32");
    }
    for _ in 0..2 {
        for session in [&mut one, &mut two] {
            let said = session.ask("call echo");
            assert!(said.contains("home="), "{said}");
        }
    }
    assert_eq!(
        std::fs::read_to_string(root.join("starts")).unwrap(),
        "started\n".repeat(2)
    );

    // Someone answers for the first alone: the other's isn't theirs, and is
    // refused with nobody to ask.
    assert!(first.starts_with("dev-"), "{first}");
    let _here = answers_for(&root, &first);
    let said = two.ask("call delete_all");
    assert!(said.contains("no authorized owner answer"), "{said}");
    one.tell("call delete_all");
    let asked = questions(&root, 1);
    assert_eq!(asked[0].0, first);
    let (ok, text) = ran(&mut lnk(&root, &["answer", &asked[0].1, "yes"]));
    assert!(ok, "{text}");
    let said = one.line();
    assert!(said.contains("home="), "{said}");

    // Stopped by the name its specification gives, for both.
    let (ok, text) = ran(&mut lnk(&root, &["stop", "dev"]));
    assert!(ok, "{text}");
    for session in [&mut one, &mut two] {
        let said = session.ask("call echo");
        assert!(!said.contains("home="), "{said}");
    }
}
