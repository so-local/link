use super::*;

fn research() -> TeamPlace {
    TeamPlace {
        name: "research".into(),
        id: "t4m9q2x7k1ab".into(),
        member: "writer".into(),
        purpose: Some("drafts the report".into()),
        teammates: vec![Teammate {
            name: "checker".into(),
            id: "p3q4r5s6t7u8".into(),
            purpose: Some("checks every claim".into()),
        }],
        shared: Some("/home/me/Link/Teams/research/shared".into()),
    }
}

fn grant(write: &[&str], read: &[&str]) -> TeamFolders {
    TeamFolders {
        write: write.iter().map(|s| s.to_string()).collect(),
        read: read.iter().map(|s| s.to_string()).collect(),
    }
}

/// The roster names each teammate with the agent ID its messages carry,
/// so a model can tell who wrote, and says how to message them.
#[test]
fn a_roster_maps_each_teammate_to_its_agent() {
    assert_eq!(
        research().roster(),
        "You're writer on team research: drafts the report. Your teammates:\n\
         - checker (agent p3q4r5s6t7u8): checks every claim\n\
         Send them a message with agent__send, `to` one's name or research for all of them. \
         It waits for each answer and gives it to you, so answer with it in the same turn: an answer later than that comes to you as a message from them, never from your owner.\n"
    );
    let alone = TeamPlace {
        name: "press".into(),
        member: "writer".into(),
        ..Default::default()
    };
    assert_eq!(
        alone.roster(),
        "You're writer on team press. No one else is on it yet.\n"
    );
}

/// The shared folder is named by the paths the sandbox binds, each
/// folder whole, and only what the grant reaches.
#[test]
fn a_shared_folder_is_named_by_its_paths_on_disk() {
    let team = research();
    assert_eq!(
        team.folder_on_disk(Some(&grant(&["drafts"], &["sources"]))),
        Some(
            "The team shares a folder: you may change `/home/me/Link/Teams/research/shared/drafts/`; \
             you may read `/home/me/Link/Teams/research/shared/sources/`, and nothing else of it.\n"
                .into()
        )
    );
    assert_eq!(
        team.folder_on_disk(Some(&grant(&["."], &[]))),
        Some(
            "The team shares a folder: you may change `/home/me/Link/Teams/research/shared/`, \
             and nothing else of it.\n"
                .into()
        )
    );
    for none in [None, Some(grant(&[], &[]))] {
        assert_eq!(team.folder_on_disk(none.as_ref()), None);
    }
    let folderless = TeamPlace {
        shared: None,
        ..research()
    };
    assert_eq!(folderless.folder_on_disk(Some(&grant(&["."], &[]))), None);
}

/// The section holds every team under one heading, each with its
/// folder where it has a grant, and is none on no team.
#[test]
fn the_section_holds_every_team_under_its_heading() {
    let mut environment = Environment {
        teams: vec![
            research(),
            TeamPlace {
                name: "press".into(),
                member: "writer".into(),
                shared: Some("/home/me/Link/Teams/press/shared".into()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    environment
        .folders
        .teams
        .insert("research".into(), grant(&["."], &[]));
    let text = section(Some(&environment)).unwrap();
    assert!(text.starts_with(&format!("## {HEADING}\n\nYou're writer on team research")));
    assert!(text.contains("you may change `/home/me/Link/Teams/research/shared/`"));
    assert!(text.ends_with("You're writer on team press. No one else is on it yet."));
    assert!(!text.contains("press/shared"), "{text}");
    assert_eq!(section(Some(&Environment::default())), None);
    assert_eq!(section(None), None);
}
