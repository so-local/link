use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering},
};

use tokio::time::sleep;

use super::*;

const SECOND: Duration = Duration::from_secs(1);

fn text(text: &str) -> Progress {
    Progress {
        text: text.into(),
        ..Progress::default()
    }
}

/// What was shown, and when. After the second, the connection says to
/// `wait`.
#[derive(Default)]
struct Looks {
    seen: Vec<(Instant, String)>,
    wait: Option<Duration>,
}

impl Shows for Looks {
    async fn show(&mut self, so_far: String) -> Option<Duration> {
        self.seen.push((Instant::now(), so_far));
        self.wait.filter(|_| self.seen.len() == 2)
    }
}

/// A hint that takes 2 seconds, or that never ends, adds nothing to the
/// answer's time, and the agent is asked at once.
#[tokio::test(start_paused = true)]
async fn a_slow_hint_adds_no_time() {
    for takes in [2 * SECOND, Duration::MAX / 4] {
        let start = Instant::now();
        let (_progress, seen) = watch::channel(Progress::default());
        let asked = Mutex::new(None);
        let asking = async {
            *asked.lock().unwrap() = Some(Instant::now());
            sleep(SECOND).await;
            "hello"
        };
        let hints = hints(4 * SECOND, seen.clone(), true, || sleep(takes));
        let answer = answering(asking, seen, Some(SECOND), hints, &mut Looks::default()).await;
        assert_eq!(answer, "hello");
        assert_eq!(*asked.lock().unwrap(), Some(start));
        assert_eq!(Instant::now(), start + SECOND);
    }
}

/// The first word comes after 10 seconds: shown at once, and the wait for
/// it wakes only to hint. Then the answer so far is shown once a second,
/// and later when the connection said to wait.
#[tokio::test(start_paused = true)]
async fn it_waits_for_the_first_word_and_then_its_timer() {
    let start = Instant::now();
    let (progress, seen) = watch::channel(Progress::default());
    let asking = async {
        sleep(10 * SECOND).await;
        progress.send_replace(text("Hel"));
        sleep(SECOND / 2).await;
        progress.send_replace(text("Hello"));
        sleep(6 * SECOND).await;
    };
    let hinted = AtomicUsize::new(0);
    let hints = hints(4 * SECOND, seen.clone(), true, || async {
        hinted.fetch_add(1, Ordering::Relaxed);
    });
    let mut looks = Looks {
        wait: Some(3 * SECOND),
        ..Looks::default()
    };
    let mut woken = 0;
    {
        let mut answering = pin!(answering(asking, seen, Some(SECOND), hints, &mut looks));
        std::future::poll_fn(|cx| {
            woken += 1;
            answering.as_mut().poll(cx)
        })
        .await;
    }
    let looks: Vec<(u64, &str)> = looks
        .seen
        .iter()
        .map(|(at, so_far)| (at.duration_since(start).as_secs(), &**so_far))
        .collect();
    assert_eq!(
        looks,
        [
            (10, "Hel"),
            (11, "Hello"),
            (14, "Hello"),
            (15, "Hello"),
            (16, "Hello")
        ]
    );
    // At 0, 4 and 8 seconds, and never once the answer shows.
    assert_eq!(hinted.load(Ordering::Relaxed), 3);
    assert!(woken < 20, "woken {woken} times");
}

/// An answer that isn't shown as it comes is hinted at until its end, and
/// never shown before it.
#[tokio::test(start_paused = true)]
async fn an_answer_not_streamed_is_hinted_at_to_its_end() {
    let (progress, seen) = watch::channel(Progress::default());
    let asking = async {
        progress.send_replace(text("Hel"));
        sleep(10 * SECOND).await;
    };
    let hinted = AtomicUsize::new(0);
    let hints = hints(4 * SECOND, seen.clone(), false, || async {
        hinted.fetch_add(1, Ordering::Relaxed);
    });
    let mut looks = Looks::default();
    answering(asking, seen, None, hints, &mut looks).await;
    assert!(looks.seen.is_empty(), "shown before its end");
    assert_eq!(hinted.load(Ordering::Relaxed), 3);
}

/// Reactions on a message go on and off in order, however slow each is,
/// and the message's turn waits for none of them.
#[tokio::test(start_paused = true)]
async fn slow_reactions_are_aside_and_in_order() {
    let start = Instant::now();
    let reacted = std::sync::Arc::new(Mutex::new(Vec::new()));
    let mut marks = Marks::default();
    let seen = reacted.clone();
    marks.begin(Some("eyes".into()), move |on, name| {
        let seen = seen.clone();
        async move {
            sleep(30 * SECOND).await;
            seen.lock().unwrap().push((on, name));
        }
    });
    marks.end(Some("wave".into()), false).await;
    assert_eq!(Instant::now(), start);
    assert_eq!(*reacted.lock().unwrap(), []);
    sleep(91 * SECOND).await;
    let expected = [(true, "eyes"), (true, "wave"), (false, "eyes")];
    let expected = expected.map(|(on, name)| (on, name.to_string()));
    assert_eq!(*reacted.lock().unwrap(), expected);
}

/// While one look takes a minute (the chat's service says to wait), the
/// agent is still heard, and the next look is the newest text.
#[tokio::test(start_paused = true)]
async fn a_slow_look_never_holds_up_the_agent() {
    struct Slow(Vec<String>);
    impl Shows for Slow {
        async fn show(&mut self, so_far: String) -> Option<Duration> {
            self.0.push(so_far);
            sleep(60 * SECOND).await;
            None
        }
    }
    let start = Instant::now();
    let (progress, seen) = watch::channel(Progress::default());
    let asking = async {
        for so_far in ["a", "ab", "abc", "abcd"] {
            progress.send_replace(text(so_far));
            sleep(20 * SECOND).await;
        }
        Instant::now()
    };
    let mut slow = Slow(Vec::new());
    let hints = std::future::pending();
    let ended = answering(asking, seen, Some(SECOND), hints, &mut slow).await;
    assert_eq!(ended, start + 80 * SECOND);
    assert_eq!(slow.0, ["a", "abcd"]);
    assert_eq!(
        Instant::now(),
        start + 121 * SECOND,
        "the last look was cut off"
    );
}
