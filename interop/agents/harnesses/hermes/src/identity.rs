//! Who the agent is, both ways ([`link_harness_contract::harness::identity`]):
//! the spec's persona, owner and standing instructions in a block of
//! Hermes's `SOUL.md`, its one file of who the agent is, and the agent's
//! skills one of Hermes's external skills folders. Out of it, in ASP's
//! portable forms: what `SOUL.md` holds besides, the skills Hermes
//! made, neither bundled with it nor installed from its hub, and its
//! memory files.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use link_format::WithinExt;
use link_harness_contract::asp;
use link_harness_contract::asp::methods::NotTaken;
use link_harness_contract::harness::home_files;
use link_harness_contract::harness::identity::{self, Identity};
use link_harness_contract::harness::transcript::or_left;
use serde_norway::Value;

pub(crate) mod external;

/// The personas Hermes writes into `SOUL.md` itself (`seeded.toml`):
/// its own, never the owner's.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Seeded {
    text: Vec<String>,
}

static SEEDED: LazyLock<Seeded> = LazyLock::new(|| {
    toml::from_str(include_str!("seeded.toml")).expect("seeded.toml is checked in")
});

/// Hermes's own separator between the entries of a memory file.
const ENTRY: &str = "\n§\n";

/// How an entry from elsewhere opens: `(from link) ...`. Hermes's own may
/// open so too, so Link keeps which it wrote.
const FROM: &str = "(from ";

/// The most of `MEMORY.md` Link fills, in characters: below Hermes's
/// limit (2,200), so its own memory tool can still add.
const FILL_MAX: usize = 1_600;

/// The entries of memory file `text` that are Hermes's own: all but those
/// Link wrote, `written`.
fn own_entries(text: &str, written: &[String]) -> Vec<String> {
    text.split(ENTRY)
        .map(str::trim)
        .filter(|e| !e.is_empty() && !written.iter().any(|written| written == e))
        .map(String::from)
        .collect()
}

/// Memory file `text` as Hermes's own install keeps it: each entry from
/// elsewhere without its `(from <source>)` opening, its own now. A source
/// is `link` or a harness's name, with what follows a colon.
pub fn owned(text: &str) -> String {
    let entries: Vec<&str> = text
        .split(ENTRY)
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .map(
            |e| match e.strip_prefix(FROM).and_then(|rest| rest.split_once(") ")) {
                Some((source, fact)) if is_source(source) => fact,
                _ => e,
            },
        )
        .collect();
    match entries.is_empty() {
        true => String::new(),
        false => entries.join(ENTRY) + "\n",
    }
}

/// Whether `source` is as Link writes one, never a person's name.
fn is_source(source: &str) -> bool {
    let name = source.split(':').next().unwrap_or_default();
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
}

/// Writes into Hermes's `MEMORY.md` in `home` what the agent remembers
/// elsewhere (`notes`, each not Hermes's own), an entry per fact, each
/// opening `(from <source>)`: after its own entries, those before them
/// taken out, as many as fit in [`FILL_MAX`]. The sources of the entries
/// it hadn't, each once.
pub fn remember(home: &Path, notes: &[asp::forms::Note]) -> anyhow::Result<Vec<String>> {
    let mut written = identity::memory::written(home, "hermes")?;
    identity::memory::reconcile(
        home,
        &home.join(".hermes/memories"),
        "hermes",
        notes,
        ENTRY,
        |text| own_entries(text, &written).join(ENTRY),
    )?;
    let path = home.join(".hermes/memories/MEMORY.md");
    let old = identity::read(&path)?.unwrap_or_default();
    let before: Vec<&str> = old.split(ENTRY).map(str::trim).collect();
    let mut new_from: Vec<String> = Vec::new();
    let theirs = notes
        .iter()
        .filter(|note| !identity::memory::belongs(note, "hermes") && !note.deleted)
        .flat_map(|note| {
            let source = note.source.as_deref().unwrap_or("link");
            let facts = facts(&note.text).into_iter();
            facts.map(move |fact| (source, format!("{FROM}{source}) {fact}")))
        })
        .collect::<Vec<_>>();
    // One there already that Link would write is Link's.
    written.extend(theirs.iter().map(|(_, entry)| entry.clone()));
    let mut entries = own_entries(&old, &written);
    let mut now = Vec::new();
    let mut used = entries.join(ENTRY).chars().count();
    for (source, entry) in theirs {
        let more = entry.chars().count() + ENTRY.len();
        if entries.contains(&entry) || used + more > FILL_MAX {
            continue;
        }
        used += more;
        if !before.contains(&entry.as_str()) && !new_from.iter().any(|s| s == source) {
            new_from.push(source.to_string());
        }
        now.push(entry.clone());
        entries.push(entry);
    }
    let new = match entries.is_empty() {
        true => String::new(),
        false => entries.join(ENTRY) + "\n",
    };
    // Kept before they're written, and those taken out after, so one cut
    // short in between is still known as Link's.
    if new.trim() != old.trim() {
        written.retain(|entry| before.contains(&entry.as_str()) || now.contains(entry));
        written.sort();
        written.dedup();
        identity::memory::wrote(home, "hermes", &written)?;
        home_files::write_in(home, &path, new.as_bytes())?;
    }
    identity::memory::wrote(home, "hermes", &now)?;
    Ok(new_from)
}

/// The facts of a memory file's `text`: Hermes's entries, a list's
/// items, or its other lines, headings left out.
fn facts(text: &str) -> Vec<String> {
    text.split(ENTRY)
        .flat_map(str::lines)
        .map(|line| line.trim().trim_start_matches(['-', '*']).trim())
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(String::from)
        .collect()
}

/// `text` without the personas Hermes wrote, what else is on their lines
/// kept.
fn unseeded(text: &str) -> String {
    let mut rest = text.replace("\r\n", "\n");
    for seeded in &SEEDED.text {
        while let Some(at) = rest.find(seeded.as_str()) {
            let before = rest[..at].trim_end_matches([' ', '\t']);
            let after = rest[at + seeded.len()..].trim_start_matches([' ', '\t']);
            // A line that held only Hermes's text goes whole.
            let after = match before.is_empty() || before.ends_with('\n') {
                true => after.strip_prefix('\n').unwrap_or(after),
                false => after,
            };
            let gap = match before.is_empty()
                || before.ends_with('\n')
                || after.is_empty()
                || after.starts_with('\n')
            {
                true => "",
                false => " ",
            };
            rest = format!("{before}{gap}{after}");
        }
    }
    rest
}

/// Writes `settings.identity` into Hermes's files in `home`: nothing
/// from a Link before it.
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
    let soul = home.join(".hermes/SOUL.md");
    // A persona of the spec's takes the place of the one Hermes wrote.
    if who.persona.is_some()
        && let Some(text) = identity::read(&soul)?
        && unseeded(&text) != text
    {
        home_files::write_in(home, &soul, unseeded(&text).as_bytes())?;
    }
    identity::write_block(&soul, block.as_deref(), who.persona.as_deref())?;
    let skills = home.join(identity::skills_relative());
    let file = home_files::Kept::in_home(home, home.join(".hermes/config.yaml"));
    let dir = skills.display().to_string();
    let added = |mut config: Value| -> anyhow::Result<(Value, bool)> {
        let new = external::add(&mut config, &dir)?;
        Ok((config, new))
    };
    let (config, new) = match file.settings(|text| added(external::settings(text)?))? {
        Some(settings) => settings,
        None => added(Value::Mapping(Default::default()))?,
    };
    if new {
        file.write(serde_norway::to_string(&config)?.as_bytes())?;
    }
    Ok(())
}

/// What Hermes in `home` holds of its own, in ASP's portable forms:
/// `SOUL.md` outside Link's block as the persona of one `AGENTS.md`,
/// without what Hermes wrote there; its skills but `shipped`, each a
/// folder of its skills folder still as Hermes shipped it; and its memory
/// files as notes. What these forms can't carry is in `omissions`.
pub fn export(home: &Path, shipped: &BTreeSet<String>) -> anyhow::Result<asp::State> {
    let mut omissions = Vec::new();
    let soul = identity::read(&home.join(".hermes/SOUL.md"));
    let persona = or_left(soul, asp::Kind::Instructions, "SOUL.md", &mut omissions)
        .map(|text| text.as_deref().and_then(identity::outside_block))
        .map(|text| unseeded(&text.unwrap_or_default()).trim().to_string());
    let (skills, left) = skills(home, shipped)?;
    omissions.extend(left);
    // Hermes's own entries: those from elsewhere are never exported back.
    let written = identity::memory::written(home, "hermes")?;
    let memory = identity::memory::exported(
        home,
        &home.join(".hermes/memories"),
        "hermes",
        &["MEMORY.md", "USER.md"].map(String::from),
        |_, text| own_entries(text, &written).join(ENTRY),
        &mut omissions,
    )?;
    omissions.extend(other_memory(home)?);
    Ok(asp::State {
        // None where it can't be read: empty would clear the next's own.
        instructions: persona.map(|text| {
            let who = Identity {
                persona: Some(text).filter(|text| !text.is_empty()),
                ..Identity::default()
            };
            who.all().unwrap_or_default()
        }),
        skills: Some(skills),
        memory: Some(memory),
        omissions,
        ..asp::State::default()
    })
}

fn omitted(kind: asp::Kind, reason: String) -> NotTaken {
    NotTaken { kind, reason }
}

/// The names in folder `dir`, sorted: none when it isn't there.
pub(crate) fn names(dir: &Path) -> anyhow::Result<Vec<String>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err).within(format!("listing {}", dir.display())),
    };
    let mut names = Vec::new();
    for entry in entries {
        names.push(entry?.file_name().to_string_lossy().into_owned());
    }
    names.sort();
    Ok(names)
}

/// Hermes's `config.yaml` in `home`: none when there's none.
fn config(home: &Path) -> anyhow::Result<Option<Value>> {
    let text = identity::read(&home.join(".hermes/config.yaml"))?;
    text.as_deref().map(external::settings).transpose()
}

/// The folders of skills Hermes is told to read besides its own and
/// Link's.
fn external_dirs(home: &Path) -> anyhow::Result<Vec<PathBuf>> {
    match config(home)? {
        Some(config) => external::folders(home, &config),
        None => Ok(Vec::new()),
    }
}

/// Its skills in ASP's portable form, but those in `shipped`, and what of
/// them the form can't carry.
fn skills(
    home: &Path,
    shipped: &BTreeSet<String>,
) -> anyhow::Result<(Vec<asp::forms::Skill>, Vec<NotTaken>)> {
    let own = home.join(".hermes/skills");
    let mut folders: Vec<String> = identity::skill_folders(home, &own, &[])
        .into_iter()
        .filter(|folder| {
            !home
                .join(folder)
                .strip_prefix(&own)
                .is_ok_and(|at| shipped.contains(&at.display().to_string()))
        })
        .collect();
    let mut omissions = Vec::new();
    let dirs = or_left(
        external_dirs(home),
        asp::Kind::Skills,
        "What skills.external_dirs names in config.yaml",
        &mut omissions,
    );
    for dir in dirs.unwrap_or_default() {
        match std::fs::metadata(&dir) {
            Ok(meta) if meta.is_dir() => folders.extend(
                identity::skill_folders(&dir, &dir, &[])
                    .into_iter()
                    .map(|folder| dir.join(folder).display().to_string()),
            ),
            _ => omissions.push(omitted(
                asp::Kind::Skills,
                format!(
                    "skills.external_dirs names {}, which Link can't read: its skills stay there",
                    dir.display()
                ),
            )),
        }
    }
    let mut skills: Vec<asp::forms::Skill> = Vec::new();
    for skill in identity::skill_forms(home, &folders, &mut omissions) {
        if skills.iter().any(|held| held.name == skill.name) {
            omissions.push(omitted(
                asp::Kind::Skills,
                format!(
                    "Another skill named {} stays in Hermes: one of that name is carried",
                    skill.name
                ),
            ));
            continue;
        }
        skills.push(skill);
    }
    Ok((skills, omissions))
}

/// What Hermes remembers by means no ASP form carries: a memory provider
/// of its own, and files beside its two.
fn other_memory(home: &Path) -> anyhow::Result<Vec<NotTaken>> {
    let mut omissions = Vec::new();
    let config = or_left(
        config(home),
        asp::Kind::Memory,
        "The memory provider config.yaml names",
        &mut omissions,
    );
    if let Some(config) = config.flatten()
        && let Some(provider) = config["memory"]["provider"]
            .as_str()
            .filter(|p| !p.is_empty())
    {
        omissions.push(omitted(
            asp::Kind::Memory,
            format!("What its memory provider {provider} holds stays with that provider"),
        ));
    }
    let beside: Vec<String> = names(&home.join(".hermes/memories"))?
        .into_iter()
        .filter(|n| n.ends_with(".md") && n != "MEMORY.md" && n != "USER.md")
        .collect();
    if !beside.is_empty() {
        omissions.push(omitted(
            asp::Kind::Memory,
            format!(
                "{} in its memories folder stay there: Hermes reads only MEMORY.md and USER.md",
                beside.join(", ")
            ),
        ));
    }
    Ok(omissions)
}

#[cfg(test)]
mod external_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_own_install_keeps_what_it_remembered_from_elsewhere_as_its_own() {
        assert_eq!(
            owned("Its own.\n§\n(from link) test-note\n§\n(from openclaw) other\n"),
            "Its own.\n§\ntest-note\n§\nother\n"
        );
        assert_eq!(owned(""), "");
    }
    use link_harness_contract::harness::{Settings, identity::Identity};

    fn seeded() -> &'static str {
        &SEEDED.text[0]
    }

    fn settings(identity: Option<Identity>) -> Settings {
        Settings {
            identity,
            ..Settings::default()
        }
    }

    /// Q-harnesses-18/F1: the spec's standing instructions and owner
    /// reach Hermes's model, in `SOUL.md`, which it reads at every turn.
    #[test]
    fn standing_instructions_and_owner_reach_soul_md() {
        let home = link_test_kit::TempDir::new("hermes-standing-owner");
        let who = Identity {
            owner: Some("The owner is called test-owner.".into()),
            standing: Some("Answer briefly. test-standing".into()),
            ..Identity::default()
        };
        configure(&home, &settings(Some(who))).unwrap();
        let soul = std::fs::read_to_string(home.join(".hermes/SOUL.md")).unwrap();
        assert!(
            soul.contains("## Your owner\n\nThe owner is called test-owner."),
            "{soul}"
        );
        assert!(
            soul.contains("Answer briefly. test-standing\n\n## Your owner"),
            "{soul}"
        );
    }

    #[test]
    fn the_spec_s_identity_goes_into_soul_md_and_its_skills_folder_into_the_config() {
        let home = link_test_kit::TempDir::new("hermes-identity");
        std::fs::create_dir_all(home.join(".hermes")).unwrap();
        std::fs::write(home.join(".hermes/SOUL.md"), "Their own voice.\n").unwrap();
        std::fs::write(
            home.join(".hermes/config.yaml"),
            "model:\n  default: test\n",
        )
        .unwrap();
        let who = Identity {
            persona: Some("test-persona".into()),
            owner: Some("test-owner".into()),
            standing: Some("test-standing".into()),
            skills: vec!["test".into()],
        };
        std::fs::write(
            home.join(".hermes/SOUL.md"),
            format!("{}\nTheir own voice.\n", seeded()),
        )
        .unwrap();
        configure(&home, &settings(Some(who))).unwrap();
        let soul = std::fs::read_to_string(home.join(".hermes/SOUL.md")).unwrap();
        assert!(
            !soul.contains(seeded()),
            "the spec's persona takes the place of Hermes's: {soul}"
        );
        configure(&home, &settings(Some(Identity::default()))).unwrap();
        let soul = std::fs::read_to_string(home.join(".hermes/SOUL.md")).unwrap();
        assert_eq!(
            soul, "Their own voice.\n",
            "an identity emptied takes the block out"
        );
        let who = Identity {
            standing: Some("test-standing".into()),
            ..Identity::default()
        };
        configure(&home, &settings(Some(who))).unwrap();
        let soul = std::fs::read_to_string(home.join(".hermes/SOUL.md")).unwrap();
        assert!(soul.contains("test-standing") && soul.ends_with("Their own voice.\n"));
        let config = std::fs::read_to_string(home.join(".hermes/config.yaml")).unwrap();
        let dir = home.join(identity::skills_relative()).display().to_string();
        assert_eq!(config.matches(&dir).count(), 1, "{config}");
        assert!(config.contains("default: test"));
    }

    #[test]
    fn what_it_remembers_elsewhere_goes_into_memory_md_after_its_own() {
        let home = link_test_kit::TempDir::new("hermes-remember");
        std::fs::create_dir_all(home.join(".hermes/memories")).unwrap();
        let path = home.join(".hermes/memories/MEMORY.md");
        std::fs::write(&path, "Its own.\n§\n(from link) stale\n").unwrap();
        identity::memory::wrote(&home, "hermes", &["(from link) stale".into()]).unwrap();
        let note = |source: &str, text: &str| asp::forms::Note {
            path: "x".into(),
            text: text.into(),
            source: Some(source.into()),
            deleted: false,
        };
        let notes = [
            note("link", "# Notes\n- test-link-note\n"),
            note("openclaw", "- test-openclaw-note\n- test-link-note\n"),
            note("hermes", "Its own."),
            note("link", &"x".repeat(FILL_MAX)),
        ];
        // Each source of an entry it hadn't, once: Link's stale one went.
        assert_eq!(remember(&home, &notes).unwrap(), ["link", "openclaw"]);
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            text,
            "Its own.\n§\n(from link) test-link-note\n§\n(from openclaw) test-openclaw-note\n§\n(from openclaw) test-link-note\n"
        );
        let written = identity::memory::written(&home, "hermes").unwrap();
        let own = own_entries(&text, &written);
        assert_eq!(own, ["Its own."], "never exported back");
        assert!(remember(&home, &notes).unwrap().is_empty(), "none new");
        remember(&home, &[]).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "Its own.\n");
    }

    /// Only what Link wrote is Link's: an entry of Hermes's own that opens
    /// as one does stays, is exported, and keeps its opening.
    #[test]
    fn its_own_entry_that_opens_as_links_do_is_never_lost() {
        let home = link_test_kit::TempDir::new("hermes-remember-own");
        std::fs::create_dir_all(home.join(".hermes/memories")).unwrap();
        let path = home.join(".hermes/memories/MEMORY.md");
        std::fs::write(&path, "(from Maya) test tea\n").unwrap();
        let note = |source: &str, text: &str| asp::forms::Note {
            path: "x".into(),
            text: text.into(),
            source: Some(source.into()),
            deleted: false,
        };
        let theirs = note("openclaw", "- (from Ann) test bread\n");
        remember(&home, &[note("link", "- test note\n"), theirs]).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            text,
            "(from Maya) test tea\n§\n(from link) test note\n§\n(from openclaw) (from Ann) test bread\n"
        );
        let memory = export(&home, &BTreeSet::new()).unwrap().memory.unwrap();
        assert_eq!(memory[0].text, "(from Maya) test tea");
        assert_eq!(
            owned(&text),
            "(from Maya) test tea\n§\ntest note\n§\n(from Ann) test bread\n"
        );
        remember(&home, &[]).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, "(from Maya) test tea\n");
    }

    #[test]
    fn a_link_before_identity_leaves_hermes_s_files_alone() {
        let home = link_test_kit::TempDir::new("hermes-identity-old");
        configure(&home, &settings(None)).unwrap();
        assert!(!home.join(".hermes").exists());
    }

    #[test]
    fn its_own_persona_skills_and_memory_come_out_but_not_what_it_came_with() {
        let home = link_test_kit::TempDir::new("hermes-native");
        let skills = home.join(".hermes/skills");
        for skill in ["notes/summarize", "bundled", "from-hub", "test"] {
            let name = skill.rsplit('/').next().unwrap();
            std::fs::create_dir_all(skills.join(skill)).unwrap();
            let text = format!("---\nname: {name}\ndescription: {name} skill\n---\n");
            std::fs::write(skills.join(skill).join("SKILL.md"), text).unwrap();
        }
        let shipped = BTreeSet::from(["bundled".to_string()]);
        let export = |home: &Path| export(home, &shipped);
        assert_eq!(export(&home).unwrap().instructions.as_deref(), Some(""));
        let soul = identity::with_block("Call me Ada.", Some("from the spec"));
        std::fs::write(home.join(".hermes/SOUL.md"), soul).unwrap();
        std::fs::create_dir_all(home.join(".hermes/memories")).unwrap();
        std::fs::write(
            home.join(".hermes/memories/MEMORY.md"),
            "- test remembers\n",
        )
        .unwrap();
        let state = export(&home).unwrap();
        let who = Identity::of_agents_md(state.instructions.as_deref().unwrap());
        assert_eq!(who.persona.as_deref(), Some("Call me Ada."));
        let names: Vec<_> = state.skills.unwrap().into_iter().map(|s| s.name).collect();
        assert_eq!(
            names,
            ["from-hub", "summarize", "test"],
            "the hub's are its owner's"
        );
        let memory = state.memory.unwrap();
        assert_eq!(memory.len(), 1);
        assert_eq!(memory[0].source.as_deref(), Some("hermes:MEMORY.md"));
        std::fs::write(home.join(".hermes/SOUL.md"), format!("{}\n", seeded())).unwrap();
        assert_eq!(export(&home).unwrap().instructions.as_deref(), Some(""));
        let soul = format!(
            "{}{}\nCall me Ada.\n",
            identity::with_block("", Some("x")),
            seeded()
        );
        std::fs::write(home.join(".hermes/SOUL.md"), soul).unwrap();
        let state = export(&home).unwrap();
        let who = Identity::of_agents_md(state.instructions.as_deref().unwrap());
        assert_eq!(
            who.persona.as_deref(),
            Some("Call me Ada."),
            "its own, after the one Hermes wrote"
        );
    }

    #[test]
    fn what_its_owner_wrote_beside_hermes_s_persona_is_carried() {
        let home = link_test_kit::TempDir::new("hermes-seeded-line");
        std::fs::create_dir_all(home.join(".hermes")).unwrap();
        let carried = |soul: String| {
            std::fs::write(home.join(".hermes/SOUL.md"), soul).unwrap();
            let state = export(&home, &BTreeSet::new()).unwrap();
            Identity::of_agents_md(state.instructions.as_deref().unwrap()).persona
        };
        let added = format!("{} Always sign off as Ada.\n", seeded());
        assert_eq!(carried(added).as_deref(), Some("Always sign off as Ada."));
        let edited = seeded().replace("No filler", "Some filler");
        assert_eq!(carried(edited.clone()).as_deref(), Some(edited.as_str()));
        for text in &SEEDED.text {
            assert_eq!(carried(format!("{text}\n")), None, "{text}");
        }
    }

    #[test]
    fn what_no_portable_form_carries_is_named() {
        let home = link_test_kit::TempDir::new("hermes-omissions");
        let skill = home.join(".hermes/skills/draw");
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::write(
            skill.join("SKILL.md"),
            "---\nname: draw\ndescription: Draw.\n---\n",
        )
        .unwrap();
        std::fs::write(skill.join("logo.png"), [0x89, 0xff, 0x00]).unwrap();
        let mine = home.join("mine/walk");
        std::fs::create_dir_all(&mine).unwrap();
        std::fs::write(
            mine.join("SKILL.md"),
            "---\nname: walk\ndescription: Walk.\n---\n",
        )
        .unwrap();
        std::fs::create_dir_all(home.join(".hermes/memories")).unwrap();
        std::fs::write(home.join(".hermes/memories/notes.md"), "x").unwrap();
        std::fs::write(
            home.join(".hermes/config.yaml"),
            "memory:\n  provider: honcho\nskills:\n  external_dirs: [~/mine, /nowhere/skills]\n",
        )
        .unwrap();
        let state = export(&home, &BTreeSet::new()).unwrap();
        let carried: Vec<_> = state.skills.unwrap().into_iter().map(|s| s.name).collect();
        assert_eq!(carried, ["draw", "walk"]);
        let said: Vec<_> = state.omissions.iter().map(|o| o.reason.as_str()).collect();
        let said = said.join("\n");
        for named in ["logo.png", "/nowhere/skills", "honcho", "notes.md"] {
            assert!(said.contains(named), "{named}: {said}");
        }
    }

    /// Instructions that can't be read are named and never given as none,
    /// which would empty the next harness's own.
    #[test]
    fn instructions_that_cannot_be_read_are_never_given_as_empty() {
        let home = link_test_kit::TempDir::new("hermes-unread-instructions");
        assert_eq!(
            export(&home, &BTreeSet::new())
                .unwrap()
                .instructions
                .as_deref(),
            Some("")
        );
        std::fs::create_dir_all(home.join(".hermes/SOUL.md")).unwrap();
        let state = export(&home, &BTreeSet::new()).unwrap();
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
        let home = link_test_kit::TempDir::new("hermes-team-folder");
        let environment = serde_json::json!({
            "teams": [{"name": "research", "id": "t", "member": "scout",
                       "shared": "/srv/research/shared"}],
            "folders": {"teams": {"research": {"write": ["."]}}},
        });
        let settings = link_harness_contract::harness::Settings {
            environment: Some(serde_json::from_value(environment).unwrap()),
            ..Default::default()
        };
        std::fs::create_dir_all(home.join(".hermes")).unwrap();
        configure(&home, &settings).unwrap();
        let told = std::fs::read_to_string(home.join(".hermes/SOUL.md")).unwrap();
        assert!(told.contains("`/srv/research/shared/`"), "{told}");
    }
}
