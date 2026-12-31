use std::sync::Mutex;

use futures_util::future::BoxFuture;
use link_interactions::questions::{Asked, Waiting};
use link_interactions::stops::{Holds, Work};
use link_interactions::{DomainId, approval::Effect, now, sources};
use link_test_kit::TempDir;
use serde_json::{Value, json};

use super::super::queue::tests::Said;
use super::*;
use crate::acp::fake::{self, Fake, Prompted, Seen, Turn};
use crate::acp::{Heard, NotStarted, Stopping};

mod idle;

const CHAT: &str = "telegram:42";
const AGENT: &str = "a1b2c3d4e5f6";

/// An agent's bridge, its harness faked, and its stops in a folder of the
/// test's own.
struct Here {
    _dir: TempDir,
    place: Place,
    bridge: Bridge,
    fake: Fake,
}

impl Here {
    async fn new(name: &str) -> Self {
        Self::seen(name, |_, _| {}).await
    }

    /// One whose harness's calls `see` is told of, with where it keeps its
    /// stops.
    async fn seen(name: &str, see: impl Fn(&Place, Seen<'_>) + Send + Sync + 'static) -> Self {
        let dir = TempDir::new(name);
        let place = Place {
            approvals: dir.join("approvals"),
            agent: AGENT.into(),
        };
        let kept = place.clone();
        // As the harnesses do, it starts nothing that's held.
        let fake = fake::serve_script(
            |asked: &Prompted| {
                let news = asked.said.stops.clone().unwrap_or_default();
                match news.holds(owners(asked.said.number)) {
                    // One word has it kept, as Link Harness keeps what waits.
                    Some(why) if asked.text == "keep it" => Turn::NotStarted(NotStarted::Kept(why)),
                    Some(why) => Turn::NotStarted(NotStarted::Held(why)),
                    // One word has it taken by no harness.
                    None if asked.text.contains("lose it") => Turn::Lost,
                    // One has it refuse to take it.
                    None if asked.text.contains("refuse it") => Turn::Declined("Not now.".into()),
                    // And one has it never say it took it.
                    None if asked.text.contains("hold it") => Turn::Held,
                    None => {
                        let answer = format!("Did {}.", asked.text);
                        Turn::once(std::future::ready(answer))
                    }
                }
            },
            |_| Vec::new(),
            move |seen| see(&kept, seen),
        )
        .await;
        let bridge = Bridge {
            agent: "work".into(),
            identity: crate::bridge::Identity {
                agent: AGENT.into(),
                ..Default::default()
            },
            endpoint: fake.endpoint.clone(),
            approvals: Some(place.approvals.clone()),
            ..Default::default()
        };
        Self {
            _dir: dir,
            place,
            bridge,
            fake,
        }
    }

    /// What the owner is told of `text`, sent in their chat.
    async fn told(&self, text: &str) -> String {
        self.told_with(text, &Scheduler::default()).await
    }

    async fn told_with(&self, text: &str, jobs: &Scheduler) -> String {
        let received = at(&self.bridge, CHAT, Some(text), Taken::Now);
        match come_with(&self.bridge, CHAT, &received, jobs).await {
            Some(Came::Said(said)) => said,
            Some(Came::Ask(ask)) => panic!("{text} asked {:?}", ask.text),
            Some(Came::GoesOn(_, threads)) => panic!("{text} goes on in {threads:?}"),
            None => panic!("{text} is no command"),
        }
    }

    async fn asks(&self, text: &str) -> String {
        let (progress, _) = tokio::sync::watch::channel(Default::default());
        crate::ask(&self.bridge, CHAT, text, &progress)
            .await
            .unwrap()
    }

    fn news(&self) -> News {
        self.place.news(CHAT).unwrap()
    }

    fn is(&self, change: impl FnOnce(&mut fake::Harness)) {
        change(&mut self.fake.harness.lock().unwrap());
    }

    fn told_harness(&self) -> Vec<Stopping> {
        self.fake.stopped.lock().unwrap().clone()
    }

    fn prompts(&self) -> Vec<Prompted> {
        self.fake.asked.lock().unwrap().clone()
    }

    /// A question asked in the chat, which waits.
    fn question(&self) -> Waiting {
        let requester = sources::requester("agent", "service:m1a2i3n4s5v6", "work").unwrap();
        let wait = std::time::Duration::from_secs(600);
        let question = sources::question(
            requester,
            sources::owner(),
            DomainId::new("question").unwrap(),
            sources::confirmation("send".into(), "Send it?".into(), "Send".into(), wait),
            Effect::ReplyOnly,
            None,
            now(),
        );
        let asked = Asked::to_reply(question.unwrap(), Some(CHAT.into())).unwrap();
        let questions = Questions::of(&self.place.approvals, AGENT).unwrap();
        questions.ask(asked).unwrap()
    }
}

/// How many questions still take an answer.
fn open(place: &Place) -> usize {
    let Some(questions) = place.questions().unwrap() else {
        return 0;
    };
    let open = questions.list().unwrap().into_iter();
    open.filter(|one| one.ending().unwrap().is_none()).count()
}

/// The scheduler, which lists `jobs` and keeps what it's asked.
#[derive(Default)]
struct Scheduler {
    jobs: Vec<Value>,
    asked: Mutex<Vec<(String, Value)>>,
    /// Whose stops it reads as it lists: whether the chat was stopped.
    place: Option<Place>,
    stopped: Mutex<Vec<bool>>,
}

impl jobs::Jobs for Scheduler {
    fn ask<'a>(&'a self, action: &'a str, input: Value) -> BoxFuture<'a, anyhow::Result<Value>> {
        if let Some(place) = &self.place {
            let news = place.news(CHAT).unwrap();
            self.stopped
                .lock()
                .unwrap()
                .push(news.stopped > Number::default());
        }
        self.asked.lock().unwrap().push((action.into(), input));
        Box::pin(async { Ok(json!({"structuredContent": {"jobs": self.jobs}})) })
    }
}

fn subagent(id: &str) -> Value {
    json!({"id": id, "kind": "task", "thread": format!("task-{id}"), "text": "Look it up",
           "next": "10:30"})
}

fn owners(number: Number) -> Work {
    Work {
        number,
        owners: true,
    }
}

/// What came before `/stop` is below it and what came after isn't, though
/// all three came in one batch and the first is handed over last.
#[tokio::test]
async fn a_message_right_after_a_stop_goes_on_and_one_before_it_never_does() {
    let here = Here::new("work-batch").await;
    let (queue, messages) = crate::queue::<Said>(&here.bridge);
    for text in ["do W", "/stop", "do X instead"] {
        queue.push(Said::direct(Some(text)));
    }
    drop(queue);
    let said = Mutex::new(Vec::new());
    let answer = async |message: Arc<Said>| {
        let answer = here.asks(message.text().unwrap()).await;
        said.lock().unwrap().push(answer);
        Ok(())
    };
    crate::per_thread(messages, answer, |_, _| std::future::ready(Ok(()))).await;
    let mut said = said.into_inner().unwrap();
    said.sort();
    assert_eq!(
        said,
        [
            "Did do X instead.",
            "Stopped.",
            "You stopped this before I began your message."
        ]
    );
    let prompts = here.prompts();
    let texts: Vec<_> = prompts.iter().map(|asked| &*asked.text).collect();
    assert_eq!(texts, ["do W", "do X instead"], "no command is a message");
    assert_eq!(here.told_harness()[0].news.stopped, here.news().stopped);
}

/// The harness hears of a stop once it's written and the chat's questions
/// are over.
#[tokio::test]
async fn a_command_takes_its_steps_in_order() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = seen.clone();
    let here = Here::seen("work-steps", move |place, seen| {
        if let Seen::Stopping(told) = seen {
            let written = place.stops().unwrap().news(&told.thread).unwrap();
            kept.lock()
                .unwrap()
                .push((written == told.news, open(place)));
        }
    })
    .await;
    for command in [
        "/stop",
        "/work pause --immediate",
        "/work archive",
        "/work delete conversation",
    ] {
        let _asked = here.question();
        assert_eq!(open(&here.place), 1);
        here.told(command).await;
        assert_eq!(seen.lock().unwrap()[0], (true, 0), "{command}");
        seen.lock().unwrap().clear();
    }
    let _asked = here.question();
    here.told("/work resume").await;
    assert_eq!(*seen.lock().unwrap(), [(true, 1)], "a resume ends none");
}

#[tokio::test]
async fn what_the_owner_reads_is_what_came_of_it() {
    let here = Here::new("work-words").await;
    for (command, words) in [
        ("/stop", "Stopped."),
        ("/work pause", "Paused. /work resume goes on"),
        ("/stop", "Stopped. It's still paused: /work resume goes on"),
        ("/work resume", "Resumed."),
        ("/work archive", "Archived. /work unarchive brings it back"),
        ("/work unarchive", "Unarchived."),
        ("/work delete conversation", "Deleted."),
    ] {
        assert_eq!(here.told(command).await, words, "{command}");
    }
    here.is(|harness| harness.name = "codex".into());
    assert_eq!(
        here.told("/stop").await,
        "Its turn has ended. Anything it left running in the background goes on until lnk agent \
         stop --agent work"
    );
    here.is(|harness| harness.heard = Some(|_| Heard::default()));
    assert_eq!(
        here.told("/stop").await,
        "Asked it to stop. It hasn't stopped yet: lnk agent stop --agent work stops all of it \
         now"
    );
    here.is(|harness| harness.heard = None);
    assert_eq!(
        here.told("/stop").await,
        "Stopped. Its harness didn't answer, so it may still write: lnk agent stop --agent \
         work stops all of it now"
    );
}

/// A call halfway out may still arrive, which the owner is told.
#[tokio::test]
async fn a_call_halfway_out_may_still_arrive() {
    let here = Here::new("work-halfway").await;
    let stops = here.place.stops().unwrap();
    let number = stops.make().unwrap().number;
    let link_interactions::stops::Going::Out(_out) = stops.go_out(CHAT, owners(number)).unwrap()
    else {
        panic!("held");
    };
    assert_eq!(
        here.told("/stop").await,
        "Stopped. One call was already being handed over and may still arrive"
    );
}

/// A stop that can't be saved still ends the turn, and what's sent next is
/// above it.
#[tokio::test]
async fn a_full_disk_still_stops_the_turn() {
    let here = Here::new("work-full").await;
    let running = number(&here.bridge).unwrap();
    let full = Err(anyhow::anyhow!("No space left on device"));
    let received = Received {
        number: Some(running),
        began: Some(Arc::new(Began {
            command: command::read("/stop").unwrap(),
            wrote: Some(here.place.written(CHAT, Does::Stop, CHAT, full)),
        })),
        taken: true,
        behind: false,
    };
    let came = come_with(&here.bridge, CHAT, &received, &Scheduler::default()).await;
    let Some(Came::Said(said)) = came else {
        panic!("not said");
    };
    assert_eq!(
        said,
        "Stopped for now. It couldn't be saved, so a restart may start it again: No space left \
         on device. Until it is, the agent's tools wait in every chat. Each message tries again"
    );
    let told = &here.told_harness()[0].news;
    assert_eq!(told.holds(owners(running)), Some(Holds::Stopped));
    // The next message saves it first, so its tools run.
    assert_eq!(here.asks("do X").await, "Did do X.");
    let stops = here.place.stops().unwrap();
    let look = |number| stops.look(CHAT, owners(number)).unwrap().0;
    let given = here.prompts()[0].said.number;
    assert_eq!(look(given), None);
    assert_eq!(look(told.number), None, "sent before it was saved");
    assert_eq!(look(running), Some(Holds::Stopped));
    assert!(unsaved().keys().all(|(place, _)| *place != here.place));
    assert_eq!(here.told("/stop").await, "Stopped.");
    assert_eq!(here.news(), here.place.stops().unwrap().news(CHAT).unwrap());
}

/// What was done to a chat and not saved outlasts the next thing done there.
#[tokio::test]
async fn a_stop_that_wasnt_saved_is_kept_by_the_pause_after_it() {
    let here = Here::new("work-full-twice").await;
    let running = number(&here.bridge).unwrap();
    let full = || Err(anyhow::anyhow!("No space left on device"));
    here.place.written(CHAT, Does::Stop, CHAT, full());
    here.place.written("telegram:9", Does::Pause, CHAT, full());
    here.told("/work pause").await;
    let stops = here.place.stops().unwrap();
    let news = stops.news(CHAT).unwrap();
    assert!(news.paused);
    assert_eq!(news.holds(owners(running)), Some(Holds::Stopped));
    assert!(stops.news("telegram:9").unwrap().paused);
}

/// A number that can't be read keeps no message back.
#[tokio::test]
async fn a_message_with_no_number_still_goes() {
    let mut here = Here::new("work-none").await;
    let taken = here.place.approvals.with_file_name("a-file");
    std::fs::write(&taken, "").unwrap();
    here.bridge.approvals = Some(taken);
    assert_eq!(here.asks("hello").await, "Did hello.");
    let said = &here.prompts()[0].said;
    assert_eq!((said.number, &said.stops), (Number::default(), &None));
}

/// A deletion whose command died is finished as the next message comes,
/// which is answered after it.
#[tokio::test]
async fn a_deletion_cut_short_is_finished_before_the_next_message() {
    let here = Here::new("work-deleting").await;
    let write = || here.place.write(CHAT, Does::Delete, CHAT).news.deleting;
    // Killed once it was written: the harness never heard.
    let first = write().unwrap();
    assert_eq!(here.asks("hello").await, "Did hello.");
    let told = here.told_harness();
    assert_eq!(told[0].news.deleting, Some(first));
    assert_eq!(told[1].news.deleting, None, "messages go on");
    // Killed once the harness erased it.
    let second = write().unwrap();
    crate::acp::stopping(&here.bridge, deleting::telling(CHAT, here.news()))
        .await
        .unwrap();
    assert_eq!(here.news().deleting, Some(second));
    assert!(finish_deletions(&here.bridge).await.unwrap());
    assert_eq!(here.news().deleting, None);
    // A late answer for the second leaves the third under way.
    let third = write().unwrap();
    let late = Heard {
        ended: true,
        erased: Some(second),
        ..Heard::default()
    };
    let over = deleting::erased(&here.bridge, &here.place, CHAT, third, &late).await;
    assert!(!over.unwrap());
    assert_eq!(here.news().deleting, Some(third));
}

/// A delete of what isn't there says so.
#[tokio::test]
async fn a_chat_deleted_already_is_said_to_be_gone() {
    let here = Here::new("work-gone").await;
    here.is(|harness| {
        harness.heard = Some(|told| Heard {
            ended: true,
            erased: told.news.deleting,
            gone: true,
            ..Heard::default()
        });
    });
    assert_eq!(
        here.told("/work delete conversation").await,
        "It was gone already."
    );
    assert_eq!(here.news().deleting, None);
}

/// A harness that can't erase yet is said, and asked again.
#[tokio::test]
async fn a_chat_that_isnt_erased_yet_says_so() {
    let here = Here::new("work-unerased").await;
    here.is(|harness| {
        harness.heard = Some(|_| Heard {
            ended: true,
            ..Heard::default()
        });
    });
    let said = here.told("/work delete conversation").await;
    assert!(said.starts_with("Stopped. It isn't erased yet"), "{said}");
    assert!(!finish_deletions(&here.bridge).await.unwrap());
    here.is(|harness| *harness = fake::Harness::default());
    assert!(finish_deletions(&here.bridge).await.unwrap());
}

/// A deletion ends the chat's jobs and its subagents', and no job of
/// another chat's.
#[tokio::test]
async fn a_deletion_ends_the_chats_jobs() {
    let here = Here::new("work-delete-jobs").await;
    let mut over = subagent("over");
    over["ended"] = json!("done");
    let scheduler = Scheduler {
        jobs: vec![
            json!({"id": "s1", "kind": "schedule", "thread": CHAT}),
            json!({"id": "s2", "kind": "schedule", "thread": "slack:D1"}),
            subagent("t1"),
            over,
        ],
        ..Default::default()
    };
    here.told_with("/work delete conversation", &scheduler)
        .await;
    let asked = scheduler.asked.into_inner().unwrap();
    let stopped: Vec<_> = (asked.iter())
        .filter(|(action, _)| action == "stop")
        .map(|(_, input)| input["id"].as_str().unwrap())
        .collect();
    assert_eq!(stopped, ["s1", "t1"]);
}

/// A resume lifts a loss only once its owner was told of it.
#[tokio::test]
async fn a_resume_before_its_owner_is_told_lifts_no_loss() {
    let here = Here::new("work-lost").await;
    here.told("/work pause").await;
    std::fs::remove_file(here.place.approvals.join(AGENT).join("stops/number.json")).unwrap();
    assert!(untold_loss(&here.bridge).unwrap().is_some());
    assert_eq!(
        here.told("/work resume").await,
        "Resumed. What was stopped or paused in work was lost. Nothing older starts until you \
         send /work resume. Send it once more to let that go on"
    );
    assert!(here.news().lost.is_some());
    assert_eq!(untold_loss(&here.bridge).unwrap(), None);
    assert_eq!(here.told("/work resume").await, "Resumed.");
    assert_eq!(here.news().lost, None);
    assert_eq!(here.told_harness().last().unwrap().news.lost, None);
}

/// Its subagents are listed once the parent's stop is written, so one made
/// in between is refused too.
#[tokio::test]
async fn a_subtree_is_the_chat_first_and_its_subagents_after() {
    let here = Here::new("work-subtree").await;
    let scheduler = Scheduler {
        jobs: vec![
            subagent("t1"),
            subagent("t2"),
            json!({"id": "s1", "kind": "schedule", "thread": "slack:D1"}),
        ],
        place: Some(here.place.clone()),
        ..Default::default()
    };
    assert_eq!(
        here.told_with("/work stop --subtree", &scheduler).await,
        "telegram:42: Stopped.\ntask-t1: Stopped.\ntask-t2: Stopped."
    );
    assert_eq!(*scheduler.stopped.lock().unwrap(), [true]);
    let asked = scheduler.asked.lock().unwrap()[0].clone();
    assert_eq!(asked, ("list".into(), json!({"thread": CHAT})));
    let before = here.news();
    here.told_with("/work pause --descendants", &scheduler)
        .await;
    assert!(!here.news().paused);
    assert_eq!(here.news().changed, before.changed);
    assert!(here.place.news("task-t2").unwrap().paused);
    // One subagent alone, by its ID.
    let said = here.told_with("/work start --target=t2", &scheduler).await;
    assert_eq!(said, "Started.");
    assert!(!here.place.news("task-t2").unwrap().paused);
    assert!(here.place.news("task-t1").unwrap().paused);
    let said = here.told_with("/work stop --target=t9", &scheduler).await;
    assert!(said.contains("/work list shows them"), "{said}");
}

#[tokio::test]
async fn a_job_is_deleted_by_the_scheduler_once_its_subagent_stopped() {
    let here = Here::new("work-delete-task").await;
    let scheduler = Scheduler {
        jobs: vec![subagent("t1")],
        ..Default::default()
    };
    let said = here
        .told_with("/work delete --target=t1 task", &scheduler)
        .await;
    assert_eq!(said, "Stopped.\nDeleted t1.");
    assert!(here.place.news("task-t1").unwrap().stopped > Number::default());
    let asked = scheduler.asked.lock().unwrap().last().unwrap().clone();
    let stop = json!({"kind": "schedule", "id": "t1", "thread": "task-t1"});
    assert_eq!(asked, ("stop".into(), stop));
}

/// A queued or steered message is a prompt that says so, and a redirect is
/// one that comes after its stop.
#[tokio::test]
async fn a_message_says_what_it_does_beside_a_turn() {
    use link_agent_state_protocol::Busy;
    let here = Here::new("work-busy").await;
    for (text, busy) in [
        ("/work queue do Y", Busy::Queue),
        ("/chat:steer do Y", Busy::Steer),
        ("/work redirect do Y", Busy::Interrupt),
    ] {
        assert_eq!(here.asks(text).await, "Did do Y.");
        let asked = here.prompts().pop().unwrap();
        assert_eq!((&*asked.text, asked.busy), ("do Y", Some(busy)));
        let told = here.told_harness().len();
        assert_eq!(told, usize::from(busy == Busy::Interrupt));
    }
    assert!(here.news().stopped > Number::default());
    here.asks("/work queue --target=slack:D1 do Z").await;
    assert_eq!(here.prompts().pop().unwrap().thread, "slack:D1");
}

/// The owner's messages to a held conversation wait. One the harness keeps
/// is never handed over again, and any other is once nothing holds it.
#[tokio::test]
async fn a_held_message_waits_and_goes_once_nothing_holds_it() {
    let here = Here::new("work-held").await;
    here.told("/work pause").await;
    let waits = "This is paused, so your message waits: /work resume goes on.";
    assert_eq!(here.asks("keep it").await, waits);
    assert_eq!(here.asks("/work resume").await, "Resumed.", "it's kept");
    here.told("/work pause").await;
    assert_eq!(here.asks("do W").await, waits);
    assert_eq!(here.asks("do X").await, waits);
    assert_eq!(
        here.asks("/work resume").await,
        "Resumed.\n\nDid do W\n\ndo X."
    );
    assert_eq!(here.asks("/work resume").await, "Resumed.", "only once");
    // Resumed from elsewhere, they go ahead of what's sent next.
    here.told("/work archive").await;
    here.asks("do Y").await;
    here.place.write(CHAT, Does::Unarchive, "slack:D1");
    assert_eq!(here.asks("do Z").await, "Did do Y\n\ndo Z.");
    // Stopped meanwhile, they're over.
    here.told("/work pause").await;
    here.asks("do V").await;
    here.told("/stop").await;
    assert_eq!(here.asks("/work resume").await, "Resumed.");
}

/// What waits is let go of only once a harness has it: one that takes none
/// of it loses nothing.
#[tokio::test]
async fn what_waits_is_kept_while_its_harness_refuses_it() {
    let here = Here::new("work-refused").await;
    here.told("/work pause").await;
    here.asks("do W").await;
    here.asks("refuse it").await;
    let failed = here.asks("/work resume").await;
    assert!(
        failed.starts_with("Resumed.\n\nWhat waited there still waits"),
        "{failed}"
    );
    let (progress, _) = tokio::sync::watch::channel(Default::default());
    let next = crate::ask(&here.bridge, CHAT, "do X", &progress).await;
    next.unwrap_err();
    let asked: Vec<_> = here.prompts().into_iter().map(|asked| asked.text).collect();
    assert_eq!(
        asked[asked.len() - 2..],
        ["do W\n\nrefuse it", "do W\n\nrefuse it\n\ndo X"]
    );
}

/// A harness that went once it had what waited may be doing it: it's never
/// handed on again, and the next message goes alone.
#[tokio::test]
async fn what_waited_is_never_handed_on_twice() {
    let here = Here::new("work-lost").await;
    let ask = async |text: &str| {
        let (progress, _) = tokio::sync::watch::channel(Default::default());
        crate::ask(&here.bridge, CHAT, text, &progress).await
    };
    here.told("/work pause").await;
    here.asks("do W").await;
    // Resumed, and the next message comes before what waited went on.
    let resume = at(&here.bridge, CHAT, Some("/work resume"), Taken::Now);
    let came = come_with(&here.bridge, CHAT, &resume, &Scheduler::default()).await;
    assert!(matches!(came, Some(Came::GoesOn(..))));
    ask("lose it").await.unwrap_err();
    assert_eq!(ask("do X").await.unwrap(), "Did do X.");
    // Nor by a resume.
    here.told("/work pause").await;
    here.asks("lose it").await;
    let lost = here.asks("/work resume").await;
    assert!(
        lost.starts_with("Resumed.\n\nWhat waited there was sent, and no answer came"),
        "{lost}"
    );
    assert_eq!(ask("do Z").await.unwrap(), "Did do Z.");
}

/// A resume of several conversations has what waited in each go on, each
/// answer below the one before.
#[tokio::test]
async fn a_resume_of_several_conversations_answers_for_each() {
    let here = Here::new("work-several").await;
    here.told("/work pause").await;
    here.asks("do W").await;
    here.told("/work pause --target=slack:D1").await;
    here.asks("/work queue --target=slack:D1 do Z").await;
    let resumed = here
        .asks(&format!("/work resume --target={CHAT},slack:D1"))
        .await;
    assert_eq!(
        resumed,
        "telegram:42: Resumed.\nslack:D1: Resumed.\n\nDid do W.\n\nDid do Z."
    );
    let threads: Vec<_> = here
        .prompts()
        .into_iter()
        .map(|asked| asked.thread)
        .collect();
    assert_eq!(threads[threads.len() - 2..], [CHAT, "slack:D1"]);
}

/// A firing whose conversation is held is tried again by whoever sent it,
/// unless the harness keeps it, or it's over.
#[test]
fn a_held_firing_is_tried_again_or_kept() {
    assert!(NotStarted::Held(Holds::Paused).again());
    assert!(NotStarted::NotYet.again());
    assert!(!NotStarted::Kept(Holds::Paused).again());
    assert!(!NotStarted::Unsettled.again());
    assert!(!NotStarted::Held(Holds::Stopped).again());
}

#[tokio::test]
async fn a_list_says_what_holds_in_each_conversation() {
    let here = Here::new("work-list").await;
    here.is(|harness| harness.conversations = vec![CHAT.into(), "slack:D1".into()]);
    let scheduler = Scheduler {
        jobs: vec![subagent("t1")],
        ..Default::default()
    };
    here.told("/work pause").await;
    here.told("/work stop --target=slack:D1").await;
    assert_eq!(
        here.told_with("/work list", &scheduler).await,
        "slack:D1: stopped, and your next message starts it\n\
         task-t1: open\n\
         - t1 (subagent, next 10:30): Look it up\n\
         telegram:42: paused"
    );
    assert_eq!(
        here.told_with("/work status", &scheduler).await,
        "telegram:42: paused"
    );
}

/// An agent whose bridge keeps no stops has its harness read the command.
#[tokio::test]
async fn a_bridge_that_keeps_no_stops_hands_the_command_on() {
    let mut here = Here::new("work-nowhere").await;
    here.bridge.chains = Chains::Nowhere;
    assert_eq!(here.asks("/stop").await, "Did /stop.");
}

/// One whose home is read-only, as a box's service has, hands the owner's
/// message on, one shaped as an answer too: it holds no question the
/// message could answer, and looks for none.
#[tokio::test]
async fn a_bridge_that_keeps_nothing_looks_for_no_question() {
    let mut here = Here::new("work-read-only").await;
    // No folder can be made in a file, whoever runs this.
    let file = here._dir.join("read-only");
    std::fs::write(&file, "").unwrap();
    here.bridge.approvals = Some(file.join("approvals"));
    here.bridge.chains = Chains::Nowhere;
    assert_eq!(here.asks("hello").await, "Did hello.");
    assert_eq!(here.asks("k7m2qx yes").await, "Did k7m2qx yes.");
}

/// A bridge of [`Here`]'s that keeps what waits in `state`, with its queue.
fn kept_in(here: &Here, state: &TempDir) -> (crate::Queue<Said>, crate::Messages<Said>) {
    let bridge = Bridge {
        state: state.to_path_buf(),
        ..link_secretive::Duplicate::duplicate(&here.bridge)
    };
    let queue = crate::queue::<Said>(&bridge);
    queue
        .0
        .restore(|event| Some(Said::direct(event["text"].as_str())));
    queue
}

fn takes(queue: &crate::Queue<Said>, texts: &[&str]) {
    for text in texts {
        queue.take(text, &json!({"text": text}), Said::direct(Some(text)));
    }
}

/// What the owner is told of all that waits, `queue` ended.
async fn answers(here: &Here, messages: crate::Messages<Said>) -> Vec<String> {
    let said = Mutex::new(Vec::new());
    let answer = async |message: Arc<Said>| {
        let answer = here.asks(message.text().unwrap()).await;
        said.lock().unwrap().push(answer);
        Ok(())
    };
    let told = Mutex::new(Vec::new());
    crate::per_thread(messages, answer, |_, words| {
        told.lock().unwrap().push(words.to_string());
        std::future::ready(Ok(()))
    })
    .await;
    let mut said = said.into_inner().unwrap();
    said.extend(told.into_inner().unwrap());
    said.sort();
    said
}

/// A bridge killed after a stop leaves both to the next: what came before
/// the stop never reaches the harness, and what came after it does. The
/// stop itself is written once.
#[tokio::test]
async fn a_stop_holds_what_came_before_it_after_a_restart() {
    let here = Here::new("work-kept").await;
    let state = TempDir::new("work-kept-state");
    let (queue, messages) = kept_in(&here, &state);
    takes(&queue, &["do W", "/stop", "do X instead"]);
    let stopped = here.news();
    drop((queue, messages));

    let (queue, messages) = kept_in(&here, &state);
    // One sent once it's back, too.
    takes(&queue, &["do Y"]);
    assert_eq!(here.news(), stopped, "no second stop is written");
    drop(queue);
    assert_eq!(
        answers(&here, messages).await,
        [
            "Did do X instead.",
            "Did do Y.",
            "Stopped.",
            "You stopped this before I began your message."
        ]
    );
}

/// A command killed midway isn't done again: its owner is told it may be
/// done in part.
#[tokio::test]
async fn a_command_cut_off_is_not_done_again() {
    let here = Here::new("work-kept-command").await;
    let state = TempDir::new("work-kept-command-state");
    let (queue, messages) = kept_in(&here, &state);
    takes(&queue, &["/work redirect go left"]);
    let answer = async |message: Arc<Said>| {
        here.asks(message.text().unwrap()).await;
        std::future::pending::<()>().await;
        Ok(())
    };
    let mut carrying = Box::pin(crate::per_thread(messages, answer, |_, _| {
        std::future::ready(Ok(()))
    }));
    while here.prompts().is_empty() {
        assert!(futures_util::poll!(&mut carrying).is_pending());
        tokio::task::yield_now().await;
    }
    drop((carrying, queue));

    let (queue, messages) = kept_in(&here, &state);
    drop(queue);
    let said = answers(&here, messages).await;
    assert_eq!(said, [crate::constants::LOST_MIDWAY]);
    assert_eq!(here.prompts().len(), 1);
}

/// A message its owner was told waits outlasts the bridge, and goes on once,
/// however many bridges come before the resume.
#[tokio::test]
async fn a_message_that_waits_on_a_pause_outlasts_its_bridge() {
    let here = Here::new("work-held").await;
    let state = TempDir::new("work-held-state");
    here.told("/work pause").await;
    let waits = ["This is paused, so your message waits: /work resume goes on."];
    for texts in [&["do W"][..], &[], &[], &[], &[]] {
        let (queue, messages) = kept_in(&here, &state);
        takes(&queue, texts);
        drop(queue);
        assert_eq!(answers(&here, messages).await, waits);
    }
    let resumed = here.asks("/work resume").await;
    assert_eq!(resumed, "Resumed.\n\nDid do W.");

    let (queue, messages) = kept_in(&here, &state);
    drop(queue);
    assert_eq!(answers(&here, messages).await, Vec::<String>::new());
}

/// One the harness says it keeps is the harness's: no bridge hands it over
/// again.
#[tokio::test]
async fn a_message_its_harness_keeps_is_handed_over_once() {
    let here = Here::new("work-harness-keeps").await;
    let state = TempDir::new("work-harness-keeps-state");
    here.told("/work pause").await;
    let (queue, messages) = kept_in(&here, &state);
    takes(&queue, &["keep it"]);
    drop(queue);
    answers(&here, messages).await;
    let (queue, messages) = kept_in(&here, &state);
    drop(queue);
    assert_eq!(answers(&here, messages).await, Vec::<String>::new());
    assert_eq!(here.prompts().len(), 1);
}

/// Runs a bridge that keeps what waits in `state`, each of `sends` sent once
/// the one before it is answered, or is with a harness that holds it, until
/// it's asked to stop: what the owner is told as it does.
async fn stopping(here: &Here, state: &TempDir, sends: Sends<'_>, pausing: bool) -> Vec<String> {
    use super::super::threads::Stopping as Asked;
    let (ask, asked) = Asked::asked_by();
    let (queue, messages) = asked.over(async { kept_in(here, state) }).await;
    let answered = std::cell::Cell::new(0);
    let told = Mutex::new(Vec::new());
    let answer = async |message: Arc<Said>| {
        here.asks(message.text().unwrap()).await;
        answered.set(answered.get() + 1);
        Ok(())
    };
    let carrying = crate::per_thread(messages, answer, |_, words| {
        told.lock().unwrap().push(words.to_string());
        std::future::ready(Ok(()))
    });
    let sending = async {
        for (n, (before, text)) in sends.iter().enumerate() {
            before();
            let prompts = here.prompts().len();
            takes(&queue, &[text]);
            let held = || *text == "hold it" && here.prompts().len() > prompts;
            while answered.get() == n && !held() {
                tokio::task::yield_now().await;
            }
        }
        ask.send_replace(Some(crate::Ending { pausing }));
    };
    tokio::join!(carrying, sending);
    told.into_inner().unwrap()
}

/// What's sent in turn, each after what's done before it.
type Sends<'a> = &'a [(&'a dyn Fn(), &'a str)];

/// A message that waited went to the harness with the next one, which never
/// said it took them before the bridge stopped: no bridge hands it on again,
/// and its owner is told to ask.
#[tokio::test]
async fn a_held_message_that_may_have_gone_is_not_handed_on_again() {
    let here = Here::new("work-held-midway").await;
    let state = TempDir::new("work-held-midway-state");
    here.told("/work pause").await;
    let resumes = || {
        here.place.write(CHAT, Does::Resume, "slack:D1");
    };
    let sends: Sends = &[(&|| {}, "do W"), (&resumes, "hold it")];
    let told = stopping(&here, &state, sends, false).await;
    assert_eq!(told, [crate::constants::STOPPED_MIDWAY]);

    let (queue, messages) = kept_in(&here, &state);
    drop(queue);
    let said = answers(&here, messages).await;
    assert_eq!(said, [crate::constants::LOST_MIDWAY]);
    let asked: Vec<_> = here.prompts().into_iter().map(|asked| asked.text).collect();
    assert_eq!(asked, ["do W", "do W\n\nhold it"]);
}

/// As the agent pauses, which keeps nothing for the next bridge, whoever was
/// told that their message waits is told to send it again. One brought by a
/// command is no different, and one that went on since isn't told of.
#[tokio::test]
async fn a_pause_says_that_held_messages_are_let_go() {
    use crate::constants::HELD_LET_GO;
    let nothing: &dyn Fn() = &|| {};
    for (name, sends, expected) in [
        (
            "kept",
            &[(nothing, "do W"), (nothing, "do X")][..],
            &[HELD_LET_GO][..],
        ),
        (
            "command",
            &[(nothing, "/work queue do W")][..],
            &[HELD_LET_GO][..],
        ),
        (
            "over",
            &[(nothing, "do W"), (nothing, "/work resume")][..],
            &[][..],
        ),
    ] {
        let here = Here::new(&format!("work-pausing-{name}")).await;
        let state = TempDir::new(&format!("work-pausing-{name}-state"));
        here.told("/work pause").await;
        assert_eq!(
            stopping(&here, &state, sends, true).await,
            expected,
            "{name}"
        );
        let (queue, messages) = kept_in(&here, &state);
        drop(queue);
        assert_eq!(
            answers(&here, messages).await,
            Vec::<String>::new(),
            "{name}"
        );
    }
}
