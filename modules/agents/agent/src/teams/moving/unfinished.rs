//! A team's move to or from a cloud account that this computer hasn't
//! finished: `~/.lnk/safe/agents/transfers/teams/<move>/finish.json`. One
//! to an account is noted before its first member is paused, so an answer
//! that never came leaves a move to ask about again, never members paused
//! with no word of why; one from an account, before the account pauses it. The
//! team's next move, or the next start or move of a member, asks the
//! account and ends it for every member together.

use std::path::Path;

use anyhow::ensure;
use link_agent::{
    hosted, moved,
    settings::{self, Settings},
};
use link_agent_place as cloud;
use link_agent_place::teams::{Movement, MovingMember};
use link_format::{
    Foreign, Name, Note, Out, Report, Reported, Sentence, WithinExt, cmd, prose, sentence,
};

use super::check;
use crate::moving::hosted_place;
use crate::moving::journal::{Ending, Step, Unfinished, could_run_twice, start_anyway};
use crate::moving::teams::{lock_all, team_lock};
use crate::moving::there::{Leave, Whole};

/// A team's move, kept until it has ended here. Repeating the command
/// ends it without a second copy.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Finish {
    pub(super) account: String,
    pub(super) group: Movement,
    pub(super) incoming: bool,
    /// Its members stay stopped where it comes, as `--no-start` asked.
    pub(super) no_start: bool,
    /// `Paused` while the account hasn't said how the move ended, then
    /// `Switched`: the team answers where it went, or all of it is here.
    pub(super) step: Step,
}

link_files::specification!(Finish, include_str!("../finish.schema.toml"));

/// Each team move's finish, which an upgrade converts.
pub(crate) fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Finish>()
}

impl Finish {
    fn root(&self) -> std::path::PathBuf {
        link_files::layout::Hidden::TeamMoving
            .path()
            .join(&self.group.id)
    }

    pub(super) fn save(&self) -> anyhow::Result<()> {
        check(&self.group)?;
        link_files::create_private_dir(&self.root())?;
        link_files::write_private(
            &self.root().join("finish.json"),
            &link_files::saved::print_json(self)?,
        )?;
        Ok(())
    }

    fn team(&self) -> anyhow::Result<link_agent_spec::Team> {
        link_agent_spec::parse_team(&self.group.file)
    }

    /// Whether the team answers where it went, every copy where it was
    /// gone: asked of the account when it hasn't said, and taken back when
    /// it says the move is over. An error, changing nothing, while it
    /// can't say.
    pub(super) fn settle(&mut self, out: &mut Out) -> anyhow::Result<bool> {
        check(&self.group)?;
        // Its copies here go only on what the account says now, whatever an
        // earlier try noted.
        let mut ended = None;
        if self.incoming || self.step == Step::Paused {
            let account =
                cloud::account(&self.account).within("the move's cloud account is missing")?;
            ended = Some(hosted::abort(&account, &self.group.id)?);
        }
        if let Some(ended @ cloud::Ended::Undone(_)) = &ended {
            self.take_back(out, ended)?;
            return Ok(false);
        }
        if self.step == Step::Paused {
            self.step = Step::Switched;
            self.save()?;
        }
        self.complete(out, ended.as_ref())?;
        Ok(true)
    }

    /// The members that are here.
    fn here(&self) -> impl Iterator<Item = (&MovingMember, anyhow::Result<Settings>)> {
        self.group
            .members
            .iter()
            .filter(|member| Settings::path_of(&member.name).exists())
            .map(|member| (member, Settings::load(&member.name)))
            .filter(|(member, agent)| {
                // One that can't be read is said by whoever asked.
                !matches!(agent, Ok(agent) if agent.agent_id() != Some(&member.id))
            })
    }

    /// The account having said the move is over: every member answering
    /// where it was again, nothing of the team left where it was going, and
    /// the move forgotten.
    fn take_back(&self, out: &mut Out, ended: &cloud::Ended) -> anyhow::Result<()> {
        let there = hosted_place(&self.account);
        if self.incoming {
            self.resume(out);
            out.block(Note(sentence!(
                "The move didn't finish: the team answers on this computer again, and nothing of \
                 it is left on {}.",
                Foreign::new(&there)
            )));
        } else {
            self.clear_arrived(out, ended)?;
            out.block(Note(sentence!(
                "The move didn't finish: the team answers on {} again, and nothing of it is left \
                 here.",
                Foreign::new(&there)
            )));
        }
        self.forget();
        Ok(())
    }

    /// What came here of a team its account still has, deleted. An error
    /// where a member's copy stays, so the move does too.
    fn clear_arrived(&self, out: &mut Out, ended: &cloud::Ended) -> anyhow::Result<()> {
        for (member, agent) in self.here() {
            let agent = agent?;
            let leave = self.leave(&agent, |account| Whole::stayed(account, &member.id, ended))?;
            crate::moving::sending::pause(out, &agent)?;
            crate::moving::sending::left(out, &agent, Some(self.place()), &leave)?;
        }
        let team = self.team()?;
        let path = settings::team_path(&team.name);
        if path.exists() && settings::team(&team.name)?.id == team.id {
            crate::teams::put_aside(&team.name)?;
            std::fs::remove_file(path)?;
        }
        Ok(())
    }

    /// What lets member `agent`'s copy here go: the account's `word` that it
    /// has all of it.
    fn leave(
        &self,
        agent: &Settings,
        word: impl Fn(&cloud::Account) -> Option<Whole>,
    ) -> anyhow::Result<Leave> {
        let account =
            cloud::account(&self.account).within("the move's cloud account is missing")?;
        let whole = word(&account).within("the cloud didn't say it has the team")?;
        Leave::by(agent, &whole)
    }

    /// The account, as a note of where a member went names it.
    fn place(&self) -> moved::Place {
        moved::Place {
            name: self.account.clone(),
            cloud: true,
            ..Default::default()
        }
    }

    fn forget(&self) {
        link_format::aside_unless_missing(&self.root(), std::fs::remove_dir_all(self.root()));
    }

    /// Whether a start may go on though the account can't say how the move
    /// ended: never where it said the team answers there.
    fn may_start_anyway(&self) -> bool {
        !self.incoming || self.step == Step::Paused
    }

    /// Every member here started, maybe beside the account's, and the move
    /// forgotten: `lnk agent start --anyway` of one of them.
    fn start_anyway(&self, out: &mut Out, team: &Name) {
        out.block(could_run_twice(team, &hosted_place(&self.account)));
        self.resume(out);
        if !self.incoming {
            for (member, _) in self.here() {
                Reported::reported(
                    moved::models::release(&member.id),
                    "forget the model its account supplied",
                );
            }
        }
        self.forget();
    }

    /// Every member here taking messages again.
    fn resume(&self, out: &mut Out) {
        for (member, agent) in self.here() {
            // One that can't be read never keeps the others stopped.
            match agent {
                Ok(agent) => {
                    crate::moving::sending::resume_during(out, &agent, Some(&member.movement));
                }
                Err(err) => out.block(
                    Report::warning(sentence!(
                        "{} didn't start again.",
                        Name::new("agent", &member.name)
                    ))
                    .why(Sentence::adopt(&format!("{err:#}"))),
                ),
            }
        }
    }

    /// Says that the account couldn't say how the move of team `name`
    /// ended, and what ends it.
    pub(super) fn held(&self, out: &mut Out, name: &str, err: anyhow::Error) {
        link_format::Reported::reported(Err::<(), _>(err), "ask the cloud how the move ended");
        let team = Name::new("team", name);
        let there = hosted_place(&self.account);
        if !self.incoming {
            out.block(
                Report::warning(sentence!(
                    "The move of {} didn't finish, and it may stay stopped on {}, which couldn't \
                     say.",
                    &team,
                    Foreign::new(&there)
                ))
                .why(prose!(
                    "What came of it here is kept, stopped, so no last copy is lost. Moving the \
                     team here again once {} answers takes this move back first.",
                    Foreign::new(&there)
                ))
                .next(
                    cmd!(
                        "lnk agent team move {} --here",
                        Foreign::new(&format!("{name}@{}", self.account))
                    ),
                    "move it again",
                ),
            );
            return;
        }
        out.block(
            Report::warning(sentence!(
                "The move of {} didn't finish, and it may answer on {}, which couldn't say.",
                &team,
                Foreign::new(&there)
            ))
            .why(prose!(
                "Every member stays stopped on this computer, so none answers in both. Moving \
                 the team again, or starting a member, once {} answers finishes the move or \
                 takes it back.",
                Foreign::new(&there)
            ))
            .next(
                cmd!(
                    "lnk agent team move {} --cloud {}",
                    &team,
                    Name::new("cloud", &self.account)
                ),
                "move it again",
            ),
        );
    }

    /// `ended` is what the account says of the move now, which lets the
    /// copies here go.
    fn complete(&self, out: &mut Out, ended: Option<&cloud::Ended>) -> anyhow::Result<()> {
        check(&self.group)?;
        let team = link_agent_spec::parse_team(&self.group.file)?;
        if self.incoming {
            // Its folder goes before anything here that can fail, so no
            // team made here after under its name shares its files.
            let path = settings::team_path(&team.name);
            if path.exists() {
                let here = settings::team(&team.name)?;
                ensure!(here.id == team.id, "another team has this name here");
                crate::memory::forget_team(&here);
                crate::teams::put_aside(&team.name)?;
            }
            for member in &self.group.members {
                if Settings::path_of(&member.name).exists() {
                    let agent = Settings::load(&member.name)?;
                    ensure!(
                        agent.agent_id() == Some(&member.id),
                        "another agent has this name here"
                    );
                    let leave =
                        self.leave(&agent, |account| Whole::came(account, &member.id, ended?))?;
                    crate::moving::sending::left(out, &agent, Some(self.place()), &leave)?;
                }
            }
            if path.exists() {
                link_agent::transfer::Known::of_team(&std::fs::read_to_string(&path)?)
                    .keep(&team.id)?;
                std::fs::remove_file(path)?;
            }
        } else {
            let account =
                cloud::account(&self.account).within("the move's cloud account is missing")?;
            ensure!(
                settings::team(&team.name)?.id == team.id,
                "another team has this name here"
            );
            for member in &self.group.members {
                let agent = Settings::load(&member.name)?;
                ensure!(
                    agent.agent_id() == Some(&member.id),
                    "another agent has this name here"
                );
                if self.no_start {
                    continue;
                }
                let warned = crate::moving::receiving::settle_and_start_during(
                    out,
                    &member.name,
                    &account.name,
                    &None,
                    Some(&member.movement),
                )?;
                crate::moving::said::warn_once(out, &warned);
            }
            let reply = hosted::call(&account, "agent-left", |r| {
                r.r#move = Some(self.group.id.clone())
            })?;
            for member in &self.group.members {
                if let Some(messages) = reply.team_held.get(&member.id) {
                    crate::moving::delivering::deliver_at(out, &None, &member.name, messages);
                }
                moved::models::release(&member.id)?;
            }
            link_agent::transfer::Known::forget(&team.id)?;
        }
        std::fs::remove_dir_all(self.root())?;
        Ok(())
    }
}

/// Move `id`'s folder, made and held while it copies: one nobody holds,
/// with nothing noted, is what a move cut short left ([`sweep`]).
pub(super) fn copying(id: &str) -> anyhow::Result<link_files::nofollow::Locked> {
    let root = link_files::layout::Hidden::TeamMoving.path().join(id);
    link_files::create_private_dir(&root)?;
    link_files::nofollow::Dir::open_unlinked(&root)
        .and_then(|folder| folder.lock(libc::LOCK_EX | libc::LOCK_NB))
        .within(format!("holding {}", root.display()))
}

/// Removes what each move killed as it was copying left: it had paused
/// nobody, and nothing of it is an agent here.
fn sweep() -> anyhow::Result<()> {
    let folders = match std::fs::read_dir(link_files::layout::Hidden::TeamMoving.path()) {
        Ok(folders) => folders,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    for folder in folders {
        let path = folder?.path();
        if !path.is_dir() || load(&path)?.is_some() {
            continue;
        }
        let held = link_files::nofollow::Dir::open_unlinked(&path)
            .and_then(|folder| folder.lock(libc::LOCK_EX | libc::LOCK_NB));
        match held {
            // Noted since it was looked at, it isn't one.
            Ok(_held) if load(&path)?.is_none() => {
                link_format::aside_unless_missing(&path, std::fs::remove_dir_all(&path));
            }
            Ok(_) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::NotFound
                ) => {}
            Err(e) => return Err(e).within(format!("reading {}", path.display())),
        }
    }
    Ok(())
}

/// Each team move in `root` this computer hasn't finished; none for one
/// still copying, which hasn't noted its members yet and holds none.
fn every_in(root: &Path) -> anyhow::Result<Vec<Option<Finish>>> {
    let folders = match std::fs::read_dir(root) {
        Ok(folders) => folders,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    folders.map(|folder| load(&folder?.path())).collect()
}

/// The team move in `folder`; none where it noted none, or its own end
/// removed it.
fn load(folder: &Path) -> anyhow::Result<Option<Finish>> {
    match std::fs::read(folder.join("finish.json")) {
        Ok(finish) => Ok(Some(link_files::saved::parse_json(&finish)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn every() -> anyhow::Result<Vec<Option<Finish>>> {
    every_in(&link_files::layout::Hidden::TeamMoving.path())
}

/// Whether agent `name` is a member of a team move this machine hasn't
/// finished: leaving it, maybe gone from it, or landing on it and not yet
/// answering. Until the move is done nothing here answers for it, so a
/// message waits for the move rather than reaching a half-gone agent or
/// a harness still starting.
pub(crate) fn finishing(name: &str) -> anyhow::Result<bool> {
    finishing_in(&link_files::layout::Hidden::TeamMoving.path(), name)
}

/// [`finishing`], of the team moves in `root`.
fn finishing_in(root: &Path, name: &str) -> anyhow::Result<bool> {
    Ok(every_in(root)?
        .iter()
        .flatten()
        .any(|finish| finish.group.members.iter().any(|m| m.name == name)))
}

/// Whether a team move here has agent `id` paused or switching.
pub(crate) fn switching(id: &str) -> anyhow::Result<bool> {
    Ok(every()?
        .iter()
        .flatten()
        .any(|finish| finish.group.members.iter().any(|m| m.id == id)))
}

/// The team move that keeps agent `id` from running here, if one does: on
/// its way to an account, or come here from one that hasn't let it go.
pub(crate) fn unfinished(id: &str) -> anyhow::Result<Option<Unfinished>> {
    Ok(every()?.into_iter().flatten().find_map(|finish| {
        let away = finish.incoming || finish.step == Step::Paused;
        let member = finish.group.members.iter().find(|m| m.id == id)?;
        away.then(|| Unfinished {
            move_id: member.movement.clone(),
            there: hosted_place(&finish.account),
        })
    }))
}

/// Whether a team move here holds agent `id` as its member's move
/// `move_id`, whose own start of it is let through.
pub(crate) fn holds(id: &str, move_id: &str) -> anyhow::Result<bool> {
    Ok(every()?.iter().flatten().any(|finish| {
        let mut members = finish.group.members.iter();
        members.any(|m| m.id == id && m.movement == move_id)
    }))
}

/// Before agent `id` is started or moved here: a team's move to or from an
/// account it's a member of that hasn't ended, finished or taken back for
/// the whole team: whether there was one. Refused while that move still
/// runs or another member is held; nothing of a team that is all here,
/// whose own move again ends it, but for a deletion.
pub(crate) fn recover_member(out: &mut Out, id: &str, ending: Ending) -> Result<bool, Report> {
    sweep()?;
    let mut recovered = false;
    for finish in every()?.into_iter().flatten() {
        let all_here = !finish.incoming && finish.step == Step::Switched;
        if all_here && !matches!(ending, Ending::StartAnyway | Ending::Delete) {
            continue;
        }
        let Some(member) = finish.group.members.iter().find(|m| m.id == id) else {
            continue;
        };
        // The move's own start of it, which holds them all.
        if crate::launching::held::is_part(&member.name) {
            continue;
        }
        let team = finish.team()?;
        let _team = team_lock(&team.id, &team.name)?;
        let _members = lock_all(finish.group.members.iter().map(|m| (&*m.id, &*m.name)))?;
        recovered |= recover(out, &finish, ending)?.is_some();
    }
    Ok(recovered)
}

/// The unfinished move `finish` was read as, its locks held by now, ended:
/// whether the team answers where it went, or none if it had ended.
fn recover(out: &mut Out, finish: &Finish, ending: Ending) -> Result<Option<bool>, Report> {
    let Some(mut finish) = load(&finish.root())? else {
        return Ok(None);
    };
    let name = finish.team()?.name;
    let team = Name::new("team", &name);
    let there = hosted_place(&finish.account);
    let way = match finish.incoming {
        true => "to",
        false => "from",
    };
    out.block(Note(sentence!(
        "An earlier move of {} {} {} ended before it finished: finishing it, or taking it back.",
        &team,
        way,
        Foreign::new(&there)
    )));
    // A deletion of one of them starts nobody: only the account lets go.
    let stopped = ending == Ending::Delete && !finish.incoming && !finish.no_start;
    finish.no_start |= stopped;
    let switched = match finish.settle(out) {
        Ok(switched) => switched,
        Err(err) if ending == Ending::StartAnyway && finish.may_start_anyway() => {
            Reported::reported(Err::<(), _>(err), "end the team's move");
            finish.start_anyway(out, &team);
            return Ok(Some(false));
        }
        Err(err) => {
            let report = Report::from(link_format::refused(err.context(match (finish.incoming, finish.step) {
                (true, _) => format!(
                    "team {name} may answer on {there}, so every member stays stopped here until \
                     it says"
                ),
                (false, Step::Switched) => {
                    format!("team {name} is here, but its move from {there} hasn't ended")
                }
                (false, _) => format!(
                    "team {name} may answer on {there}, so what came of it here stays stopped \
                     until it says"
                ),
            })));
            let member = finish.here().next();
            return Err(match member {
                Some((member, _)) if finish.may_start_anyway() => report.next(
                    start_anyway(&member.name),
                    "start the team here all the same, if the cloud no longer has it: it could \
                     then run twice",
                ),
                _ => report,
            });
        }
    };
    if switched && finish.incoming {
        out.block(Note(sentence!(
            "{} answers on {}; the move is finished.",
            &team,
            Foreign::new(&there)
        )));
    }
    if switched && stopped {
        out.block(
            Report::warning(sentence!("{} is here, and its move started nobody.", &team)).next(
                cmd!("lnk agent team start {}", &team),
                "start those who stay",
            ),
        );
    }
    Ok(Some(switched))
}

/// Before `lnk agent team move` of `named` to `target`: a move of it that
/// hasn't ended, finished or taken back, one to an account wherever the
/// team goes now, one here only as it's asked again. What to say when that
/// was all this move asks.
pub(super) fn recover_named(
    out: &mut Out,
    named: &str,
    target: Option<&link_workplace::Target>,
) -> Result<Option<String>, Report> {
    sweep()?;
    let asked = match target {
        Some(link_workplace::Target::Here) => Some("here"),
        Some(link_workplace::Target::Cloud { cloud, zone: None }) => Some(cloud.as_str()),
        _ => None,
    };
    let (name, account) = named
        .rsplit_once('@')
        .map_or((named, None), |(n, a)| (n, Some(a)));
    for finish in every()?.into_iter().flatten() {
        let team = finish.team()?;
        if (name != team.name && name != team.id) || account.is_some_and(|a| a != finish.account) {
            continue;
        }
        if !finish.incoming && asked != Some("here") {
            continue;
        }
        let _team = team_lock(&team.id, &team.name)?;
        let _members = lock_all(finish.group.members.iter().map(|m| (&*m.id, &*m.name)))?;
        let ended = recover(out, &finish, Ending::Move)?;
        if ended == Some(true) && !finish.incoming {
            return Ok(Some(format!("Finished moving team {} here.", team.name)));
        }
        if ended == Some(true) && asked == Some(finish.account.as_str()) {
            return Ok(Some(format!(
                "Finished moving team {} to its cloud.",
                team.name
            )));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A member of a switched team move is finishing until the move's
    /// folder goes; a move not yet switched, with no finish of its own,
    /// and an agent of no move aren't.
    #[test]
    fn a_switched_moves_members_are_finishing_until_its_folder_goes() {
        let fixture = link_test_kit::TempDir::new("team-finishing");
        let root = fixture.canonicalize().unwrap();
        assert!(!finishing_in(&root.join("absent"), "scout").unwrap());
        std::fs::create_dir_all(root.join("copying")).unwrap();
        assert!(!finishing_in(&root, "scout").unwrap());
        let finish: Finish = serde_json::from_value(serde_json::json!({
            "account": "link",
            "incoming": false,
            "no_start": false,
            "step": "switched",
            "group": {
                "id": "switched",
                "file": "",
                "folder": "",
                "members": [{"id": "a1b2c3d4e5f6", "name": "scout", "movement": "scout-move"}],
            },
        }))
        .unwrap();
        let switched = root.join("switched");
        std::fs::create_dir_all(&switched).unwrap();
        std::fs::write(
            switched.join("finish.json"),
            link_files::saved::print_json(&finish).unwrap(),
        )
        .unwrap();
        assert!(finishing_in(&root, "scout").unwrap());
        assert!(!finishing_in(&root, "writer").unwrap());
        std::fs::remove_dir_all(&switched).unwrap();
        assert!(!finishing_in(&root, "scout").unwrap());
    }
}
