//! The work a chat's people started, which ends once the agent isn't
//! shared with it.
use link_connection_contract::access::Standing;

use crate::{Job, Store};

/// Ends each job of `store` that came from `chat` (`slack:C0TEAM`) and
/// from anyone but the agent's owner: a schedule, a subagent waiting or at
/// work, and any message of theirs. Their IDs. One that can't be ended
/// leaves the rest to end, and is an error: asked again, what's left ends.
pub fn unshare(store: &Store, chat: &str) -> anyhow::Result<Vec<String>> {
    let mut tried = std::collections::BTreeSet::new();
    let mut ended = Vec::new();
    let mut failed = None;
    // Looked at again until none is left, since one at work may have
    // started another before it ended.
    loop {
        let left: Vec<Job> = store
            .jobs()
            .into_iter()
            .chain(store.firing())
            .filter(|job| job.standing != Standing::Owner && made_in(job, chat))
            .filter(|job| tried.insert(job.id.clone()))
            .collect();
        if left.is_empty() {
            break;
        }
        for job in left {
            match store.end_unshared(&job) {
                Ok(true) => ended.push(job.id),
                // It ended by itself.
                Ok(false) => {}
                Err(err) => {
                    failed.get_or_insert(err);
                }
            }
        }
    }
    match failed {
        None => Ok(ended),
        Some(err) => Err(err),
    }
}

/// Whether `job` came from `chat`, or goes to a conversation of it.
fn made_in(job: &Job, chat: &str) -> bool {
    is_in(&job.thread, chat)
        || job
            .origin
            .as_deref()
            .is_some_and(|origin| is_in(origin, chat))
}

/// Whether conversation `thread` is `chat`'s, or one of its threads or
/// topics (`slack:C0TEAM.1712.5`).
fn is_in(thread: &str, chat: &str) -> bool {
    thread
        .strip_prefix(chat)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Kind;
    use crate::tests::{job, store};
    use link_connection_contract::AnswerTo;

    /// A chat's own, its topics' and its subagents' go; the owner's and a
    /// longer-named chat's stay.
    #[test]
    fn a_chats_schedules_go_and_the_rest_stay() {
        let (_dir, store) = store("unshared");
        let put = |id: &str, thread: &str, standing: Standing| {
            let job = Job {
                thread: thread.into(),
                standing,
                ..job(id, 900)
            };
            store.put(&job).unwrap();
        };
        put("aaaaaaaaaaa1", "telegram:-100", Standing::Member);
        put("aaaaaaaaaaa2", "telegram:-100.7", Standing::Member);
        put("aaaaaaaaaaa3", "telegram:-100", Standing::Owner);
        put("aaaaaaaaaaa4", "telegram:-1002", Standing::Member);
        for (id, thread) in [
            ("aaaaaaaaaaa5", "task-aaaaaaaaaaa9"),
            ("aaaaaaaaaaa6", "schedule-aaaaaaaaaaa1-900"),
        ] {
            let job = Job {
                thread: thread.into(),
                origin: Some("telegram:-100.7".into()),
                standing: Standing::Member,
                ..job(id, 900)
            };
            store.put(&job).unwrap();
        }
        let mut gone = unshare(&store, "telegram:-100").unwrap();
        gone.sort();
        assert_eq!(
            gone,
            [
                "aaaaaaaaaaa1",
                "aaaaaaaaaaa2",
                "aaaaaaaaaaa5",
                "aaaaaaaaaaa6"
            ]
        );
        let mut left: Vec<String> = store.jobs().into_iter().map(|job| job.id).collect();
        left.sort();
        assert_eq!(left, ["aaaaaaaaaaa3", "aaaaaaaaaaa4"]);
        assert!(unshare(&store, "telegram:-100").unwrap().is_empty());
    }

    /// A subagent of a member's, waiting or at work, ends with the share,
    /// and starts nothing after.
    #[test]
    fn a_chats_subagents_end_with_the_share() {
        let (_dir, store) = store("unshared-tasks");
        for id in ["aaaaaaaaaaa1", "aaaaaaaaaaa2"] {
            store
                .put(&Job {
                    kind: Kind::Task,
                    thread: format!("task-{id}"),
                    answer: AnswerTo::Thread("telegram:-100".into()),
                    origin: Some("telegram:-100".into()),
                    standing: Standing::Member,
                    ..job(id, 900)
                })
                .unwrap();
        }
        assert!(store.claim("aaaaaaaaaaa2"));
        let mut gone = unshare(&store, "telegram:-100").unwrap();
        gone.sort();
        assert_eq!(gone, ["aaaaaaaaaaa1", "aaaaaaaaaaa2"]);
        assert!(store.jobs().is_empty() && store.firing().is_empty());
        // Neither starts anything more.
        assert!(!store.at_work("aaaaaaaaaaa1") && !store.at_work("aaaaaaaaaaa2"));
        assert!(unshare(&store, "telegram:-100").unwrap().is_empty());
    }
}
