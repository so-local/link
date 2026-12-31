//! Answers a turn writes after the one it told, while it keeps its
//! conversation's compaction: each is heard once, by whoever waits for it
//! or by the chat, in every `[turns] busy`. What was heard is compared
//! with what the conversation holds.

use super::quiet::held_scheduler;
use super::*;
use link_agent_spec::Busy;
use link_harness::turn::{Asked, Telling};
use link_test_kit::wait;
use std::time::Duration;

/// A message sent, and what its sender is told.
type Sent = tokio::task::JoinHandle<anyhow::Result<Asked>>;

const MODES: [&str; 3] = ["steer", "queue", "interrupt"];

/// A conversation whose first message's answer is told, its turn still
/// keeping its compaction.
struct Later {
    root: TempDir,
    agent: Agent,
    thread: Thread,
    harness: Arc<Harness>,
    model: common::Model,
    /// How many of its scheduler's calls are answered.
    open: tokio::sync::watch::Sender<usize>,
    calls: Arc<Mutex<Vec<Value>>>,
    turn: Sent,
    /// The texts its senders were told.
    heard: Vec<String>,
}

fn deadline() -> Duration {
    wait::scaled(Duration::from_secs(10))
}

async fn later(busy: &str) -> Later {
    let (open, held) = tokio::sync::watch::channel(0);
    let (scheduler, calls) = held_scheduler(held).await;
    let own = format!(
        "[turns]\nbusy = \"{busy}\"\n[window]\nsave_notes = false\n[connections]\ncompact_after = \"55m\"\n"
    );
    let env = vec![("LNK_TOOL_CRON".into(), scheduler)];
    let world = world_paused("later", &own, env, 100_000, common::Hold::Until).await;
    let harness = Arc::new(world.harness);
    let thread = Thread::new("telegram:42").unwrap();
    world.asked.stand_in.let_go_up_to(1);
    let (tell, told) = tokio::sync::oneshot::channel();
    let turn = tokio::spawn({
        let (harness, agent, thread) = (harness.clone(), world.agent.clone(), thread.clone());
        async move {
            let (pieces, _open) = tokio::sync::mpsc::channel(64);
            let hello = event::Event::user("Hello.");
            harness
                .ask_told(
                    &agent,
                    &thread,
                    hello,
                    pieces,
                    None,
                    Some(Telling::new(tell, Default::default())),
                    None,
                )
                .await
        }
    });
    let told = tokio::time::timeout(deadline(), told).await.unwrap();
    let later = Later {
        root: world.root,
        agent: world.agent,
        thread,
        harness,
        model: world.asked,
        open,
        calls,
        turn,
        heard: vec![told.unwrap().text],
    };
    later.keeping(1).await;
    later
}

impl Later {
    /// Its turn is keeping its compaction for the `n`th time.
    async fn keeping(&self, n: usize) {
        wait::eventually_async("the scheduler asked", deadline(), || {
            self.calls.lock().unwrap().len() >= n
        })
        .await;
    }

    async fn asking(&self, n: usize) {
        wait::eventually_async("the model asked", deadline(), || {
            self.model.asked().len() >= n
        })
        .await;
    }

    /// The owner's `text`, sent to be read by the turn that runs.
    async fn steer(&self, text: &str) -> Sent {
        self.send(text, None, Some(Busy::Steer)).await
    }

    /// `text` sent, by `from` where it's not the owner, its sender told it
    /// waits before this returns.
    async fn send(&self, text: &str, from: Option<&str>, busy: Option<Busy>) -> Sent {
        let (harness, agent, thread) = (
            self.harness.clone(),
            self.agent.clone(),
            self.thread.clone(),
        );
        let message = event::Event {
            from: from.map(Into::into),
            ..event::Event::user(text)
        };
        let (begun, begins) = tokio::sync::oneshot::channel();
        let sent = tokio::spawn(async move {
            let (pieces, _open) = tokio::sync::mpsc::channel(64);
            harness
                .ask_told(&agent, &thread, message, pieces, Some(begun), None, busy)
                .await
        });
        tokio::time::timeout(deadline(), begins)
            .await
            .unwrap()
            .unwrap();
        sent
    }

    /// What the sender of `sent` was told, among what's heard.
    async fn hears(&mut self, sent: Sent) {
        let told = tokio::time::timeout(deadline(), sent).await.unwrap();
        if let Asked::Answered(answer) = told.unwrap().unwrap() {
            self.heard.push(answer.text.clone());
        }
    }

    fn let_go(&self) {
        self.model.stand_in.let_go();
        self.open.send_replace(usize::MAX);
    }

    async fn ended(&mut self) -> anyhow::Result<Asked> {
        tokio::time::timeout(deadline(), &mut self.turn)
            .await
            .unwrap()
            .unwrap()
    }

    /// What its bridge finds kept for the chat.
    async fn kept(&self) -> Vec<String> {
        let kept = self.harness.recovered(&self.agent).await;
        assert!(kept.iter().all(|(thread, _)| thread == "telegram:42"));
        kept.into_iter().map(|(_, text)| text).collect()
    }

    /// Each whole answer of the conversation was heard once, by a sender
    /// or as one of `kept`, and none of its messages is left.
    fn each_heard_once(&self, case: &str, kept: &[String]) {
        let log = common::events(&self.root.join("files/chats/telegram-42"));
        let answers = log.iter().filter(|e| {
            e["role"] == "assistant" && e.get("calls").is_none() && e["interrupted"] != true
        });
        let mut held: Vec<String> = answers
            .clone()
            .map(|e| e["text"].as_str().unwrap().into())
            .collect();
        let mut heard: Vec<String> = self.heard.iter().chain(kept).cloned().collect();
        held.sort();
        heard.sort();
        assert_eq!(heard, held, "{case}: kept {kept:?}");
        let read = answers.filter_map(|e| e["seen"].as_u64()).max().unwrap();
        let left = log
            .iter()
            .filter(|e| e["role"] == "user" && e["seq"].as_u64().unwrap() > read);
        assert_eq!(left.count(), 0, "{case}: a message is left");
    }
}

/// One steer after the answer was told, then two in a row: each is told its
/// own answer, in order, and the chat none beside it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn each_steer_after_the_told_answer_is_told_its_own() {
    for busy in MODES {
        for steers in [1, 2] {
            let mut w = later(busy).await;
            w.model.stand_in.let_go();
            let mut sent = Vec::new();
            for n in 1..=steers {
                sent.push(w.steer(&format!("Steer {n}")).await);
                w.open.send_replace(n);
                w.keeping(n + 1).await;
            }
            w.let_go();
            for sent in sent {
                w.hears(sent).await;
            }
            w.ended().await.unwrap();
            let answers: Vec<String> = (1..=steers + 1).map(|n| format!("Answer {n}")).collect();
            assert_eq!(w.heard, answers, "{busy}, {steers} steers");
            let kept = w.kept().await;
            w.each_heard_once(busy, &kept);
        }
    }
}

/// Someone's message waits beside a steer, or comes while that steer's
/// answer is written: its sender and the owner hear each answer once.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_message_beside_a_steer_is_heard_by_its_sender_once() {
    for busy in MODES {
        for during in [false, true] {
            let case = format!("{busy}, during the answer: {during}");
            let mut w = later(busy).await;
            let (steer, sent) = match during {
                false => {
                    let sent = w.send("Mine.", Some("member:telegram:7"), None).await;
                    (w.steer("And this").await, sent)
                }
                true => {
                    let steer = w.steer("And this").await;
                    w.open.send_replace(1);
                    w.asking(2).await;
                    let sent = w.send("Mine.", Some("member:telegram:7"), Some(Busy::Queue));
                    (steer, sent.await)
                }
            };
            w.let_go();
            w.hears(sent).await;
            w.hears(steer).await;
            w.ended().await.unwrap();
            let kept = w.kept().await;
            w.each_heard_once(&case, &kept);
        }
    }
}

/// The owner's plain message waits for its own turn: its sender hears the
/// answer, and the chat isn't told it again, nor that it failed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_waiting_owners_answer_or_failure_is_told_once() {
    for busy in MODES {
        let mut w = later(busy).await;
        let sent = w.send("And this.", None, None).await;
        w.let_go();
        w.hears(sent).await;
        w.ended().await.unwrap();
        let kept = w.kept().await;
        w.each_heard_once(busy, &kept);

        let mut w = later(busy).await;
        let sent = w.send("Refuse with 400 no.", None, None).await;
        w.let_go();
        let told = tokio::time::timeout(deadline(), sent).await.unwrap();
        assert!(told.unwrap().is_err(), "{busy}: its sender is told");
        w.ended().await.unwrap();
        assert_eq!(w.kept().await, [""; 0], "{busy}: told twice");
    }
}

/// A firing nobody hears, sent as `w`'s turn has ended.
async fn fire(w: &Later, text: &str) -> anyhow::Result<Asked> {
    let firing = event::Event {
        from: Some("schedule:daily".into()),
        ..event::Event::user(text)
    };
    let (pieces, _) = tokio::sync::mpsc::channel(1);
    w.harness
        .ask(&w.agent, &w.thread, firing, pieces, None)
        .await
}

/// An answer kept for the chat stays beside the next one nobody hears.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_firings_answer_replaces_no_other() {
    let mut w = later("steer").await;
    w.let_go();
    w.ended().await.unwrap();
    fire(&w, "Say good morning.").await.unwrap();
    fire(&w, "Say good night.").await.unwrap();
    assert_eq!(w.kept().await, ["Answer 2", "Answer 3"]);
}

/// A turn stopped as it keeps its compaction after an answer nobody hears:
/// that answer was kept for the chat as it was written.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_after_a_later_answer_leaves_it_for_the_chat() {
    let mut w = later("steer").await;
    w.model.stand_in.let_go();
    w.open.send_replace(1);
    w.ended().await.unwrap();
    {
        let fired = fire(&w, "Say good morning.");
        tokio::select! {
            ended = fired => panic!("{ended:?}"),
            () = w.keeping(2) => {}
        }
    }
    assert_eq!(w.kept().await, ["Answer 2"]);
}
