//! A call that asks, through the route: its question is in its agent's own
//! files, where the agent's bridge notes the chats it asked and tells each
//! what came of it.

use super::*;
use crate::bridges::tools::remove;
use link_interactions::questions::{How, Open, Outcome, Place, Questions, Settled, Shown};
use link_test_kit::wait::eventually;

const AGENT: &str = "aaaaaaaaaaa1";
const CHAT: &str = "telegram:42";
/// Says when it's called in `$HERE/calls`.
const RECORDS: &str = r#"while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([^,}]*\).*/\1/p')
  case "$line" in *tools/call*) printf 'called\n' >> "$HERE/calls"
    while [ -e "$HERE/hold" ]; do sleep 0.02; done ;; esac
  result='{}'
  [ -e "$HERE/fails" ] && result='{"isError":true,"content":[{"type":"text","text":"MARKER"}]}'
  [ -n "$id" ] && printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$result"
done"#;

type Serving = tokio::task::JoinHandle<anyhow::Result<()>>;

/// A session of a tool whose every call asks, for an agent whose bridge is
/// there to ask its owner.
struct World {
    name: &'static str,
    tools: &'static Tools,
    questions: Questions,
    session: String,
    _bridge: link_interactions::presence::Presence,
    _dir: link_test_kit::TempDir,
}

impl World {
    async fn new(name: &'static str) -> Self {
        let (_, dir) = tool_running(name, RECORDS);
        let sandboxes = link_files::layout::Hidden::Sandboxes.at(&dir);
        let mut tool = load(&sandboxes, name).unwrap();
        tool.ask = Ask::All;
        save(&sandboxes, &tool).unwrap();
        let mut tools = given_now(sandboxes, vec![name.into()]);
        tools.asking = Some(link_sandbox_client::routes::Asking {
            agent: "main".into(),
            id: AGENT.into(),
            wait_secs: 60,
            unbound: false,
            vouches: false,
        });
        let store = crate::bridges::asks::presences(&tools.dir).unwrap();
        let bridge = store.presence("agent:main", None).unwrap();
        let questions = Questions::of(store.approvals(), AGENT).unwrap();
        let tools: &'static Tools = Box::leak(Box::new(tools));
        let (client, serving) = post(tools, name, None, &initialize());
        let answer = answered(client).await;
        serving.await.unwrap().unwrap();
        let session = answer
            .lines()
            .find_map(|line| line.strip_prefix("Mcp-Session-Id: "))
            .expect("a session")
            .trim()
            .to_string();
        Self {
            name,
            tools,
            questions,
            session,
            _bridge: bridge,
            _dir: dir,
        }
    }

    /// Makes a call, and gives its question once the agent's bridge has
    /// asked it in a chat.
    async fn asked(&self) -> (tokio::io::DuplexStream, Serving, Open) {
        let approvals = crate::bridges::asks::approvals(&self.tools.dir).unwrap();
        let stops = link_interactions::stops::Stops::of(&approvals, AGENT).unwrap();
        let call = json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {
            "name": "send", "arguments": {}, "_meta": {"link.local/thread": CHAT,
                "link.local/number": stops.make().unwrap().number}}});
        let (client, serving) = post(self.tools, self.name, Some(&self.session), &call);
        let questions = self.questions.clone();
        let look = move || {
            eventually("the question", Duration::from_secs(20), || {
                questions.list().unwrap().pop()
            })
        };
        let open = tokio::task::spawn_blocking(look).await.unwrap();
        assert_eq!(open.asked.chat(), Some(CHAT));
        assert!(open.sent_to(vec![Place::on(CHAT, "telegram")]).unwrap());
        (client, serving, open)
    }

    /// What the agent's bridge finds to tell the chat it asked in.
    fn told(&self) -> Settled {
        let mut owed = self.questions.owed().unwrap();
        assert_eq!(owed.len(), 1);
        let owed = owed.pop().unwrap();
        assert_eq!(owed.places[0].route, CHAT);
        owed.settled
    }

    fn calls(&self) -> usize {
        match std::fs::read_to_string(self.tools.dir.join("calls")) {
            Ok(calls) => calls.lines().count(),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => 0,
            Err(err) => panic!("reading what was called: {err}"),
        }
    }
}

/// The owner's yes to `open`, from the chat it was asked in.
fn yes(open: &Open) {
    use link_interactions::*;
    let by = Ingress {
        actor: sources::owner(),
        route: CHAT.into(),
        surface: "telegram".into(),
        input_kind: InputKind::Typed,
    };
    let question = open.asked.question();
    let value = reply::parse(question, "yes", false, false, false).unwrap();
    let event = TransportEventId::new("one").unwrap();
    open.answer(by, value, event, Shown::InChat).unwrap();
}

async fn answered(mut client: tokio::io::DuplexStream) -> String {
    let mut answer = String::new();
    client.read_to_string(&mut answer).await.unwrap();
    answer
}

#[tokio::test]
async fn an_approved_call_is_made_once_and_its_chat_hears_so() {
    let world = World::new("asks-yes").await;
    let (client, serving, open) = world.asked().await;
    assert_eq!(world.calls(), 0, "nothing runs before the yes");
    yes(&open);
    assert!(answered(client).await.contains("200 OK"));
    serving.await.unwrap().unwrap();
    assert_eq!(world.calls(), 1);
    assert_eq!(world.told().outcome, Outcome::Ran);
}

/// An approved call whose caller leaves once it's made is followed to its
/// answer, and its chat hears that it ran.
#[tokio::test]
async fn a_call_whose_caller_leaves_once_its_made_is_followed() {
    let world = World::new("asks-followed").await;
    std::fs::write(world.tools.dir.join("hold"), "").unwrap();
    let (client, serving, open) = world.asked().await;
    yes(&open);
    let made = world.tools.dir.clone();
    tokio::task::spawn_blocking(move || {
        eventually("the call is made", Duration::from_secs(10), || {
            made.join("calls").exists().then_some(())
        })
    })
    .await
    .unwrap();
    drop(client);
    assert!(serving.await.unwrap().is_err());
    std::fs::remove_file(world.tools.dir.join("hold")).unwrap();
    let questions = world.questions.clone();
    tokio::task::spawn_blocking(move || {
        eventually("it's settled", Duration::from_secs(10), || {
            (!questions.owed().unwrap().is_empty()).then_some(())
        })
    })
    .await
    .unwrap();
    assert_eq!(world.told().outcome, Outcome::Ran);
    assert_eq!(world.calls(), 1);
}

/// What a tool says of its failure can hold what it read: its caller has
/// it, and what's kept and sent to chats doesn't.
#[tokio::test]
async fn a_failed_calls_words_are_its_callers_alone() {
    let world = World::new("asks-fails").await;
    std::fs::write(world.tools.dir.join("fails"), "").unwrap();
    let (client, serving, open) = world.asked().await;
    yes(&open);
    assert!(answered(client).await.contains("MARKER"));
    serving.await.unwrap().unwrap();
    let told = world.told();
    let Outcome::Failed { why } = told.outcome else {
        panic!("it failed, not {:?}", told.outcome);
    };
    assert!(!why.contains("MARKER"), "{why}");
}

/// The tool was changed while its owner was asked, or removed and another
/// added under its name, though the same but for its ID, so their yes was
/// to something else: nothing runs, and the chat they answered from hears
/// why.
#[tokio::test]
async fn a_yes_whose_tool_changed_makes_no_call_and_its_chat_hears_why() {
    for (name, replaced) in [("asks-changed", false), ("asks-replaced", true)] {
        let world = World::new(name).await;
        let (client, serving, open) = world.asked().await;
        let mut tool = load(&world.tools.dir, world.name).unwrap();
        if replaced {
            assert!(remove(&world.tools.dir, world.name).unwrap());
            tool.id = "a1b2c3d4e5f6".into();
        } else {
            tool.argv.push("changed".into());
        }
        save(&world.tools.dir, &tool).unwrap();
        yes(&open);
        assert!(serving.await.unwrap().is_err());
        drop(client);
        assert_eq!(world.calls(), 0);
        let told = world.told();
        assert_eq!(told.ending.confirmed(), Some(true));
        let Outcome::NeverMade { why } = told.outcome else {
            panic!("it was never made, not {:?}", told.outcome);
        };
        assert!(why.contains("changed"), "{why}");
    }
}

/// Whoever called left before the answer: the question ends, and a yes
/// that comes later makes no call.
#[tokio::test]
async fn a_client_that_leaves_ends_its_question() {
    let world = World::new("asks-left").await;
    let (client, serving, _open) = world.asked().await;
    drop(client);
    assert!(serving.await.unwrap().is_err());
    // The call kept its place until its question was settled.
    assert!(world.questions.list().unwrap().is_empty());
    let told = world.told();
    assert_eq!(told.ending.how, How::CallerLeft);
    assert!(matches!(told.outcome, Outcome::NeverMade { .. }));
    assert_eq!(world.calls(), 0);
}

/// Its caller cancels a call that waits for an answer, and stays: the call
/// is answered at once, its question ends, and a yes that comes later makes
/// no call.
#[tokio::test]
async fn a_call_cancelled_while_it_asks_ends_its_question() {
    let world = World::new("asks-cancelled").await;
    let (client, serving, open) = world.asked().await;
    let cancel = |id: i64| {
        let cancelled = json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
            "params": {"requestId": id}});
        let (client, serving) = post(world.tools, world.name, Some(&world.session), &cancelled);
        async move {
            assert!(answered(client).await.contains("202 Accepted"));
            serving.await.unwrap().unwrap();
        }
    };
    // Another's cancel leaves it be.
    cancel(8).await;
    assert!(open.waits().unwrap());
    cancel(7).await;
    let answer = tokio::time::timeout(Duration::from_secs(10), answered(client));
    let answer = answer.await.expect("answered once cancelled");
    assert!(answer.contains("its caller cancelled it"), "{answer}");
    assert!(serving.await.unwrap().is_err());
    let told = world.told();
    assert_eq!(told.ending.how, How::CallerLeft);
    assert!(matches!(told.outcome, Outcome::NeverMade { .. }));
    assert_eq!(world.calls(), 0);
}
