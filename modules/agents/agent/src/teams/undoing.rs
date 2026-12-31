//! A new team filled, and what a change to a team that couldn't be
//! finished puts back.

use std::ffi::OsStr;
use std::path::Path;

use link_files::nofollow::{Dir, Kind};

use super::*;

/// What making a team did to the agents it took in, to undo where another
/// can't join.
#[derive(Default)]
pub(super) struct Taken {
    /// Those stopped for what they lost by joining.
    pub(super) lost: Lost,
    /// Each that joined, and whether its scheduler was turned on for it.
    pub(super) agents: Vec<(String, bool)>,
}

impl Taken {
    /// Unmakes team `team`: each agent's grant of it, then its file, its ID
    /// and its folder; and each agent stopped for it starts again. What
    /// can't be undone is said, and the rest goes on.
    pub(super) async fn undo(mut self, out: &mut Out, team: &str) {
        for (agent, scheduled) in &self.agents {
            if *scheduled {
                scheduler_off(agent);
            }
            // Never started with it, so it loses nothing it runs with; a
            // start of its own since then is one that does.
            let dropped = losses::losing(std::slice::from_ref(agent), || {
                drop_grant(out, agent, team);
                anyhow::Ok(())
            });
            match dropped {
                Ok(()) => self.lost.join(lose(std::slice::from_ref(agent))),
                Err(err) => aside(&format!("take {agent}'s grant of the team back"), &err),
            }
        }
        if let Err(err) = unmade(team) {
            aside("unmake the team", &err);
        }
        if let Err(err) = restart(out, self.lost, &[]).await {
            out.block(crate::restarting::warned(err));
        }
    }
}

/// Makes [`new`]'s team, as its file's `table` says it, with each of
/// `agents` on it: the team. What it did to each is in `taken`, to undo
/// where another can't join.
pub(super) async fn filled(
    out: &mut Out,
    team: &str,
    table: &toml::Table,
    agents: &[String],
    lead: Option<&str>,
    grant: Option<TeamFolders>,
    taken: &mut Taken,
) -> Result<Team, Report> {
    write_team(team, table)?;
    let made = team_now(team)?;
    if let Some(shared) = &made.shared {
        make_shared(team, shared)?;
    }
    for agent in agents {
        let added = add(team, agent, None, None, grant.clone()).await?;
        taken.lost.join(added.lost);
        taken.agents.push((agent.clone(), added.scheduled));
        out.block(Note(added.said));
        if let Some(note) = added.no_writer {
            out.block(note);
        }
    }
    if let Some(lead) = lead {
        let mut table = read_team(team)?;
        table.insert("lead".into(), lead.into());
        write_team(team, &table)?;
    }
    Ok(made)
}

fn aside(what: &str, err: &anyhow::Error) {
    link_format::aside_failed(what, &format!("{err:#}"));
}

/// Removes team `team`'s file and retires its ID. Its folder goes where
/// nothing was put in it, and else is put aside, as a deleted team's is.
fn unmade(team: &str) -> anyhow::Result<()> {
    let path = settings::team_path(team);
    if !path.exists() {
        return Ok(());
    }
    let id = team_now(team)?.id;
    let folder = settings::team_dir(team);
    if folder.exists() && !emptied(&folder)? {
        put_aside(team)?;
    }
    settings::ids::TEAMS.retire(&id)?;
    std::fs::remove_file(&path).within(format!("removing {}", path.display()))
}

/// Removes folder `folder` where it holds nothing but folders: whether it
/// did.
fn emptied(folder: &Path) -> anyhow::Result<bool> {
    let read = || format!("reading {}", folder.display());
    let name = folder.file_name().within(read())?;
    let within = Dir::open(folder.parent().within(read())?).within(read())?;
    emptied_in(&within, name, folder)
}

/// [`emptied`] for folder `name` in `within`, at `at`. The team's agents
/// write in it, so each is opened and removed in the one holding it, never
/// through a link.
fn emptied_in(within: &Dir, name: &OsStr, at: &Path) -> anyhow::Result<bool> {
    let read = || format!("reading {}", at.display());
    let folder = within.folder(name).within(read())?;
    for name in folder.names().within(read())? {
        let folders = folder.kind(&name).within(read())? == Kind::Folder;
        if !folders || !emptied_in(&folder, &name, &at.join(&name))? {
            return Ok(false);
        }
    }
    within
        .remove_folder(name)
        .within(format!("removing {}", at.display()))?;
    Ok(true)
}

/// Puts team `team`'s file back as it `was`.
pub(super) fn file_back(team: &str, was: &str) {
    let back = link_files::write_private(&settings::team_path(team), was.as_bytes());
    if let Err(err) = back {
        aside("put the team back", &err.into());
    }
}

/// Turns agent `agent`'s scheduler off again: it wasn't restarted with it
/// on, so it loses nothing by it. Held as it's changed, as any other change.
pub(super) fn scheduler_off(agent: &str) {
    let off = losses::Changing::of(agent)
        .and_then(|_held| Settings::load(agent)?.set_tool_enabled("scheduler", false));
    if let Err(err) = off {
        aside(&format!("turn {agent}'s scheduler off again"), &err);
    }
}

/// Grants agent `agent` again what it `had` of team `team`.
pub(super) fn grant_back(agent: &str, team: &str, had: TeamFolders) {
    let back = sandbox_file::change(
        agent,
        |read| {
            let mut sandbox = read?;
            sandbox.spec.teams.insert(team.to_string(), had);
            anyhow::Ok((Some(sandbox), ()))
        },
        |_, _| Ok(()),
    );
    if let Err(err) = back {
        aside(&format!("grant {agent} the team's folders again"), &err);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_test_kit::TempDir;

    #[test]
    fn a_folder_of_empty_folders_goes_and_one_with_a_file_stays() {
        let dir = TempDir::new("team-emptied");
        std::fs::create_dir_all(dir.join("team/shared/notes")).unwrap();
        assert!(emptied(&dir.join("team")).unwrap());
        assert!(!dir.join("team").exists());
        std::fs::create_dir_all(dir.join("team/shared")).unwrap();
        std::fs::write(dir.join("team/shared/kept"), "kept").unwrap();
        assert!(!emptied(&dir.join("team")).unwrap());
        assert!(dir.join("team/shared/kept").exists());
    }

    /// A folder swapped for a link as it's looked through: none is
    /// removed where the link leads.
    #[test]
    fn a_folder_swapped_for_a_link_is_never_emptied_through() {
        let dir = TempDir::new("team-emptied-swapped");
        let (team, outside, link) = (dir.join("team"), dir.join("outside"), dir.join("link"));
        std::fs::create_dir_all(team.join("shared")).unwrap();
        // Keeps the team's folder, so it can be looked through again.
        std::fs::write(team.join("shared/kept"), "kept").unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        let _swapping = link_test_kit::fault::Swapping::start(&team.join("shared"), &link);
        for _ in 0..5000 {
            std::fs::create_dir_all(outside.join("theirs")).unwrap();
            // Kept for the file or for the link, or refused.
            assert!(!emptied(&team).unwrap_or(false));
            assert!(outside.join("theirs").exists());
        }
    }
}
