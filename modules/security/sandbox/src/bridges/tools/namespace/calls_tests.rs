//! What becomes of a namespace's call its caller no longer waits for, over
//! the bridge's own streams and providers written in sh.

use super::*;
use crate::bridges::tools::left::Left;
use crate::bridges::tools::room::{PER_AGENT, Room};
use crate::bridges::tools::{Ask, Tool, save};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};
use tokio::net::UnixStream;

const WITHIN: Duration = Duration::from_secs(20);

/// A provider that answers a call but one told to `hold`, and notes each
/// call it's told is cancelled in `$HERE/cancelled-<its name>`, where one
/// told to be `late` is answered. One told to `close` closes its input and
/// runs on, and one asked for `large` answers with 2 MB.
const PROVIDER: &str = r#"
  id_of() { printf '%s' "$1" | sed -n 's/.*"id":\([0-9]*\)[,}].*/\1/p'; }
  while IFS= read -r line; do
    case "$line" in
      *'"method":"notifications/cancelled"'*)
        printf '%s\n' "$line" >>"$HERE/cancelled-$LNK_SANDBOX_TOOL"
        [ -z "$late" ] || printf '{"jsonrpc":"2.0","id":%s,"result":{"content":[{"type":"text","text":"late"}]}}\n' "$late"
        continue ;;
      *'"method":"link.local/describe"'*)
        printf 'asked\n' >>"$HERE/described-$LNK_SANDBOX_TOOL"
        continue ;;
      *'"holds":"'"$LNK_SANDBOX_TOOL"'"'*) continue ;;
      *'"hold":true'*)
        printf 'held\n' >>"$HERE/held-$LNK_SANDBOX_TOOL"
        case "$line" in *'"late":true'*) late=$(id_of "$line") ;; esac
        continue ;;
    esac
    id=$(id_of "$line")
    [ -n "$id" ] || continue
    case "$line" in
      *'"method":"tools/list"'*)
        result='{"tools":[{"name":"work","inputSchema":{"type":"object","properties":{"hold":{"type":"boolean"},"close":{"type":"boolean"},"late":{"type":"boolean"},"large":{"type":"boolean"},"pad":{"type":"string"},"holds":{"type":"string"}}}}]}' ;;
      *'"large":true'*)
        text=$(head -c 2200000 /dev/zero | tr '\0' x)
        result='{"content":[{"type":"text","text":"'$text'"}]}' ;;
      *'"method":"tools/call"'*) result='{"content":[{"type":"text","text":"done"}]}' ;;
      *) result='{"capabilities":{"experimental":{"link.local/describe":{"calls":["work"]}}}}' ;;
    esac
    printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$result"
    case "$line" in *'"close":true'*)
      exec 0<&-
      : >"$HERE/closed"
      exec sleep 30 ;;
    esac
  done"#;

/// One agent's tools: the providers `one` and `other`, and namespaces of
/// both whose action `work` picks between them by `kind`.
struct Agent {
    root: link_test_kit::TempDir,
    tools: route::Tools,
}

/// A namespace's session: what it's sent, and what it answers.
struct Opened {
    lines: UnixStream,
    answers: tokio::io::Lines<BufReader<DuplexStream>>,
}

impl Agent {
    fn new() -> Self {
        let root = link_test_kit::TempDir::new("namespace-calls");
        let dir = link_files::layout::Hidden::Sandboxes.at(&root);
        for name in ["one", "other"] {
            let tool = Tool {
                accepted: Vec::new(),
                id: "t1t2t3t4t5t6".into(),
                name: name.into(),
                argv: vec!["/bin/sh".into(), "-c".into(), PROVIDER.into()],
                env: [
                    ("PATH".to_string(), "/usr/bin:/bin".to_string().into()),
                    ("HERE".to_string(), root.display().to_string().into()),
                ]
                .into(),
                ask: Ask::None,
                allow: vec![],
                ask_if: vec![],
                ask_if_hint: None,
                shared: false,
            };
            save(&dir, &tool).unwrap();
        }
        let mut tools = route::Tools::new("agent-1", dir, vec![]);
        tools.room = Arc::<Room>::default().part("agent-1");
        Self { root, tools }
    }

    /// A namespace, both its providers open.
    async fn opened(&self) -> Opened {
        let target = |server: &str| json!({"server":server, "tool":"work"});
        let namespace: Namespace = serde_json::from_value(json!({
            "name":"test", "dir":self.tools.dir, "timeout_ms":600_000,
            "actions":{
                "work":{"targets":{"one":target("one"),"other":target("other")}},
                "all":{"broadcast":true,"targets":{"one":target("one"),"other":target("other")}}
            }
        }))
        .unwrap();
        let file = self.root.join("namespace.json");
        std::fs::write(&file, link_files::saved::print_json(&namespace).unwrap()).unwrap();
        let served = load(&self.tools.dir, "one").unwrap();
        let (lines, answers) = inside(&served, &file, &self.tools).unwrap();
        let mut opened = Opened {
            lines,
            answers: BufReader::new(answers).lines(),
        };
        opened
            .says(json!({"jsonrpc":"2.0","id":0,"method":"tools/list"}))
            .await;
        opened.answer().await;
        opened
    }

    /// Has the owner asked before each call at the tool "other", which its
    /// provider describes no further. They can be asked while this is held.
    fn asks_first(&self) -> link_interactions::presence::Presence {
        let dir = &self.tools.dir;
        let mut tool = load(dir, "other").unwrap();
        tool.ask = Ask::All;
        tool.argv[2] = tool.argv[2].replace("link.local/describe", "nothing");
        save(dir, &tool).unwrap();
        let store = crate::bridges::asks::presences(dir).unwrap();
        store.presence("sandbox:agent-1", None).unwrap()
    }

    /// The owner's yes to the question that waits, and the question's code.
    async fn allows(&self) -> String {
        use crate::bridges::asks::{answer, counts, waiting};
        let dir = self.tools.dir.clone();
        let asked = tokio::task::spawn_blocking(move || {
            let asked = link_test_kit::wait::eventually("its question", WITHIN, || {
                waiting(&dir).unwrap().pop()
            });
            assert!(counts(&answer(&dir, &asked.response_code, true).unwrap()));
            asked.response_code
        });
        asked.await.unwrap()
    }

    /// The calls `provider`'s session waits on an answer to.
    async fn waiting(&self, provider: &str) -> usize {
        let providers = self.tools.providers();
        let open = providers.open.read().await;
        let peer = open.get(provider).expect("its provider is open");
        peer.session.pending.lock().unwrap().len()
    }

    async fn waits_on(&self, provider: &str, calls: usize) {
        let what = format!("{provider} has {calls} calls waiting on it");
        let waiting = || async { self.waiting(provider).await == calls };
        link_test_kit::wait::eventually_await(&what, WITHIN, waiting).await;
    }

    async fn appears(&self, name: &str) -> String {
        let file = self.root.join(name);
        let read = || {
            std::fs::read_to_string(&file)
                .ok()
                .filter(|t| t.ends_with('\n'))
        };
        link_test_kit::wait::eventually_async(name, WITHIN, read).await
    }
}

fn call(id: u64, kind: &str, mut arguments: Value) -> Value {
    arguments["kind"] = json!(kind);
    json!({"jsonrpc":"2.0","id":id,"method":"tools/call",
        "params":{"name":"work","arguments":arguments}})
}

impl Opened {
    async fn says(&mut self, message: Value) {
        let line = format!("{message}\n");
        let said = tokio::time::timeout(WITHIN, self.lines.write_all(line.as_bytes()));
        said.await.expect("its line is taken").unwrap();
    }

    async fn calls(&mut self, id: u64, kind: &str, arguments: Value) {
        self.says(call(id, kind, arguments)).await;
    }

    async fn cancels(&mut self, id: u64) {
        self.says(json!({"jsonrpc":"2.0","method":"notifications/cancelled",
            "params":{"requestId":id}}))
            .await;
    }

    async fn answer(&mut self) -> Value {
        let line = tokio::time::timeout(WITHIN, self.answers.next_line());
        let line = line.await.expect("it answers").unwrap();
        serde_json::from_str(&line.expect("it still serves")).unwrap()
    }
}

/// A call a namespace is answering is held in its agent's part of the
/// memory, beside what the route holds of it, until its last provider has it
/// or it's cancelled.
#[tokio::test]
async fn a_namespaces_call_is_counted_until_its_cancelled() {
    let agent = Agent::new();
    let mut namespace = agent.opened().await;
    let free = |bytes: usize| agent.tools.room.take(PER_AGENT - bytes).is_ok();
    let empty = "nothing's held between calls";
    link_test_kit::wait::eventually_async(empty, WITHIN, || free(0)).await;
    let pad = "x".repeat(50_000);
    namespace
        .calls(6, "one", json!({"hold":true, "pad":pad}))
        .await;
    agent.waits_on("one", 1).await;
    let sent = "nothing's held of a call its provider has";
    link_test_kit::wait::eventually_async(sent, WITHIN, || free(0)).await;
    namespace
        .says(json!({"jsonrpc":"2.0","id":7,"method":"tools/call",
            "params":{"name":"all","arguments":{"holds":"one", "pad":pad}}}))
        .await;
    agent.waits_on("one", 2).await;
    assert!(
        !free(pad.len()),
        "a call the next provider hasn't had isn't counted"
    );
    namespace.cancels(7).await;
    link_test_kit::wait::eventually_async("what it held is free", WITHIN, || free(0)).await;
}

/// A cancelled call ends: its provider is told, by the ID it was given, and
/// waited on no more, and the namespace answers its next.
#[tokio::test]
async fn a_cancelled_call_is_forgotten_at_its_provider() {
    let agent = Agent::new();
    let mut namespace = agent.opened().await;
    namespace.calls(7, "one", json!({"hold":true})).await;
    agent.appears("held-one").await;
    namespace.cancels(7).await;
    agent.waits_on("one", 0).await;
    assert!(agent.appears("cancelled-one").await.contains("requestId"));
    let ended = namespace.answer().await;
    assert_eq!(ended["id"], 7, "{ended}");
    assert!(ended["error"]["message"].is_string(), "{ended}");
    namespace.calls(8, "one", json!({})).await;
    let answer = namespace.answer().await;
    assert_eq!(answer["id"], 8, "{answer}");
    assert_eq!(answer["result"]["content"][0]["text"], "done", "{answer}");
}

/// A call cancelled while its provider says what it would do is waited on
/// no more either.
#[tokio::test]
async fn a_call_cancelled_as_its_described_is_forgotten() {
    let agent = Agent::new();
    let mut tool = load(&agent.tools.dir, "one").unwrap();
    tool.ask = Ask::All;
    save(&agent.tools.dir, &tool).unwrap();
    let mut namespace = agent.opened().await;
    namespace.calls(7, "one", json!({})).await;
    agent.appears("described-one").await;
    agent.waits_on("one", 1).await;
    namespace.cancels(7).await;
    let ended = namespace.answer().await;
    assert_eq!(ended["id"], 7, "{ended}");
    agent.waits_on("one", 0).await;
}

/// A call its owner allowed is seen to its end though it's cancelled: its
/// provider is told, and what came of it is still kept.
#[tokio::test]
async fn an_allowed_call_that_is_cancelled_is_seen_to_its_end() {
    use link_interactions::questions::{Outcome, Questions};
    let agent = Agent::new();
    let _here = agent.asks_first();
    let mut namespace = agent.opened().await;
    let late = json!({"hold":true, "late":true});
    namespace.calls(7, "other", late).await;
    let code = agent.allows().await;
    agent.appears("held-other").await;
    let approvals = crate::bridges::asks::approvals(&agent.tools.dir).unwrap();
    let everyones = Questions::everyones(&approvals).unwrap();
    let settled = || everyones.iter().find_map(|its| its.settled(&code).unwrap());
    assert!(settled().is_none());
    namespace.cancels(7).await;
    let answer = namespace.answer().await;
    assert_eq!(answer["id"], 7, "{answer}");
    assert_eq!(answer["result"]["content"][0]["text"], "late", "{answer}");
    assert_eq!(settled().unwrap().outcome, Outcome::Ran);
}

/// Such a call whose caller leaves, having cancelled it or not, is followed
/// among its agent's others, and no longer than those.
#[tokio::test]
async fn an_allowed_call_is_followed_only_so_long_once_its_caller_leaves() {
    for cancelled in [false, true] {
        let mut agent = Agent::new();
        agent.tools.left = Arc::new(Left::of(8, Duration::from_millis(200)));
        let _here = agent.asks_first();
        let mut leaves = agent.opened().await;
        let _stays = agent.opened().await;
        leaves.calls(7, "other", json!({"hold":true})).await;
        agent.allows().await;
        agent.appears("held-other").await;
        if cancelled {
            leaves.cancels(7).await;
            agent.appears("cancelled-other").await;
        }
        assert_eq!(agent.waiting("other").await, 1);
        drop(leaves);
        agent.waits_on("other", 0).await;
    }
}

/// A session given up gives back its calls at a provider it shares, so the
/// agent's other namespace has its places there.
#[tokio::test]
async fn a_session_given_up_frees_its_places_at_a_shared_provider() {
    let agent = Agent::new();
    let mut left = agent.opened().await;
    let mut stays = agent.opened().await;
    for id in [7, 8, 9] {
        left.calls(id, "one", json!({"hold":true})).await;
    }
    agent.waits_on("one", 3).await;
    drop(left);
    agent.waits_on("one", 0).await;
    agent.appears("cancelled-one").await;
    stays.calls(7, "one", json!({})).await;
    let answer = stays.answer().await;
    assert_eq!(answer["result"]["content"][0]["text"], "done", "{answer}");
}

/// Only the provider a call reached is told it's cancelled.
#[tokio::test]
async fn a_cancel_is_told_only_where_the_call_went() {
    let agent = Agent::new();
    let mut namespace = agent.opened().await;
    namespace.calls(7, "one", json!({"hold":true})).await;
    agent.appears("held-one").await;
    namespace.cancels(7).await;
    agent.appears("cancelled-one").await;
    // What `other` was told before this call, it has read once it answers.
    namespace.calls(8, "other", json!({})).await;
    while namespace.answer().await["id"] != 8 {}
    assert!(!agent.root.join("cancelled-other").exists());
}

/// A provider that's gone doesn't end a session whose call to another is
/// cancelled.
#[tokio::test]
async fn a_cancel_with_another_provider_gone_ends_no_session() {
    let agent = Agent::new();
    let mut namespace = agent.opened().await;
    namespace.calls(7, "one", json!({"hold":true})).await;
    agent.appears("held-one").await;
    namespace.calls(8, "other", json!({"close":true})).await;
    assert_eq!(namespace.answer().await["id"], 8);
    let closed = agent.root.join("closed");
    link_test_kit::wait::eventually_async("its input closed", WITHIN, || closed.exists()).await;
    namespace.cancels(7).await;
    agent.appears("cancelled-one").await;
    namespace.calls(9, "one", json!({})).await;
    while namespace.answer().await["id"] != 9 {}
}

/// Namespaces that reach one provider that never starts wait for it once,
/// together.
#[tokio::test]
async fn a_provider_that_never_starts_is_waited_for_once() {
    let agent = Agent::new();
    let mut dead = load(&agent.tools.dir, "one").unwrap();
    dead.name = "dead".into();
    dead.argv[2] = r#"echo started >>"$HERE/dead"; exec sleep 60"#.into();
    save(&agent.tools.dir, &dead).unwrap();
    let providers = agent.tools.providers();
    let serving = || {
        let namespace = serde_json::from_value(json!({
            "name":"test", "dir":agent.tools.dir, "timeout_ms":1000,
            "actions":{"work":{"targets":{"one":{"server":"dead","tool":"work"}}}}
        }));
        Server::within(namespace.unwrap(), &agent.tools, providers.clone())
    };
    let servers = [serving(), serving(), serving()];
    let opened = servers.iter().map(|server| server.peers(server.reached()));
    let opened = tokio::time::timeout(WITHIN, futures_util::future::join_all(opened));
    for (_, unavailable) in opened.await.expect("each is told in time") {
        assert!(
            unavailable["dead"].contains("didn't answer"),
            "{unavailable:?}"
        );
    }
    let started = || std::fs::read_to_string(agent.root.join("dead")).unwrap();
    assert_eq!(started(), "started\n");
    // Asked again a while later, it's tried again.
    let opening = providers.opening("dead");
    opening.lock().await.as_mut().unwrap().at -= crate::constants::TOOL_UNSTARTED;
    let again = servers[0].peers(servers[0].reached());
    tokio::time::timeout(WITHIN, again).await.expect("in time");
    assert_eq!(started(), "started\nstarted\n");
}

/// Answers too large together fail their call, which says its tools ran,
/// and the session goes on.
#[tokio::test]
async fn an_answer_too_large_together_says_its_tools_ran() {
    let agent = Agent::new();
    let mut namespace = agent.opened().await;
    namespace
        .says(json!({"jsonrpc":"2.0","id":7,"method":"tools/call",
            "params":{"name":"all","arguments":{"large":true}}}))
        .await;
    let answer = namespace.answer().await;
    let why = answer["error"]["message"].as_str().expect("too large");
    assert!(why.contains("what they did stands"), "{why}");
    namespace.calls(8, "one", json!({})).await;
    assert_eq!(namespace.answer().await["id"], 8);
}

/// What the first of a broadcast's providers answered is counted while the
/// next one works.
#[tokio::test]
async fn a_broadcasts_first_answer_is_counted_while_the_next_works() {
    let agent = Agent::new();
    let mut namespace = agent.opened().await;
    let free = |bytes: usize| agent.tools.room.take(PER_AGENT - bytes).is_ok();
    namespace
        .says(json!({"jsonrpc":"2.0","id":7,"method":"tools/call",
            "params":{"name":"all","arguments":{"large":true,"holds":"other"}}}))
        .await;
    agent.waits_on("other", 1).await;
    assert!(!free(2_000_000), "its first answer isn't counted");
}

/// A provider with all the calls it may have waiting refuses the next, and
/// keeps those it has.
#[tokio::test]
async fn a_full_provider_refuses_one_call_and_goes_on() {
    let agent = Agent::new();
    let mut namespace = agent.opened().await;
    for id in 0..64 {
        namespace.calls(100 + id, "one", json!({"hold":true})).await;
    }
    agent.waits_on("one", 64).await;
    namespace.calls(7, "one", json!({})).await;
    let answer = namespace.answer().await;
    assert_eq!(answer["id"], 7, "{answer}");
    assert!(
        answer.to_string().contains("calls waiting on it"),
        "{answer}"
    );
    assert_eq!(agent.waiting("one").await, 64);
}
