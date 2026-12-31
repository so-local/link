use super::*;
use crate::constants::{PAUSED_MIDWAY, STOPPED_MIDWAY};
use crate::policy::{Connection, Groups};
use link_agent_identity::access::chat_member;
use tokio::sync::{Notify, watch};

mod kept;

/// A message as a bridge carries one, for the rules' own tests.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Said {
    chat: String,
    topic: Option<u32>,
    group: bool,
    member: Option<ChatMember>,
    text: Option<String>,
    /// The message it replies to.
    replies: Option<String>,
    /// Its own ID, where the test's connection gives one.
    id: Option<String>,
}

impl Said {
    /// The owner's, in their direct chat.
    pub(crate) fn direct(text: Option<&str>) -> Self {
        Self {
            chat: "42".into(),
            topic: None,
            group: false,
            member: None,
            text: text.map(str::to_string),
            replies: None,
            id: None,
        }
    }

    /// The owner's, in group `chat`.
    pub(crate) fn owner(chat: &str, text: &str) -> Self {
        Self {
            chat: chat.into(),
            group: true,
            ..Self::direct(Some(text))
        }
    }

    /// Member `id`'s, in group `chat`.
    pub(crate) fn member(chat: &str, id: u32, text: &str) -> Self {
        Self {
            member: Some(chat_member("telegram", &id.to_string()).unwrap()),
            ..Self::owner(chat, text)
        }
    }

    fn in_topic(self, topic: u32) -> Self {
        Self {
            topic: Some(topic),
            ..self
        }
    }

    /// A reply to message `to`.
    pub(crate) fn replying(self, to: &str) -> Self {
        Self {
            replies: Some(to.into()),
            ..self
        }
    }

    /// It, as message `id`.
    pub(crate) fn numbered(self, id: &str) -> Self {
        Self {
            id: Some(id.into()),
            ..self
        }
    }

    fn said(&self) -> &str {
        self.text.as_deref().unwrap_or_default()
    }
}

impl Carried for Said {
    fn thread(&self) -> String {
        match self.topic {
            Some(topic) => format!("telegram:{}.{topic}", self.chat),
            None => format!("telegram:{}", self.chat),
        }
    }
    fn chat(&self) -> String {
        self.chat.clone()
    }
    fn in_group(&self) -> bool {
        self.group
    }
    fn member(&self) -> Option<&ChatMember> {
        self.member.as_ref()
    }
    fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }
    fn replies(&self) -> Option<Reply<'_>> {
        self.replies.as_deref().map(|to| Reply {
            route: self.thread(),
            to,
            event: "1",
        })
    }
    fn id(&self) -> Option<String> {
        self.id.clone()
    }
}

/// A question open under the code `k7m2qx`, and as message 9.
struct Asked;

impl questions::Answers for Asked {
    fn urgent(&self, _: &Bridge, message: &dyn Carried) -> bool {
        matches!(message.text(), Some("k7m2qx" | "/stop" | "/work stop"))
            || message.replies().is_some_and(|reply| reply.to == "9")
    }
    fn caught(
        &self,
        _: &Bridge,
        _: &str,
        _: &str,
        _: Option<&str>,
    ) -> anyhow::Result<Option<questions::Heard>> {
        unreachable!("the queue only asks what is urgent")
    }
    fn replied(
        &self,
        _: &Bridge,
        _: &Reply<'_>,
        _: &str,
    ) -> anyhow::Result<Option<questions::Heard>> {
        unreachable!("the queue only asks what is urgent")
    }
}

fn queued() -> (Queue<Said>, Messages<Said>) {
    queued_for(&Bridge::default())
}

fn queued_for(bridge: &Bridge) -> (Queue<Said>, Messages<Said>) {
    queue_with(bridge, Arc::new(Asked), Stopping::default())
}

/// What's answered and who's told, in order, once the queue is dropped.
async fn run(messages: Messages<Said>) -> (Vec<Said>, Vec<Said>) {
    let (answered, told) = (Mutex::new(Vec::new()), Mutex::new(Vec::new()));
    super::super::per_thread(
        messages,
        |message| {
            answered.lock().unwrap().push((*message).clone());
            std::future::ready(Ok(()))
        },
        |message, text| {
            assert_eq!(text, crate::constants::LEFT_OUT);
            told.lock().unwrap().push((*message).clone());
            std::future::ready(Ok(()))
        },
    )
    .await;
    (answered.into_inner().unwrap(), told.into_inner().unwrap())
}

impl Waiting<Said> {
    /// How many of members' wait, or of the owner's.
    fn waiting(&self, member: bool) -> usize {
        let of = self
            .counts
            .iter()
            .filter(|(of, _)| of.is_member() == member);
        of.map(|(_, count)| count).sum()
    }
}

/// A test's messages and events, its waits given up on past ten seconds.
async fn within<F: Future>(what: F) -> F::Output {
    tokio::time::timeout(std::time::Duration::from_secs(10), what)
        .await
        .expect("the queue stopped")
}

/// Only the owner's answer to a question, or command, skips its turn: a
/// member's words that look like one wait.
#[test]
fn a_member_waits_their_turn_whatever_they_say() {
    let (queue, messages) = queued();
    for text in ["/work stop", "k7m2qx", "/stop"] {
        queue.push(Said::member("-1", 7, text));
        assert!(messages.next_urgent().is_none(), "{text}");
        assert_eq!(messages.next_turn().unwrap().1.message.said(), text);
        messages.answered("telegram:-1".into());
        queue.push(Said::owner("-1", text));
        assert_eq!(messages.next_urgent().unwrap().message.said(), text);
        messages.replied();
    }
    let reply = Said::direct(Some("yes")).replying("9");
    queue.push(reply.clone());
    assert_eq!(messages.next_urgent().unwrap().message, reply);
    // Neither a question's: they wait as any message does.
    for message in [
        Said::direct(Some("create")),
        Said::direct(Some("yes")).replying("8"),
    ] {
        queue.push(message.clone());
        assert!(messages.next_urgent().is_none());
        assert_eq!(answer_one(&messages), Some(message));
    }
}

/// With `groups = "never"`, nothing said in a group is queued, the
/// owner's or a member's; the owner's direct messages are.
#[tokio::test]
async fn groups_never_leaves_every_group_message_alone() {
    let bridge = Bridge {
        spec: Some(Connection {
            groups: Some(Groups::Never),
            ..Default::default()
        }),
        ..Default::default()
    };
    let (queue, messages) = queued_for(&bridge);
    for n in 0..1000 {
        queue.push(Said::owner("-1", &format!("{n}")));
    }
    queue.push(Said::owner("-1", "/stop"));
    queue.push(Said::member("-1", 7, "hi"));
    let direct = Said::direct(Some("hi"));
    queue.push(direct.clone());
    drop(queue);
    let (answered, told) = within(run(messages)).await;
    assert_eq!(answered, [direct]);
    assert_eq!(told, []);
}

/// Each chat holds so many of its members' messages, whichever topics
/// they're in, and all chats together so many. None of it takes the
/// owner's places.
#[tokio::test]
async fn what_waits_is_limited_and_never_costs_the_owner_a_message() {
    let (queue, messages) = queued();
    for n in 0..500 {
        queue.push(Said::member("-1", n % 10, "x").in_topic(n));
    }
    assert_eq!(messages.0.waiting().waiting(true), MEMBERS_WAITING_IN_CHAT);
    for chat in 2..500 {
        for n in 0..3 {
            queue.push(Said::member(&format!("-{chat}"), 7, "x").in_topic(n));
        }
    }
    {
        let waiting = messages.0.waiting();
        assert_eq!(waiting.waiting(true), MEMBERS_WAITING);
        assert!(waiting.told.len() <= TOLD_KEPT);
        assert!(waiting.left_out.len() <= TELLING);
        assert!(waiting.threads.len() <= MEMBERS_WAITING);
    }
    // The owner's all fit, in the fullest chat too.
    for n in 0..OWNER_WAITING_IN_CHAT {
        queue.push(Said::owner("-1", &format!("mine {n}")));
    }
    assert_eq!(messages.0.waiting().waiting(false), OWNER_WAITING_IN_CHAT);
    // The owner's have limits of their own.
    for chat in 1..=50 {
        for _ in 0..OWNER_WAITING_IN_CHAT {
            queue.push(Said::owner(&format!("-{chat}"), "more"));
        }
    }
    assert_eq!(messages.0.waiting().waiting(false), OWNER_WAITING);
    drop(queue);
    let (answered, told) = within(run(messages)).await;
    assert_eq!(answered.len(), MEMBERS_WAITING + OWNER_WAITING);
    let mine = answered.iter().filter(|m| m.said().starts_with("mine"));
    assert_eq!(mine.count(), OWNER_WAITING_IN_CHAT);
    assert_eq!(told.len(), TELLING);
}

/// A person may write twenty messages in a burst, and still leaves the
/// others in their chat, and other chats, most of the places.
#[test]
fn a_burst_waits_whole_and_shuts_nobody_out() {
    let (queue, messages) = queued();
    for n in 0..20 {
        queue.push(Said::member("-1", 7, &n.to_string()));
    }
    assert_eq!(messages.0.waiting().waiting(true), 20);
    assert_eq!(told(&messages), []);
    for n in 0..100 {
        queue.push(Said::member("-1", 7, &n.to_string()));
    }
    assert_eq!(messages.0.waiting().waiting(true), 20);
    for (chat, person) in [("-1", 8), ("-1", 9), ("-2", 7)] {
        for n in 0..20 {
            queue.push(Said::member(chat, person, &n.to_string()));
        }
    }
    assert_eq!(messages.0.waiting().waiting(true), 80);
    assert_eq!(told(&messages).len(), 1, "only who sent more was told");
}

/// Everyone waiting to be told that a message was left out.
fn told(messages: &Messages<Said>) -> Vec<Said> {
    std::iter::from_fn(|| messages.left_out())
        .map(|telling| (*telling.message).clone())
        .collect()
}

/// Answers the next message waiting.
fn answer_one(messages: &Messages<Said>) -> Option<Said> {
    let (thread, entry) = messages.next_turn()?;
    messages.answered(thread);
    Some(entry.message)
}

/// One person's messages take a share of their chat's places, whichever
/// topics they're in, so someone else's still fit.
#[test]
fn one_person_never_shuts_the_others_out() {
    let (queue, messages) = queued();
    for n in 0..100 {
        queue.push(Said::member("-1", 7, "flood").in_topic(n));
    }
    let next = Said::member("-1", 8, "a question");
    queue.push(next.clone());
    assert_eq!(
        told(&messages),
        [Said::member("-1", 7, "flood").in_topic(MEMBER_WAITING_IN_CHAT.try_into().unwrap())]
    );
    let answered: Vec<Said> = std::iter::from_fn(|| answer_one(&messages)).collect();
    assert_eq!(answered.len(), MEMBER_WAITING_IN_CHAT + 1);
    assert_eq!(answered.last(), Some(&next));
}

/// Whoever's message is left out is told once while the chat is full, each
/// for themselves, and again once half its places and theirs are free: so
/// what they send again, as asked, is never dropped unsaid.
#[test]
fn a_person_left_out_again_is_told_again() {
    let (queue, messages) = queued();
    let fill = |people: std::ops::Range<u32>| {
        for id in people {
            for _ in 0..MEMBER_WAITING_IN_CHAT {
                queue.push(Said::member("-1", id, "x"));
            }
        }
    };
    fill(1..5);
    assert_eq!(told(&messages), []);
    for _ in 0..50 {
        queue.push(Said::member("-1", 7, "seven's"));
        queue.push(Said::member("-1", 8, "eight's"));
    }
    assert_eq!(
        told(&messages),
        [
            Said::member("-1", 7, "seven's"),
            Said::member("-1", 8, "eight's")
        ]
    );
    // One place free: still quiet once it's taken.
    answer_one(&messages).unwrap();
    queue.push(Said::member("-1", 7, "fits"));
    queue.push(Said::member("-1", 7, "doesn't"));
    assert_eq!(told(&messages), []);
    // Half are free, others still waiting: told again when left out again.
    for _ in 0..MEMBERS_WAITING_IN_CHAT / 2 {
        answer_one(&messages).unwrap();
    }
    fill(10..12);
    queue.push(Said::member("-1", 7, "again"));
    assert_eq!(told(&messages), [Said::member("-1", 7, "again")]);
}

/// The owner's `/stop`, or answer to a question, is never left out,
/// however many of theirs wait.
#[test]
fn the_owners_command_is_never_left_out() {
    let (queue, messages) = queued();
    for _ in 0..OWNER_WAITING_IN_CHAT {
        queue.push(Said::direct(Some("x")));
    }
    for _ in 0..super::super::MAX_URGENT * 3 {
        queue.push(Said::direct(Some("/stop")));
        queue.push(Said::direct(Some("k7m2qx")));
    }
    assert_eq!(told(&messages), []);
    let mut taken = 0;
    while let Some(entry) = messages.next_urgent() {
        messages.replied();
        assert!(matches!(entry.message.said(), "/stop" | "k7m2qx"));
        taken += 1;
    }
    taken += std::iter::from_fn(|| answer_one(&messages))
        .filter(|message| message.said() != "x")
        .count();
    assert_eq!(taken, super::super::MAX_URGENT * 6);
}

/// Members' turns leave one for the owner, whose threads go first.
#[test]
fn the_owner_never_waits_for_members_in_other_threads() {
    let (queue, messages) = queued();
    for n in 0..super::super::MAX_ANSWERING as u64 + 6 {
        queue.push(Said::member("-1", n as _, "x").in_topic(n as _));
    }
    let begun: Vec<String> = std::iter::from_fn(|| messages.next_turn())
        .take(super::super::MAX_ANSWERING)
        .map(|(thread, _)| thread)
        .collect();
    assert_eq!(begun.len(), super::super::MAX_ANSWERING - 1);
    let mine = Said::direct(Some("mine"));
    queue.push(mine.clone());
    assert_eq!(messages.next_turn().unwrap().1.message, mine);
    // And before the members already waiting, once a turn ends.
    messages.answered(begun[0].clone());
    let more = Said::owner("-2", "more");
    queue.push(more.clone());
    assert_eq!(messages.next_turn().unwrap().1.message, more);
}

/// Members leave the owner a turn even where the owner waits behind each of
/// them, in the same threads.
#[test]
fn members_leave_the_owner_a_turn_in_their_own_threads_too() {
    let (queue, messages) = queued();
    for chat in 1..=super::super::MAX_ANSWERING {
        let chat = &format!("-{chat}");
        queue.push(Said::member(chat, 7, "first"));
        queue.push(Said::owner(chat, "second"));
    }
    for _ in 0..super::super::MAX_ANSWERING - OWNERS_TURNS {
        assert!(messages.next_turn().unwrap().1.message.member().is_some());
    }
    assert!(messages.next_turn().is_none());
    queue.push(Said::owner("-99", "mine"));
    assert_eq!(messages.next_turn().unwrap().1.message.said(), "mine");
    messages.answered("telegram:-1".into());
    assert_eq!(
        messages.next_turn().unwrap().1.message,
        Said::owner("-1", "second")
    );
}

/// Only so many urgent replies run beside the queue at once: past
/// [`MAX_URGENT`](super::super::MAX_URGENT), one waits its thread's turn,
/// and every one is answered.
#[tokio::test]
async fn urgent_replies_are_capped() {
    let most = super::super::MAX_URGENT;
    let (queue, messages) = queued();
    for _ in 0..most * 3 {
        queue.push(Said::direct(Some("/stop")));
    }
    drop(queue);
    let (now, answered) = (watch::channel(0).0, Mutex::new(0));
    within(super::super::per_thread(
        messages,
        |_| async {
            now.send_modify(|now| *now += 1);
            assert!(*now.borrow() <= most + 1);
            tokio::task::yield_now().await;
            now.send_modify(|now| *now -= 1);
            *answered.lock().unwrap() += 1;
            Ok(())
        },
        |_, _| std::future::ready(Ok(())),
    ))
    .await;
    assert_eq!(answered.into_inner().unwrap(), most * 3);
}

/// No more than [`MAX_ANSWERING`](super::super::MAX_ANSWERING) threads are
/// answered at once, and every message is answered.
#[tokio::test]
async fn at_most_so_many_threads_at_once() {
    let (queue, messages) = queued();
    let chats = super::super::MAX_ANSWERING * 2;
    for chat in 0..chats {
        for _ in 0..3 {
            queue.push(Said::owner(&format!("-{chat}"), "x"));
        }
    }
    drop(queue);
    let (now, most, answered) = (Mutex::new(0), Mutex::new(0), Mutex::new(0));
    within(super::super::per_thread(
        messages,
        |_| async {
            {
                let mut now = now.lock().unwrap();
                *now += 1;
                let mut most = most.lock().unwrap();
                *most = (*most).max(*now);
            }
            tokio::task::yield_now().await;
            *now.lock().unwrap() -= 1;
            *answered.lock().unwrap() += 1;
            Ok(())
        },
        |_, _| std::future::ready(Ok(())),
    ))
    .await;
    assert_eq!(answered.into_inner().unwrap(), chats * 3);
    assert_eq!(most.into_inner().unwrap(), super::super::MAX_ANSWERING);
}

/// A reply that could answer a question is answered while its thread's
/// turn still runs, as that turn may wait for it; any other message waits
/// its turn. It comes while the turn runs.
#[tokio::test]
async fn a_reply_is_answered_beside_its_threads_turn() {
    let (queue, messages) = queued();
    queue.push(Said::direct(Some("wipe it")));
    let queue = Mutex::new(Some(queue));
    let (log, released) = (Mutex::new(Vec::new()), Notify::new());
    within(super::super::per_thread(
        messages,
        |message| {
            let (log, released, queue) = (&log, &released, &queue);
            async move {
                log.lock().unwrap().push(message.said().to_string());
                match message.said() {
                    // The turn waits for the owner's answer.
                    "wipe it" => {
                        let queue = queue.lock().unwrap().take().unwrap();
                        queue.push(Said::direct(Some("later")));
                        queue.push(Said::direct(Some("k7m2qx")));
                        drop(queue);
                        released.notified().await;
                    }
                    "k7m2qx" => released.notify_one(),
                    _ => {}
                }
                Ok(())
            }
        },
        |_, _| std::future::ready(Ok(())),
    ))
    .await;
    assert_eq!(*log.lock().unwrap(), ["wipe it", "k7m2qx", "later"]);
}

/// Each thread's messages are answered in order, one at a time, and
/// another thread's alongside: a long answer holds up no other chat.
#[tokio::test]
async fn threads_are_answered_side_by_side_each_in_order() {
    let (queue, messages) = queued();
    // Thread a's first answer waits until thread b's is written.
    for (chat, n) in [("a", 1), ("a", 2), ("b", 1), ("a", 3), ("b", 2)] {
        queue.push(Said::owner(chat, &format!("{chat}{n}")));
    }
    drop(queue);
    let (log, released) = (Mutex::new(Vec::new()), Notify::new());
    within(super::super::per_thread(
        messages,
        |message| {
            let (log, released) = (&log, &released);
            async move {
                let said = message.said();
                log.lock().unwrap().push(format!("{said} starts"));
                if said == "a1" {
                    released.notified().await;
                }
                tokio::task::yield_now().await;
                log.lock().unwrap().push(format!("{said} ends"));
                if said == "b1" {
                    released.notify_one();
                }
                Ok(())
            }
        },
        |_, _| std::future::ready(Ok(())),
    ))
    .await;
    let log = log.into_inner().unwrap();
    let at = |entry: String| log.iter().position(|e| *e == entry).unwrap();
    assert_eq!(log.len(), 10, "{log:?}");
    // b answered while a1 waited.
    assert!(at("b1 ends".into()) < at("a1 ends".into()), "{log:?}");
    // Within a thread, one at a time and in order.
    for (thread, last) in [("a", 3), ("b", 2)] {
        for n in 1..last {
            assert!(
                at(format!("{thread}{n} ends")) < at(format!("{thread}{} starts", n + 1)),
                "{log:?}"
            );
        }
    }
}

/// What each person is told at a stop, in order, of messages whose text
/// says how far they get: `kept` or `lost`, handed on where an answer is
/// kept or isn't; `said`, whose answer is on its way to the chat; anything
/// else is never handed on. `late` comes once somebody's told.
async fn stopped(pausing: bool, texts: Vec<Said>, late: Vec<Said>) -> Vec<(Said, String)> {
    use super::super::threads::Turn;
    let (ask, stopping) = Stopping::asked_by();
    let (queue, messages) = queue_with(&Bridge::default(), Arc::new(Asked), stopping);
    for message in texts {
        queue.push(message);
    }
    let late = Mutex::new(late);
    let told = Mutex::new(Vec::new());
    within(super::super::per_thread(
        messages,
        |message| {
            let told = &told;
            let ask = &ask;
            async move {
                match message.said() {
                    "kept" => {
                        Turn::current().handing().unwrap();
                        Turn::current().kept();
                    }
                    "lost" => Turn::current().handing().unwrap(),
                    "said" => Turn::current().said(Some("its answer")),
                    _ => {}
                }
                // Every turn begun by then has got as far.
                tokio::task::yield_now().await;
                ask.send_replace(Some(Ending { pausing }));
                if message.said() == "said" {
                    tokio::task::yield_now().await;
                    told.lock()
                        .unwrap()
                        .push(((*message).clone(), "its answer".into()));
                    return Ok(());
                }
                std::future::pending().await
            }
        },
        |message, text| {
            for message in std::mem::take(&mut *late.lock().unwrap()) {
                queue.push(message);
            }
            told.lock().unwrap().push(((*message).clone(), text));
            std::future::ready(Ok(()))
        },
    ))
    .await;
    told.into_inner().unwrap()
}

/// Asked to stop, it tells each person once what became of their message:
/// one never handed on is to be sent again, and one handed on isn't,
/// since work on it may go on.
#[tokio::test]
async fn a_stop_tells_each_what_became_of_theirs() {
    let member = |id, text| Said::member("-1", id, text).in_topic(id);
    let texts = [
        member(7, "waits"),
        member(7, "waits too"),
        member(8, "lost"),
        member(9, "kept"),
        Said::direct(Some("lost")),
        Said::direct(Some("next")),
    ];
    let told = stopped(
        false,
        texts.to_vec(),
        vec![member(9, "later"), member(7, "no")],
    )
    .await;
    assert_eq!(
        told[..2],
        [
            (Said::direct(Some("lost")), STOPPED_MIDWAY.into()),
            (Said::direct(Some("next")), STOPPED_LATER.into()),
        ],
        "the owner first"
    );
    let mut rest = told[2..].to_vec();
    rest.sort_by_key(|(said, _)| said.said().to_string());
    assert_eq!(
        rest,
        [
            (member(9, "later"), STOPPED_LATER.into()),
            (member(8, "lost"), STOPPED_MIDWAY.into()),
            (member(7, "waits"), STOPPED.into()),
        ]
    );
}

/// At a pause, whoever's answer is kept is told that it follows.
#[tokio::test]
async fn a_pause_says_a_kept_answer_follows() {
    for (pausing, expected) in [(true, vec![PAUSED_MIDWAY]), (false, vec![])] {
        let told = stopped(pausing, vec![Said::direct(Some("kept"))], vec![]).await;
        let told: Vec<_> = told.into_iter().map(|(_, words)| words).collect();
        assert_eq!(told, expected, "{pausing}");
    }
}

/// An answer that's known is said to its end, an urgent message's too, and
/// one of the owner's never begun is to be sent again.
#[tokio::test]
async fn a_known_answer_is_said_at_a_stop() {
    let said = Said::direct(Some("said"));
    let urgent = Said::owner("-2", "said").replying("9");
    let mut told = stopped(false, vec![said.clone(), urgent.clone()], vec![]).await;
    told.sort_by_key(|(message, _)| message.replies().is_some());
    assert_eq!(
        told,
        [(said, "its answer".into()), (urgent, "its answer".into())]
    );
    let begun = Said::direct(Some("/stop"));
    assert_eq!(
        stopped(false, vec![begun.clone()], vec![]).await,
        [(begun, STOPPED.into())]
    );
}

/// At a stop everyone's told beside the notices still under way, as many
/// as may be at once.
#[tokio::test]
async fn notices_under_way_hold_up_no_telling_at_a_stop() {
    use crate::constants::{LEFT_OUT, MEMBER_WAITING_IN_CHAT, TELLING};
    let (ask, stopping) = Stopping::asked_by();
    let (queue, messages) = queue_with(&Bridge::default(), Arc::new(Asked), stopping);
    for chat in 0..TELLING {
        for n in 0..=MEMBER_WAITING_IN_CHAT {
            queue.push(Said::member(&format!("-{}", chat + 10), 7, &n.to_string()));
        }
    }
    let (told, seen) = watch::channel((0, 0));
    let telling = super::super::per_thread(
        messages,
        |_| std::future::pending(),
        |_, words| {
            told.send_modify(|told| match words == LEFT_OUT {
                true => told.0 += 1,
                false => told.1 += 1,
            });
            std::future::pending()
        },
    );
    let mut seen = seen;
    let stopped = async {
        seen.wait_for(|told| told.0 == TELLING).await.unwrap();
        ask.send_replace(Some(Ending::default()));
        seen.wait_for(|told| told.1 == TELLING).await.unwrap();
    };
    within(async {
        tokio::select! {
            () = telling => panic!("it ended before everyone was told"),
            () = stopped => {}
        }
    })
    .await;
}

/// A message come while another's sender is still being told is told of at
/// once.
#[tokio::test]
async fn a_late_message_is_told_of_as_it_comes() {
    let (ask, stopping) = Stopping::asked_by();
    let (queue, messages) = queue_with(&Bridge::default(), Arc::new(Asked), stopping);
    queue.push(Said::direct(Some("waits")));
    let (told, mut seen) = watch::channel(0);
    let telling = super::super::per_thread(
        messages,
        |_| std::future::pending(),
        |_, _| {
            told.send_modify(|told| *told += 1);
            std::future::pending()
        },
    );
    let late = async {
        ask.send_replace(Some(Ending::default()));
        seen.wait_for(|told| *told == 1).await.unwrap();
        // Only once it waits for that telling to end.
        tokio::task::yield_now().await;
        queue.push(Said::member("-9", 8, "late"));
        seen.wait_for(|told| *told == 2).await.unwrap();
    };
    within(async {
        tokio::select! {
            () = telling => panic!("it ended before everyone was told"),
            () = late => {}
        }
    })
    .await;
}

/// A message a stop gave up on is never handed on after.
#[tokio::test]
async fn a_message_given_up_on_is_never_handed_on() {
    use super::super::threads::Turn;
    let (ask, stopping) = Stopping::asked_by();
    let (queue, messages) = queue_with(&Bridge::default(), Arc::new(Asked), stopping);
    queue.push(Said::direct(Some("hi")));
    let turn = Mutex::new(None);
    within(super::super::per_thread(
        messages,
        |_| async {
            *turn.lock().unwrap() = Some(Turn::current());
            ask.send_replace(Some(Ending::default()));
            std::future::pending().await
        },
        |_, _| std::future::ready(Ok(())),
    ))
    .await;
    let turn = turn.into_inner().unwrap().unwrap();
    turn.handing().unwrap_err();
}

/// What reads a chat service reads nothing once the bridge is asked to
/// stop, even what's there already.
#[tokio::test]
async fn nothing_is_read_once_it_stops() {
    let (ask, stopping) = Stopping::asked_by();
    let (put, mut got) = tokio::sync::mpsc::unbounded_channel();
    let read = Mutex::new(Vec::new());
    let reading = stopping.over(super::super::reading(async {
        while let Some(n) = got.recv().await {
            read.lock().unwrap().push(n);
            if n == 1 {
                ask.send_replace(Some(Ending::default()));
                tokio::task::yield_now().await;
            }
        }
    }));
    put.send(1).unwrap();
    put.send(2).unwrap();
    let mut reading = Box::pin(reading);
    for _ in 0..10 {
        assert!(futures_util::poll!(&mut reading).is_pending());
        tokio::task::yield_now().await;
    }
    assert_eq!(*read.lock().unwrap(), [1]);
}

/// How many are answered at once is the connection's setting, `at_once`.
#[tokio::test]
async fn threads_at_once_are_the_connections_setting() {
    let (queue, messages) = queued_for(&Bridge {
        spec: Some(crate::policy::Connection {
            at_once: Some(6),
            ..Default::default()
        }),
        ..Bridge::default()
    });
    for chat in 0..10 {
        queue.push(Said::owner(&format!("-{chat}"), "x"));
    }
    drop(queue);
    let (now, most) = (Mutex::new(0), Mutex::new(0));
    within(super::super::per_thread(
        messages,
        |_| async {
            {
                let mut now = now.lock().unwrap();
                *now += 1;
                let mut most = most.lock().unwrap();
                *most = (*most).max(*now);
            }
            tokio::task::yield_now().await;
            *now.lock().unwrap() -= 1;
            Ok(())
        },
        |_, _| std::future::ready(Ok(())),
    ))
    .await;
    assert_eq!(most.into_inner().unwrap(), 6);
}
