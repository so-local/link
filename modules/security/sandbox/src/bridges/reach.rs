//! What a call's caller may reach: asked of its keeper as the call comes,
//! and again once you've answered its question, since you may have taken it
//! away meanwhile.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Instant;

use link_sandbox_client::grants::Authority;
use tokio::sync::OnceCell;

type Asks = dyn Fn() -> anyhow::Result<Authority> + Send + Sync;

/// A caller's reach, by the ID its calls are proved as.
#[derive(Clone)]
pub struct Reach {
    asks: Arc<Asks>,
    readings: Arc<Readings>,
    /// When it was made, before it was first asked.
    since: Instant,
}

/// One caller's questions, asked of its keeper one at a time. Those that
/// come while one is asked take the next one's answer together: it began
/// after each of them came, so it's as new as one of their own. An answer
/// is dropped with those who waited for it, and never given to a question
/// that comes after it began.
#[derive(Default)]
struct Readings {
    asking: tokio::sync::Mutex<()>,
    /// The next one's answer, once it's asked.
    next: Mutex<Arc<OnceCell<Result<Authority, String>>>>,
}

/// Each caller's readings, by its ID and sandbox, while a call of its
/// holds them.
static CALLERS: Mutex<BTreeMap<(String, String), Weak<Readings>>> = Mutex::new(BTreeMap::new());

impl Reach {
    /// `caller`'s, from `sandbox`.
    pub fn of(caller: &str, sandbox: &str) -> Self {
        let (caller, sandbox) = (caller.to_string(), sandbox.to_string());
        let mut callers = CALLERS.lock().unwrap_or_else(PoisonError::into_inner);
        callers.retain(|_, readings| readings.strong_count() > 0);
        let key = (caller.clone(), sandbox.clone());
        let readings = callers
            .get(&key)
            .and_then(Weak::upgrade)
            .unwrap_or_default();
        callers.insert(key, Arc::downgrade(&readings));
        Self {
            asks: Arc::new(move || Authority::of(&caller, &sandbox)),
            readings,
            since: Instant::now(),
        }
    }

    /// What `asks` answers each time.
    pub fn asking(asks: impl Fn() -> anyhow::Result<Authority> + Send + Sync + 'static) -> Self {
        Self {
            asks: Arc::new(asks),
            readings: Arc::default(),
            since: Instant::now(),
        }
    }

    /// No later than when it was first asked: what that answered is no
    /// newer.
    pub fn since(&self) -> Instant {
        self.since
    }

    /// What it is now ([`Authority::of`]), or why none could be learned: no
    /// keeper answers for the caller, or its keeper failed, as a module
    /// built from other sources than this bridge does. Said on stderr too.
    /// Asked together with those that wait at once ([`Readings`]).
    pub async fn now(&self) -> Result<Authority, String> {
        let next = |readings: &Readings| {
            let next = readings.next.lock();
            next.unwrap_or_else(PoisonError::into_inner).clone()
        };
        let mine = next(&self.readings);
        let answer = mine.get_or_init(|| async {
            let _asking = self.readings.asking.lock().await;
            // Whoever comes from here on waits for one that begins later.
            *self
                .readings
                .next
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Arc::default();
            self.ask().await
        });
        answer.await.clone()
    }

    async fn ask(&self) -> Result<Authority, String> {
        let asks = self.asks.clone();
        let why = match tokio::task::spawn_blocking(move || asks()).await {
            Ok(Ok(authority)) => return Ok(authority),
            Ok(Err(err)) => format!("{err:#}"),
            Err(err) => format!("asking what a caller may reach: {err}"),
        };
        link_format::daemon::warn!("{why}");
        Err(why)
    }

    /// Whether it still covers `what` as `covers` says, asked again before a
    /// call that waited is made: why not, for the caller, where it doesn't.
    /// A keeper that doesn't answer is given up on soon.
    pub async fn still(
        &self,
        what: &str,
        covers: impl Fn(&Authority) -> bool,
    ) -> Result<(), String> {
        let now = match tokio::time::timeout(crate::constants::REACH_AGAIN, self.now()).await {
            Ok(now) => now,
            Err(_) => Err("its keeper didn't answer in time: try again".into()),
        };
        match now {
            Ok(authority) if covers(&authority) => Ok(()),
            Ok(_) => Err(format!(
                "{what} was taken from this sandbox while this waited, so nothing ran: ask \
                 your owner to grant it again"
            )),
            Err(why) => Err(format!(
                "nothing ran, as Link couldn't check that {what} is still granted: {why}"
            )),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::Path;
    use std::time::Duration;

    /// The reach of a caller of `sandbox` that has `granted` until the next
    /// question waits in `dir`, and `left` from then on, before that
    /// question is answered yes. The thread ends once it is, with the
    /// question's ID. Someone is here to answer for as long as the reach
    /// is held, past the answer, as an owner's terminal is: the question is
    /// out before who is here is read, so leaving on answering could have
    /// it taken for no one's.
    #[expect(clippy::disallowed_methods, reason = "waits for a question's file")]
    pub(crate) fn changed_while_asked(
        dir: &Path,
        sandbox: &str,
        granted: Authority,
        left: Authority,
    ) -> (Reach, std::thread::JoinHandle<link_interactions::RequestId>) {
        let now = Arc::new(Mutex::new(granted));
        let (dir, taking) = (dir.to_path_buf(), now.clone());
        // Someone is here to answer.
        let store = crate::bridges::asks::presences(&dir).unwrap();
        let here = store.presence(&format!("sandbox:{sandbox}"), None).unwrap();
        let answering = std::thread::spawn(move || {
            for _ in 0..1500 {
                if let Some(ask) = crate::bridges::asks::waiting(&dir).unwrap().first() {
                    *taking.lock().unwrap() = left;
                    let said =
                        crate::bridges::asks::answer(&dir, &ask.response_code, true).unwrap();
                    assert!(crate::bridges::asks::counts(&said));
                    return ask.question.id.clone();
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            panic!("nothing was asked");
        });
        let reach = Reach::asking(move || {
            let _here = &here;
            Ok(now.lock().unwrap().clone())
        });
        (reach, answering)
    }

    /// Whether the yes to question `id`, in `dir`, may still be used.
    pub(crate) fn still_yes(dir: &Path, id: &link_interactions::RequestId) -> bool {
        let store = crate::bridges::asks::presences(dir).unwrap();
        let everyones =
            link_interactions::questions::Questions::everyones(store.approvals()).unwrap();
        let mut open = everyones.iter().flat_map(|its| its.list().unwrap());
        open.any(|open| open.asked.question().id == *id)
    }

    /// An agent granted `tools`, and pages on `hosts`.
    pub(crate) fn agent(tools: &[&str], hosts: &[&str]) -> Authority {
        let owned = |names: &[&str]| names.iter().map(|name| name.to_string()).collect();
        Authority::Agent(link_sandbox_client::grants::Current {
            tools: owned(tools),
            browser: (!hosts.is_empty()).then(|| owned(hosts)),
            ..Default::default()
        })
    }

    /// A keeper that never answers holds a call only so long.
    #[tokio::test]
    async fn a_keeper_that_hangs_is_waited_for_so_long() {
        let (held, hangs) = std::sync::mpsc::channel::<()>();
        let hangs = Mutex::new(hangs);
        let reach = Reach::asking(move || {
            // Ends once the test does.
            Err(hangs.lock().unwrap().recv().unwrap_err().into())
        });
        let still = reach.still("tool gh", |_| true);
        let why = tokio::time::timeout(Duration::from_secs(30), still)
            .await
            .expect("the refusal came")
            .unwrap_err();
        drop(held);
        assert!(why.contains("didn't answer in time"), "{why}");
    }

    /// Questions that come while one is asked share the next answer, which
    /// began after they came: a grant taken before them is never in it, and
    /// one that comes later is asked for itself.
    #[tokio::test]
    async fn questions_that_wait_share_the_next_answer() {
        let (began, mut begun) = tokio::sync::mpsc::unbounded_channel();
        let (go, gate) = std::sync::mpsc::channel::<()>();
        let gate = Mutex::new(gate);
        let granted = Arc::new(Mutex::new(agent(&["gh"], &[])));
        let now = granted.clone();
        let reach = Reach::asking(move || {
            // Read as it begins, whatever changes before it answers.
            let read = now.lock().unwrap().clone();
            began.send(())?;
            gate.lock().unwrap().recv()?;
            Ok(read)
        });
        let ask = || {
            let reach = reach.clone();
            tokio::spawn(async move { reach.now().await.unwrap() })
        };
        let first = ask();
        begun.recv().await.unwrap();
        // Taken away while the first is read: nobody after it is told of it.
        *granted.lock().unwrap() = agent(&[], &[]);
        let waiting: Vec<_> = (0..22).map(|_| ask()).collect();
        // On this one thread, each has come once they've all had a turn.
        for _ in 0..50 {
            tokio::task::yield_now().await;
        }
        // Let through however many are asked, to be counted.
        for _ in 0..=24 {
            go.send(()).unwrap();
        }
        assert_eq!(first.await.unwrap(), agent(&["gh"], &[]));
        for one in waiting {
            assert_eq!(one.await.unwrap(), agent(&[], &[]));
        }
        let mut asked = || std::iter::from_fn(|| begun.try_recv().ok()).count();
        assert_eq!(asked(), 1, "asked for all that waited");
        ask().await.unwrap();
        assert_eq!(asked(), 1, "asked again for one that came later");
    }

    /// Only one caller's own questions are asked together, from one
    /// sandbox, and nothing of them is held once they're gone.
    #[test]
    fn a_callers_readings_are_its_own() {
        let one = Reach::of("reachtest1", "a");
        let same = Reach::of("reachtest1", "a");
        assert!(Arc::ptr_eq(&one.readings, &same.readings));
        for (caller, sandbox) in [("reachtest2", "a"), ("reachtest1", "b")] {
            let other = Reach::of(caller, sandbox);
            assert!(!Arc::ptr_eq(&one.readings, &other.readings));
        }
        drop((one, same));
        let _other = Reach::of("reachtest2", "a");
        let callers = CALLERS.lock().unwrap();
        assert!(!callers.contains_key(&("reachtest1".into(), "a".into())));
    }

    /// A keeper that can't answer after a question lets nothing through.
    #[tokio::test]
    async fn a_reach_that_cant_be_asked_again_covers_nothing() {
        let reach = Reach::asking(|| anyhow::bail!("its keeper is gone"));
        let why = reach.still("tool gh", |_| true).await.unwrap_err();
        assert!(why.contains("its keeper is gone"), "{why}");
    }
}
