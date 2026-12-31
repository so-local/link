//! Teams, each a file and a folder, that bring their members along.

use std::cell::RefCell;
use std::path::Path;

use link_test_kit::TempDir;

use super::*;

/// An owner of teams, each a file in `~/Link/Safe/Teams` naming its
/// members, one a line, and a folder in `~/Link/Teams`: it brings each
/// member along, labelled by its line, and its export carries the file
/// with a line of its own added. It notes the names its adoption is told.
#[derive(Default)]
struct Teams {
    agents: Fake,
    told: RefCell<Vec<String>>,
}

impl Owner for Teams {
    fn check(&self, thing: &ThingFolders) -> anyhow::Result<()> {
        let file = thing.folder(team_file_entry()).unwrap();
        anyhow::ensure!(file.is_file(), "{} isn't a file", file.display());
        Ok(())
    }
    /// Its members in its file's order, each by its label.
    fn order(&self, thing: &ThingFolders) -> anyhow::Result<Vec<String>> {
        let file = thing.folder(team_file_entry()).unwrap();
        Ok(std::fs::read_to_string(file)?
            .lines()
            .map(|member| format!("m-{member}"))
            .collect())
    }
    fn running(&self, _: &ThingFolders) -> anyhow::Result<Option<Running>> {
        Ok(None)
    }
    fn carry(&self, thing: &ThingFolders, staging: &Path) -> anyhow::Result<Carried> {
        let file = thing.folder(team_file_entry()).unwrap();
        let text = std::fs::read_to_string(file)?;
        let with = staging.join("team.toml");
        write(&with, &format!("{text}carried\n"));
        Ok(Carried {
            notes: Vec::new(),
            missing: false,
            replaced: vec![Replaced {
                file: file.clone(),
                with: Some(with),
            }],
            with: text
                .lines()
                .map(|member| (format!("m-{member}"), sel(&format!("agent.{member}"))))
                .collect(),
        })
    }
    fn missing(&self, _: &ThingFolders) -> anyhow::Result<Vec<Missing>> {
        Ok(Vec::new())
    }
    fn adopt(
        &self,
        thing: &ThingFolders,
        was: &str,
        with: &std::collections::BTreeMap<String, String>,
    ) -> anyhow::Result<Adopted> {
        let adopted: Vec<String> = self
            .agents
            .asked
            .borrow()
            .iter()
            .filter(|a| a.starts_with("adopt"))
            .cloned()
            .collect();
        self.told.borrow_mut().push(format!(
            "adopt {} was {was} with {with:?} after {}",
            thing.name,
            adopted.len()
        ));
        Ok(Adopted {
            notes: Vec::new(),
            next: format!("lnk agent team start {}", thing.name),
        })
    }
}

impl Owners for Teams {
    fn of(&self, kind: &str) -> Option<&dyn Owner> {
        match kind {
            "agent" => Some(&self.agents as &dyn Owner),
            "team" => Some(self as &dyn Owner),
            _ => None,
        }
    }
}

fn team_file_entry() -> link_files::layout::map::Entry {
    link_files::layout::map::Entry::Home(link_files::layout::Home::TeamSpecs)
}

/// Team `name` on `roots` of agents `members`, each made too.
fn team(roots: &Roots, name: &str, members: &[&str]) {
    for member in members {
        agent(roots, member);
    }
    let lines: String = members.iter().map(|m| format!("{m}\n")).collect();
    write(
        &roots.link.join("Safe/Teams").join(format!("{name}.toml")),
        &lines,
    );
    write(
        &roots.link.join("Teams").join(name).join("shared/plan.md"),
        "Plan",
    );
}

/// A team, a file each, goes with its folder and every member it brings,
/// though only it was selected: the archive records whom it brings, and
/// import adopts each member before the team, telling it the name each
/// member took here.
#[test]
fn a_team_brings_its_members_and_its_file() {
    let dir = TempDir::new("archive-team");
    let (from, to) = (machine(&dir, "a"), machine(&dir, "b"));
    team(&from, "suite", &["ceo", "cfo"]);
    agent(&from, "other");
    let owners = Teams::default();
    let out = dir.join("suite.tar.gz");
    let exported = export(&from, &[sel("team.suite")], &owners, &out, "A team", None).unwrap();
    assert_eq!(
        exported
            .things
            .iter()
            .map(|(s, _)| s.to_string())
            .collect::<Vec<_>>(),
        ["team.suite", "agent.ceo", "agent.cfo"]
    );
    let manifest = read_manifest(&out).unwrap();
    assert_eq!(manifest.map["link.team-specs"], "Safe/Teams");
    assert_eq!(
        manifest.things["team.suite"].with,
        [
            ("m-ceo".to_string(), "agent.ceo".to_string()),
            ("m-cfo".into(), "agent.cfo".into())
        ]
        .into()
    );
    // The file goes as its owner carries it; this machine's stays as it was.
    assert_eq!(
        std::fs::read_to_string(from.link.join("Safe/Teams/suite.toml")).unwrap(),
        "ceo\ncfo\n"
    );

    let picks = parse_picks("team.suite,agent.ceo=agent.chief").unwrap();
    let imported = import(&out, &to, Some(&picks), &owners, None).unwrap();
    assert_eq!(
        imported
            .things
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>(),
        ["suite", "chief", "cfo"]
    );
    assert_eq!(
        imported
            .things
            .iter()
            .map(|t| t.brought)
            .collect::<Vec<_>>(),
        // ceo, picked by name, keeps its own start; cfo came with the team.
        [false, false, true]
    );
    assert_eq!(
        std::fs::read_to_string(to.link.join("Safe/Teams/suite.toml")).unwrap(),
        "ceo\ncfo\ncarried\n"
    );
    assert_eq!(
        std::fs::read_to_string(to.link.join("Teams/suite/shared/plan.md")).unwrap(),
        "Plan"
    );
    assert!(to.link.join("Agents/chief").is_dir());
    assert!(!to.link.join("Agents/other").exists());
    assert_eq!(
        owners.told.borrow().as_slice(),
        [r#"adopt suite was suite with {"m-ceo": "agent.chief", "m-cfo": "agent.cfo"} after 2"#]
    );
}

/// A team's name is taken here while its file is, though it has no
/// folder, and `--all` finds a team by its file.
#[test]
fn a_teams_file_alone_takes_its_name() {
    let dir = TempDir::new("archive-team-name");
    let roots = machine(&dir, "a");
    write(&roots.link.join("Safe/Teams/solo.toml"), "");
    assert!(roots.taken("teams", "solo"));
    assert!(!roots.taken("teams", "other"));
    let owners = Teams::default();
    assert_eq!(everything(&roots, &owners).unwrap(), [sel("team.solo")]);
}

/// An archive whose thing brings one it doesn't hold is refused before
/// anything is staged.
#[test]
fn a_thing_brought_along_must_be_in_the_archive() {
    let manifest: Manifest = link_files::saved::parse(
        "schema = 1\n[map]\n\"link.teams\" = \"Teams\"\n\"link.team-specs\" = \"Safe/Teams\"\n\
         [\"team.suite\"]\nwith = { ceo = \"agent.ceo\" }\n",
    )
    .unwrap();
    let err = crate::reading::Plan::of(&manifest).err().unwrap();
    assert!(format!("{err:#}").contains("brings agent.ceo"), "{err:#}");
}

/// A team that is its file alone, with no folder, exports and imports:
/// a kind kept as one file needs none of its folders. A team's folder
/// left behind without its file isn't a team, so `--all` passes it over.
#[test]
fn a_team_with_no_folder_goes_and_a_folder_alone_is_no_team() {
    let dir = TempDir::new("archive-team-no-folder");
    let (from, to) = (machine(&dir, "a"), machine(&dir, "b"));
    agent(&from, "scout");
    write(&from.link.join("Safe/Teams/solo.toml"), "scout\n");
    std::fs::create_dir_all(from.link.join("Teams/gone/shared")).unwrap();
    let owners = Teams::default();
    assert_eq!(
        everything(&from, &owners).unwrap(),
        [sel("agent.scout"), sel("team.solo")]
    );
    let out = dir.join("solo.tar.gz");
    export(&from, &[sel("team.solo")], &owners, &out, "A team", None).unwrap();
    import(&out, &to, None, &owners, None).unwrap();
    assert!(to.link.join("Safe/Teams/solo.toml").is_file());
    assert!(!to.link.join("Teams/solo").exists());
}

/// A team's names are asked in its owner's order, the team's first and
/// then each member as its file lists them, never the archive's
/// alphabetical one, and its result lists them so; each member is still
/// adopted before the team. Its export lists them in the same order.
#[test]
fn a_teams_names_are_asked_in_its_own_order() {
    let dir = TempDir::new("archive-team-order");
    let (from, to) = (machine(&dir, "a"), machine(&dir, "b"));
    team(&from, "suite", &["zed", "amy", "kim"]);
    let owners = Teams::default();
    let out = dir.join("suite.tar.gz");
    let exported = export(&from, &[sel("team.suite")], &owners, &out, "A team", None).unwrap();
    assert_eq!(
        exported
            .things
            .iter()
            .map(|(s, _)| s.to_string())
            .collect::<Vec<_>>(),
        ["team.suite", "agent.zed", "agent.amy", "agent.kim"]
    );
    let mut script = Script::new(&["n", "n", "y", "ann", "n"]);
    let imported = import(&out, &to, None, &owners, Some(&mut script)).unwrap();
    assert_eq!(
        script.told,
        [
            "This team is named suite. Rename it?",
            "This agent is named zed. Rename it?",
            "This agent is named amy. Rename it?",
            "Name: ",
            "This agent is named kim. Rename it?",
        ]
    );
    assert_eq!(
        imported
            .things
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>(),
        ["suite", "zed", "ann", "kim"]
    );
    assert_eq!(
        imported.things[0].with,
        [sel("agent.zed"), sel("agent.ann"), sel("agent.kim")]
    );
    assert_eq!(
        owners.told.borrow().as_slice(),
        [
            r#"adopt suite was suite with {"m-amy": "agent.ann", "m-kim": "agent.kim", "m-zed": "agent.zed"} after 3"#
        ]
    );
}
