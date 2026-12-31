//! What a command does once it's written, in order: the conversation's
//! open questions end, no call is halfway out, and its harness is told.

use std::fmt::Write as _;

use futures_util::future::join_all;
use link_interactions::stops::{Holds, News};

use super::command::{Command, Does, Reach};
use super::deleting::{erased, telling};
use super::jobs::{self, Jobs};
use super::{Place, Wrote, conversation, lost_words, untold, waiting};
use crate::acp::{self, Heard};
use crate::constants::{NOTHING_TO_STOP, STOPPED_WHILE_DOWN};
use crate::{Bridge, Unreached, warn};

/// What the owner is told of a call that was halfway out.
const HALFWAY: &str = "One call was already being handed over and may still arrive";

/// A command being done, sent on `thread`.
pub(super) struct Work<'a> {
    pub(super) bridge: &'a Bridge,
    pub(super) place: Place,
    pub(super) jobs: &'a dyn Jobs,
    pub(super) thread: &'a str,
    /// Whether that chat had another message answered or waiting as the
    /// command came.
    pub(super) behind: bool,
}

/// How a harness took what it was told.
enum Told {
    /// Whether its turn ended, whether the conversation is erased, whether
    /// nothing was there to erase, and whether nothing was there to end.
    Heard {
        links: bool,
        ended: bool,
        erased: bool,
        gone: bool,
        idle: bool,
    },
    /// None runs.
    Down,
    /// It's up, and gave no answer.
    Silent,
}

/// What came of a command in one conversation.
struct Done {
    wrote: Wrote,
    told: Told,
    /// Whether the bridge itself had something to end there: a question, or
    /// a message that waited.
    ended: bool,
}

impl Done {
    /// Whether a stop found nothing to end there, by its harness's word. One
    /// that's down may have gone down in the middle of an answer.
    fn was_idle(&self) -> bool {
        let idle = match self.told {
            Told::Heard { idle, .. } => idle,
            Told::Down | Told::Silent => false,
        };
        idle && !self.ended
    }
}

impl Work<'_> {
    fn own(&self) -> &str {
        conversation(self.thread)
    }

    /// The conversations `command` names: its own chat, or each target's.
    pub(super) async fn targets(&self, command: &Command) -> anyhow::Result<Vec<String>> {
        if command.targets.is_empty() {
            return Ok(vec![self.own().into()]);
        }
        let mut found: Vec<String> = Vec::new();
        for named in &command.targets {
            let thread = match is_conversation(named) {
                true => named.clone(),
                false => self.job(named).await?.thread,
            };
            if !found.contains(&thread) {
                found.push(thread);
            }
        }
        Ok(found)
    }

    /// The one conversation `command` names.
    pub(super) async fn target(&self, command: &Command) -> anyhow::Result<String> {
        let mut targets = self.targets(command).await?;
        Ok(targets.remove(0))
    }

    async fn job(&self, id: &str) -> anyhow::Result<jobs::Job> {
        let listed = jobs::listed(self.jobs, None).await?;
        let job = listed.jobs.into_iter().find(|job| job.id == id);
        job.ok_or_else(|| {
            anyhow::anyhow!(
                "no conversation or job is named {}: /work list shows them",
                link_format::clean(id)
            )
        })
    }

    /// The subagents below `parent`, by their conversations.
    pub(super) async fn below(&self, parent: &str) -> anyhow::Result<Vec<String>> {
        let listed = jobs::listed(self.jobs, Some(parent)).await?;
        anyhow::ensure!(
            listed.cut == 0,
            "there are more jobs than the scheduler lists at once"
        );
        let below = listed.jobs.into_iter();
        Ok(below
            .filter(|job| job.is_subagent() && job.thread != parent)
            .map(|job| job.thread)
            .collect())
    }

    /// Does `does`, whose own chat's part is `wrote` already, and says what
    /// came of it.
    pub(super) async fn done(
        &self,
        command: &Command,
        does: Does,
        wrote: Option<Wrote>,
    ) -> anyhow::Result<String> {
        let targets = self.targets(command).await?;
        let mut all: Vec<Wrote> = wrote.into_iter().collect();
        let mut notes = Vec::new();
        if command.reach != Reach::Descendants {
            self.write(&mut all, &targets, does);
        }
        // Listed once the parent's is written, so a subagent made in
        // between is refused as it starts.
        if command.reach != Reach::Alone {
            match self.below(&targets[0]).await {
                Ok(below) => self.write(&mut all, &below, does),
                Err(err) => {
                    warn(&format!("listing a chat's subagents: {err:#}"));
                    notes.push(format!(
                        "Its subagents couldn't be listed, so nothing was done to them: {err:#}"
                    ));
                }
            }
        }
        let own = targets.len() == 1 && command.reach == Reach::Alone;
        let (done, clear) = self.follow(all, does, &mut notes).await;
        if done.is_empty() && notes.is_empty() {
            return Ok("It has no subagents.".into());
        }
        let mut said = String::new();
        for one in &done {
            let words = self.words(one, does, clear);
            match own {
                true => said.push_str(&words),
                false => {
                    let named = link_format::clean(&one.wrote.conversation);
                    writeln!(said, "{named}: {words}")?;
                }
            }
        }
        for note in notes {
            write!(said, "\n{note}")?;
        }
        Ok(said.trim().to_string())
    }

    fn write(&self, all: &mut Vec<Wrote>, to: &[String], does: Does) {
        for conversation in to {
            if !all.iter().any(|one| one.conversation == *conversation) {
                all.push(self.place.write(conversation, does, self.thread));
            }
        }
    }

    /// A redirect: what ran in `thread` ends before its new message goes.
    /// What the owner is told above the answer, if that isn't all of it.
    pub(super) async fn redirected(
        &self,
        thread: &str,
        does: Does,
        wrote: Option<Wrote>,
    ) -> Option<String> {
        let wrote = wrote.unwrap_or_else(|| self.place.write(thread, does, self.thread));
        let mut notes = Vec::new();
        let (done, clear) = self.follow(vec![wrote], does, &mut notes).await;
        let plain = |one: &Done| {
            let ended = matches!(one.told, Told::Heard { ended: true, .. } | Told::Down);
            ended && one.wrote.failed.is_none() && one.wrote.news.lost.is_none()
        };
        if clear && notes.is_empty() && done.iter().all(plain) {
            return None;
        }
        let words = done.iter().map(|one| self.words(one, does, clear));
        Some(words.chain(notes).collect::<Vec<_>>().join("\n"))
    }

    /// The steps after the write, for all that was written: what came of
    /// each, and whether no call was halfway out.
    async fn follow(
        &self,
        all: Vec<Wrote>,
        does: Does,
        notes: &mut Vec<String>,
    ) -> (Vec<Done>, bool) {
        let mut clear = true;
        let mut asked = Vec::new();
        if does.ends() && !all.is_empty() {
            let conversations: Vec<_> = all.iter().map(|one| one.conversation.clone()).collect();
            let place = self.place.clone();
            let waited = tokio::task::spawn_blocking(move || let_go(&place, &conversations)).await;
            let (ended, none_out) = waited.unwrap_or_else(|err| {
                (Err(anyhow::anyhow!("{err}")), Err(anyhow::anyhow!("{err}")))
            });
            match ended {
                Ok(of) => asked = of,
                Err(err) => {
                    warn(&format!("ending a chat's questions: {err:#}"));
                    notes.push(format!("Its open questions couldn't be ended: {err:#}"));
                }
            }
            clear = none_out.unwrap_or_else(|err| {
                warn(&format!("waiting for the agent's calls: {err:#}"));
                false
            });
        }
        if does == Does::Delete {
            for one in &all {
                if let Err(err) = self.end_jobs(&one.conversation).await {
                    warn(&format!("ending a deleted chat's jobs: {err:#}"));
                    notes.push(format!("Its jobs couldn't be ended: {err:#}"));
                }
            }
        }
        // One that wasn't saved and lifts nothing has nothing to tell.
        let tells = |one: &Wrote| does.ends() || one.failed.is_none();
        let asked = &asked;
        let told = join_all(all.into_iter().map(|wrote| async move {
            let at = &wrote.conversation;
            let waited = does.ends() && waiting::end(&self.place, at, wrote.news.stopped);
            let behind = self.behind && at == self.own();
            let ended = waited || behind || asked.contains(at);
            let told = match tells(&wrote) {
                true => self.tell(&wrote).await,
                false => Told::Down,
            };
            Done { wrote, told, ended }
        }));
        (told.await, clear)
    }

    async fn tell(&self, wrote: &Wrote) -> Told {
        let told = telling(&wrote.conversation, wrote.news.clone());
        let (heard, name) = match acp::told(self.bridge, told).await {
            Ok(heard) => heard,
            Err(err) => {
                let nobody = err.chain().any(|cause| cause.is::<Unreached>());
                warn(&format!("telling the harness what its owner did: {err:#}"));
                return match nobody {
                    true => Told::Down,
                    false => Told::Silent,
                };
            }
        };
        let erased = self.erased(wrote, &heard).await;
        Told::Heard {
            links: name.as_deref() == Some(acp::LINK_HARNESS),
            ended: heard.ended,
            erased,
            gone: heard.gone,
            idle: heard.idle,
        }
    }

    async fn erased(&self, wrote: &Wrote, heard: &Heard) -> bool {
        let Some(asked) = wrote.news.deleting else {
            return false;
        };
        erased(self.bridge, &self.place, &wrote.conversation, asked, heard)
            .await
            .unwrap_or_else(|err| {
                warn(&format!("finishing a chat's deletion: {err:#}"));
                false
            })
    }

    /// Ends each job sent to `conversation`, and each subagent below it.
    async fn end_jobs(&self, conversation: &str) -> anyhow::Result<()> {
        let listed = jobs::listed(self.jobs, Some(conversation)).await?;
        for job in listed.jobs {
            if !job.is_over() && (job.is_subagent() || job.thread == conversation) {
                jobs::stop(self.jobs, &job.id, conversation).await?;
            }
        }
        anyhow::ensure!(
            listed.cut == 0,
            "there are more jobs than the scheduler lists at once: delete it once more"
        );
        Ok(())
    }

    /// Deletes each job `command` names: a subagent is stopped first.
    pub(super) async fn delete_task(&self, command: &Command) -> anyhow::Result<String> {
        let mut said = Vec::new();
        for id in &command.targets {
            let job = self.job(id.strip_prefix("task-").unwrap_or(id)).await?;
            if job.is_subagent() {
                let wrote = self.place.write(&job.thread, Does::Stop, self.thread);
                let (done, clear) = self.follow(vec![wrote], Does::Stop, &mut said).await;
                said.extend(done.iter().map(|one| self.words(one, Does::Stop, clear)));
            }
            jobs::stop(self.jobs, &job.id, &job.thread).await?;
            said.push(format!("Deleted {}.", link_format::clean(&job.id)));
        }
        Ok(said.join("\n"))
    }

    /// What the owner is told of `done`, in its conversation.
    fn words(&self, done: &Done, does: Does, clear: bool) -> String {
        let agent = link_format::clean(&self.bridge.agent);
        let news = &done.wrote.news;
        let mut said: Vec<String> = Vec::new();
        if let Some(why) = &done.wrote.failed {
            if !does.ends() {
                return format!("That couldn't be saved, so nothing changed: {why}");
            }
            let did = match does {
                Does::Pause => "Paused for now",
                Does::Archive => "Archived for now",
                Does::Delete => "Stopped for now, and not deleted",
                _ => "Stopped for now",
            };
            said.push(did.into());
            said.push(format!(
                "It couldn't be saved, so a restart may start it again: {why}"
            ));
            said.push(
                "Until it is, the agent's tools wait in every chat. Each message tries again"
                    .into(),
            );
        }
        let (links, ended, erased, gone) = match done.told {
            Told::Heard {
                links,
                ended,
                erased,
                gone,
                ..
            } => (links, ended, erased, gone),
            Told::Down | Told::Silent => (true, true, false, false),
        };
        let idle = clear && done.was_idle();
        if done.wrote.failed.is_none() {
            let did: &[&str] = match does {
                Does::Stop if idle => &[NOTHING_TO_STOP],
                Does::Stop if matches!(done.told, Told::Down) => &[STOPPED_WHILE_DOWN],
                Does::Stop if !ended => &["Asked it to stop"],
                // A harness that isn't Link's says it below.
                Does::Stop if !links => &[],
                Does::Stop => &["Stopped"],
                Does::Pause => &["Paused", "/work resume goes on"],
                Does::Archive => &["Archived", "/work unarchive brings it back"],
                Does::Resume => &["Resumed"],
                Does::Start => &["Started"],
                Does::Unarchive => &["Unarchived"],
                Does::Delete if erased && gone => &["It was gone already"],
                Does::Delete if erased => &["Deleted"],
                Does::Delete => &[
                    "Stopped",
                    "It isn't erased yet: that ends before your next message here is answered",
                ],
            };
            said.extend(did.iter().map(|one| one.trim_end_matches('.').to_string()));
        }
        if does.ends() {
            let left = format!("lnk agent stop --agent {agent}");
            if !clear {
                said.push(HALFWAY.into());
            }
            if matches!(done.told, Told::Silent) {
                said.push(format!(
                    "Its harness didn't answer, so it may still write: {left} stops all of it now"
                ));
            } else if !ended {
                said.push(format!("It hasn't stopped yet: {left} stops all of it now"));
            } else if !links {
                if !idle {
                    said.push("Its turn has ended".into());
                }
                said.push(format!(
                    "Anything it left running in the background goes on until {left}"
                ));
            }
        }
        said.extend(self.held(news, does));
        match said.as_slice() {
            [one] => format!("{one}."),
            _ => said.join(". "),
        }
    }

    /// What holds there that `does` didn't.
    fn held(&self, news: &News, does: Does) -> Option<String> {
        if let Some(lost) = untold(news) {
            if does.change() != link_interactions::stops::Change::Resume {
                // It's told by the bridge, apart.
                return None;
            }
            let told = self.place.stops().and_then(|stops| stops.told(lost));
            if let Err(err) = told {
                warn(&format!(
                    "noting that its owner was told of a loss: {err:#}"
                ));
            }
            return Some(format!(
                "{}. Send it once more to let that go on",
                lost_words(&self.bridge.agent)
            ));
        }
        let next = link_interactions::stops::Work {
            number: news.number,
            owners: true,
        };
        let held = news.holds(next)?;
        let words = match held {
            Holds::Paused if does != Does::Pause => "It's still paused: /work resume goes on",
            Holds::Archived if does != Does::Archive => {
                "It's still archived: /work unarchive brings it back"
            }
            _ => return None,
        };
        Some(words.into())
    }
}

/// Ends the open questions of `conversations`, and waits until no call is
/// halfway out: what came of each, first the conversations that had one.
fn let_go(
    place: &Place,
    conversations: &[String],
) -> (anyhow::Result<Vec<String>>, anyhow::Result<bool>) {
    let ended = (|| {
        let mut asked = Vec::new();
        let Some(questions) = place.questions()? else {
            return Ok(asked);
        };
        for conversation in conversations {
            if questions.stop_in(conversation)? {
                asked.push(conversation.clone());
            }
        }
        Ok(asked)
    })();
    (
        ended,
        place.stops().and_then(|stops| stops.none_going_out()),
    )
}

/// Whether `named` is a conversation's name, and not a job's ID.
fn is_conversation(named: &str) -> bool {
    const KINDS: [&str; 4] = ["task-", "agent-", "team-", "schedule-"];
    named.contains(':')
        || named == acp::DEFAULT_THREAD
        || KINDS.iter().any(|kind| named.starts_with(kind))
}
