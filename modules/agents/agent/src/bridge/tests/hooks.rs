//! A webhook's posts, from the way in to how each ends.

use super::*;

/// A hook's post is delivered once the harness has taken it, while
/// its turn still runs; the turn's answer is read after, and its
/// conversation then owes nothing.
#[test]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn a_hooks_post_is_delivered_once_taken() {
    use link_connection_contract::acp::fake::{self, Turn};
    use link_connection_contract::{AnswerTo, Firing};
    let dir = link_test_kit::TempDir::new("way-in-taken");
    let runtime = tokio::runtime::Runtime::new().unwrap();
    // A harness that takes the message at once and ends its turn only
    // when `end` says.
    let (end, ended) = tokio::sync::mpsc::channel::<()>(1);
    let ended = Arc::new(tokio::sync::Mutex::new(ended));
    let endpoint = runtime
        .block_on(fake::serve_script(
            move |_| {
                let ended = ended.clone();
                let rest = futures_util::stream::once(async move {
                    ended.lock().await.recv().await;
                    String::new()
                });
                Turn::Answer(Box::pin(futures_util::StreamExt::chain(
                    futures_util::stream::once(std::future::ready("On it".to_string())),
                    rest,
                )))
            },
            |_| Vec::new(),
            |_| {},
        ))
        .endpoint;
    let way_in = Arc::new(Fake::way_in_at(&dir, &endpoint));
    let owed = way_in.owed_path("webhook:deploys");
    let deliver = crate::pushed::delivering(way_in);
    let post = Firing {
        thread: "webhook:deploys".into(),
        from: "webhook:deploys".into(),
        text: "A deploy.".into(),
        answer: AnswerTo::Nowhere,
        hops: 0,
        standing: link_connection_contract::access::Standing::Owner,
        ..Firing::default()
    };
    runtime.block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(10), deliver(post))
            .await
            .expect("delivered before its turn ends")
            .unwrap();
        assert!(owed.exists(), "owed while its turn runs");
        end.send(()).await.unwrap();
        for _ in 0..200 {
            if !owed.exists() {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        panic!("its turn's answer was never read");
    });
}

/// A post its harness has already is delivered: sent again after the bridge
/// lost sight of it, it's never run twice, nor refused as if it weren't had.
#[test]
fn a_hooks_post_its_harness_has_already_is_delivered() {
    use link_connection_contract::acp::fake;
    let fake = Fake::new("way-in-repeated", serde_json::json!([]));
    let endpoint = fake
        .runtime
        .block_on(fake::serve_script(
            |_| fake::Turn::Repeated,
            |_| Vec::new(),
            |_| {},
        ))
        .endpoint;
    let deliver = crate::pushed::delivering(Arc::new(Fake::way_in_at(&fake.dir, &endpoint)));
    let post = link_connection_contract::Firing {
        thread: "webhook:deploys".into(),
        from: "webhook:deploys".into(),
        text: "A deploy.".into(),
        answer: link_connection_contract::AnswerTo::Nowhere,
        ..Default::default()
    };
    fake.runtime.block_on(deliver(post)).unwrap();
}

/// A post whose turn fails is told to the owner, as its poster heard only
/// that it was taken: once, then again only when one has worked since.
#[test]
fn a_hooks_post_that_fails_is_told_to_the_owner_once() {
    use link_connection_contract::acp::{Failed, fake};
    use link_model_contract::chat::Failure;
    use link_model_contract::chat::refusal::Refusal;
    let fake = Fake::new("way-in-hook-failed", serde_json::json!([]));
    let endpoint = fake
        .runtime
        .block_on(fake::serve_script(
            |asked| match asked.text.as_str() {
                "It worked." => fake::Turn::Answer(Box::pin(futures_util::stream::once(
                    std::future::ready("Done.".to_string()),
                ))),
                _ => fake::Turn::Refused(
                    Vec::new(),
                    String::new(),
                    Failed {
                        why: "out of credit".into(),
                        refusal: Refusal::new(Failure::NoCredit, Default::default()),
                        answered: false,
                    },
                ),
            },
            |_| Vec::new(),
            |_| {},
        ))
        .endpoint;
    let way_in = Arc::new(Fake::way_in_at(&fake.dir, &endpoint));
    let deliver = crate::pushed::delivering(way_in.clone());
    let post = |text: &str| {
        let post = link_connection_contract::Firing {
            thread: "webhook:deploys".into(),
            from: "webhook:deploys".into(),
            text: text.into(),
            answer: link_connection_contract::AnswerTo::Nowhere,
            ..Default::default()
        };
        fake.runtime.block_on(deliver(post)).unwrap();
    };
    // No chat of the owner's takes it: it's for their next `lnk agent chat`.
    let told = || {
        link_test_kit::wait::eventually("telling the owner", Duration::from_secs(10), || {
            let told = fake.way_in.held.away("chat:mainmainmain").unwrap();
            (!told.is_empty()).then_some(told)
        })
    };
    post("A stranger's words.");
    let first = told();
    assert!(first[0].contains("webhook deploys"), "{first:?}");
    assert!(!first[0].contains("stranger"), "{first:?}");
    // Told of already: not again.
    let again = |text: &str| panic!("told again: {text}");
    way_in
        .tell_failed("webhook:deploys", "again", again)
        .unwrap();
    post("It worked.");
    link_test_kit::eventually("one that worked", Duration::from_secs(10), || {
        let marks = std::fs::read_dir(fake.dir.join("schedules-held")).unwrap();
        marks.count() == 0
    });
    post("A stranger's words.");
    assert_eq!(told().len(), 1);
}

/// A post that starts no turn isn't one that worked. The owner is told where
/// it waits for their word or won't come again, beside a failure they know
/// of; one its harness starts by itself says nothing.
#[test]
fn a_hooks_post_that_starts_nothing_is_told_to_the_owner() {
    use link_connection_contract::acp::{NotStarted, fake};
    use link_interactions::stops::Holds;
    let mut fake = Fake::new("way-in-hook-waits", serde_json::json!([]));
    let endpoint = fake
        .runtime
        .block_on(fake::serve_script(
            |asked| match asked.text.as_str() {
                "unsettled" => fake::Turn::NotStarted(NotStarted::Unsettled),
                "stopped" => fake::Turn::NotStarted(NotStarted::Held(Holds::Stopped)),
                "kept" => fake::Turn::NotStarted(NotStarted::Kept(Holds::Paused)),
                _ => fake::Turn::once(std::future::ready("Done.".to_string())),
            },
            |_| Vec::new(),
            |_| {},
        ))
        .endpoint;
    fake.way_in = Fake::way_in_at(&fake.dir, &endpoint);
    let way_in = Arc::new(Fake::way_in_at(&fake.dir, &endpoint));
    let deliver = crate::pushed::delivering(way_in.clone());
    let post = |text: &str| {
        let post = link_connection_contract::Firing {
            thread: "webhook:deploys".into(),
            from: "webhook:deploys".into(),
            text: text.into(),
            answer: link_connection_contract::AnswerTo::Nowhere,
            ..Default::default()
        };
        fake.runtime.block_on(deliver(post)).unwrap();
    };
    let marks = || match std::fs::read_dir(fake.dir.join("schedules-held")) {
        Ok(marks) => marks.count(),
        Err(_) => 0,
    };
    let told = || {
        link_test_kit::wait::eventually("telling the owner", Duration::from_secs(10), || {
            let told = fake.way_in.held.away("chat:mainmainmain").unwrap();
            (!told.is_empty()).then_some(told)
        })
    };
    post("stopped");
    let stopped = told();
    assert!(stopped[0].contains("was stopped or held"));
    assert!(stopped[0].contains("show webhook:deploys --agent main"));
    post("unsettled");
    let waits = told();
    assert!(
        waits[0].contains("lnk agent chat send --agent main --chat webhook:deploys"),
        "{waits:?}"
    );
    // Neither worked, nor does one that's kept: both are known of still.
    post("kept");
    link_test_kit::eventually("the marks", Duration::from_secs(10), || marks() == 2);
    post("It worked.");
    link_test_kit::eventually("one that worked", Duration::from_secs(10), || marks() == 0);
    let quiet = fake.way_in.held.away("chat:mainmainmain").unwrap();
    assert!(quiet.is_empty(), "{quiet:?}");
}

/// The owner's word in a webhook's conversation: the terminal that waits on
/// it says so, so a question it asks shows there, and the next wait is told.
#[test]
fn the_owners_word_to_a_webhook_is_waited_on_and_ends_its_wait() {
    let fake = Fake::new("way-in-hook-goes-on", serde_json::json!([]));
    let hook = "webhook:deploys";
    let live = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (seen, presences) = (live.clone(), fake.way_in.presences.clone().unwrap());
    let endpoint = fake
        .runtime
        .block_on(link_connection_contract::acp::fake::serve_script(
            move |_| {
                *seen.lock().unwrap() = presences.active_routes("chat:main").unwrap();
                link_connection_contract::acp::fake::Turn::once(std::future::ready("On.".into()))
            },
            |_| Vec::new(),
            |_| {},
        ))
        .endpoint;
    let waits = crate::bridge::waiting_of(hook);
    let told = std::cell::Cell::new(0);
    let tell = || {
        let tell = |_: &str| {
            told.set(told.get() + 1);
            Ok(())
        };
        fake.way_in.tell_failed(&waits, "waits", tell).unwrap();
    };
    tell();
    tell();
    assert_eq!(told.get(), 1);
    let chat = crate::chat::Chat::with(
        Fake::way_in_at(&fake.dir, &endpoint),
        hook.into(),
        crate::chat::Held::at(&fake.dir.join("held.jsonl")),
        true,
    );
    let say = |text: &str| {
        let (_, mut never) = tokio::sync::mpsc::channel(1);
        let said = crate::chat::once(&chat, text, None, &mut never);
        fake.runtime.block_on(said).unwrap().unwrap();
    };
    say("/work resume");
    tell();
    assert_eq!(told.get(), 1, "a command is no word to go on");
    say("Go on");
    assert_eq!(*live.lock().unwrap(), [hook]);
    tell();
    assert_eq!(told.get(), 2);
}

/// What's said in a webhook's conversation with nobody waiting is kept for
/// the next chat there: its connection sends nothing.
#[test]
fn an_answer_in_a_webhooks_conversation_waits_for_its_chat() {
    let hook = "webhook:deploys";
    let fake = Fake::new(
        "way-in-hook-stopped",
        serde_json::json!([{"thread": hook, "text": "Went on.", "id": "1"}]),
    );
    fake.runtime.block_on(fake.way_in.recover()).unwrap();
    let done = || fake.done.lock().unwrap().last().cloned().unwrap();
    assert_ne!(done(), serde_json::json!({"done": ["1"]}));
    fake.way_in.deliver(hook, "A question").unwrap();
    let chat = crate::chat::Chat::with(
        Fake::way_in_at(&fake.dir, &fake.endpoint),
        hook.into(),
        crate::chat::Held::at(&fake.dir.join("held.jsonl")),
        true,
    );
    let handed = fake.runtime.block_on(chat.handed()).unwrap();
    assert_eq!(handed.answers, ["A question", "Went on."]);
}
