use super::*;
use link_interactions::{questions::Settled, stops::Change};
use link_test_kit::{TempDir, wait};
use std::sync::atomic::AtomicUsize;

/// The questions kept for `asker` in the installation of `dir`.
fn kept(dir: &Path, asker: &str) -> Questions {
    Questions::of(&approvals(dir).unwrap(), asker).unwrap()
}
/// What came of the question `reviewed` holds, once `then` is done with it.
fn settled(dir: &Path, reviewed: Reviewed, then: impl FnOnce(Reviewed)) -> Settled {
    let (id, by) = (
        reviewed.question.id.clone(),
        reviewed.question.requester.clone(),
    );
    then(reviewed);
    let found = kept(dir, NO_AGENT).requested(&by, &id);
    match found.unwrap() {
        Some(questions::Found::Settled(settled)) => *settled,
        _ => panic!("the question isn't settled"),
    }
}
/// Answers `code`, and gives whether that's the answer that counts.
fn answer(dir: &Path, code: &str, yes: bool) -> anyhow::Result<bool> {
    super::answer(dir, code, yes).map(|said| counts(&said))
}
fn never(settled: &Settled) -> &str {
    match &settled.outcome {
        Outcome::NeverMade { why } => why,
        other => panic!("it was never made, not {other:?}"),
    }
}
fn asking(agent: &str, id: &str) -> link_sandbox_client::routes::Asking {
    link_sandbox_client::routes::Asking {
        agent: agent.into(),
        id: id.into(),
        wait_secs: 30,
        unbound: false,
        vouches: false,
    }
}

fn proposal() -> Proposal {
    let mut proposal = Proposal::sandbox(
        "main",
        "run tool example's write",
        vec![format!("With {{\"text\":\"{}\"}}", "x".repeat(2000))],
    );
    proposal.payload = b"exact call".to_vec();
    proposal
}
struct Fake {
    answer: Option<Answer>,
    shown: AtomicUsize,
}
impl Dialog for Fake {
    fn show(
        &self,
        text: &str,
        _: &[(String, String)],
        _: Duration,
        _: &AtomicBool,
    ) -> Option<Answer> {
        assert!(text.contains("x".repeat(2000).as_str()));
        self.shown.fetch_add(1, Ordering::Relaxed);
        self.answer
    }
}
#[test]
fn dialog_only_decisions_have_a_record_and_require_a_fresh_single_use_claim() {
    let root = TempDir::new("approval-dialog");
    let dir = link_files::layout::Hidden::Sandboxes.at(&root);
    let dialog = Fake {
        answer: Some(Answer::Allowed),
        shown: AtomicUsize::new(0),
    };
    let reviewed = ask_with(
        &dialog,
        &dir,
        &proposal(),
        &[],
        Waits::IfAnswered,
        Duration::from_secs(30),
    )
    .unwrap();
    assert_eq!(reviewed.answer, Answer::Allowed);
    let settled = settled(&dir, reviewed, |reviewed| {
        drop(reviewed.claim(b"exact call", true).unwrap());
    });
    assert_eq!(settled.outcome, Outcome::NotKnown);
    assert_eq!(settled.ending.confirmed(), Some(true));
    assert_eq!(dialog.shown.load(Ordering::Relaxed), 1);
}
/// A call its owner allowed, handed over in `dir`.
pub(in crate::bridges) fn application(dir: &Path) -> Application {
    let dialog = Fake {
        answer: Some(Answer::Allowed),
        shown: AtomicUsize::new(0),
    };
    let wait = Duration::from_secs(30);
    let reviewed = ask_with(&dialog, dir, &proposal(), &[], Waits::IfAnswered, wait).unwrap();
    let mut made = reviewed.claim(b"exact call", true).unwrap();
    drop(made.going_out());
    made
}

#[test]
fn a_chat_and_dialog_share_one_decision_and_losing_controls_cannot_replace_it() {
    let root = TempDir::new("approval-surfaces");
    let dir = link_files::layout::Hidden::Sandboxes.at(&root);
    let dialog = Fake {
        answer: None,
        shown: AtomicUsize::new(0),
    };
    std::thread::scope(|scope| {
        let ask = scope.spawn(|| {
            ask_with(
                &dialog,
                &dir,
                &proposal(),
                &[],
                Waits::Always,
                Duration::from_secs(30),
            )
            .unwrap()
        });
        let envelope = wait::eventually("full question available", Duration::from_secs(10), || {
            waiting(&dir).unwrap().into_iter().next()
        });
        assert!(answer(&dir, &envelope.response_code, false).unwrap());
        assert!(!answer(&dir, &envelope.response_code, true).unwrap());
        // Closed since it was listed: gone from the list, never its failure.
        assert!(waiting(&dir).unwrap().is_empty());
        assert_eq!(ask.join().unwrap().answer, Answer::Refused);
    });
    assert!(waiting(&dir).unwrap().is_empty());
}
/// A question is in its agent's own files, which its bridge delivers from:
/// asked while a surface is present, it waits there rather than being
/// refused for want of a dialog, and an answer from a chat reaches the ask.
#[test]
fn an_ask_waits_where_its_agents_bridge_delivers_from() {
    use link_files::layout::Hidden;
    let root = TempDir::new("approval-machine-store");
    let dir = Hidden::Sandboxes.at(&root);
    // Where `Presences::machine` is for this installation folder.
    let machine = link_interactions::presence::Presences::at(Hidden::Approvals.at(&root));
    let _present = machine.presence("sandbox:main", None).unwrap();
    let dialog = Fake {
        answer: None,
        shown: AtomicUsize::new(0),
    };
    let mut proposal = proposal().for_agent(Some(&asking("main", "aaaaaaaaaaa1")));
    proposal.conversation = Some("telegram:42".into());
    let its = Questions::of(machine.approvals(), "aaaaaaaaaaa1").unwrap();
    std::thread::scope(|scope| {
        let ask = scope.spawn(|| {
            ask_with(
                &dialog,
                &dir,
                &proposal,
                &[],
                Waits::IfAnswered,
                Duration::from_secs(30),
            )
            .unwrap()
        });
        let open = wait::eventually("the question waiting", Duration::from_secs(10), || {
            its.list().unwrap().pop()
        });
        assert_eq!(open.asked.question().requester.source.as_str(), "sandbox");
        assert_eq!(open.asked.chat(), Some("telegram:42"));
        let text = render::text_capabilities();
        let envelope = open.shown_on("chat:owner", "chat", &text).unwrap();
        assert!(counts(
            &submit(&its, &envelope, yes_or_no(&envelope, true)).unwrap()
        ));
        assert_eq!(ask.join().unwrap().answer, Answer::Allowed);
    });
    assert!(its.list().unwrap().is_empty());
}
/// A tool call of an agent whose owner waits on a turn of it, as `lnk
/// agent chat send` does with no chat connected, is asked and waits for
/// the owner's answer, which `lnk agent question list` gives: never
/// refused at once for want of a dialog.
#[test]
fn an_ask_waits_while_its_agents_owner_waits_on_a_turn() {
    use link_files::layout::Hidden;
    let root = TempDir::new("approval-owner-turn");
    let dir = Hidden::Sandboxes.at(&root);
    let machine = link_interactions::presence::Presences::at(Hidden::Approvals.at(&root));
    // The presence `lnk agent chat send` holds while its turn runs.
    let _turn = machine.presence("turn:main", Some("link:main")).unwrap();
    let dialog = Fake {
        answer: None,
        shown: AtomicUsize::new(0),
    };
    let proposal = proposal().for_agent(Some(&asking("main", "aaaaaaaaaaa1")));
    std::thread::scope(|scope| {
        let ask = scope.spawn(|| {
            ask_with(
                &dialog,
                &dir,
                &proposal,
                &[],
                Waits::IfAnswered,
                Duration::from_secs(30),
            )
            .unwrap()
        });
        let envelope = wait::eventually("the question waiting", Duration::from_secs(10), || {
            waiting(&dir).unwrap().into_iter().next()
        });
        assert!(answer(&dir, &envelope.response_code, true).unwrap());
        assert_eq!(ask.join().unwrap().answer, Answer::Allowed);
    });
}
#[test]
fn absent_surfaces_cancel_the_record_instead_of_approving_outside_the_engine() {
    let root = TempDir::new("approval-unavailable");
    let dir = link_files::layout::Hidden::Sandboxes.at(&root);
    let dialog = Fake {
        answer: None,
        shown: AtomicUsize::new(0),
    };
    let reviewed = ask_with(
        &dialog,
        &dir,
        &proposal(),
        &[],
        Waits::IfAnswered,
        Duration::from_secs(30),
    )
    .unwrap();
    assert_eq!(reviewed.answer, Answer::Unasked);
    assert!(reviewed.claim(b"exact call", true).is_err());
    assert!(waiting(&dir).unwrap().is_empty());
}

#[test]
fn a_qualified_yes_neither_allows_the_call_nor_ends_its_question() {
    struct Qualified;
    impl Dialog for Qualified {
        fn show(
            &self,
            _: &str,
            _: &[(String, String)],
            _: Duration,
            _: &AtomicBool,
        ) -> Option<Answer> {
            None
        }
        fn response(
            &self,
            _: &Path,
            envelope: &DeliveryEnvelope,
            _: &[(String, String)],
            _: Duration,
            _: &AtomicBool,
        ) -> Option<ResponseValue> {
            Some(ResponseValue::Submit(SetSubmission {
                answers: std::collections::BTreeMap::from([(
                    envelope.question.questions[0].id.clone(),
                    ItemAnswer::Confirmation { yes: true },
                )]),
                comment: Some("Only after I review the destination".into()),
            }))
        }
    }
    let root = TempDir::new("qualified-permission");
    let reviewed = ask_with(
        &Qualified,
        &link_files::layout::Hidden::Sandboxes.at(&root),
        &proposal(),
        &[],
        Waits::IfAnswered,
        // Nothing else answers, so it ends with its time.
        Duration::from_secs(2),
    )
    .unwrap();
    assert_eq!(reviewed.answer, Answer::Unanswered);
    assert!(reviewed.claim(b"exact call", true).is_err());
}
#[test]
fn wrong_payload_and_revoked_source_authority_cannot_claim_a_yes() {
    let root = TempDir::new("approval-source-checks");
    let dir = link_files::layout::Hidden::Sandboxes.at(&root);
    let dialog = Fake {
        answer: Some(Answer::Allowed),
        shown: AtomicUsize::new(0),
    };
    let reviewed = ask_with(
        &dialog,
        &dir,
        &proposal(),
        &[],
        Waits::IfAnswered,
        Duration::from_secs(30),
    )
    .unwrap();
    let changed = settled(&dir, reviewed, |reviewed| {
        assert!(reviewed.claim(b"changed call", true).is_err());
    });
    assert!(!never(&changed).is_empty());
    let reviewed = ask_with(
        &dialog,
        &dir,
        &proposal(),
        &[],
        Waits::IfAnswered,
        Duration::from_secs(30),
    )
    .unwrap();
    let revoked = settled(&dir, reviewed, |reviewed| {
        assert!(reviewed.claim(b"exact call", false).is_err());
    });
    assert!(never(&revoked).contains("access"));
}

/// Whoever said yes always hears the rest: a call that's refused after it,
/// dropped, or held by a stop is settled as never made, and says why.
#[test]
fn a_yes_whose_call_is_never_made_is_settled_with_why() {
    let root = TempDir::new("approval-never-made");
    let dir = link_files::layout::Hidden::Sandboxes.at(&root);
    let dialog = Fake {
        answer: Some(Answer::Allowed),
        shown: AtomicUsize::new(0),
    };
    let ask = || {
        let mut proposal = proposal();
        proposal.conversation = Some("telegram:42".into());
        let wait = Duration::from_secs(30);
        ask_with(&dialog, &dir, &proposal, &[], Waits::IfAnswered, wait).unwrap()
    };
    let changed = settled(&dir, ask(), |reviewed| {
        reviewed.never_made("the tool changed")
    });
    assert_eq!(never(&changed), "the tool changed");
    let dropped = settled(&dir, ask(), drop);
    assert!(never(&dropped).contains("left"));
    let stops = Stops::of(&approvals(&dir).unwrap(), NO_AGENT).unwrap();
    for (change, why) in [(Change::Stop, "stopped"), (Change::Pause, "paused")] {
        let held = settled(&dir, ask(), |reviewed| {
            let by = Ingress {
                actor: sources::owner(),
                route: "telegram:42".into(),
                surface: "telegram".into(),
                input_kind: InputKind::Typed,
            };
            stops.change("telegram:42", change, by).unwrap();
            assert!(reviewed.claim(b"exact call", true).is_err());
        });
        assert!(never(&held).contains(why), "{}", never(&held));
    }
}

/// A call that's handed over holds back a stop until it's sent, and is
/// settled as its source reports it.
#[test]
fn a_call_that_goes_out_is_settled_as_its_source_reports() {
    let root = TempDir::new("approval-goes-out");
    let dir = link_files::layout::Hidden::Sandboxes.at(&root);
    let dialog = Fake {
        answer: Some(Answer::Allowed),
        shown: AtomicUsize::new(0),
    };
    let applied = EffectOutcome::Applied {
        detail: "sent".into(),
    };
    let failed = EffectOutcome::Failed {
        reason: "it failed".into(),
    };
    let ran = Outcome::Failed {
        why: "it failed".into(),
    };
    for (reported, outcome) in [(applied, Outcome::Ran), (failed, ran)] {
        let reviewed = ask_with(
            &dialog,
            &dir,
            &proposal(),
            &[],
            Waits::IfAnswered,
            Duration::from_secs(30),
        )
        .unwrap();
        let settled = settled(&dir, reviewed, |reviewed| {
            let mut application = reviewed.claim(b"exact call", true).unwrap();
            assert!(application.going_out().is_some());
            application.report(reported).unwrap();
        });
        assert_eq!(settled.outcome, outcome);
    }
}

/// A caller that stops waiting ends its question, so a later yes makes no
/// call that nobody hears of.
#[test]
fn a_caller_that_leaves_ends_its_question() {
    let root = TempDir::new("approval-caller-left");
    let dir = link_files::layout::Hidden::Sandboxes.at(&root);
    let asked = proposal();
    std::thread::scope(|scope| {
        let ask = scope.spawn(|| {
            let wait = Duration::from_secs(30);
            ask_with(&Desktop, &dir, &asked, &[], Waits::Always, wait).unwrap()
        });
        let envelope = wait::eventually("the question waiting", Duration::from_secs(10), || {
            waiting(&dir).unwrap().pop()
        });
        drop(asked.left.until_dropped());
        let reviewed = ask.join().unwrap();
        assert_eq!(reviewed.answer, Answer::Refused);
        assert!(!answer(&dir, &envelope.response_code, true).unwrap());
        assert_eq!(settled(&dir, reviewed, drop).ending.how, How::CallerLeft);
    });
    // One that left before its question was written has none, so it pushes
    // no other's out of what's kept.
    let settled_now = || {
        let folder = approvals(&dir).unwrap().join(NO_AGENT).join("settled");
        let askers = std::fs::read_dir(folder).unwrap();
        askers
            .map(|asker| std::fs::read_dir(asker.unwrap().path()).unwrap().count())
            .sum::<usize>()
    };
    let before = settled_now();
    let wait = Duration::from_secs(30);
    assert!(ask_with(&Desktop, &dir, &asked, &[], Waits::Always, wait).is_err());
    assert!(waiting(&dir).unwrap().is_empty());
    assert_eq!(settled_now(), before);
}
#[test]
fn complete_reviews_escape_controls_and_keep_the_sources_wait_bounds() {
    let mut proposal = proposal();
    proposal.capability.push(char::from(27));
    assert!(!proposal.text().contains(char::from(27)));
    assert!(proposal.text().len() > 2000);
    for (seconds, expected) in [(0, 1), (600, 600), (u64::MAX, MOST.as_secs())] {
        assert_eq!(
            wait_of(Some(&link_sandbox_client::routes::Asking {
                unbound: false,
                vouches: false,
                agent: "main".into(),
                id: "aaaaaaaaaaa1".into(),
                wait_secs: seconds
            }))
            .as_secs(),
            expected
        );
    }
    // Its questions are kept in its installation folder's store: the test's own.
    let root = TempDir::new("approval-unknown");
    assert!(
        !answer(
            &link_files::layout::Hidden::Sandboxes.at(&root),
            "abc234",
            true
        )
        .unwrap()
    );
}

#[test]
fn retrying_the_same_host_tool_call_cannot_create_a_new_approval_or_replay_an_unknown_effect() {
    let root = TempDir::new("approval-retry");
    let dir = link_files::layout::Hidden::Sandboxes.at(&root);
    let mut proposal = proposal();
    proposal.conversation = Some("cli:main".into());
    proposal.call = Some("exact-model-call".into());
    let dialog = Fake {
        answer: Some(Answer::Allowed),
        shown: AtomicUsize::new(0),
    };
    let reviewed = ask_with(
        &dialog,
        &dir,
        &proposal,
        &[],
        Waits::IfAnswered,
        Duration::from_secs(30),
    )
    .unwrap();
    let mut changed = proposal.clone();
    changed.payload = b"different call".to_vec();
    assert!(
        ask_with(
            &dialog,
            &dir,
            &changed,
            &[],
            Waits::IfAnswered,
            Duration::from_secs(30),
        )
        .is_err()
    );
    drop(reviewed.claim(&proposal.payload, true).unwrap());
    assert!(
        ask_with(
            &dialog,
            &dir,
            &proposal,
            &[],
            Waits::IfAnswered,
            Duration::from_secs(30),
        )
        .is_err()
    );
    assert_eq!(dialog.shown.load(Ordering::Relaxed), 1);
}
/// An ask nobody answers within its wait is unanswered, and its refusal
/// says so rather than printing the closed record.
#[test]
fn an_ask_nobody_answers_is_unanswered_not_refused() {
    let root = TempDir::new("approval-unanswered");
    let dir = link_files::layout::Hidden::Sandboxes.at(&root);
    let dialog = Fake {
        answer: None,
        shown: AtomicUsize::new(0),
    };
    let reviewed = ask_with(
        &dialog,
        &dir,
        &proposal(),
        &[],
        Waits::Always,
        Duration::from_secs(1),
    )
    .unwrap();
    assert_eq!(reviewed.answer, Answer::Unanswered);
    assert!(
        !reviewed.refusal().contains("{\""),
        "{}",
        reviewed.refusal()
    );
}

/// A bridge whose blocking calls have `threads` threads.
fn bridge(threads: usize) -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(threads)
        .enable_all()
        .build()
        .unwrap()
}

/// Asks as `sandbox`, for as long as the test may take.
async fn asked_of(dir: std::path::PathBuf, sandbox: &'static str) -> anyhow::Result<Reviewed> {
    let mut proposal = proposal();
    proposal.sandbox = sandbox.into();
    ask(
        &dir,
        proposal,
        Vec::new(),
        Waits::Always,
        Duration::from_secs(60),
        std::future::pending(),
    )
    .await
}

/// The question that waits, once one does.
fn one_waiting(dir: &Path) -> DeliveryEnvelope {
    wait::eventually("a question waits", Duration::from_secs(10), || {
        waiting(dir).unwrap().into_iter().next()
    })
}

/// Two conversations of one sandbox each have a question that waits: the
/// same call asked in both is two questions, and neither holds up the other.
#[test]
fn each_conversation_of_a_sandbox_asks_its_own_question() {
    let root = TempDir::new("approval-two-chats");
    let dir = link_files::layout::Hidden::Sandboxes.at(&root);
    let bridge = bridge(3);
    let asks = |conversation: &'static str| {
        let dir = dir.clone();
        bridge.spawn(async move {
            let mut proposal = proposal();
            proposal.conversation = Some(conversation.into());
            let wait = Duration::from_secs(60);
            let never = std::future::pending();
            ask(&dir, proposal, Vec::new(), Waits::Always, wait, never).await
        })
    };
    let calls = [asks("chat:mainmainmain"), asks("chat:qaqaqaqaqaqa")];
    let questions = wait::eventually("each asks", Duration::from_secs(10), || {
        Some(waiting(&dir).unwrap()).filter(|waiting| waiting.len() == 2)
    });
    let asked_in = |name| {
        questions
            .iter()
            .find(|q| q.conversation.as_deref() == Some(name))
    };
    let second = asked_in("chat:qaqaqaqaqaqa").unwrap();
    assert!(answer(&dir, &second.response_code, true).unwrap());
    let [first, second] = calls;
    let answered = |call: tokio::task::JoinHandle<anyhow::Result<Reviewed>>| {
        bridge.block_on(call).unwrap().unwrap().answer
    };
    assert_eq!(answered(second), Answer::Allowed);
    let first_asked = asked_in("chat:mainmainmain").unwrap();
    assert!(answer(&dir, &first_asked.response_code, false).unwrap());
    assert_eq!(answered(first), Answer::Refused);
}

/// While one question of a sandbox waits, its other calls wait their turn
/// on no thread, whether they stay or leave: another agent's call is still
/// answered. A caller that left while in line asks nothing, and the next
/// one that stayed does.
#[test]
fn calls_waiting_their_turn_to_ask_hold_no_thread() {
    let root = TempDir::new("approval-line");
    let dir = link_files::layout::Hidden::Sandboxes.at(&root);
    let bridge = bridge(3);
    let held = bridge.spawn(asked_of(dir.clone(), "main"));
    let first = one_waiting(&dir);
    let left: Vec<_> = (0..12)
        .map(|_| bridge.spawn(asked_of(dir.clone(), "main")))
        .collect();
    let stays: Vec<_> = (0..12)
        .map(|_| bridge.spawn(asked_of(dir.clone(), "main")))
        .collect();
    for call in left {
        call.abort();
        assert!(bridge.block_on(call).is_err_and(|err| err.is_cancelled()));
    }
    let reached = bridge.block_on(async {
        let reach = crate::bridges::reach::Reach::asking(|| anyhow::bail!("asked"));
        tokio::time::timeout(Duration::from_secs(10), reach.now()).await
    });
    assert!(reached.is_ok(), "calls in line hold up every other");
    assert_eq!(waiting(&dir).unwrap().len(), 1);
    // Each that stayed asks in its turn, one at a time.
    assert!(answer(&dir, &first.response_code, true).unwrap());
    assert_eq!(
        bridge.block_on(held).unwrap().unwrap().answer,
        Answer::Allowed
    );
    for _ in &stays {
        let next = one_waiting(&dir);
        assert_eq!(waiting(&dir).unwrap().len(), 1);
        assert!(answer(&dir, &next.response_code, false).unwrap());
    }
    for call in stays {
        assert_eq!(
            bridge.block_on(call).unwrap().unwrap().answer,
            Answer::Refused
        );
    }
    assert!(waiting(&dir).unwrap().is_empty());
}

/// The terminal's question and the list's hold every character of the
/// review, each line on its own.
#[test]
fn the_terminal_shows_a_review_as_it_is_written() {
    let written = "With `rm -rf build`\nand then $(send it)";
    let shown = terminal("approval-terminal", written.into());
    for line in ["With `rm -rf build`", "and then $(send it)"] {
        assert!(shown.lines().any(|l| l.trim() == line), "{line}: {shown}");
    }
    let action = "run tool example's write";
    assert_eq!(shown.matches(action).count(), 1, "{shown}");
    assert_eq!(shown.matches("Allow this once?").count(), 1, "{shown}");
}

/// Where a long review scrolled the action away, it's there again just
/// above the prompt, with how much there is to read.
#[test]
fn a_long_review_on_the_terminal_ends_with_its_action() {
    let shown = terminal("approval-terminal-long", "line\n".repeat(400));
    let (_, end) = shown.rsplit_once("run tool example's write").unwrap();
    assert!(end.contains("3 KiB") && end.lines().count() < 8, "{end}");
    assert!(end.contains("Allow this once?"), "{end}");
}

/// What the terminal shows of a question with `details`.
fn terminal(name: &str, details: String) -> String {
    let root = TempDir::new(name);
    let dir = link_files::layout::Hidden::Sandboxes.at(&root);
    let mut proposal = proposal();
    proposal.details = vec![details];
    let presence = presences(&dir)
        .unwrap()
        .presence("sandbox:main", None)
        .unwrap();
    std::thread::scope(|scope| {
        let asking = scope.spawn(|| {
            ask_with(
                &Desktop,
                &dir,
                &proposal,
                &[],
                Waits::Always,
                Duration::from_secs(30),
            )
        });
        let envelope = wait::eventually("the question to wait", Duration::from_secs(10), || {
            waiting(&dir).unwrap().pop()
        });
        let shown = answering::on_terminal(&envelope).plain();
        assert!(answer(&dir, &envelope.response_code, false).unwrap());
        assert_eq!(asking.join().unwrap().unwrap().answer, Answer::Refused);
        assert!(shown.contains(&envelope.response_code));
        drop(presence);
        shown
    })
}

/// A question asked of `dir`, which waits, with `then` run on it: gives how
/// it was answered.
fn while_it_waits(dir: &Path, then: impl FnOnce(&Questions, Open)) -> Answer {
    std::thread::scope(|scope| {
        let wait = Duration::from_secs(30);
        let asking =
            scope.spawn(move || ask_with(&Desktop, dir, &proposal(), &[], Waits::Always, wait));
        let code = one_waiting(dir).response_code;
        let questions = kept(dir, NO_AGENT);
        let open = questions.find(&code).unwrap().unwrap();
        then(&questions, open);
        asking.join().unwrap().unwrap().answer
    })
}

/// A terminal to ask on, and its person's side.
fn person() -> (
    link_format::streams::Terminal,
    std::os::unix::net::UnixStream,
) {
    let (tty, person) = std::os::unix::net::UnixStream::pair().unwrap();
    person
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let tty = std::os::fd::OwnedFd::from(tty);
    (link_format::streams::Terminal::over(tty.into()), person)
}

/// What `person` is shown until it ends with `end`.
fn shown_until(person: &mut std::os::unix::net::UnixStream, end: &str) -> String {
    use std::io::Read;
    let mut shown = Vec::new();
    while !shown.ends_with(end.as_bytes()) {
        let mut buf = [0; 4096];
        let n = person
            .read(&mut buf)
            .unwrap_or_else(|err| panic!("{end:?}: {err}: {}", String::from_utf8_lossy(&shown)));
        assert!(n > 0, "{end:?}: {}", String::from_utf8_lossy(&shown));
        shown.extend_from_slice(&buf[..n]);
    }
    String::from_utf8(shown).unwrap()
}

/// The terminal says that a call is allowed only once the yes typed there
/// counts, and a question that ends elsewhere ends its prompt, which says
/// how it went.
#[test]
fn a_terminal_says_how_its_question_ended() {
    use std::io::Write;
    const PROMPT: &str = "anything else refuses it: ";
    let root = TempDir::new("approval-terminal-ended");
    let dir = link_files::layout::Hidden::Sandboxes.at(&root);
    let typed = |yes: bool| {
        let mut shown = String::new();
        let answered = while_it_waits(&dir, |questions, open| {
            let (mut tty, mut person) = person();
            std::thread::scope(|scope| {
                let asked = scope.spawn(|| answering::ask_here(&mut tty, questions, &open));
                shown_until(&mut person, PROMPT);
                let code = if yes { &open.code } else { "no" };
                writeln!(person, "{code}").unwrap();
                asked.join().unwrap().unwrap();
                shown = shown_until(&mut person, ".\n");
            });
        });
        (answered, shown)
    };
    assert_eq!(typed(true), (Answer::Allowed, "Allowed once.\n".into()));
    assert_eq!(typed(false), (Answer::Refused, "Refused.\n".into()));
    // Refused elsewhere as it's shown here.
    while_it_waits(&dir, |questions, open| {
        let (mut tty, mut person) = person();
        std::thread::scope(|scope| {
            let asked = scope.spawn(|| answering::ask_here(&mut tty, questions, &open));
            shown_until(&mut person, PROMPT);
            assert!(answer(&dir, &open.code, false).unwrap());
            let shown = shown_until(&mut person, ".\n");
            assert!(shown.contains("No longer asked: "), "{shown}");
            asked.join().unwrap().unwrap();
        });
    });
    // And with its yes typed here before the prompt could end.
    while_it_waits(&dir, |questions, open| {
        let (mut tty, mut person) = person();
        std::thread::scope(|scope| {
            let asked = scope.spawn(|| answering::ask_here(&mut tty, questions, &open));
            shown_until(&mut person, PROMPT);
            assert!(answer(&dir, &open.code, false).unwrap());
            writeln!(person, "{}", open.code).unwrap();
            let shown = shown_until(&mut person, ".\n");
            assert!(shown.ends_with(": it was refused already.\n"), "{shown}");
            asked.join().unwrap().unwrap();
        });
    });
    // A yes typed just after it ended.
    while_it_waits(&dir, |questions, open| {
        assert!(answer(&dir, &open.code, false).unwrap());
        let said = super::answer(&dir, &open.code, true).unwrap();
        assert!(!counts(&said));
        assert_eq!(why_not(said.as_ref()), "it was refused already");
        // Over before it's asked, it's never shown.
        let (mut tty, mut person) = person();
        answering::ask_here(&mut tty, questions, &open).unwrap();
        drop(tty);
        let mut shown = String::new();
        std::io::Read::read_to_string(&mut person, &mut shown).unwrap();
        assert_eq!(shown, "");
    });
}

/// A question whose ending can't be read is left out of what waits, and
/// keeps no other from being listed.
#[test]
fn a_damaged_question_hides_no_other() {
    let root = TempDir::new("approval-damaged");
    let dir = link_files::layout::Hidden::Sandboxes.at(&root);
    while_it_waits(&dir, |questions, open| {
        let mut other = proposal();
        other.agent = Some(asking("one", "aaaaaaaaaaa1"));
        let other = Asked::of_call(
            question(&other, Duration::from_secs(30)).unwrap(),
            other.called().unwrap(),
        );
        let its = kept(&dir, "aaaaaaaaaaa1");
        let _held = its.ask(other).unwrap();
        assert_eq!(waiting(&dir).unwrap().len(), 2);
        let approvals = approvals(&dir).unwrap();
        let code = its.codes().unwrap().pop().unwrap();
        let ending = approvals.join(format!("aaaaaaaaaaa1/open/{code}.end.json"));
        std::fs::write(&ending, "{").unwrap();
        let listed = waiting(&dir).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].response_code, open.code);
        std::fs::remove_file(ending).unwrap();
        assert!(answer(&dir, &open.code, false).unwrap());
        drop(questions.list().unwrap());
    });
}

/// A sandbox's lock goes with its question: a run's name is its own, and
/// would leave one each.
#[test]
fn a_line_leaves_no_lock_behind() {
    let root = TempDir::new("approval-locks");
    let dir = link_files::layout::Hidden::Sandboxes.at(&root);
    let bridge = bridge(3);
    let turn = |sandbox: &'static str| bridge.block_on(Turn::of(&dir, sandbox, None)).unwrap();
    let locks =
        |sandbox: &str| link_files::lock_path(&turn::file(&dir, sandbox, None).unwrap()).unwrap();
    let first = turn("run-one");
    assert!(locks("run-one").exists());
    let next = bridge.spawn({
        let dir = dir.clone();
        async move { Turn::of(&dir, "run-one", None).await }
    });
    drop(first);
    let next = bridge.block_on(next).unwrap().unwrap();
    assert!(
        link_files::try_lock_of(&turn::file(&dir, "run-one", None).unwrap())
            .unwrap()
            .is_none(),
        "the next turn holds the lock that's there"
    );
    drop(next);
    assert!(!locks("run-one").exists());
}
