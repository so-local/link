//! The teams this machine moved whole to one of the owner's boxes, as it
//! keeps word of them while they're away:
//! `~/.lnk/safe/agents/places/box-teams.toml`. Each is named by its ID,
//! with its name, the box that holds it, its members and its file as it
//! left. Team commands and the team's chat read it to reach the team on
//! its box, and a member's own move reads it to refuse moving alone. The
//! team's move back removes its entry.

use std::collections::BTreeMap;

use link_format::WithinExt;
use serde::{Deserialize, Serialize};

/// A team kept whole on one of the owner's boxes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoxTeam {
    /// The team's name.
    pub name: String,
    /// The box that holds it, by the name you type for it.
    #[serde(rename = "box")]
    pub box_name: String,
    /// The box's installation ID, when it was known, so another box made
    /// under the name is never taken for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    /// Each member as it left, by its agent ID, with its name.
    pub members: BTreeMap<String, String>,
    /// The team's file as it left this machine.
    pub file: String,
    /// When it left, in Unix seconds.
    pub at: u64,
}

impl BoxTeam {
    /// An error unless its names and IDs are ones Link takes.
    fn check(&self, id: &str) -> anyhow::Result<()> {
        link_machine::machine::check_id(id)?;
        link_machine::machine::check_name(&self.name)?;
        link_machine::machine::check_name(&self.box_name)?;
        for (member, name) in &self.members {
            link_machine::machine::check_id(member)?;
            link_machine::machine::check_name(name)?;
        }
        let team = link_agent_spec::parse_team(&self.file)?;
        anyhow::ensure!(
            team.id == id && team.name == self.name,
            "the record of team {} holds another team's file",
            self.name
        );
        Ok(())
    }
}

/// `~/.lnk/safe/agents/places/box-teams.toml`: each team on a box, by its
/// ID.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Away {
    #[serde(default)]
    pub teams: BTreeMap<String, BoxTeam>,
}

link_files::specification!(Away, include_str!("box_teams.schema.toml"));

/// The teams-on-boxes file, which an upgrade converts.
pub(crate) fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Away>()
}

impl Away {
    /// Its file, where its schema's `[[files]]` says.
    pub fn path() -> anyhow::Result<std::path::PathBuf> {
        use link_files::schema::Specification;
        let name = Self::format().files[0]
            .path
            .clone()
            .within("the teams on boxes' schema names its file")?;
        Ok(link_files::layout::Hidden::AgentPlaces
            .try_path()?
            .join(name))
    }

    /// What's kept. A file that's there but can't be read refuses, never
    /// taken for none, which would lose a team on a box.
    pub fn load() -> anyhow::Result<Self> {
        let path = Self::path()?;
        if !path.exists() {
            return Ok(Self::default());
        }
        let away: Self =
            link_files::saved::read(&path).within(format!("reading {}", path.display()))?;
        for (id, team) in &away.teams {
            team.check(id)
                .within(format!("reading {}", path.display()))?;
        }
        Ok(away)
    }

    /// Saved, the file gone once no team is away.
    pub fn save(&self) -> anyhow::Result<()> {
        let path = Self::path()?;
        if self.teams.is_empty() {
            match std::fs::remove_file(&path) {
                Ok(()) => return Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                Err(e) => return Err(e).within(format!("removing {}", path.display())),
            }
        }
        if let Some(dir) = path.parent() {
            link_files::create_private_dir(dir)?;
        }
        link_files::saved::write(&path, self).within(format!("writing {}", path.display()))
    }
}

/// The team named `name` on a box, with its ID.
pub fn named(name: &str) -> anyhow::Result<Option<(String, BoxTeam)>> {
    Ok(Away::load()?
        .teams
        .into_iter()
        .find(|(id, team)| team.name == name || id == name))
}

/// The team on a box agent `id` left with, with the team's ID.
pub fn of_member(id: &str) -> anyhow::Result<Option<(String, BoxTeam)>> {
    Ok(Away::load()?
        .teams
        .into_iter()
        .find(|(_, team)| team.members.contains_key(id)))
}

/// Team `id` is on `team`'s box now.
pub fn record(id: &str, team: BoxTeam) -> anyhow::Result<()> {
    team.check(id)?;
    let mut away = Away::load()?;
    away.teams.insert(id.to_string(), team);
    away.save()
}

/// Team `id` is on no box now.
pub fn forget(id: &str) -> anyhow::Result<()> {
    let mut away = Away::load()?;
    if away.teams.remove(id).is_some() {
        away.save()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The file is where its schema says, so `lnk upgrade` finds it.
    #[test]
    fn the_file_is_where_its_schema_says() {
        use link_files::schema::Specification;
        let place = &Away::format().files[0];
        assert_eq!(place.location, "lnk.agent-places");
        assert!(Away::path().unwrap().ends_with("box-teams.toml"));
    }

    /// A record whose file is another team's is refused, never taken for
    /// the team it names.
    #[test]
    fn a_record_holding_another_teams_file_is_refused() {
        let team = BoxTeam {
            name: "company".into(),
            box_name: "gcp-1".into(),
            machine: None,
            members: BTreeMap::from([("a1b2c3d4e5f6".into(), "ceo".into())]),
            file: "schema = 1\nid = \"t4m9q2x7k1ab\"\nname = \"company\"\n[member.ceo]\nid = \"a1b2c3d4e5f6\"\n"
                .into(),
            at: 0,
        };
        team.check("t4m9q2x7k1ab").unwrap();
        assert!(team.check("z9z9z9z9z9z9").is_err());
    }
}
