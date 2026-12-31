//! The room every agent's large requests are parsed in: one budget of
//! bytes for the whole bridge, since a request's JSON takes many times its
//! length in memory while it's read. One agent has one of them in it at a
//! time, or arriving, so it never takes the room from another, and an
//! ordinary request waits for none of them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use super::BODY_TIMEOUT;
use link_format::WithinExt;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::sync::{OwnedMutexGuard, OwnedSemaphorePermit, Semaphore};

/// The bytes of requests parsed at once: two of the largest.
const BYTES: usize = 2 * super::MAX_BODY;
/// The most a request is that waits for no room.
const ORDINARY: usize = 1024 * 1024;
/// How long a request waits for its room before it's answered busy.
const WAIT: Duration = Duration::from_secs(30);

/// What a request that found no room in time is told: with a 503, since
/// nothing was done with it and it can be asked again.
pub(in crate::bridge) const BUSY: &str = "busy with other large requests: try again";

/// A budget of bytes requests are parsed in.
pub(in crate::bridge) struct Room {
    left: Arc<Semaphore>,
    bytes: usize,
    wait: Duration,
    /// The longest request that needs no room: it's read as soon as it's
    /// here.
    ordinary: usize,
    /// Each asker's queue, while one of its large requests is in it.
    queues: Mutex<HashMap<Whose, Weak<tokio::sync::Mutex<()>>>>,
    /// The work done at once, off the async runtime, on requests that need
    /// no room: as much as the machine has cores for.
    cores: Arc<Semaphore>,
}

/// Whose request it is, an agent's by its ID: large ones of the same take
/// turns, whichever route each is on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Whose(pub String);

/// No room in time ([`BUSY`]).
#[derive(Debug)]
pub(in crate::bridge) struct Busy;

impl std::fmt::Display for Busy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(BUSY)
    }
}

impl std::error::Error for Busy {}

impl Room {
    pub(in crate::bridge) fn new(bytes: usize, wait: Duration, ordinary: usize) -> Self {
        Self {
            left: Arc::new(Semaphore::new(bytes)),
            bytes,
            wait,
            ordinary,
            queues: Mutex::default(),
            cores: Arc::new(Semaphore::new(
                // One that can't be counted works on one at a time.
                std::thread::available_parallelism().map_or(1, usize::from),
            )),
        }
    }

    /// The bridge's own, which every route shares.
    pub(in crate::bridge) fn shared() -> &'static Room {
        #[cfg(test)]
        if let Ok(room) = TEST_ROOM.try_with(|room| *room) {
            return room;
        }
        static SHARED: std::sync::LazyLock<Room> =
            std::sync::LazyLock::new(|| Room::new(BYTES, WAIT, ORDINARY));
        &SHARED
    }

    /// What `parse` makes of `body` once there's room for all of it, held
    /// until it's done. The body has arrived by then, so a program slow to
    /// send holds none of it, and nothing here waits for anyone while it
    /// holds some.
    #[cfg(test)]
    pub(in crate::bridge) async fn parse<T: Send + 'static>(
        &self,
        turn: Turn,
        body: Vec<u8>,
        parse: impl FnOnce(Vec<u8>) -> T + Send + 'static,
    ) -> anyhow::Result<T> {
        self.enter(turn, body.len()).await?.run(body, parse).await
    }

    /// The turn of a request of `bytes` of `whose`, had before its body is
    /// read: a caller's large ones arrive one at a time, however many it
    /// sends, and one slow to arrive holds up its own caller's alone.
    pub(in crate::bridge) async fn turn(&self, whose: &Whose, bytes: usize) -> Result<Turn, Busy> {
        if bytes <= self.ordinary {
            return Ok(Turn(None));
        }
        let turn = self.queue(whose).lock_owned();
        match tokio::time::timeout(self.wait, turn).await {
            Ok(turn) => Ok(Turn(Some(turn))),
            Err(_) => Err(Busy),
        }
    }

    /// Room for a request of `bytes` that has had its `turn` and has
    /// arrived, held until what this gives, and the work it runs, are done
    /// with.
    pub(in crate::bridge) async fn enter(&self, turn: Turn, bytes: usize) -> Result<Held, Busy> {
        if bytes <= self.ordinary {
            return Ok(Held {
                place: Err(self.cores.clone()),
                bytes,
            });
        }
        // One larger than all of it takes all of it.
        let room = u32::try_from(bytes.min(self.bytes)).unwrap_or(u32::MAX);
        let permit = self.left.clone().acquire_many_owned(room);
        match tokio::time::timeout(self.wait, permit).await {
            Ok(Ok(permit)) => Ok(Held {
                place: Ok(Arc::new(Place {
                    _permit: permit,
                    _turn: turn,
                })),
                bytes,
            }),
            // It's never closed, so this is the wait's end.
            Ok(Err(_)) | Err(_) => Err(Busy),
        }
    }

    /// The queue `whose` large requests take their turns in, made for the
    /// first of them and gone with the last.
    fn queue(&self, whose: &Whose) -> Arc<tokio::sync::Mutex<()>> {
        let mut queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
        queues.retain(|_, queue| queue.strong_count() > 0);
        let queue = queues
            .get(whose)
            .and_then(Weak::upgrade)
            .unwrap_or_default();
        queues.insert(whose.clone(), Arc::downgrade(&queue));
        queue
    }
}

/// Takes in the `left` bytes of a body that won't be read, keeping none, so
/// its program has sent them all and reads what it's told.
pub(in crate::bridge) async fn unread<S: AsyncRead + Unpin>(client: &mut S, left: usize) {
    let mut body = client.take(left as u64);
    let mut nowhere = tokio::io::sink();
    let taking = tokio::io::copy(&mut body, &mut nowhere);
    // One that stops sending, or is gone, is told all the same.
    drop(tokio::time::timeout(BODY_TIMEOUT, taking).await);
}

/// A large request's turn among its caller's own; none for an ordinary one.
#[derive(Debug, Default)]
pub(in crate::bridge) struct Turn(
    #[expect(dead_code, reason = "held")] Option<OwnedMutexGuard<()>>,
);

/// What a large request holds, given back together.
#[derive(Debug)]
struct Place {
    _permit: OwnedSemaphorePermit,
    _turn: Turn,
}

/// A request's place in the [`Room`].
#[derive(Debug)]
pub(in crate::bridge) struct Held {
    /// Its place, or, for an ordinary one, where its work waits for a core.
    place: Result<Arc<Place>, Arc<Semaphore>>,
    bytes: usize,
}

impl Held {
    /// `work` done on `input`, which it owns and so can drop as soon as
    /// it's read: off the async runtime for a long request, its room kept
    /// though its caller leaves.
    pub(in crate::bridge) async fn run<I: Send + 'static, T: Send + 'static>(
        &self,
        input: I,
        work: impl FnOnce(I) -> T + Send + 'static,
    ) -> anyhow::Result<T> {
        if self.bytes <= OFF_RUNTIME {
            return Ok(work(input));
        }
        let (place, core) = match &self.place {
            Ok(place) => (Some(place.clone()), None),
            Err(cores) => (None, Some(cores.clone().acquire_owned().await?)),
        };
        tokio::task::spawn_blocking(move || {
            let done = work(input);
            drop((place, core));
            done
        })
        .await
        .within("reading the request")
    }
}

/// The most a request is that's read in place. The threads that carry
/// every agent's answers are few, so while one works on a request what it
/// carries waits: past this each step of the work takes several times the
/// 40 us a handover to another thread does.
const OFF_RUNTIME: usize = 64 * 1024;

#[cfg(test)]
tokio::task_local! {
    /// The room a test's call finds, in place of the bridge's own.
    pub(in crate::bridge) static TEST_ROOM: &'static Room;
}

#[cfg(test)]
pub(in crate::bridge) mod tests {
    use super::*;

    /// A room that's full for good: its every byte held.
    pub(in crate::bridge) fn full() -> &'static Room {
        let room = Room::new(8, Duration::from_millis(10), 0);
        room.left.forget_permits(8);
        Box::leak(Box::new(room))
    }

    /// Requests are parsed together only while their bytes fit, whichever
    /// agent sent them; one gives its room back once it's parsed.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn requests_parsed_at_once_fit_the_room() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        const LONG: usize = OFF_RUNTIME + 1;
        let room = Arc::new(Room::new(2 * LONG, Duration::from_secs(20), 0));
        let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let calls: Vec<_> = (0..8)
            .map(|agent| {
                let (room, now, most) = (room.clone(), now.clone(), most.clone());
                tokio::spawn(async move {
                    let parse = move |body: Vec<u8>| {
                        most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                        // Work a parse does, while others would start.
                        let sum: usize = body.iter().map(|b| usize::from(*b)).sum();
                        now.fetch_sub(1, Ordering::SeqCst);
                        sum
                    };
                    let turn = room
                        .turn(&Whose(format!("agent-{agent}")), LONG)
                        .await
                        .unwrap();
                    room.parse(turn, vec![1; LONG], parse).await.unwrap()
                })
            })
            .collect();
        for call in calls {
            assert_eq!(call.await.unwrap(), LONG);
        }
        assert!(most.load(Ordering::SeqCst) <= 2, "{most:?} at once");
        assert_eq!(room.left.available_permits(), 2 * LONG);
    }

    /// Requests that need no room are worked on together only as far as the
    /// machine has cores, so many at once take no thread each.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn ordinary_requests_share_the_cores() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NOW: AtomicUsize = AtomicUsize::new(0);
        static MOST: AtomicUsize = AtomicUsize::new(0);
        const LONG: usize = OFF_RUNTIME + 1;
        let mut room = Room::new(8, Duration::from_secs(20), 1 << 20);
        room.cores = Arc::new(Semaphore::new(2));
        let room = Arc::new(room);
        let calls: Vec<_> = (0..16)
            .map(|_| {
                let room = room.clone();
                tokio::spawn(async move {
                    let parse = |body: Vec<u8>| {
                        MOST.fetch_max(NOW.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                        let sum: usize = body.iter().map(|b| usize::from(*b)).sum();
                        NOW.fetch_sub(1, Ordering::SeqCst);
                        sum
                    };
                    room.parse(Turn(None), vec![1; LONG], parse).await.unwrap()
                })
            })
            .collect();
        for call in calls {
            assert_eq!(call.await.unwrap(), LONG);
        }
        let most = MOST.load(Ordering::SeqCst);
        assert!(most <= 2, "{most} at once");
        assert_eq!(room.cores.available_permits(), 2);
    }

    /// A request that finds no room is told it's busy, and one larger
    /// than the room takes all of it instead of waiting for good.
    #[tokio::test]
    async fn a_request_with_no_room_is_busy() {
        let busy = full().parse(Turn(None), vec![1], |_| ()).await.unwrap_err();
        assert!(busy.is::<Busy>(), "{busy:#}");
        let room = Room::new(2, Duration::from_millis(10), 0);
        assert_eq!(
            room.parse(Turn(None), vec![1; 9], |body| body.len())
                .await
                .unwrap(),
            9
        );
    }

    /// Every route parses in the room, and answers one it has none for
    /// with a 503 in the sandbox's words, as a call that can be asked
    /// again: a provider's native API, a local runtime's, and an action.
    #[tokio::test]
    async fn every_route_turns_a_request_away_when_the_room_is_full() {
        use tokio::io::AsyncReadExt;
        let counter = crate::bridge::usage::Counter::new();
        let runtime = link_test_kit::Held::loopback();
        let port = runtime.address().port();
        let _listening = runtime.listener();
        let head = |path: &str| format!("POST {path} HTTP/1.1\r\nContent-Length: 2\r\n\r\n");
        for route in ["hosted", "local", "action"] {
            let (mut program, wire) = tokio::io::duplex(4096);
            let wire = link_sandbox_route::Unsaid(wire);
            let served = TEST_ROOM.scope(full(), async {
                match route {
                    "hosted" => {
                        let head = head("/_link/model/v1/messages");
                        let head = super::super::tests::wired(head.as_bytes());
                        let key = super::super::tests::key("anthropic");
                        let pool = link_sandbox_route::pool::Pool::<tokio::io::DuplexStream>::new();
                        let connect = |_| async { anyhow::bail!("dialed with no room") };
                        super::super::relay_to(
                            wire,
                            &head,
                            b"{}".to_vec(),
                            &key,
                            false,
                            &pool,
                            crate::bridge::WayOut::new(&Default::default(), "direct"),
                            &counter,
                            connect,
                        )
                        .await
                    }
                    route => {
                        let head = head(match route {
                            "local" => "/v1/chat/completions",
                            _ => "/_link/model/chat",
                        });
                        crate::bridge::local::relay_request(
                            wire,
                            head.as_bytes(),
                            b"{}".to_vec(),
                            port,
                            &crate::bridge::turns::NOBODY,
                            None,
                            &counter,
                        )
                        .await
                    }
                }
            });
            let served = tokio::time::timeout(Duration::from_secs(10), served);
            let why = served.await.expect(route).unwrap_err();
            assert!(why.to_string().contains(BUSY), "{route}: {why:#}");
            let mut answer = String::new();
            program.read_to_string(&mut answer).await.unwrap();
            assert!(answer.starts_with("HTTP/1.1 503 "), "{route}: {answer}");
            let said = format!("Link's sandbox: {BUSY}\n");
            assert!(answer.ends_with(&said), "{route}: {answer}");
        }
        assert_eq!(counter.now().requests, 0);
    }

    /// One agent with its every call a large one waits for itself alone:
    /// another's ordinary call goes at once, and its large one finds room.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn one_agent_never_keeps_anothers_calls_waiting() {
        const LONG: usize = 2 * ORDINARY;
        let room = Arc::new(Room::new(2 * LONG, Duration::from_secs(20), ORDINARY));
        let agent = |name: &str| Whose(name.into());
        let entered = async |whose: Whose, bytes: usize| {
            let turn = room.turn(&whose, bytes).await?;
            room.enter(turn, bytes).await
        };
        let held = entered(agent("loud"), LONG).await.unwrap();
        let queued: Vec<_> = (0..31)
            .map(|_| {
                let (room, loud) = (room.clone(), agent("loud"));
                tokio::spawn(async move {
                    let turn = room.turn(&loud, LONG).await.unwrap();
                    room.enter(turn, LONG).await.is_ok()
                })
            })
            .collect();
        for bytes in [9, LONG] {
            let quiet = entered(agent("quiet"), bytes);
            let quiet = tokio::time::timeout(Duration::from_secs(5), quiet).await;
            drop(quiet.expect("another agent's call waited").unwrap());
        }
        // Its own go one after another once it lets go.
        drop(held);
        for queued in queued {
            assert!(queued.await.unwrap());
        }
        assert_eq!(room.left.available_permits(), 2 * LONG);
        drop(room.queue(&agent("quiet")));
        assert_eq!(
            room.queues.lock().unwrap().len(),
            1,
            "queues are left behind"
        );
    }

    /// Work longer than a handover leaves the threads that carry answers,
    /// and shorter work stays.
    #[tokio::test]
    async fn long_work_leaves_the_threads_that_carry_answers() {
        let here = std::thread::current().id();
        let room = Room::new(8, Duration::from_secs(1), 1 << 20);
        for (bytes, stays) in [(10_000, true), (100_000, false), (1 << 20, false)] {
            let turn = room.turn(&Whose("one".into()), bytes).await.unwrap();
            let there = room.parse(turn, vec![1; bytes], |_| std::thread::current().id());
            assert_eq!(there.await.unwrap() == here, stays, "{bytes}");
        }
    }
}
