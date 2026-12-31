//! How a message waits for its conversation's turn to end ([`Wait`]).

use super::LOOK_EVERY;

/// The longest a waiting message goes without looking for a turn another
/// process runs to end.
const LOOK_AT_MOST: std::time::Duration = std::time::Duration::from_secs(1);

/// The waits of a message for the conversation's turn to end, between
/// tries to take it. A turn of this harness wakes it as it ends. Another
/// process's is looked for, less often each time, since each look is a
/// write to the store.
pub(super) struct Wait(std::time::Duration);

impl Wait {
    pub(super) fn new() -> Self {
        Self(LOOK_EVERY)
    }

    /// Waits until `ended`, or for as long as this wait goes.
    pub(super) async fn next(
        &mut self,
        ended: std::pin::Pin<&mut tokio::sync::futures::Notified<'_>>,
    ) {
        if tokio::time::timeout(self.0, ended).await.is_err() {
            self.0 = (self.0 * 2).min(LOOK_AT_MOST);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    /// A message waiting for another process's turn looks for its end
    /// about once a second, each look a write to the store, and one
    /// waiting for this harness's own is woken as it ends. Both by a
    /// clock that moves only as they wait.
    #[tokio::test(start_paused = true)]
    async fn a_waiting_message_looks_seldom_and_wakes_at_once() {
        let marks = Marks::default();
        let agent = Agent::new("main").unwrap();
        let thread = Thread::new("telegram:42").unwrap();
        let end = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
        let (mut waits, mut looks) = (Wait::new(), 0);
        while tokio::time::Instant::now() < end {
            looks += 1;
            waits.next(std::pin::pin!(marks.waiting())).await;
        }
        assert!(looks <= 65, "looked {looks} times in a minute");
        let mut ended = std::pin::pin!(marks.waiting());
        ended.as_mut().enable();
        // Ended between the look and the wait.
        marks.release(&agent, &thread);
        let asked = tokio::time::Instant::now();
        waits.next(ended).await;
        assert_eq!(tokio::time::Instant::now(), asked, "it waited on the clock");
    }

    /// A harness whose agent's conversation another turn, `other`, holds.
    fn held(name: &str) -> (link_test_kit::TempDir, Harness, Agent, Thread) {
        let root = link_test_kit::TempDir::new(name);
        let agent = Agent::new("main").unwrap();
        let mut agents = Agents::default();
        let files = crate::agent::Folder::flat(&root.join("files"));
        agents.add(agent.clone(), root.join("home"), files);
        let store = Arc::new(crate::store::Files::new(agents.clone()));
        let thread = Thread::new("telegram:42").unwrap();
        std::fs::create_dir(root.join("home")).unwrap();
        store.set_config(&agent, &Config::default()).unwrap();
        let first = Event {
            seq: 1,
            at: event::now(),
            ..Event::user("First.")
        };
        store.append(&agent, &thread, &first, &[]).unwrap();
        store.take_turn(&agent, &thread, "other").unwrap();
        (root, Harness::new(agents, store).unwrap(), agent, thread)
    }

    /// A message that comes as a turn that has answered looks for one last
    /// time is that turn's where the look read it, and is never told it
    /// has a turn of its own; one that comes after the look has one.
    #[tokio::test]
    async fn a_message_as_a_turn_ends_is_one_turns_alone() {
        for (looked_through, own) in [(2, false), (1, true)] {
            let (_root, harness, agent, thread) = held("one-turns-alone");
            // The other turn has answered, and hasn't looked yet.
            harness.compacting.mark(&agent, &thread);
            let (pieces, _heard) = mpsc::channel(8);
            let (begin, mut begun) = tokio::sync::oneshot::channel();
            let message = Event::user("And this.");
            let asking =
                harness.ask_told(&agent, &thread, message, pieces, Some(begin), None, None);
            let looking = async {
                let written = || harness.events(&agent, &thread).unwrap().len() == 2;
                link_test_kit::wait::eventually_async(
                    "the message written",
                    std::time::Duration::from_secs(10),
                    written,
                )
                .await;
                assert!(begun.try_recv().is_err(), "nothing is known of it yet");
                harness.compacting.looked(&agent, &thread, looked_through);
                match own {
                    true => (&mut begun).await.expect("a turn of its own"),
                    // It read the message, so goes on and answers it.
                    false => harness.compacting.release(&agent, &thread),
                }
            };
            tokio::pin!(asking);
            match own {
                true => tokio::select! {
                    asked = &mut asking => panic!("{asked:?}"),
                    () = looking => {}
                },
                false => {
                    let (asked, ()) = tokio::join!(asking, looking);
                    assert_eq!(asked.unwrap(), Asked::Steered);
                    assert!(begun.await.is_err(), "never a turn of its own");
                }
            }
        }
    }

    /// A message waits for a turn's end as [`Wait`] says, and the end of
    /// one in this harness wakes it at once: by a clock that moves only
    /// as both wait, it takes its turn the moment the other ends.
    #[tokio::test(start_paused = true)]
    async fn a_waiting_message_has_its_turn_as_the_other_ends() {
        let (_root, harness, agent, thread) = held("woken");
        harness.compacting.mark(&agent, &thread);
        harness.compacting.looked(&agent, &thread, 1);
        let (pieces, _heard) = mpsc::channel(8);
        let (begin, begun) = tokio::sync::oneshot::channel();
        let message = Event::user("And this.");
        let asking = async {
            let asked = harness
                .ask_told(&agent, &thread, message, pieces, Some(begin), None, None)
                .await;
            (asked, tokio::time::Instant::now())
        };
        let ending = async {
            begun.await.expect("a turn of its own");
            // Between two of its looks, by then a second apart.
            #[expect(clippy::disallowed_methods, reason = "a paused clock's")]
            tokio::time::sleep(std::time::Duration::from_millis(7_777)).await;
            harness.end_lease(&agent, &thread, "other");
            tokio::time::Instant::now()
        };
        let ((asked, took), ended) = tokio::join!(asking, ending);
        assert!(asked.is_err(), "it has no model to ask: {asked:?}");
        assert_eq!(took, ended, "it waited past the other's end");
    }
}
