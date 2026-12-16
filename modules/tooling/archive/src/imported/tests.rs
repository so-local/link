use link_archive::{Missing, Selection, Setup};

use super::*;

fn sel(kind: &str, name: &str) -> Selection {
    Selection::new(kind, name).unwrap()
}

/// What an agent's start asks: its model provider's credential.
fn credential() -> Missing {
    Missing {
        what: "Its model provider's credential (anthropic)".into(),
        setup: Setup::Start,
    }
}

/// Agent `name`, brought along or not, opening `opens`, needing nothing.
fn agent(name: &str, brought: bool, opens: &[&str]) -> ImportedThing {
    ImportedThing {
        was: sel("agent", name),
        name: name.into(),
        missing: Vec::new(),
        notes: Vec::new(),
        facts: Vec::new(),
        opens: opens.iter().map(|o| o.to_string()).collect(),
        take_back: Some(format!("lnk agent permission remove --agent {name}")),
        next: format!("lnk agent start --agent {name}"),
        moves: Some(format!("lnk agent move <cloud> --agent {name}")),
        brought,
        with: Vec::new(),
    }
}

/// What a person reads: stdout, then stderr.
fn shown(imported: &Imported) -> (String, String) {
    let (mut out, captured) = Out::capture(false, &["archive", "import", "suite.tar.gz"]);
    let done = show(&mut out, imported);
    out.finish(Ok(done));
    (captured.stdout(), captured.stderr())
}

/// Executive Suite as its import brings it, in the team's order: one
/// success naming the team and counting its agents, its lead and its
/// members as one list in that order, what every member needs said once,
/// which the team's start asks, what every member opens said once and
/// then what each opens beyond it, rows shared by members opening the
/// same, and the team's start and its move to a cloud as the Next, never
/// a member's own.
#[test]
fn a_team_reads_as_one_in_its_own_order() {
    const WEB: &[&str] = &["--files.write .", "--tools.names web"];
    let members = ["ceo", "coo", "cfo", "cto", "cmo", "cdo"];
    let team = ImportedThing {
        was: sel("team", "company"),
        name: "company".into(),
        missing: Vec::new(),
        notes: Vec::new(),
        facts: vec![
            ("Lead".into(), vec!["ceo".into()]),
            ("Members".into(), members.map(String::from).to_vec()),
        ],
        opens: Vec::new(),
        take_back: None,
        next: "lnk agent team start company".into(),
        moves: Some("lnk agent team move company --cloud <cloud>".into()),
        brought: false,
        with: members.iter().map(|m| sel("agent", m)).collect(),
    };
    let cto = agent(
        "cto",
        true,
        &[
            "--files.write .",
            "--files.write_dot_files .",
            "--commands.toolchains jvm",
        ],
    );
    let mut imported = Imported {
        things: vec![
            team,
            agent("ceo", true, WEB),
            agent("coo", true, WEB),
            agent("cfo", true, &["--files.write ."]),
            cto,
            agent("cmo", true, WEB),
            agent("cdo", true, WEB),
        ],
    };
    for member in &mut imported.things[1..] {
        member.missing.push(credential());
    }
    let (stdout, stderr) = shown(&imported);
    assert_eq!(
        stdout,
        "✓ Imported team company and its 6 agents.\n\
         \nLead     ceo\
         \nMembers  ceo, coo, cfo, cto, cmo, and cdo\n\
         \nNAME          NEEDS\
         \nevery member  Its model provider's credential (anthropic)\n\
         \nWhat Each Sandbox File Opens\
         \n  every member        --files.write .\
         \n  ceo, coo, cmo, cdo  --tools.names web\
         \n  cto                 --files.write_dot_files ., --commands.toolchains jvm\n",
        "{stdout}"
    );
    assert_eq!(
        stderr,
        "\nNext\
         \n  lnk agent team start company                  start it, asking what it needs\
         \n  lnk agent team move company --cloud <cloud>   move it to a cloud\n",
        "{stderr}"
    );
}

/// A member's need its start asks is set up by the team's start, which
/// asks it once for every member, never by the member's own; a need with
/// a command of its own names that command.
#[test]
fn a_members_need_is_set_up_by_its_teams_start() {
    let team = ImportedThing {
        was: sel("team", "company"),
        name: "company".into(),
        missing: Vec::new(),
        notes: Vec::new(),
        facts: Vec::new(),
        opens: Vec::new(),
        take_back: None,
        next: "lnk agent team start company".into(),
        moves: Some("lnk agent team move company --cloud <cloud>".into()),
        brought: false,
        with: vec![sel("agent", "ceo"), sel("agent", "cto")],
    };
    let mut cto = agent("cto", true, &[]);
    cto.missing.push(credential());
    cto.missing.push(Missing {
        what: "Its slack connection".into(),
        setup: Setup::Command("lnk agent connect slack --agent cto".into()),
    });
    let (stdout, stderr) = shown(&Imported {
        things: vec![team, agent("ceo", true, &[]), cto],
    });
    assert!(
        stdout.contains(
            "NAME  NEEDS                                        SET UP WITH\
             \ncto   Its model provider's credential (anthropic)  lnk agent team start company\
             \ncto   Its slack connection                         lnk agent connect slack --agent cto\n"
        ),
        "{stdout}"
    );
    assert!(!stdout.contains("lnk agent start"), "{stdout}");
    assert!(
        stderr.contains(
            "lnk agent team start company                  start it, asking what it needs"
        ),
        "{stderr}"
    );
}

/// One agent reads the same way: the success names it, its section says
/// what its sandbox file opens, what it still needs is a table, and the
/// Next starts it, moves it to a cloud and takes a grant back.
#[test]
fn one_agent_reads_the_same_way() {
    let mut work = agent("work", false, &["--files.write .", "--internet.hosts '*'"]);
    work.missing.push(credential());
    work.missing.push(Missing {
        what: "Its telegram connection".into(),
        setup: Setup::Command("lnk agent connect telegram --agent work".into()),
    });
    let (stdout, stderr) = shown(&Imported { things: vec![work] });
    assert!(stdout.starts_with("✓ Imported agent work.\n"), "{stdout}");
    // Its start asks one need, and a command of its own sets up the
    // other, so the table names how for each.
    for setup in [
        "lnk agent start --agent work",
        "lnk agent connect telegram --agent work",
    ] {
        assert!(stdout.contains(setup), "{setup}: {stdout}");
    }
    assert!(
        stdout.contains(
            "What Its Sandbox File Opens\n  work  --files.write ., --internet.hosts '*'\n"
        ),
        "{stdout}"
    );
    assert_eq!(
        stderr,
        "\nNext\
         \n  lnk agent start --agent work                      start it, asking what it needs\
         \n  lnk agent move <cloud> --agent work               move it to a cloud\
         \n  lnk agent permission remove --agent work <flag>   take back what it opens\n",
        "{stderr}"
    );
}
