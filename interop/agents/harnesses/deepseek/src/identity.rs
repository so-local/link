//! Who the agent is, both ways ([`link_harness_contract::harness::identity`]):
//! the spec's persona, owner and standing instructions in a block of
//! `dsh`'s user-level `AGENTS.md`, which it reads at each session's start,
//! and the agent's skills one of the skill folders it scans
//! ([`crate::patches::skills_config`]). Out of it, what that `AGENTS.md` holds besides and the
//! skills in its own folder, in ASP's portable forms. It keeps no memory of
//! its own: Link's memory reaches it as a tool.

use std::path::{Path, PathBuf};

use link_harness_contract::asp;
use link_harness_contract::asp::methods::NotTaken;
use link_harness_contract::harness::identity;
use link_harness_contract::harness::transcript::or_left;

use crate::state::LAYOUT;

/// `dsh`'s own home in home `home`.
fn dsh_home(home: &Path) -> PathBuf {
    home.join(&LAYOUT.home)
}

/// Its user-level `AGENTS.md` in home `home`.
pub(crate) fn instructions(home: &Path) -> PathBuf {
    dsh_home(home).join(&LAYOUT.instructions)
}

/// The skills folder of its own in home `home`.
fn skills(home: &Path) -> PathBuf {
    dsh_home(home).join(&LAYOUT.skills)
}

/// Writes `settings.identity` into `dsh`'s `AGENTS.md` in `home`, the rest
/// of the file as its owner or another harness left it.
pub fn configure(
    home: &Path,
    settings: &link_harness_contract::harness::Settings,
) -> anyhow::Result<()> {
    // A team's member is told of it though its spec says nothing of who
    // it is.
    let block = identity::block(settings);
    if settings.identity.is_none() && block.is_none() {
        return Ok(());
    }
    let none = Default::default();
    let who = settings.identity.as_ref().unwrap_or(&none);
    identity::write_block(
        &instructions(home),
        block.as_deref(),
        who.persona.as_deref(),
    )
}

/// What `dsh` in `home` holds of its own, in ASP's portable forms: its
/// `AGENTS.md` outside Link's block, and the skills in its own folder,
/// but those under a folder starting with `.` (its `.system` skills).
pub fn export(home: &Path) -> anyhow::Result<asp::State> {
    let mut omissions = Vec::new();
    let read = identity::read(&instructions(home));
    let text = or_left(read, asp::Kind::Instructions, "AGENTS.md", &mut omissions)
        .map(|text| text.as_deref().and_then(identity::outside_block))
        .map(|text| text.unwrap_or_default().trim().to_string());
    let folders = identity::skill_folders(home, &skills(home), &[]);
    let skills = identity::skill_forms(home, &folders, &mut omissions);
    Ok(asp::State {
        // None where it can't be read: empty would clear the next's own.
        instructions: text,
        skills: Some(skills),
        omissions,
        ..asp::State::default()
    })
}

/// Takes `state`'s instructions and skills into `dsh` in `home`, and says
/// why each other kind isn't taken here.
pub fn import(
    home: &Path,
    state: &asp::State,
    imported: &mut asp::methods::Imported,
) -> anyhow::Result<()> {
    if let Some(text) = &state.instructions {
        identity::write_outside(&instructions(home), text)?;
        imported.taken.push(asp::Kind::Instructions);
    }
    if let Some(given) = &state.skills {
        for skill in given {
            identity::write_skill(&skills(home), skill)?;
        }
        imported.taken.push(asp::Kind::Skills);
    }
    let mut not = |kind, reason: &str| {
        imported.not_taken.push(NotTaken {
            kind,
            reason: reason.into(),
        })
    };
    if state.memory.is_some() {
        not(
            asp::Kind::Memory,
            "DeepSeek Harness keeps no memory of its own; Link's memory reaches it as a tool",
        );
    }
    if state.tools.is_some() {
        not(
            asp::Kind::Tools,
            "DeepSeek Harness takes its MCP servers from Link with each session",
        );
    }
    if state.settings.as_ref().is_some_and(|s| !s.is_empty()) {
        not(
            asp::Kind::Settings,
            "DeepSeek Harness takes its settings from Link's",
        );
    }
    if state.schedules.is_some() {
        not(
            asp::Kind::Schedules,
            "Link owns portable schedules; DeepSeek Harness's ACP profile runs none",
        );
    }
    if state.sessions.is_some() {
        not(
            asp::Kind::Sessions,
            "DeepSeek owns its native format; the hub supplies portable continuation separately",
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_harness_contract::harness::{Settings, identity::Identity};

    fn settings(identity: Option<Identity>) -> Settings {
        Settings {
            identity,
            ..Settings::default()
        }
    }

    /// The spec's persona, owner and standing instructions reach `dsh`'s
    /// `AGENTS.md` in Link's block, and what its owner wrote there stays.
    #[test]
    fn the_spec_reaches_agents_md_beside_its_owners_text() {
        let home = link_test_kit::TempDir::new("deepseek-identity");
        let file = instructions(&home);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "Prefer short commits.\n").unwrap();
        let who = Identity {
            persona: Some("You are test-persona.".into()),
            owner: Some("The owner is test-owner.".into()),
            standing: Some("Answer briefly.".into()),
            ..Identity::default()
        };
        configure(&home, &settings(Some(who))).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        for part in [
            "test-persona",
            "test-owner",
            "Answer briefly.",
            "Prefer short commits.",
        ] {
            assert!(text.contains(part), "{part}: {text}");
        }
        // Nothing handed, nothing written.
        let other = link_test_kit::TempDir::new("deepseek-identity-none");
        configure(&other, &settings(None)).unwrap();
        assert!(!instructions(&other).exists());
    }

    /// Out of it, its own text and skills, never Link's block or its own
    /// `.system` skills; into another, the same, which it exports again.
    #[test]
    fn its_own_instructions_and_skills_go_both_ways() {
        let home = link_test_kit::TempDir::new("deepseek-identity-export");
        configure(
            &home,
            &settings(Some(Identity {
                persona: Some("You are test-persona.".into()),
                ..Identity::default()
            })),
        )
        .unwrap();
        let file = instructions(&home);
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, format!("{text}\nKeep notes in docs/.\n")).unwrap();
        for (folder, name) in [("triage", "triage"), (".system/bundled", "bundled")] {
            let dir = skills(&home).join(folder);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                dir.join("SKILL.md"),
                format!("---\nname: {name}\ndescription: Sort the inbox.\n---\nSort it.\n"),
            )
            .unwrap();
        }
        let state = export(&home).unwrap();
        assert_eq!(state.instructions.as_deref(), Some("Keep notes in docs/."));
        let names: Vec<_> = state
            .skills
            .iter()
            .flatten()
            .map(|s| s.name.clone())
            .collect();
        assert_eq!(names, ["triage"]);

        let other = link_test_kit::TempDir::new("deepseek-identity-import");
        let mut imported = asp::methods::Imported::default();
        let incoming = asp::State {
            memory: Some(Vec::new()),
            ..state.clone()
        };
        import(&other, &incoming, &mut imported).unwrap();
        assert_eq!(imported.taken, [asp::Kind::Instructions, asp::Kind::Skills]);
        assert_eq!(imported.not_taken.len(), 1);
        assert_eq!(imported.not_taken[0].kind, asp::Kind::Memory);
        let again = export(&other).unwrap();
        assert_eq!(again.instructions, state.instructions);
        assert_eq!(
            again.skills.unwrap()[0].files,
            state.skills.unwrap()[0].files
        );
    }

    /// Instructions that can't be read are named and never given as none,
    /// which would empty the next harness's own.
    #[test]
    fn instructions_that_cannot_be_read_are_never_given_as_empty() {
        let home = link_test_kit::TempDir::new("deepseek-unread-instructions");
        assert_eq!(export(&home).unwrap().instructions.as_deref(), Some(""));
        std::fs::create_dir_all(instructions(&home)).unwrap();
        let state = export(&home).unwrap();
        assert_eq!(state.instructions, None);
        let [left] = &state.omissions[..] else {
            panic!("{:?}", state.omissions)
        };
        assert_eq!(left.kind, asp::Kind::Instructions);
    }

    /// A member on a team is told the shared folder by the path its tools
    /// write: one told no path wrote the team's file into its own home.
    #[test]
    fn a_member_is_told_its_teams_folder() {
        let home = link_test_kit::TempDir::new("deepseek-team-folder");
        let environment = serde_json::json!({
            "teams": [{"name": "research", "id": "t", "member": "scout",
                       "shared": "/srv/research/shared"}],
            "folders": {"teams": {"research": {"write": ["."]}}},
        });
        let settings = link_harness_contract::harness::Settings {
            environment: Some(serde_json::from_value(environment).unwrap()),
            ..Default::default()
        };

        configure(&home, &settings).unwrap();
        let told = std::fs::read_to_string(instructions(&home)).unwrap();
        assert!(told.contains("`/srv/research/shared/`"), "{told}");
    }
}
