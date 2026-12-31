//! What a team the agent is on tells its model ([`TeamPlace`]): its place
//! on the team and its teammates, the same for every
//! harness, and the team's shared folder, which each harness names as its
//! own tools take it.
//!
//! Link Harness names the folder as its file tool takes it, in its own
//! prompt. A harness from outside Link reads and writes with tools of its
//! own, which take the folder's paths on disk, as the sandbox binds them
//! ([`TeamFolders::paths`]), so its adapter writes [`section`] into Link's
//! block of its instructions file ([`super::identity::block`]).

use super::*;

/// `word` as a model reads code: between backticks.
fn code(word: impl std::fmt::Display) -> String {
    format!("{tick}{word}{tick}", tick = '`')
}

/// The heading [`section`] puts the teams under.
pub const HEADING: &str = "Your teams";

impl TeamPlace {
    /// Its place on the team and its teammates, by name, agent ID and
    /// purpose: a line, then a list when it has teammates. A message from a teammate names its agent
    /// ID, which the list maps to its name.
    pub fn roster(&self) -> String {
        let purpose = |purpose: &Option<String>| match purpose {
            Some(purpose) => format!(": {purpose}"),
            None => String::new(),
        };
        let mut text = format!(
            "You're {} on team {}{}.",
            self.member,
            self.name,
            purpose(&self.purpose)
        );
        if self.teammates.is_empty() {
            text.push_str(" No one else is on it yet.\n");
            return text;
        }
        text.push_str(" Your teammates:\n");
        for mate in &self.teammates {
            text.push_str(&format!(
                "- {} (agent {}){}\n",
                mate.name,
                mate.id,
                purpose(&mate.purpose)
            ));
        }
        text
    }

    /// The team's shared folder by its paths on disk, which `grant` says
    /// what of it the agent may change and only read, for a harness whose
    /// own tools take those paths: none when the team has no folder or the
    /// grant reaches none of it.
    pub fn folder_on_disk(&self, grant: Option<&TeamFolders>) -> Option<String> {
        let (shared, grant) = (self.shared.as_ref()?, grant?);
        let (written, read) = grant.paths(shared);
        let names = |paths: &[std::path::PathBuf]| {
            paths
                .iter()
                .map(|p| code(format!("{}/", p.display())))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut reach = Vec::new();
        if !written.is_empty() {
            reach.push(format!("you may change {}", names(&written)));
        }
        if !read.is_empty() {
            reach.push(format!("you may read {}", names(&read)));
        }
        (!reach.is_empty()).then(|| {
            format!(
                "The team shares a folder: {}, and nothing else of it. {}",
                reach.join("; "),
                self.folder_alike().unwrap_or_default()
            )
        })
    }

    /// What every member is told of the shared folder alike, whatever its
    /// harness: the path to name its files by to a teammate, which each one's
    /// tools take, and that Link Harness's own name for it is that folder.
    /// None when the team has none.
    pub fn folder_alike(&self) -> Option<String> {
        let shared = code(format!("{}/", self.shared.as_ref()?.display()));
        let own = code(format!("{}/{}/", super::team_paths(), self.name));
        Some(format!(
            "Every teammate, whatever its harness, and your owner find the shared folder at \
             {shared}: name its files to them by their whole path there. A teammate may write \
             {own} for that same folder: never make a folder of that name in it.\n"
        ))
    }
}

/// Every team in `environment`, each its [`TeamPlace::roster`] and its
/// [`TeamPlace::folder_on_disk`], under [`HEADING`], for a harness that
/// reads it from its instructions file: none on no team.
pub fn section(environment: Option<&Environment>) -> Option<String> {
    let environment = environment?;
    let teams: Vec<String> = environment
        .teams
        .iter()
        .map(|team| {
            let folder = team.folder_on_disk(environment.folders.teams.get(&team.name));
            format!("{}{}", team.roster(), folder.unwrap_or_default())
        })
        .collect();
    (!teams.is_empty()).then(|| format!("## {HEADING}\n\n{}", teams.join("\n").trim_end()))
}

#[cfg(test)]
mod tests;
