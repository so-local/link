//! Owner chat routing and output at the agent/harness seam. The fixture
//! advertises typed history and serves ACP with the shared stand-in; no
//! model, sandbox, service manager, or external account runs here.

use std::fs::File;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use link_connection_contract::acp::fake;
use link_test_kit::{ChildGroup, TempDir, env, gate};
use serde_json::{Value, json};

const ORIGINAL: &str = "chat:o1r2i3g4i5n6";
const COPIED: &str = "chat:c1o2p3i4e5d6";
const TEAM: &str = "t1e2a3m4i5d6";

/// A command that runs.
struct Begun {
    child: ChildGroup,
    stdout: PathBuf,
    stderr: PathBuf,
}

struct Fixture {
    home: TempDir,
    bin: PathBuf,
    locks: Vec<File>,
}

impl Fixture {
    fn new() -> Option<Self> {
        let home = TempDir::new("owner-chat-routing");
        let policy = link_files::layout::Hidden::AgentPolicy.in_home(&home);
        if !gate::settings(&policy) {
            return None;
        }
        let bin = home.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        link_test_kit::write_core(&bin.join("lnk"), "#!/bin/sh\nexit 1\n").unwrap();
        let mut contract = link_harness_contract::harness::Contract::new(false);
        contract.conversations = true;
        contract.conversation_history = true;
        contract.conversation_fork = true;
        let contract = serde_json::to_string(&contract).unwrap();
        link_test_kit::write_program(
            &bin.join("lnk-chat-fixture"),
            format!(
                "#!/bin/sh\ncase \"$*\" in\n  contract) printf '%s\\n' '{contract}' ;;\n  'conversations list --json') cat \"$HOME/list.json\" ;;\n  'conversations fork '*) cat \"$HOME/fork.json\" ;;\n  'conversation '*|'conversations move '*) cat \"$HOME/shown.txt\" ;;\n  *) echo \"unexpected fixture request: $*\" >&2; exit 1 ;;\nesac\n"
            ),
        )
        .unwrap();
        Some(Self {
            home,
            bin,
            locks: Vec::new(),
        })
    }

    fn agent(&mut self, name: &str, id: &str, endpoint: &str) -> PathBuf {
        crate::common::write_agent(
            &self.home,
            name,
            &format!("id = 'agent:{id}'\nharness = 'chat-fixture'\nsandbox = false\n"),
        );
        let data = link_files::layout::Hidden::Agents
            .in_home(&self.home)
            .join(name);
        let harness = link_files::layout::Hidden::AgentData
            .in_home(&self.home)
            .join(name)
            .join("harnesses/chat-fixture");
        std::fs::create_dir_all(&harness).unwrap();
        std::fs::write(harness.join("list.json"), br#"{"chats":[]}"#).unwrap();
        let plan: link_agent::bridge::Plan = serde_json::from_value(json!({
            "endpoint": endpoint, "key": "fixture-key", "proof": false,
            "connections": [], "from": false, "recover": false,
            "tools": false, "parts": false,
        }))
        .unwrap();
        link_files::write_private(
            &data.join("bridge.json"),
            &link_files::saved::print_json(&plan).unwrap(),
        )
        .unwrap();
        let lock = File::create(crate::common::foreground_lock(&self.home, name)).unwrap();
        lock.lock().unwrap();
        self.locks.push(lock);
        harness
    }

    /// Has `name`'s bridge ask its harness for answers nobody took.
    fn recovers(&self, name: &str) {
        let data = link_files::layout::Hidden::Agents
            .in_home(&self.home)
            .join(name);
        let file = data.join("bridge.json");
        let mut plan: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        plan["recover"] = true.into();
        link_files::write_private(&file, plan.to_string().as_bytes()).unwrap();
    }

    fn run(&self, args: &[&str]) -> (std::process::ExitStatus, String, String) {
        self.ended(self.start("command", args))
    }

    /// The command `args`, begun, its output kept as `name`.
    fn start(&self, name: &str, args: &[&str]) -> Begun {
        self.start_as(name, args, None)
    }

    /// [`Self::start`], by a tool of the agent whose ID is `caller`.
    fn start_as(&self, name: &str, args: &[&str], caller: Option<&str>) -> Begun {
        let stdout = self.home.join(format!("{name}.out"));
        let stderr = self.home.join(format!("{name}.err"));
        let mut command = env::command(env!("CARGO_BIN_EXE_lnk-agent"), &self.home);
        command
            .args(args)
            .env("PATH", format!("{}:/usr/bin:/bin", self.bin.display()))
            .env("LNK_EXE", self.bin.join("lnk"))
            .env("LNK_SERVICES", "off")
            .stdin(Stdio::null())
            .stdout(File::create(&stdout).unwrap())
            .stderr(File::create(&stderr).unwrap());
        if let Some(caller) = caller {
            command.env("LNK_SANDBOX_CALLER_ID", caller);
        }
        let child = ChildGroup::spawn(&mut command).unwrap();
        Begun {
            child,
            stdout,
            stderr,
        }
    }

    /// How `begun` ended, and what it printed.
    fn ended(&self, begun: Begun) -> (std::process::ExitStatus, String, String) {
        let Begun {
            child,
            stdout,
            stderr,
        } = begun;
        link_test_kit::wait::eventually(
            "owner chat command exits",
            Duration::from_secs(10),
            || child.try_status().unwrap().is_some(),
        );
        let status = child.try_status().unwrap().unwrap();
        drop(child);
        (
            status,
            std::fs::read_to_string(stdout).unwrap(),
            std::fs::read_to_string(stderr).unwrap(),
        )
    }
}

/// A harness prints a chat and what it moved as it likes, and a model or a
/// stranger wrote the chat: a person reads its lines and tabs, and nothing
/// in it sets the clipboard, moves the cursor or turns the text around.
#[test]
fn what_a_harness_prints_of_its_chats_is_shown_cleaned() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    let harness = fixture.agent("main", "m1a2i3n4i5d6", "http://127.0.0.1:9/acp");
    std::fs::write(
        harness.join("list.json"),
        json!({"chats": [{"id": ORIGINAL, "title": "original", "made": "2026-12-21T00:00:00Z"}]})
            .to_string(),
    )
    .unwrap();
    std::fs::write(
        harness.join("shown.txt"),
        "## Agent\n\n\tsee\x1b]52;c;bHM=\x07 this\u{9b}2J\n\n## Others\n\n> a\u{202e}b\r\n",
    )
    .unwrap();
    let cleaned = "## Agent\n\n\tsee]52;c;bHM= this2J\n\n## Others\n\n> ab\n";
    let (status, stdout, stderr) = fixture.run(&["chat", "show", "original"]);
    assert!(status.success(), "{stdout}{stderr}");
    assert_eq!(stdout, cleaned);
    // Moved only while it's stopped.
    fixture.locks.clear();
    let (status, stdout, stderr) = fixture.run(&["chat", "export", "--format", "sqlite"]);
    assert!(status.success(), "{stdout}{stderr}");
    assert_eq!(stdout, cleaned);
}

/// Codex's agent, asked for a new chat: a harness that keeps none is told
/// as such, with what to do instead, never as a fault inside Link.
#[test]
fn a_harness_that_keeps_no_chats_refuses_a_new_one() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    fixture.agent("main", "m1a2i3n4i5d6", "http://127.0.0.1:9/acp");
    let program = fixture.bin.join("lnk-chat-fixture");
    let keeps = std::fs::read_to_string(&program).unwrap();
    let none = keeps.replace(
        r#""conversation_history":true"#,
        r#""conversation_history":false"#,
    );
    assert_ne!(keeps, none);
    link_test_kit::write_program(&program, none).unwrap();
    let (status, stdout, stderr) = fixture.run(&["chat", "create"]);
    assert_eq!(status.code(), Some(2), "{stdout}{stderr}");
    for said in ["keeps no chats of its own", "lnk agent harness set link"] {
        assert!(stderr.contains(said), "{said}: {stderr}");
    }
}

/// Fork consumes its harness's typed document, but a person receives a
/// formatted success naming the new chat rather than the harness's JSON.
#[test]
fn a_fork_names_its_new_chat_in_formatted_output() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    let harness = fixture.agent("main", "m1a2i3n4i5d6", "http://127.0.0.1:9/acp");
    std::fs::write(
        harness.join("list.json"),
        json!({"chats": [{"id": ORIGINAL, "title": "original", "made": "2026-12-21T00:00:00Z"}]})
            .to_string(),
    )
    .unwrap();
    std::fs::write(
        harness.join("fork.json"),
        json!({"id": COPIED, "made": "2026-12-21T00:00:00Z", "messages": []}).to_string(),
    )
    .unwrap();
    let (status, stdout, stderr) = fixture.run(&[
        "chat",
        "fork",
        "original",
        "--before",
        "message:m1e2s3s4a5g6",
    ]);
    assert!(status.success(), "{stdout}{stderr}");
    assert!(stdout.contains(COPIED), "{stdout}{stderr}");
    assert!(
        !stdout.contains('{'),
        "a person received raw JSON: {stdout}"
    );
    assert!(stderr.contains("lnk agent chat --chat"), "{stdout}{stderr}");
}

/// An adapter's successful process exit does not make malformed protocol
/// output a valid fork result. The agent refuses the bytes at this seam.
#[test]
fn a_fork_refuses_a_malformed_harness_document() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    let harness = fixture.agent("main", "m1a2i3n4i5d6", "http://127.0.0.1:9/acp");
    std::fs::write(
        harness.join("list.json"),
        json!({"chats": [{"id": ORIGINAL, "title": "original", "made": "2026-12-21T00:00:00Z"}]})
            .to_string(),
    )
    .unwrap();
    std::fs::write(harness.join("fork.json"), b"not a chat document").unwrap();
    let (status, stdout, stderr) = fixture.run(&[
        "chat",
        "fork",
        "original",
        "--before",
        "message:m1e2s3s4a5g6",
    ]);
    assert!(
        !status.success(),
        "malformed fork succeeded: {stdout}{stderr}"
    );
    assert!(!stdout.contains("not a chat document"), "{stdout}{stderr}");
}

/// A team's default conversation is an internal identity, so the first
/// send reaches ACP even though the harness lists no chats yet. Ordinary
/// owner selectors still refuse a missing title or ID before ACP.
#[tokio::test]
async fn a_teams_default_chat_reaches_its_lead_and_selected_member() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    let scout = fake::serve(|_| "from-scout".into(), Vec::new()).await;
    let writer = fake::serve(|_| "from-writer".into(), Vec::new()).await;
    fixture.agent("scout", "s1c2o3u4t5i6", &scout.endpoint);
    fixture.agent("writer", "w1r2i3t4e5r6", &writer.endpoint);
    let team = link_files::layout::Home::TeamSpecs
        .at(&fixture.home.join("Link"))
        .join("research.toml");
    link_files::write_private(
        &team,
        format!(
            "schema = 1\nname = 'research'\nid = '{TEAM}'\nlead = 'scout'\n[member.scout]\nid = 's1c2o3u4t5i6'\n[member.writer]\nid = 'w1r2i3t4e5r6'\n"
        ).as_bytes(),
    )
    .unwrap();
    let (fixture, answered) = tokio::task::spawn_blocking(move || {
        let answered = [
            vec![
                "chat", "send", "--team", "research", "-m", "first", "--json",
            ],
            vec![
                "chat", "send", "--team", "research", "-m", "again", "--json",
            ],
            vec![
                "chat", "send", "--team", "research", "--member", "writer", "-m", "member",
                "--json",
            ],
        ]
        .map(|args| {
            let (status, stdout, stderr) = fixture.run(&args);
            assert!(status.success(), "{stdout}{stderr}");
            serde_json::from_str::<Value>(&stdout).unwrap()
        });
        (fixture, answered)
    })
    .await
    .unwrap();
    let thread = format!("chat:{TEAM}");
    for (answer, text) in answered
        .iter()
        .zip(["from-scout", "from-scout", "from-writer"])
    {
        assert_eq!(answer["chat"], thread);
        assert_eq!(answer["answer"], text);
    }
    {
        let asked = scout.asked.lock().unwrap();
        assert_eq!(
            asked.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(),
            ["first", "again"]
        );
        assert!(asked.iter().all(|p| p.thread == thread));
    }
    {
        let asked = writer.asked.lock().unwrap();
        assert_eq!(asked.len(), 1);
        assert_eq!(
            (asked[0].thread.as_str(), asked[0].text.as_str()),
            (thread.as_str(), "member")
        );
    }
    let (fixture, missing) = tokio::task::spawn_blocking(move || {
        let missing = ["missing-title", "chat:n1o2s3u4c5h6"].map(|selector| {
            fixture.run(&[
                "chat", "send", "--agent", "scout", "--chat", selector, "-m", "refused",
            ])
        });
        (fixture, missing)
    })
    .await
    .unwrap();
    for (status, stdout, stderr) in missing {
        assert!(!status.success(), "{stdout}{stderr}");
        assert!(stderr.contains("has no chat"), "{stdout}{stderr}");
    }
    assert_eq!(scout.asked.lock().unwrap().len(), 2);
    drop(fixture);
}

/// A second `lnk agent chat send` that joins the turn a first one began
/// ends with that turn's answer, once the first is gone and the turn ends.
#[tokio::test]
async fn a_second_send_into_a_running_turn_prints_its_answer() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    let over = std::sync::Arc::new(AtomicBool::new(false));
    let kept = over.clone();
    let thread = format!("chat:{TEAM}");
    let its = thread.clone();
    let harness = std::sync::Arc::new(
        fake::serve_script(
            |asked| match asked.text.as_str() {
                "build" => fake::Turn::once(std::future::pending()),
                _ => fake::Turn::Steered,
            },
            move |_| match kept.load(Ordering::Acquire) {
                false => Vec::new(),
                true => vec![link_connection_contract::Recovered {
                    thread: its.clone(),
                    text: "Built.".into(),
                    id: Some("9".into()),
                    ..Default::default()
                }],
            },
            |_| {},
        )
        .await,
    );
    harness.harness.lock().unwrap().running = vec![thread];
    fixture.agent("scout", "s1c2o3u4t5i6", &harness.endpoint);
    fixture.recovers("scout");
    let team = link_files::layout::Home::TeamSpecs
        .at(&fixture.home.join("Link"))
        .join("research.toml");
    let spec = format!(
        "schema = 1\nname = 'research'\nid = '{TEAM}'\nlead = 'scout'\n[member.scout]\nid = 's1c2o3u4t5i6'\n"
    );
    link_files::write_private(&team, spec.as_bytes()).unwrap();
    let asked = harness.clone();
    let (status, stdout, stderr) = tokio::task::spawn_blocking(move || {
        let waits = Duration::from_secs(10);
        let took = |text: &str| {
            link_test_kit::wait::eventually("the harness has the message", waits, || {
                let asked = asked.asked.lock().unwrap();
                asked.iter().any(|prompted| prompted.text == text)
            });
        };
        let send = |name: &str, text: &str| {
            fixture.start(
                name,
                &["chat", "send", "--team", "research", "-m", text, "--json"],
            )
        };
        let first = send("first", "build");
        took("build");
        let second = send("second", "and test");
        took("and test");
        assert!(second.child.try_status().unwrap().is_none());
        drop(first);
        asked.harness.lock().unwrap().running.clear();
        over.store(true, Ordering::Release);
        fixture.ended(second)
    })
    .await
    .unwrap();
    assert!(status.success(), "{stdout}{stderr}");
    let answer: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(answer["answer"], "Built.", "{stdout}{stderr}");
}

const ASKER: &str = "a1s2k3e4r5a6";
const NOTES: &str = "n1o2t3e4s5a6";

/// The agent `main`, whose tool sends messages to `notes`, which
/// [`asks`] a question: its code.
fn asking(fixture: &mut Fixture, endpoint: &str) -> String {
    fixture.agent("main", ASKER, endpoint);
    asks(fixture, endpoint)
}

/// The agent `notes`, and a question it waits on in its chat [`ORIGINAL`]:
/// its code.
fn asks(fixture: &mut Fixture, endpoint: &str) -> String {
    use link_interactions::{DomainId, approval::Effect, sources};
    let harness = fixture.agent("notes", NOTES, endpoint);
    std::fs::write(
        harness.join("list.json"),
        json!({"chats": [{"id": ORIGINAL, "title": "original", "made": "2026-12-21T00:00:00Z"}]})
            .to_string(),
    )
    .unwrap();
    let approvals = approvals(fixture);
    let questions = link_interactions::questions::Questions::of(&approvals, NOTES).unwrap();
    let minutes = Duration::from_secs(600);
    let question = sources::question(
        sources::requester("webhook", "service:m1a2i3n4s5v6", "notes").unwrap(),
        sources::owner(),
        DomainId::new("external.consent").unwrap(),
        sources::confirmation("add".into(), "Add `milk`?".into(), "add".into(), minutes),
        Effect::ReplyOnly,
        None,
        link_interactions::now(),
    );
    questions.post(question.unwrap()).unwrap()
}

fn approvals(fixture: &Fixture) -> PathBuf {
    link_files::layout::Hidden::Approvals.in_home(&fixture.home)
}

/// What waits to be shown in `agent`'s chats.
fn held(fixture: &Fixture, agent: &str) -> link_agent::chat::Held {
    let agents = link_files::layout::Hidden::Agents.in_home(&fixture.home);
    let file = agents.join(agent).join("connections/link/held.jsonl");
    link_agent::chat::Held::at(&file)
}

/// A harness whose turn goes on until it's stopped, and each that begins.
fn waiting_harness(
    runtime: &tokio::runtime::Runtime,
) -> (fake::Fake, std::sync::mpsc::Receiver<()>) {
    let (begins, begun) = std::sync::mpsc::channel();
    let script = fake::serve_script(
        move |_| {
            begins.send(()).unwrap();
            fake::Turn::Working(Vec::new(), Box::pin(futures_util::stream::pending()))
        },
        |_| Vec::new(),
        |_| {},
    );
    (runtime.block_on(script), begun)
}

/// A message an agent's tool sends another agent: the question that one
/// asks shows whole in the chat its owner has open, with the command that
/// answers it, and the tool, whose agent reads what it prints, isn't told.
/// Told to stop, as when the turn that ran it is, it stops the other's turn.
#[test]
fn a_question_of_a_message_an_agent_sent_shows_in_the_owners_chat() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (harness, begun) = waiting_harness(&runtime);
    let code = asking(&mut fixture, &harness.endpoint);
    let presences = link_interactions::presence::Presences::at(approvals(&fixture));
    let _turn = presences.presence("turn:main", Some(COPIED)).unwrap();
    let _read = presences.presence("chat:main", Some(COPIED)).unwrap();
    let send = [
        "chat", "send", "--agent", "notes", "--chat", ORIGINAL, "Add milk",
    ];
    let sending = fixture.start_as("sent", &send, Some(ASKER));
    begun.recv_timeout(Duration::from_secs(10)).unwrap();
    // As the bridge of `notes` asks it, once the turn does.
    let asked = format!("Add `milk`?\nReply {code} for yes.");
    held(&fixture, "notes").keep(ORIGINAL, &asked).unwrap();
    let shown = link_test_kit::wait::eventually(
        "the question shows where its owner is",
        Duration::from_secs(10),
        || held(&fixture, "main").take(COPIED).unwrap().pop(),
    );
    // An agent wrote it, so its lines stand apart from Link's own.
    assert!(shown.contains("\n  Add `milk`?\n"), "{shown}");
    assert!(
        shown.starts_with("Asked because main sent notes a message:\n"),
        "{shown}"
    );
    let command = format!("\nAnswer with lnk agent question list {code} --agent notes --reply yes");
    assert!(shown.contains(&command), "{shown}");
    assert!(!shown.contains(&format!("Reply {code}")), "{shown}");
    let told = std::fs::read_to_string(&sending.stderr).unwrap();
    assert!(!told.contains(&code), "{told}");
    assert!(harness.stopped.lock().unwrap().is_empty());
    sending.child.interrupt();
    let (status, stdout, stderr) = fixture.ended(sending);
    assert!(!status.success(), "{stdout}{stderr}");
    assert_eq!(harness.stopped.lock().unwrap().len(), 1, "{stderr}");
}

/// Where the question can't be put in its owner's chat, the tool hears that
/// one waits, never what it asks or its code, and it's kept for the owner.
#[test]
fn a_question_that_cant_be_shown_to_its_owner_is_kept_and_untold() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (harness, begun) = waiting_harness(&runtime);
    let code = asking(&mut fixture, &harness.endpoint);
    let agents = link_files::layout::Hidden::Agents.in_home(&fixture.home);
    // Nothing is kept for `main`: a folder has its file's place.
    std::fs::create_dir_all(agents.join("main/connections/link/held.jsonl")).unwrap();
    let send = [
        "chat", "send", "--agent", "notes", "--chat", ORIGINAL, "Add milk",
    ];
    let sending = fixture.start_as("sent", &send, Some(ASKER));
    begun.recv_timeout(Duration::from_secs(10)).unwrap();
    let asked = format!("Add `milk`?\nReply {code} for yes.");
    held(&fixture, "notes").keep(ORIGINAL, &asked).unwrap();
    let told = link_test_kit::wait::eventually(
        "the tool hears that a question waits",
        Duration::from_secs(10),
        || {
            let told = std::fs::read_to_string(&sending.stderr).unwrap();
            (told.contains("A question waits for the owner of notes.") || told.contains(&code))
                .then_some(told)
        },
    );
    assert!(!told.contains(&code) && !told.contains("milk"), "{told}");
    let kept = held(&fixture, "notes").take("link").unwrap().join("\n");
    let command = format!("lnk agent question list {code} --agent notes --reply yes");
    assert!(kept.contains(&command), "{kept}");
}

/// What's kept for an agent's owner is theirs: a tool that sends the agent a
/// message, or opens a chat with it, is told none of it and it waits on.
#[test]
fn an_agents_tool_is_told_nothing_kept_for_the_owner() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let harness = runtime.block_on(fake::serve(|_| "Hello.".into(), Vec::new()));
    let code = asking(&mut fixture, &harness.endpoint);
    let kept = format!("Add `milk`?\nReply {code} for yes.");
    held(&fixture, "notes").keep("link", &kept).unwrap();
    held(&fixture, "notes").keep(ORIGINAL, "Done.").unwrap();
    let send = ["chat", "send", "--agent", "notes", "--chat", ORIGINAL, "hi"];
    let live = ["chat", "start", "--agent", "notes", "--chat", ORIGINAL];
    for args in [
        &send[..],
        &[&send[..], &["--json"]].concat(),
        &[&live[..], &["--message", "hi"]].concat(),
    ] {
        let (status, stdout, stderr) = fixture.ended(fixture.start_as("tool", args, Some(ASKER)));
        assert!(status.success(), "{stdout}{stderr}");
        assert!(stdout.contains("Hello."), "{stdout}{stderr}");
        let told = format!("{stdout}{stderr}");
        assert!(!told.contains(&code) && !told.contains("Done."), "{told}");
    }
    let (status, stdout, stderr) = fixture.run(&send);
    assert!(status.success(), "{stdout}{stderr}");
    assert!(
        stdout.contains(&code) && stdout.contains("Done."),
        "{stdout}"
    );
}

/// A question's code sent by an agent's tool is no answer of the owner's,
/// whichever way it's sent: the question waits on.
#[test]
fn an_agents_tool_answers_no_question_in_a_chat() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (harness, _begun) = waiting_harness(&runtime);
    let code = asking(&mut fixture, &harness.endpoint);
    let questions =
        link_interactions::questions::Questions::of(&approvals(&fixture), NOTES).unwrap();
    // Asked in this chat, so the owner's own code answers it here.
    let open = questions.find(&code).unwrap().unwrap();
    let place = link_interactions::questions::Place::on(ORIGINAL, "link");
    assert!(open.sent_to(vec![place]).unwrap());
    let send = [
        "chat", "send", "--agent", "notes", "--chat", ORIGINAL, &code,
    ];
    let (status, stdout, stderr) = fixture.ended(fixture.start_as("forged", &send, Some(ASKER)));
    assert!(!status.success(), "{stdout}{stderr}");
    assert!(stderr.contains("Only you answer that"), "{stdout}{stderr}");
    assert!(questions.find(&code).unwrap().unwrap().waits().unwrap());
    let (status, stdout, stderr) = fixture.run(&send);
    assert!(status.success(), "{stdout}{stderr}");
    assert!(
        questions
            .find(&code)
            .unwrap()
            .is_none_or(|open| !open.waits().unwrap())
    );
}

/// The same with no tool above it: a script's message to the agent whose
/// turn sent the other one shows that one's question beside its answer.
#[test]
fn a_question_further_down_shows_to_whoever_sent_the_first_message() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (harness, begun) = waiting_harness(&runtime);
    let code = asking(&mut fixture, &harness.endpoint);
    let send = [
        "chat", "send", "--agent", "notes", "--chat", ORIGINAL, "Go on",
    ];
    let sending = fixture.start("sent", &send);
    begun.recv_timeout(Duration::from_secs(10)).unwrap();
    // The question is `main`'s, which a turn of `notes` sent a message.
    let approvals = approvals(&fixture);
    std::fs::rename(approvals.join(NOTES), approvals.join(ASKER)).unwrap();
    let asked = format!("Add `milk`?\nAnswer it with {code}.");
    held(&fixture, "notes").keep(ORIGINAL, &asked).unwrap();
    let command = format!("lnk agent question list {code} --agent main --reply yes");
    link_test_kit::wait::eventually("the question shows", Duration::from_secs(10), || {
        let told = std::fs::read_to_string(&sending.stderr).unwrap();
        told.contains(&command).then_some(())
    });
}

/// `main` here and `notes` on the box `b1`, a home of its own that this
/// computer's `lnk box run` reaches as ssh would: a program apart, whose
/// output alone comes back, and which hears no Ctrl-C.
fn on_a_box(endpoint: &str) -> Option<(Fixture, Fixture, String)> {
    let (mut here, mut there) = (Fixture::new()?, Fixture::new()?);
    let code = asks(&mut there, endpoint);
    here.agent("main", ASKER, endpoint);
    let note = link_agent::moved::Note::new(
        Some(NOTES.into()),
        "notes",
        link_agent::moved::Place::of_box("b1", None),
    );
    let agents = link_files::layout::Hidden::Agents.in_home(&here.home);
    let kept = agents.join(format!("transfers/moved/{NOTES}.toml"));
    link_files::create_private_dir(kept.parent().unwrap()).unwrap();
    link_files::saved::write(&kept, &note).unwrap();
    let core = format!(
        "#!/bin/sh\n[ \"$*\" = 'box run b1 -- --version' ] && exit\n\
         if [ \"$1 $2\" = 'box machine' ]; then\n  cat >/dev/null\n  \
         echo '{{\"version\": 1, \"result\": {{\"Ok\": {{\"kind\": \"not-managed\"}}}}}}'\n  exit\nfi\n\
         [ \"$1 $2 $3 $4 $5\" = 'box run b1 -- agent' ] || exit 1\nshift 5\n\
         export HOME='{home}' XDG_RUNTIME_DIR='{run}' LNK_EXE='{bin}/lnk'\n\
         {{ {{ {{ {apart} '{agent}' \"$@\"; echo $? >\"$HOME/$$\"; }} | cat; }} 2>&1 1>&3 | cat >&2; }} 3>&1\n\
         exit $(cat \"$HOME/$$\")\n",
        home = there.home.display(),
        run = env::runtime(&there.home).display(),
        bin = there.bin.display(),
        apart = link_test_kit::process::APART,
        agent = env!("CARGO_BIN_EXE_lnk-agent"),
    );
    link_test_kit::write_core(&here.bin.join("lnk"), core).unwrap();
    Some((here, there, code))
}

/// A tool's message to an agent on a box: its question shows whole to the
/// owner of the agent that sent it, here, with a command that answers it
/// from here, and stopping the tool's command stops the turn there.
#[test]
fn a_question_of_an_agent_on_a_box_shows_in_the_owners_chat_here() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (harness, begun) = waiting_harness(&runtime);
    let Some((here, there, code)) = on_a_box(&harness.endpoint) else {
        return;
    };
    held(&there, "notes").keep("link", "Done.").unwrap();
    let send = [
        "chat", "send", "--agent", "notes", "--chat", ORIGINAL, "Add milk",
    ];
    let sending = here.start_as("sent", &send, Some(ASKER));
    begun.recv_timeout(Duration::from_secs(10)).unwrap();
    let asked = format!("Add `milk`?\nReply {code} for yes.");
    held(&there, "notes").keep(ORIGINAL, &asked).unwrap();
    let shown = link_test_kit::wait::eventually(
        "the question shows where its owner is",
        Duration::from_secs(10),
        || held(&here, "main").take("link").unwrap().pop(),
    );
    assert!(shown.contains("\n  Add `milk`?\n"), "{shown}");
    let command =
        format!("\nAnswer with lnk agent question list {code} --agent notes@b1 --reply yes");
    assert!(shown.contains(&command), "{shown}");
    let told = ["out", "err"]
        .map(|end| std::fs::read_to_string(here.home.join(format!("sent.{end}"))).unwrap());
    let told = told.concat();
    assert!(
        told.contains("A question waits for the owner of notes."),
        "{told}"
    );
    assert!(!told.contains(&code) && !told.contains("Done."), "{told}");
    let answer = [
        "question", "list", &code, "--agent", "notes@b1", "--reply", "yes",
    ];
    let (status, stdout, stderr) = here.ended(here.start_as("forged", &answer, Some(ASKER)));
    assert!(!status.success(), "{stdout}{stderr}");
    assert!(stderr.contains("Only you answer that"), "{stdout}{stderr}");
    let (status, stdout, stderr) = here.run(&answer);
    assert!(status.success(), "{stdout}{stderr}");
    let questions = link_interactions::questions::Questions::of(&approvals(&there), NOTES).unwrap();
    let left = questions.find(&code).unwrap();
    assert!(left.is_none_or(|open| !open.waits().unwrap()));
    assert!(harness.stopped.lock().unwrap().is_empty());
    sending.child.interrupt();
    let (status, stdout, stderr) = here.ended(sending);
    assert!(!status.success(), "{stdout}{stderr}");
    link_test_kit::wait::eventually("the turn there is stopped", Duration::from_secs(10), || {
        (harness.stopped.lock().unwrap().len() == 1).then_some(())
    });
}

/// A question's code sent by an agent's tool to an agent on a box, or its
/// team there, is no answer of the owner's: the question waits on.
#[test]
fn an_agents_tool_answers_no_question_on_a_box() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (harness, _begun) = waiting_harness(&runtime);
    let Some((here, there, code)) = on_a_box(&harness.endpoint) else {
        return;
    };
    let spec = format!(
        "schema = 1\nname = 'research'\nid = '{TEAM}'\nlead = 'notes'\n[member.notes]\nid = '{NOTES}'\n"
    );
    let team = link_files::layout::Home::TeamSpecs
        .at(&there.home.join("Link"))
        .join("research.toml");
    link_files::write_private(&team, spec.as_bytes()).unwrap();
    let moved = link_agent::box_teams::BoxTeam {
        name: "research".into(),
        box_name: "b1".into(),
        machine: None,
        members: [(NOTES.to_string(), "notes".to_string())].into(),
        file: spec,
        at: 3,
    };
    let away = link_agent::box_teams::Away {
        teams: [(TEAM.to_string(), moved)].into(),
    };
    let places = link_files::layout::Hidden::AgentPlaces.in_home(&here.home);
    link_files::create_private_dir(&places).unwrap();
    link_files::saved::write(&places.join("box-teams.toml"), &away).unwrap();
    let questions = link_interactions::questions::Questions::of(&approvals(&there), NOTES).unwrap();
    let open = questions.find(&code).unwrap().unwrap();
    let chats = [ORIGINAL.to_string(), format!("chat:{TEAM}")];
    let places = chats.map(|chat| link_interactions::questions::Place::on(&chat, "link"));
    assert!(open.sent_to(places.into()).unwrap());
    let to_agent = [
        "chat", "send", "--agent", "notes", "--chat", ORIGINAL, &code,
    ];
    let to_team = ["chat", "send", "--team", "research", &code];
    for send in [&to_agent[..], &to_team] {
        let (status, stdout, stderr) = here.ended(here.start_as("forged", send, Some(ASKER)));
        assert!(!status.success(), "{stdout}{stderr}");
        assert!(stderr.contains("Only you answer that"), "{stdout}{stderr}");
        assert!(questions.find(&code).unwrap().unwrap().waits().unwrap());
    }
    let (status, stdout, stderr) = here.run(&to_team);
    assert!(status.success(), "{stdout}{stderr}");
    let left = questions.find(&code).unwrap();
    assert!(left.is_none_or(|open| !open.waits().unwrap()));
}

/// The owner's `@<team>/<member>` in an agent's chat reaches that member in
/// their words. An agent's tool that sends one is still no owner: the code of
/// a question there answers nothing.
#[test]
fn a_message_to_a_teams_member_keeps_its_words_and_who_sent_it() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let harness = runtime.block_on(fake::serve(|_| "On it.".into(), Vec::new()));
    let code = asking(&mut fixture, &harness.endpoint);
    let agent = env!("CARGO_BIN_EXE_lnk-agent");
    let core = format!("#!/bin/sh\n[ \"$1\" = agent ] || exit 1\nshift\nexec '{agent}' \"$@\"\n");
    link_test_kit::write_core(&fixture.bin.join("lnk"), core).unwrap();
    let team = link_files::layout::Home::TeamSpecs
        .at(&fixture.home.join("Link"))
        .join("research.toml");
    let spec = format!(
        "schema = 1\nname = 'research'\nid = '{TEAM}'\nlead = 'notes'\n[member.notes]\nid = '{NOTES}'\n"
    );
    link_files::write_private(&team, spec.as_bytes()).unwrap();
    let questions =
        link_interactions::questions::Questions::of(&approvals(&fixture), NOTES).unwrap();
    // Asked in the team's chat, so the owner's own code answers it there.
    let open = questions.find(&code).unwrap().unwrap();
    let place = link_interactions::questions::Place::on(&format!("chat:{TEAM}"), "link");
    assert!(open.sent_to(vec![place]).unwrap());
    let to = |text: &str| format!("@research/notes {text}");
    let (draft, answer) = (to("Draft it."), to(&code));
    let send = [
        "chat",
        "send",
        "--agent",
        "notes",
        "--chat",
        ORIGINAL,
        "--message",
    ];
    let (status, stdout, stderr) = fixture.run(&[&send[..], &[&draft]].concat());
    assert!(status.success(), "{stdout}{stderr}");
    let words = harness.asked.lock().unwrap().pop().unwrap().text;
    assert_eq!(words, "Draft it.");
    let forged = [&send[..], &[&answer]].concat();
    let (_, stdout, stderr) = fixture.ended(fixture.start_as("forged", &forged, Some(ASKER)));
    assert!(stdout.contains("Only you answer that"), "{stdout}{stderr}");
    assert!(questions.find(&code).unwrap().unwrap().waits().unwrap());
    let (_, stdout, stderr) = fixture.run(&forged);
    let waits = questions.find(&code).unwrap();
    assert!(
        waits.is_none_or(|open| !open.waits().unwrap()),
        "{stdout}{stderr}"
    );
}
