//! The skills folders a person named themselves (`skills.external_dirs`).

use super::*;
use link_harness_contract::harness::{Settings, identity::Identity};

/// A home whose `config.yaml` is `config`.
fn home_with(name: &str, config: &str) -> link_test_kit::TempDir {
    let home = link_test_kit::TempDir::new(name);
    std::fs::create_dir_all(home.join(".hermes")).unwrap();
    std::fs::write(home.join(".hermes/config.yaml"), config).unwrap();
    home
}

fn skill(folder: &Path, name: &str) {
    let folder = folder.join(name);
    std::fs::create_dir_all(&folder).unwrap();
    let text = format!("---\nname: {name}\ndescription: {name}.\n---\n");
    std::fs::write(folder.join("SKILL.md"), text).unwrap();
}

fn configured(home: &Path) -> anyhow::Result<Vec<String>> {
    let settings = Settings {
        identity: Some(Identity::default()),
        ..Settings::default()
    };
    configure(home, &settings)?;
    let text = std::fs::read_to_string(home.join(".hermes/config.yaml"))?;
    let config: Value = serde_norway::from_str(&text)?;
    let dirs = config["skills"]["external_dirs"].as_sequence().unwrap();
    Ok(dirs.iter().map(|d| d.as_str().unwrap().into()).collect())
}

/// Each way Hermes takes them: Link's own folder is added, and the
/// person's stay as they wrote them.
#[test]
fn links_folder_goes_beside_the_persons_own() {
    for (skills, theirs) in [
        ("{external_dirs: ~/mine}", vec!["~/mine"]),
        ("{external_dirs: [~/mine, $MINE]}", vec!["~/mine", "$MINE"]),
        ("{external_dirs: ''}", vec![]),
        ("{external_dirs: }", vec![]),
        ("[]", vec![]),
        ("", vec![]),
    ] {
        let home = home_with("hermes-dirs-configure", &format!("skills: {skills}\n"));
        let links = home.join(identity::skills_relative()).display().to_string();
        let wanted: Vec<String> = theirs.into_iter().map(String::from).collect();
        let wanted = [wanted, vec![links]].concat();
        assert_eq!(configured(&home).unwrap(), wanted, "{skills}");
        assert_eq!(configured(&home).unwrap(), wanted, "{skills}, again");
    }
}

/// Settings Link can't add to are named with what to do, and stay as they
/// were.
#[test]
fn a_config_that_holds_no_settings_is_named_and_stays() {
    for config in [
        "- a\n",
        "bare text\n",
        "skills: [a]\n",
        "skills:\n  a: [b\n",
    ] {
        let home = home_with("hermes-dirs-unread", config);
        let said = format!("{:#}", configured(&home).unwrap_err());
        assert!(said.contains("config.yaml can't be read"), "{said}");
        let kept = std::fs::read_to_string(home.join(".hermes/config.yaml")).unwrap();
        assert_eq!(kept, config);
    }
}

/// Skills come from every folder Hermes reads, however it's written, and
/// one that can't be read is named.
#[test]
fn skills_come_from_each_folder_as_hermes_reads_it() {
    let taken = |dirs: &str| {
        let home = home_with(
            "hermes-dirs-export",
            &format!("skills:\n  external_dirs: {dirs}\n"),
        );
        skill(&home.join("mine"), "walk");
        skill(&home.join(".hermes/near"), "near");
        skill(&home.join(".hermes/skills"), "own");
        std::os::unix::fs::symlink("mine", home.join("linked")).unwrap();
        let env = format!("MINE={}\n", home.join("mine").display());
        std::fs::write(home.join(".hermes/.env"), env).unwrap();
        let state = export(&home, &BTreeSet::new()).unwrap();
        let skills: Vec<_> = state.skills.unwrap().into_iter().map(|s| s.name).collect();
        let left: Vec<_> = state.omissions.into_iter().map(|o| o.reason).collect();
        (skills, left.join("\n"))
    };
    for dirs in [
        "~/mine",
        "' ~/mine '",
        "[~/mine]",
        "['${MINE}']",
        "$MINE",
        "['${HOME}/mine', ~/mine]",
        "~/linked",
        "['$HERMES_HOME/../mine', ~/.hermes/skills]",
    ] {
        let (skills, left) = taken(dirs);
        assert_eq!(skills, ["own", "walk"], "{dirs}: {left}");
        assert_eq!(left, "", "{dirs}");
    }
    assert_eq!(taken("near").0, ["own", "near"], "from Hermes's own home");
    for (dirs, named) in [
        ("['${GONE}/x']", "${GONE}/x"),
        ("~other/x", "~other/x"),
        ("[7]", "7"),
    ] {
        let (skills, left) = taken(dirs);
        assert_eq!(skills, ["own"]);
        assert!(left.contains(named), "{dirs}: {left}");
    }
}

/// A config cut short is named, and what else Hermes holds still goes.
#[test]
fn a_config_cut_short_holds_up_nothing_else() {
    let home = home_with("hermes-dirs-cut", "skills:\n  external_dirs: [~/mi");
    skill(&home.join(".hermes/skills"), "own");
    let state = export(&home, &BTreeSet::new()).unwrap();
    assert_eq!(state.skills.unwrap().len(), 1);
    let kinds: Vec<_> = state.omissions.iter().map(|o| o.kind).collect();
    assert_eq!(kinds, [asp::Kind::Skills, asp::Kind::Memory]);
    assert!(state.omissions[0].reason.contains("config.yaml"));
}
