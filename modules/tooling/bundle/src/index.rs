//! `agents.json`, the index of a bundle's archives: what a website or
//! any other reader shows of each without downloading it, written from
//! each archive's `archive.toml` beside the archives, with each one's
//! picture as `link-<name>.<extension>`, before the seal covers them. It
//! names its schema, as every file Link writes for another program does.

use std::path::Path;

use anyhow::{Context, ensure};
use serde::{Deserialize, Serialize};

use crate::constants::{IMPORT, INDEX, JOBS};

/// `agents.toml`, beside the archives: their jobs, in order.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Jobs {
    jobs: Vec<String>,
}

/// `agents.json`.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Index {
    /// The bundle's version.
    pub version: String,
    /// The jobs, in the order a reader shows them.
    pub jobs: Vec<String>,
    /// Each archive, its job's in order, then by name.
    pub agents: Vec<Listed>,
}

link_files::specification!(Index, include_str!("index.schema.toml"));

/// Whether an archive brings one agent or a team of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Agent,
    Team,
}

/// One archive, as the index lists it.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Listed {
    pub kind: Kind,
    /// Its folder's name, which names its files (`vibe-coder`).
    pub name: String,
    pub title: String,
    pub description: String,
    pub job: String,
    pub needs: Vec<String>,
    /// The command that imports it once downloaded.
    pub command: String,
    /// Its file in the release (`link-vibe-coder.tar.gz`).
    pub archive: String,
    /// Its picture's file in the release (`link-vibe-coder.svg`).
    pub picture: String,
}

/// Writes `agents.json` into `dist` for the archives named `names`
/// (`vibe-coder`, each packed as `link-<name>.tar.gz`) from their folders
/// in `folder`, and copies each one's picture beside it. Each needs a
/// job `agents.toml` lists, a title and a picture.
pub fn write(folder: &Path, names: &[String], dist: &Path, version: &str) -> anyhow::Result<Index> {
    let jobs_file = folder.join(JOBS);
    let jobs: Jobs = toml::from_str(
        &std::fs::read_to_string(&jobs_file)
            .with_context(|| format!("{} lists the archives' jobs", jobs_file.display()))?,
    )
    .with_context(|| format!("reading {}", jobs_file.display()))?;
    let mut agents = Vec::new();
    for name in names {
        let manifest = link_archive::read_folder_manifest(&folder.join(name))?;
        ensure!(
            !manifest.title.is_empty(),
            "{name}'s archive.toml has no title"
        );
        ensure!(
            jobs.jobs.contains(&manifest.job),
            "{name}'s job {:?} isn't one {JOBS} lists",
            manifest.job
        );
        let picture = manifest
            .picture
            .as_deref()
            .with_context(|| format!("{name}'s archive.toml names no picture"))?;
        let extension = Path::new(picture)
            .extension()
            .and_then(|e| e.to_str())
            .with_context(|| format!("{name}'s picture {picture} has no extension"))?;
        let shown = format!("link-{name}.{extension}");
        ensure!(
            !dist.join(&shown).exists(),
            "the bundle holds {shown} already"
        );
        std::fs::copy(folder.join(name).join(picture), dist.join(&shown))
            .with_context(|| format!("copying {name}'s picture {picture}"))?;
        let archive = format!("link-{name}.tar.gz");
        let team = manifest.things.keys().any(|key| key.starts_with("team."));
        agents.push(Listed {
            kind: if team { Kind::Team } else { Kind::Agent },
            name: name.clone(),
            title: manifest.title,
            description: manifest.description,
            job: manifest.job,
            needs: manifest.needs,
            command: format!("{IMPORT} {archive}"),
            archive,
            picture: shown,
        });
    }
    let place = |job: &str| jobs.jobs.iter().position(|j| j == job);
    agents.sort_by(|a, b| place(&a.job).cmp(&place(&b.job)).then(a.name.cmp(&b.name)));
    let index = Index {
        version: version.to_string(),
        jobs: jobs.jobs,
        agents,
    };
    ensure!(
        !dist.join(INDEX).exists(),
        "the bundle holds {INDEX} already"
    );
    std::fs::write(dist.join(INDEX), link_files::saved::print_json(&index)?)?;
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_index_lists_each_archive_by_its_jobs_order_with_its_picture() {
        let dir = link_test_kit::temp::TempDir::new("bundle-index");
        let (folder, dist) = (dir.path().join("archives"), dir.path().join("dist"));
        std::fs::create_dir_all(&dist).unwrap();
        std::fs::create_dir_all(folder.join("coder/Agents/coder/agent")).unwrap();
        std::fs::create_dir_all(folder.join("desk/Agents/lead/agent")).unwrap();
        std::fs::write(folder.join(JOBS), "jobs = [\"Start Here\", \"Code\"]\n").unwrap();
        std::fs::write(
            folder.join("coder/Agents/coder/agent/picture.svg"),
            "<svg/>",
        )
        .unwrap();
        std::fs::write(folder.join("desk/Agents/lead/agent/picture.png"), "png").unwrap();
        std::fs::write(
            folder.join("coder/archive.toml"),
            "schema = 1\ntitle = \"Coder\"\ndescription = \"Codes\"\njob = \"Code\"\n\
             needs = [\"Anthropic\"]\npicture = \"Agents/coder/agent/picture.svg\"\n\
             [map]\n\"link.agents\" = \"Agents\"\n\"link.agent-settings\" = \"Safe/Agents\"\n[\"agent.coder\"]\n",
        )
        .unwrap();
        std::fs::write(
            folder.join("desk/archive.toml"),
            "schema = 1\ntitle = \"Desk\"\ndescription = \"Starts\"\njob = \"Start Here\"\n\
             picture = \"Agents/lead/agent/picture.png\"\n\
             [map]\n\"link.agents\" = \"Agents\"\n\"link.agent-settings\" = \"Safe/Agents\"\n\"link.teams\" = \"Teams\"\n\"link.team-specs\" = \"Safe/Teams\"\n[\"team.desk\"]\nwith = { lead = \"agent.lead\" }\n[\"agent.lead\"]\n",
        )
        .unwrap();
        let names = ["coder".to_string(), "desk".to_string()];
        let index = write(&folder, &names, &dist, "0.4.0").unwrap();
        let written: Index =
            link_files::saved::parse_json(&std::fs::read(dist.join(INDEX)).unwrap()).unwrap();
        assert_eq!(written, index);
        let order: Vec<_> = index
            .agents
            .iter()
            .map(|a| (a.name.as_str(), a.kind))
            .collect();
        assert_eq!(order, [("desk", Kind::Team), ("coder", Kind::Agent)]);
        assert_eq!(
            index.agents[1].command,
            "lnk archive import link-coder.tar.gz"
        );
        assert_eq!(
            std::fs::read_to_string(dist.join("link-coder.svg")).unwrap(),
            "<svg/>"
        );
        assert!(dist.join("link-desk.png").is_file());
        // A job the list lacks is refused.
        std::fs::write(folder.join(JOBS), "jobs = [\"Code\"]\n").unwrap();
        let other = dir.path().join("other");
        std::fs::create_dir_all(&other).unwrap();
        let refused = write(&folder, &names, &other, "0.4.0").unwrap_err();
        assert!(refused.to_string().contains("isn't one"), "{refused}");
    }
}
