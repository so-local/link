//! What an owner's stops say of a job, before it starts.
//!
//! A job carries the number it was made under, and a schedule's firing
//! takes its own as it comes due. The runner looks at the job's own
//! conversation and at each above it, up to the one that started them all.
//! What's stopped ends unstarted. What's paused, archived, being deleted
//! or lost waits, and that is no failed try. The conversations of one
//! agent share one number, and a teammate's message starts work under that
//! agent's own, so a job needs no other.

use std::collections::BTreeSet;

use link_interactions::reached::Approvals;
use link_interactions::stops::{Change, Holds, News, Stops};

use super::*;
use crate::constants;

/// What a look says of a job that's due.
pub(crate) enum Look {
    /// It starts.
    Starts,
    /// It waits as it is, and is looked at again.
    Waits,
    /// It never starts.
    Over(How),
}

/// `job` with the number of the firing that's due, taken once and saved
/// before anything else, so a retry and a restart reuse it. None once it
/// was cancelled meanwhile.
pub(crate) fn numbered(store: &Store, job: Job) -> anyhow::Result<Option<Job>> {
    let Some(approvals) = &store.approvals else {
        return Ok(Some(job));
    };
    let Some(thread) = job.schedules_thread().filter(|_| job.firing.is_none()) else {
        return Ok(Some(job));
    };
    let news = approvals.news(&[thread])?;
    let job = Job {
        firing: news.first().map(|news| news.number),
        ..job
    };
    Ok(store.put_again(&job)?.then_some(job))
}

/// Whether `job` starts now, by what holds in each conversation it's
/// looked at in.
pub(crate) fn look(store: &Store, job: &Job) -> anyhow::Result<Look> {
    let Some(approvals) = &store.approvals else {
        return Ok(Look::Starts);
    };
    let mut waits = false;
    for thread in store.looked_at(job) {
        let (holds, _) = approvals.look(&thread, job.work())?;
        match holds {
            // A teammate's answer goes to its harness, which keeps it and
            // starts nothing.
            Some(Holds::Stopped) if job.kind == Kind::Reply => {}
            Some(Holds::Stopped) => {
                return Ok(Look::Over(How::Cancelled {
                    why: constants::stopped(&thread),
                }));
            }
            Some(Holds::NotGiven) => {
                return Ok(Look::Over(How::Failed {
                    why: constants::NOT_GIVEN.into(),
                }));
            }
            Some(Holds::Paused | Holds::Archived | Holds::Deleting | Holds::Lost) => waits = true,
            None => {}
        }
    }
    Ok(match (waits, job.kind) {
        // Its prompt cache is gone before anything resumes.
        (true, Kind::Compact) => Look::Over(How::Cancelled {
            why: constants::COMPACTION_HELD.into(),
        }),
        (true, _) => Look::Waits,
        (false, _) => Look::Starts,
    })
}

/// Stops conversation `thread`, as its owner does: what it was doing goes
/// no further, wherever it runs.
pub(crate) fn stop(store: &Store, thread: &str) -> anyhow::Result<()> {
    let Some(Approvals::Folder { approvals, agent }) = &store.approvals else {
        return Ok(());
    };
    let by = link_interactions::Ingress {
        actor: link_interactions::sources::owner(),
        route: thread.into(),
        surface: "command".into(),
        input_kind: link_interactions::InputKind::Typed,
    };
    Stops::of(approvals, agent)?
        .change(thread, Change::Stop, by)
        .with_context(|| format!("stopping {thread}"))?;
    Ok(())
}

/// Refuses `job`, as it's made, where its owner already stopped it or a
/// conversation above it. What only waits is kept, and waits.
pub(crate) fn ensure_not_over(store: &Store, job: &Job) -> anyhow::Result<()> {
    // A schedule's firing takes its number later.
    if job.kind == Kind::Schedule {
        return Ok(());
    }
    if let Look::Over(How::Cancelled { why } | How::Failed { why }) = look(store, job)? {
        bail!("Not started: {why}.");
    }
    Ok(())
}

/// Tells the owner, in the chat `job` came from, that it was refused for
/// its number: a message of its own, which its agent passes on. Said in the
/// log alone where it came from no chat.
pub(crate) fn tell_refused(store: &Store, job: &Job) -> anyhow::Result<()> {
    let Some(approvals) = &store.approvals else {
        return Ok(());
    };
    let looked = store.looked_at(job);
    let Some(chat) = looked.into_iter().rev().find(|thread| thread.contains(':')) else {
        return Ok(());
    };
    let news = approvals.news(std::slice::from_ref(&chat))?;
    let id = link_id::candidate()?;
    let began: String = job.text.chars().take(limits().listed_text_max).collect();
    store.put(&Job {
        number: news.first().map(|news| news.number).unwrap_or_default(),
        owners: false,
        made: None,
        firing: None,
        occurrence: None,
        portable: None,
        kind: Kind::Schedule,
        thread: chat,
        text: constants::refused(&job.id, &began),
        answer: AnswerTo::Chat,
        due: now(),
        cron: None,
        zone: None,
        created: now(),
        tries: 0,
        tools: None,
        model: None,
        to: None,
        parent: None,
        after: Vec::new(),
        description: None,
        outcome: None,
        failed: None,
        delayed: None,
        id,
        ..job.clone()
    })
}

/// Deletes the jobs of each conversation its owner deleted, with all they
/// started. What was made there since the deletion stays, and so does a
/// schedule of the agent's specification, which plans it again.
pub(crate) fn delete_tasks(store: &Store) -> anyhow::Result<()> {
    let Some(approvals) = &store.approvals else {
        return Ok(());
    };
    let jobs: Vec<Job> = [store.jobs(), store.firing(), store.ended_jobs()]
        .concat()
        .into_iter()
        .filter(|job| job.portable.is_none())
        .collect();
    let of: BTreeSet<String> = jobs.iter().flat_map(conversations).collect();
    let of: Vec<String> = of.into_iter().collect();
    let news = approvals.news(&of)?;
    for (thread, news) in of.iter().zip(news) {
        let Some(number) = deletion(approvals, thread, &news)? else {
            continue;
        };
        let under_way = news.deleting.is_some();
        let mut gone = vec![thread.clone()];
        let mut from = 0;
        while let Some(thread) = gone.get(from).cloned() {
            let first = from == 0;
            from += 1;
            for job in &jobs {
                // One with no number says nothing of when it was made.
                let since = job.number >= number || (job.number == Number::default() && !under_way);
                if !conversations(job).contains(&thread) || (first && since) {
                    continue;
                }
                store.delete(&job.id)?;
                if job.kind == Kind::Task && !gone.contains(&job.thread) {
                    gone.push(job.thread.clone());
                }
            }
        }
    }
    Ok(())
}

/// The number of the deletion of `thread` that its jobs end with. One
/// whose log was erased before any look says so only in the stops
/// themselves.
fn deletion(approvals: &Approvals, thread: &str, news: &News) -> anyhow::Result<Option<Number>> {
    let Approvals::Folder { approvals, agent } = approvals else {
        return Ok(news.deleting);
    };
    // A deletion stops its conversation too.
    if news.deleting.is_some() || news.stopped == Number::default() {
        return Ok(news.deleting);
    }
    let stop = Stops::of(approvals, agent)?.stop_of(thread)?;
    Ok(stop.and_then(|stop| stop.deletion).map(|one| one.number))
}

/// The conversations `job` is of: its own, and the one that made it.
fn conversations(job: &Job) -> Vec<String> {
    let started_in = match &job.answer {
        AnswerTo::Thread(back) => Some(back.clone()),
        _ => None,
    };
    // A message to a teammate goes to a conversation of that agent's.
    let its = (job.kind != Kind::Send).then(|| job.thread.clone());
    [its, job.schedules_thread(), started_in]
        .into_iter()
        .flatten()
        .collect()
}

impl Store {
    /// The conversations `job` is looked at in, its own first: a
    /// schedule's own name, where its firing goes, and each above that up
    /// to the one that started them all.
    pub(crate) fn looked_at(&self, job: &Job) -> Vec<String> {
        let goes_to = match (job.kind, &job.answer) {
            // Its own agent's is where it was sent from.
            (Kind::Send, AnswerTo::Thread(back)) => back.clone(),
            _ => job.firing().thread,
        };
        let mut looked: Vec<String> = job.schedules_thread().into_iter().collect();
        looked.push(goes_to);
        // A subagent's schedule is under it, whatever conversation it runs in.
        if job.kind == Kind::Schedule && job.parent.is_some() && !looked.contains(&job.thread) {
            looked.push(job.thread.clone());
        }
        while let Some(above) = looked
            .last()
            .and_then(|thread| self.started_by(thread, job))
        {
            if looked.contains(&above) {
                break;
            }
            looked.push(above);
        }
        looked
    }

    /// The conversation that started subagent `thread`, as its job says:
    /// `job` itself, before it's kept.
    fn started_by(&self, thread: &str, job: &Job) -> Option<String> {
        let id = thread.strip_prefix("task-")?;
        let its = match job.id == id {
            true => Some(job.clone()),
            false => self.find(id),
        };
        match its?.answer {
            AnswerTo::Thread(above) => Some(above),
            _ => None,
        }
    }

    /// Every conversation above a job still to start or being fired.
    pub(crate) fn above_all(&self) -> BTreeSet<String> {
        let jobs = self.jobs().into_iter().chain(self.firing());
        jobs.flat_map(|job| self.looked_at(&job)).collect()
    }
}

#[cfg(test)]
mod tests;
