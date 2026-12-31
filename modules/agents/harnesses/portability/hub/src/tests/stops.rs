//! What the owner stops, pauses, archives or deletes, told to the hub:
//! the turns it ends, those it keeps from starting, and what it erases.
//! Each turn is held open by the fake harness.

use super::*;
use link_connection_contract::acp::{Heard as Ended, Stopping};
use link_interactions::stops::{Holds, Lost, News, Number};

const THREAD: &str = "chat:mainmainmain";

/// Writes what a command did into its news.
type Command = fn(&mut News);

/// A hub, on a fake harness that deletes sessions when `deletes`.
fn hub(dir: &std::path::Path, asked: &Asked, deletes: bool) -> Arc<Hub> {
    let asked = asked.clone();
    Hub::new(Config {
        start: Box::new(move || {
            Ok(fake_options(
                asked.clone(),
                1,
                true,
                None,
                false,
                deletes,
                &["clear", "compact"],
            ))
        }),
        cwd: "/agent".into(),
        key: Some(link_secretive::Secret::from(KEY.to_string())),
        agent: Some(AGENT.into()),
        sessions: dir.join("sessions.json"),
        state: None,
        tools: Tools::default(),
    })
    .with_calls(Duration::from_secs(10))
}

/// News of the conversation's change `changed`, which `set` says.
fn news(changed: u64, set: impl FnOnce(&mut News)) -> News {
    let mut news = News {
        number: Number(changed),
        changed: Number(changed),
        ..News::default()
    };
    set(&mut news);
    news
}

fn stopped(at: u64) -> News {
    news(at, |news| news.stopped = Number(at))
}

fn paused(changed: u64) -> News {
    news(changed, |news| news.paused = true)
}

fn deleting(number: u64) -> News {
    news(number, |news| {
        news.stopped = Number(number);
        news.deleting = Some(Number(number));
    })
}

/// A message made under `number`.
fn made(number: u64) -> Said {
    Said {
        number: Number(number),
        ..Said::default()
    }
}

async fn tell(at: &str, news: News) -> Ended {
    let told = Stopping {
        thread: THREAD.into(),
        news,
    };
    asking(at, async move |cx: ConnectionTo<sdk::Agent>| {
        cx.send_request(InitializeRequest::new(ProtocolVersion::V1))
            .block_task()
            .await?;
        cx.send_request(told).block_task().await
    })
    .await
    .unwrap()
}

type Saying = tokio::task::JoinHandle<(Heard, sdk::Result<()>)>;

/// `text` made under `number`, on its own task.
fn saying(at: &str, text: &'static str, number: u64) -> Saying {
    let at = at.to_string();
    tokio::spawn(async move { say(&at, THREAD, text, made(number)).await })
}

async fn said(at: &str, text: &str, said: Said) -> Heard {
    let (heard, ended) = say(at, THREAD, text, said).await;
    ended.unwrap();
    heard
}

/// Once the harness has been asked `what`.
async fn reached(asked: &Asked, what: &str) {
    link_test_kit::eventually_async(what, Duration::from_secs(10), || {
        asked.lock().unwrap().iter().any(|a| a == what)
    })
    .await;
}

fn all(asked: &Asked) -> Vec<String> {
    asked.lock().unwrap().clone()
}

fn held(why: Holds) -> Option<NotStarted> {
    Some(NotStarted::Held(why))
}

const ENDED: Ended = Ended {
    ended: true,
    erased: None,
    gone: false,
    idle: false,
};

/// Heard with no turn there.
const IDLE: Ended = Ended {
    idle: true,
    ..ENDED
};

#[tokio::test]
async fn a_stop_ends_the_turn_below_it_and_none_above_it() {
    let dir = temp("hub-stops-number");
    let asked = Asked::default();
    let at = served(hub(&dir, &asked, false)).await;
    let turn = saying(&at, "hold", 20);
    reached(&asked, "s1: hold").await;
    assert_eq!(tell(&at, stopped(10)).await, ENDED);
    assert_eq!(all(&asked), ["new", "s1: hold"], "a later turn goes on");
    assert_eq!(tell(&at, stopped(30)).await, ENDED);
    assert_eq!(all(&asked), ["new", "s1: hold", "cancel s1"]);
    turn.await.unwrap().1.unwrap();
}

#[tokio::test]
async fn a_pause_an_archive_and_a_deletion_end_any_turn() {
    let cases: [(Holds, Command); 3] = [
        (Holds::Paused, |news| news.paused = true),
        (Holds::Archived, |news| news.archived = true),
        (Holds::Deleting, |news| news.deleting = Some(Number(5))),
    ];
    for (why, set) in cases {
        let dir = temp("hub-stops-held");
        let asked = Asked::default();
        let at = served(hub(&dir, &asked, false)).await;
        let turn = saying(&at, "hold", 20);
        reached(&asked, "s1: hold").await;
        assert!(tell(&at, news(5, set)).await.ended, "{why:?}");
        assert!(all(&asked).contains(&"cancel s1".to_string()), "{why:?}");
        turn.await.unwrap().1.unwrap();
        // And nothing starts there.
        let heard = said(&at, "more", made(21)).await;
        assert_eq!(heard.not_started, held(why));
        assert!(!heard.taken && heard.pieces.is_empty(), "{heard:?}");
        assert!(!all(&asked).iter().any(|a| a == "s1: more"));
    }
}

#[tokio::test]
async fn a_resume_lets_the_next_message_start_and_older_news_undoes_nothing() {
    let dir = temp("hub-stops-resume");
    let asked = Asked::default();
    let at = served(hub(&dir, &asked, false)).await;
    assert_eq!(tell(&at, paused(5)).await, IDLE);
    // News of an earlier change than the pause, heard after it.
    let old = Said {
        stops: Some(news(3, |_| {})),
        ..made(6)
    };
    assert_eq!(said(&at, "one", old).await.not_started, held(Holds::Paused));
    assert_eq!(tell(&at, news(7, |_| {})).await, IDLE);
    assert_eq!(said(&at, "two", made(8)).await.pieces, ["echo: two"]);
}

#[tokio::test]
async fn a_message_waiting_behind_a_turn_looks_again_as_its_turn_comes() {
    let dir = temp("hub-stops-waiting");
    let asked = Asked::default();
    let hub = hub(&dir, &asked, false);
    let at = served(hub.clone()).await;
    let first = saying(&at, "hold", 5);
    reached(&asked, "s1: hold").await;
    let second = saying(&at, "behind it", 6);
    link_test_kit::eventually_async("the one behind it", Duration::from_secs(10), || {
        hub.activity.turns(THREAD) == 2
    })
    .await;
    assert_eq!(tell(&at, stopped(10)).await, ENDED);
    first.await.unwrap().1.unwrap();
    let (heard, ended) = second.await.unwrap();
    ended.unwrap();
    assert_eq!(heard.not_started, held(Holds::Stopped));
    assert!(!heard.taken, "{heard:?}");
    assert!(!all(&asked).iter().any(|a| a == "s1: behind it"));
}

#[tokio::test]
async fn a_message_brings_the_stop_its_command_never_told() {
    let dir = temp("hub-stops-brought");
    let asked = Asked::default();
    let at = served(hub(&dir, &asked, false)).await;
    let turn = saying(&at, "hold", 5);
    reached(&asked, "s1: hold").await;
    let next = Said {
        stops: Some(stopped(10)),
        ..made(11)
    };
    assert_eq!(said(&at, "instead", next).await.pieces, ["echo: instead"]);
    turn.await.unwrap().1.unwrap();
    assert!(all(&asked).contains(&"cancel s1".to_string()));
}

#[tokio::test]
async fn with_the_stops_lost_only_the_owners_new_message_starts() {
    let dir = temp("hub-stops-lost");
    let asked = Asked::default();
    let at = served(hub(&dir, &asked, false)).await;
    let lost = news(10, |news| {
        news.lost = Some(Lost {
            below: Number(10),
            told: true,
        });
    });
    assert_eq!(tell(&at, lost).await, IDLE);
    let old = said(&at, "old", made(5)).await;
    assert_eq!(old.not_started, held(Holds::Lost));
    for from in ["schedule:a1b2c3d4e5f6", "webhook:deploy"] {
        let theirs = Said {
            from: Some(from.into()),
            ..made(11)
        };
        let heard = said(&at, "theirs", theirs).await;
        assert_eq!(heard.not_started, held(Holds::Lost), "{from}");
    }
    assert_eq!(said(&at, "mine", made(11)).await.pieces, ["echo: mine"]);
}

/// A hub started again has heard of no stop, and asks for none.
#[tokio::test]
async fn a_hub_as_it_starts_knows_of_no_stop() {
    let dir = temp("hub-stops-restart");
    let asked = Asked::default();
    let at = served(hub(&dir, &asked, false)).await;
    assert_eq!(tell(&at, paused(5)).await, IDLE);
    let at = served(hub(&dir, &asked, false)).await;
    assert_eq!(said(&at, "again", made(6)).await.pieces, ["echo: again"]);
}

#[tokio::test]
async fn a_turn_that_won_t_end_is_said_to_run_still() {
    let dir = temp("hub-stops-stuck");
    let asked = Asked::default();
    let hub = hub(&dir, &asked, true).with_ending(Duration::ZERO);
    let at = served(hub).await;
    let _turn = saying(&at, "stuck", 5);
    reached(&asked, "s1: stuck").await;
    let heard = tell(&at, deleting(10)).await;
    assert_eq!(
        heard,
        Ended {
            ended: false,
            ..ENDED
        }
    );
    assert_eq!(hub_sessions(&dir)[THREAD], "s1", "nothing is erased");
    let heard = said(&at, "/stop", Said::default()).await;
    assert_eq!(
        heard.pieces,
        [
            "Asked it to stop.",
            " It hasn't stopped yet. lnk agent stop --agent hub-agent stops all of it now."
        ]
    );
}

#[tokio::test]
async fn a_deleted_conversation_is_erased_and_starts_afresh() {
    for deletes in [true, false] {
        let dir = temp("hub-stops-delete");
        let asked = Asked::default();
        let at = served(hub(&dir, &asked, deletes)).await;
        let turn = saying(&at, "hold", 5);
        reached(&asked, "s1: hold").await;
        let erased = Ended {
            erased: Some(Number(10)),
            ..ENDED
        };
        assert_eq!(tell(&at, deleting(10)).await, erased);
        turn.await.unwrap().1.unwrap();
        assert!(hub_sessions(&dir).is_empty());
        let session_deleted = all(&asked).iter().any(|a| a == "delete s1");
        assert_eq!(session_deleted, deletes);
        // The next message there starts afresh, once the deletion is over.
        let next = Said {
            stops: Some(news(11, |news| news.stopped = Number(10))),
            ..made(12)
        };
        assert_eq!(said(&at, "anew", next).await.pieces, ["echo: anew"]);
        assert_eq!(hub_sessions(&dir)[THREAD], "s2");
        // Told again, or told late of an older one, it erases nothing.
        let again = Ended {
            idle: true,
            ..erased
        };
        assert_eq!(tell(&at, deleting(10)).await, again);
        assert_eq!(tell(&at, deleting(7)).await, IDLE);
        assert_eq!(hub_sessions(&dir)[THREAD], "s2");
        let deleted = all(&asked);
        let deleted = deleted.iter().filter(|a| a.starts_with("delete "));
        assert_eq!(deleted.count(), usize::from(deletes));
    }
}

/// A hub that ends between the harness's deletion and its own leaves its
/// link to a session the harness has no more.
#[tokio::test]
async fn a_deletion_the_harness_already_made_is_finished() {
    let dir = temp("hub-stops-deleted-before");
    let sessions = crate::sessions::Sessions::at(dir.join("sessions.json"));
    sessions.begin(THREAD, "gone", None).unwrap();
    let asked = Asked::default();
    let at = served(hub(&dir, &asked, true)).await;
    let erased = Ended {
        erased: Some(Number(10)),
        gone: true,
        ..IDLE
    };
    assert_eq!(tell(&at, deleting(10)).await, erased);
    assert!(all(&asked).iter().any(|a| a == "delete gone"));
    assert!(hub_sessions(&dir).is_empty());
}

#[tokio::test]
async fn an_erasure_older_than_what_s_known_is_skipped() {
    // A newer deletion under way, and one that's over.
    let later: [News; 2] = [deleting(9), news(9, |news| news.stopped = Number(8))];
    for known in later {
        let dir = temp("hub-stops-older");
        let asked = Asked::default();
        let at = served(hub(&dir, &asked, true)).await;
        said(&at, "hello", made(1)).await;
        let next = Said {
            stops: Some(known.clone()),
            ..made(2)
        };
        said(&at, "more", next).await;
        assert_eq!(tell(&at, deleting(8)).await, IDLE);
        assert_eq!(hub_sessions(&dir)[THREAD], "s1", "{known:?}");
        assert!(!all(&asked).iter().any(|a| a == "delete s1"));
    }
}

#[tokio::test]
async fn a_deletion_erases_the_portable_history() {
    let dir = temp("hub-stops-history");
    let asked = Asked::default();
    link_harness_contract::harness::continuation::Context::configure(
        &dir,
        "example",
        &contract::Settings::default(),
    )
    .unwrap();
    let hub = hub(&dir, &asked, false).with_continuity(&dir).unwrap();
    let at = served(hub.clone()).await;
    said(&at, "a secret", made(1)).await;
    let archive = hub.continuity.as_ref().unwrap();
    assert_eq!(archive.threads(), [THREAD]);
    assert_eq!(tell(&at, deleting(10)).await.erased, Some(Number(10)));
    assert!(archive.threads().is_empty());
    assert!(archive.session(THREAD).unwrap().is_none());
    let logs = link_harness_contract::harness::continuation::folder(&dir).join("conversations");
    assert_eq!(std::fs::read_dir(logs).unwrap().count(), 0);
}
