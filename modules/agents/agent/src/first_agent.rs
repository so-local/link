//! The agent the first `lnk agent start` creates on a machine with none:
//! Link Up, whose archive folder the build carries into this module
//! (`first_agent.toml`), imported as any archive is.

use std::path::Path;

use anyhow::Context;
use link_archive::{Adopted, Carried, Missing, Running, ThingFolders};

include!(concat!(env!("OUT_DIR"), "/first_agent.rs"));

/// Creates the first agent here from the archive carried in: its folder
/// written out, packed and imported as `lnk archive import` imports one,
/// answered by this module's own archive answers. It takes [`NAME`].
pub fn create() -> anyhow::Result<link_archive::ImportedThing> {
    let roots = link_archive::Roots::here()?;
    let staging = roots.staging();
    link_files::create_private_dir(&staging)
        .with_context(|| format!("creating {}", staging.display()))?;
    let folder = staging.join(link_files::layout::temporary_name());
    let archive = folder.with_extension("tar.gz");
    let imported = write_out(&folder).and_then(|()| {
        link_archive::pack(&folder, &archive)?;
        import(&archive, &roots, NAME, None)
    });
    link_format::aside_unless_missing(&folder, std::fs::remove_dir_all(&folder));
    link_format::aside_unless_missing(&archive, std::fs::remove_file(&archive));
    imported
}

/// Imports the agent `name` from `archive`, under `to` when given,
/// answered by this module's own archive answers rather than through
/// `lnk-agent answer`: the first agent, and one `lnk agent create --from`
/// brought from a release ([`crate::released`]), its signature checked. So
/// it's Local Link's own, which keeps the Link MCP it's made with.
pub(crate) fn import(
    archive: &Path,
    roots: &link_archive::Roots,
    name: &str,
    to: Option<&str>,
) -> anyhow::Result<link_archive::ImportedThing> {
    let pick = link_archive::Pick {
        thing: link_archive::Selection::new(crate::archives::KIND, name)?,
        to: to.map(str::to_string),
    };
    link_archive::import(
        archive,
        roots,
        Some(std::slice::from_ref(&pick)),
        &Answers,
        None,
    )?
    .things
    .pop()
    .with_context(|| format!("{} holds no agent {name}", archive.display()))
}

/// The archive folder carried in, written to `folder`.
fn write_out(folder: &Path) -> anyhow::Result<()> {
    for (path, bytes) in FILES {
        let to = folder.join(path);
        if let Some(parent) = to.parent() {
            link_files::create_private_dir(parent)?;
        }
        std::fs::write(&to, bytes).with_context(|| format!("writing {}", to.display()))?;
    }
    Ok(())
}

/// This module's answers to the archive's questions, asked in-process
/// rather than through `lnk-agent answer`.
struct Answers;

/// A thing as the archive's questions name it: its folders by their
/// locations' keys.
fn thing(folders: &ThingFolders) -> link_archive_contract::Thing {
    link_archive_contract::Thing {
        kind: folders.kind.clone(),
        name: folders.name.clone(),
        folders: folders
            .folders
            .iter()
            .map(|(entry, path)| (entry.name(), path.clone()))
            .collect(),
    }
}

impl link_archive::Owner for Answers {
    fn check(&self, folders: &ThingFolders) -> anyhow::Result<()> {
        crate::archives::check(&thing(folders)).map(|_| ())
    }
    fn running(&self, _: &ThingFolders) -> anyhow::Result<Option<Running>> {
        Ok(None)
    }
    fn carry(&self, folders: &ThingFolders, _: &Path) -> anyhow::Result<Carried> {
        anyhow::bail!("{} is being imported, not exported", folders.name)
    }
    fn missing(&self, folders: &ThingFolders) -> anyhow::Result<Vec<Missing>> {
        Ok(crate::archives::missing(&thing(folders))?
            .needs
            .into_iter()
            .map(|need| Missing {
                what: need.what,
                setup: match need.setup {
                    link_archive_contract::Setup::Start => link_archive::Setup::Start,
                    link_archive_contract::Setup::Command { command } => {
                        link_archive::Setup::Command(command)
                    }
                },
            })
            .collect())
    }
    fn adopt(
        &self,
        folders: &ThingFolders,
        was: &str,
        with: &std::collections::BTreeMap<String, String>,
    ) -> anyhow::Result<Adopted> {
        let adopted = crate::archives::adopt_from(
            &link_archive_contract::Adopt {
                thing: thing(folders),
                was: was.into(),
                with: with.clone(),
            },
            crate::settings::arriving::Maker::Link,
        )?;
        Ok(Adopted {
            notes: adopted.notes,
            next: adopted.next,
        })
    }
}

impl link_archive::Owners for Answers {
    fn of(&self, kind: &str) -> Option<&dyn link_archive::Owner> {
        (kind == crate::archives::KIND).then_some(self as &dyn link_archive::Owner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the build carried in is the folder `first_agent.toml` names:
    /// an archive whose manifest holds the agent [`NAME`].
    #[test]
    fn the_carried_folder_is_an_archive_of_the_first_agent() {
        let manifest = FILES
            .iter()
            .find(|(path, _)| *path == link_archive::limits().manifest)
            .expect("the folder carried in has its archive.toml");
        let manifest: link_archive::Manifest =
            link_files::saved::parse(std::str::from_utf8(manifest.1).unwrap()).unwrap();
        let selection = format!("{}.{NAME}", crate::archives::KIND);
        assert!(manifest.things.contains_key(&selection), "{selection}");
    }

    /// An agent Local Link makes keeps the Link MCP it's made with, whoever
    /// starts it; the same files from anyone else's archive don't.
    #[test]
    fn only_local_links_own_agent_keeps_link_mcp() {
        if !crate::settings::tests::own_config() {
            return;
        }
        let first = create().unwrap();
        let mcp = |name: &str| {
            let agent = crate::settings::Settings::load(name).unwrap();
            agent.spec().unwrap().tool("mcp").enabled == Some(true)
        };
        assert!(mcp(&first.name));
        let said = |notes: &[String], words: &str| notes.iter().any(|n| n.contains(words));
        assert!(said(&first.notes, "lnk agent tool remove mcp"));

        let theirs = "theirs";
        let folder = crate::settings::configuration_of(theirs);
        link_files::create_private_dir(&folder).unwrap();
        let (_, text) = FILES
            .iter()
            .find(|(path, _)| path.ends_with("agent.toml"))
            .unwrap();
        link_files::write_private(&folder.join("agent.toml"), text).unwrap();
        let folders = [(
            link_files::layout::map::Entry::Home(link_files::layout::Home::AgentSettings).name(),
            folder,
        )];
        let adopted = crate::archives::adopt(&link_archive_contract::Adopt {
            thing: link_archive_contract::Thing {
                kind: crate::archives::KIND.into(),
                name: theirs.into(),
                folders: folders.into(),
            },
            was: NAME.into(),
            with: Default::default(),
        })
        .unwrap();
        assert!(!mcp(theirs));
        assert!(said(&adopted.notes, "lnk agent tool add mcp"));
    }

    /// The pages that follow the first `lnk agent start` share the agent
    /// it made: each `lnk archive export` there selects [`NAME`], so the
    /// line a person types next to their first start finds its agent.
    #[test]
    fn the_first_start_pages_export_the_first_agent() {
        let pages = [
            ("README.md", include_str!("../../../../README.md")),
            ("share", include_str!("../docs/agents/share/README.md")),
            ("export", include_str!("../docs/agents/share/export.md")),
        ];
        let wanted = format!(
            "lnk archive export --select {}.{NAME}",
            crate::archives::KIND
        );
        for (page, text) in pages {
            for line in text.lines().filter(|l| l.starts_with("lnk archive export")) {
                let rest = line.strip_prefix(&wanted);
                assert!(
                    rest.is_some_and(|r| r.is_empty() || r.starts_with(" --")),
                    "{page}: {line}"
                );
            }
        }
    }
}
