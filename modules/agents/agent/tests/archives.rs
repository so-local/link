//! An agent carried by `lnk archive`: the real archive module asking this
//! module's answers, behind a core that lists only this module.

use std::path::{Path, PathBuf};
use std::process::Output;

use link_test_kit::{TempDir, env};

/// A machine whose `lnk` lists the agent module as answering the archive
/// questions, the real `lnk-agent` beside it.
fn machine(test: &str) -> (TempDir, PathBuf) {
    let home = TempDir::new(test);
    let bin = home.join("bin");
    crate::common::harness(&bin);
    let lnk = bin.join("lnk");
    link_test_kit::write_core(
        &lnk,
        r#"#!/bin/sh
case "$*" in
  "module list --json")
    echo '[{"name": "agent", "installed": true, "bare": true, "answers": ["archive.check", "archive.running", "archive.carry", "archive.missing", "archive.adopt"]}]' ;;
  *) echo "fake lnk: $*" >&2; exit 1 ;;
esac
"#,
    )
    .unwrap();
    (home, lnk)
}

fn archive(home: &Path, lnk: &Path, args: &[&str]) -> Output {
    env::command(link_test_kit::programs().join("lnk-archive"), home)
        .env("LNK_EXE", lnk)
        .args(args)
        .output()
        .unwrap()
}

fn said(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr)
}

fn ok(output: &Output) -> String {
    let text = said(output);
    assert!(output.status.success(), "{text}");
    text
}

const ID: &str = "c0d3r1a2b3c4";

/// Agent `name` on Link Harness with a hosted model, a skill, a note
/// and a Telegram connection.
fn an_agent(home: &Path, name: &str, harness: &str) {
    crate::common::write_agent(
        home,
        name,
        &format!(
            "id = \"agent:{ID}\"\nport = 23000\nharness = \"{harness}\"\nfiles = \"~/Link/Agents/{name}/home\"\n\
             [model]\nprovider = \"anthropic\"\napi_key = \"sk-ant-secret-key\"\n\n{}",
            crate::common::connection(
                "telegram",
                &["token"],
                "token = \"123:SECRET\"",
                "id = \"7\"\nname = \"coder_bot\"",
            )
        ),
    );
    let own = home.join("Link/Agents").join(name);
    std::fs::create_dir_all(own.join("home")).unwrap();
    std::fs::write(own.join("home/notes.txt"), "notes").unwrap();
    let skill = own.join("agent/skills/review");
    std::fs::create_dir_all(&skill).unwrap();
    std::fs::write(
        skill.join("SKILL.md"),
        "---\nname: review\ndescription: Review a diff\n---\n# Review\n",
    )
    .unwrap();
}

/// The evidence of a call proposed in work this machine names: the
/// agent's ID, its session and its attempt here.
fn proposed_here() -> link_harness_wire::evidence::Evidence {
    use link_harness_wire::evidence::{Evidence, Phase, Proposal, Record};
    Evidence::new(Record::Proposed(Proposal {
        phase: Phase::Turn,
        attempt: "turn-1".into(),
        work: Some(link_interactions_contract::WorkRef {
            kind: link_interactions_contract::WorkKind::Conversation,
            owner: link_interactions_contract::Actor::Owner,
            agent: ID.into(),
            session: "link:main".into(),
            task: None,
            attempt: "turn-1".into(),
            generation: 1,
            control_revision: 0,
        }),
        started_unix_ms: 0,
        calls: Vec::new(),
    }))
}

/// Its `link:main` chat, in its data: a message, then the evidence of a
/// call proposed in work this machine names.
fn a_chat(home: &Path, name: &str) {
    let chat = home
        .join(".lnk/data/agents")
        .join(name)
        .join("chats/link-main");
    std::fs::create_dir_all(&chat).unwrap();
    let said =
        serde_json::json!({"seq": 1, "role": "user", "text": "Hi", "at": "2026-11-20T09:00:00Z"});
    let proposed = serde_json::json!({"seq": 2, "role": "evidence", "text": "",
        "at": "2026-11-20T09:00:01Z", "evidence": proposed_here()});
    std::fs::write(chat.join("events.jsonl"), format!("{said}\n{proposed}\n")).unwrap();
}

/// What a `.tar.gz` holds, decompressed.
fn unpacked(path: &Path) -> String {
    let mut text = Vec::new();
    std::io::Read::read_to_end(
        &mut flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()),
        &mut text,
    )
    .unwrap();
    String::from_utf8_lossy(&text).into_owned()
}

#[test]
fn an_exported_agent_is_imported_as_a_new_agent_without_its_secrets() {
    let (here, here_lnk) = machine("archive-agent-here");
    let (there, there_lnk) = machine("archive-agent-there");
    an_agent(&here, "coder", "link");
    a_chat(&here, "coder");
    let exported = ok(&archive(
        &here,
        &here_lnk,
        &["export", "--select", "agent.coder"],
    ));
    let file = here.join("Link/Archive/coder.tar.gz");
    assert!(file.is_file(), "{exported}");
    // State only: no key, token, ID or port of this machine's.
    let inside = unpacked(&file);
    for secret in [
        "sk-ant-secret-key",
        "123:SECRET",
        ID,
        "23000",
        "identity.toml",
    ] {
        assert!(!inside.contains(secret), "{secret} is in the archive");
    }
    assert!(inside.contains("Agents/coder/agent/skills/review/SKILL.md"));

    let path = file.display().to_string();
    let imported = ok(&archive(
        &there,
        &there_lnk,
        &["import", &path, "--select", "agent.coder=agent.mine"],
    ));
    assert!(
        imported.contains("lnk agent start --agent mine"),
        "{imported}"
    );
    assert!(imported.contains("anthropic"), "{imported}");
    assert!(
        imported.contains("lnk agent connect telegram --agent mine"),
        "{imported}"
    );
    let identity = crate::common::record(&there, "mine", "identity.toml");
    let id = identity["id"].as_str().unwrap();
    assert_ne!(id, ID, "a copy has an ID of its own");
    assert!(identity["service"].is_string() && identity["owner"]["kind"].is_string());
    assert!(crate::common::record(&there, "mine", "here.toml")["port"].is_u64());
    let settings = std::fs::read_to_string(there.join("Link/Safe/Agents/mine/agent.toml")).unwrap();
    // Stored relative to the Link folder, so it follows the folder.
    assert!(
        settings.contains("files = \"Agents/mine/home\""),
        "{settings}"
    );
    // Its archive chose its tools: its first start offers none on top.
    assert!(settings.contains("tools_offered = true"), "{settings}");
    assert_eq!(
        std::fs::read_to_string(there.join("Link/Agents/mine/home/notes.txt")).unwrap(),
        "notes"
    );
    // Its chat whole, each event read as it was written, the work it was
    // proposed in none: what named this machine's stayed here.
    let log =
        std::fs::read_to_string(there.join(".lnk/data/agents/mine/chats/link-main/events.jsonl"))
            .unwrap();
    let events: Vec<serde_json::Value> = log
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(events.len(), 2, "{log}");
    assert_eq!(events[0]["text"], "Hi");
    assert!(
        log.lines().nth(1).unwrap().starts_with(r#"{"seq":2,"#),
        "{log}"
    );
    let evidence: link_harness_wire::evidence::Evidence =
        serde_json::from_value(events[1]["evidence"].clone()).unwrap();
    let mut expected = proposed_here();
    if let link_harness_wire::evidence::Record::Proposed(proposal) = &mut expected.record {
        proposal.work = None;
    }
    assert_eq!(evidence, expected);
    // Here, its chat is as it was.
    let kept =
        std::fs::read_to_string(here.join(".lnk/data/agents/coder/chats/link-main/events.jsonl"))
            .unwrap();
    assert!(kept.contains(ID), "{kept}");
    // In its kind's list, by its new name.
    assert_eq!(link_agent_names(&there), ["mine"]);
}

/// The agents a machine's own files say it has.
fn link_agent_names(home: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(home.join(".lnk/safe/agents"))
        .unwrap()
        .flatten()
        .filter(|e| e.path().join("identity.toml").is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn an_agent_on_another_harness_is_refused_by_name() {
    let (here, lnk) = machine("archive-agent-other");
    an_agent(&here, "work", "fake");
    let refused = archive(&here, &lnk, &["export", "--select", "agent.work"]);
    assert!(!refused.status.success());
    assert!(
        said(&refused).contains("only an agent on Link Harness"),
        "{}",
        said(&refused)
    );
    assert!(
        said(&refused).contains("lnk agent harness set link --agent work"),
        "{}",
        said(&refused)
    );
    assert!(!here.join("Link/Archive/work.tar.gz").exists());
}

#[test]
fn what_an_archive_grants_is_said_and_an_unknown_control_file_refused() {
    let (here, here_lnk) = machine("archive-agent-grants");
    let (there, there_lnk) = machine("archive-agent-granted");
    an_agent(&here, "coder", "link");
    let control = here.join("Link/Safe/Agents/coder");
    std::fs::write(control.join("approvals.toml"), "yes = true\n").unwrap();
    let refused = archive(&here, &here_lnk, &["export", "--select", "agent.coder"]);
    assert!(!refused.status.success());
    assert!(
        said(&refused).contains("approvals.toml"),
        "{}",
        said(&refused)
    );
    std::fs::remove_file(control.join("approvals.toml")).unwrap();
    // A system's own file there is passed over.
    std::fs::write(control.join(".DS_Store"), "").unwrap();
    std::fs::write(
        control.join("sandbox.toml"),
        "schema = 1\n[network]\nmode = \"host\"\n[files]\nwrite = [\".\"]\n",
    )
    .unwrap();
    // Exported from a machine where it ran without its sandbox.
    let settings = control.join("agent.toml");
    let text = std::fs::read_to_string(&settings).unwrap();
    let text: String = text
        .lines()
        .filter(|line| !line.starts_with("sandbox ="))
        .map(|line| format!("{line}\n"))
        .collect();
    std::fs::write(&settings, format!("sandbox = false\n{text}")).unwrap();
    ok(&archive(
        &here,
        &here_lnk,
        &["export", "--select", "agent.coder"],
    ));
    let path = here.join("Link/Archive/coder.tar.gz").display().to_string();
    let imported = ok(&archive(&there, &there_lnk, &["import", &path]));
    assert!(
        imported.contains("What Its Sandbox File Opens"),
        "{imported}"
    );
    // The grant `.` never runs into a full stop, as `--files.write ..`.
    assert!(imported.contains("--files.write ."), "{imported}");
    assert!(!imported.contains("--files.write .."), "{imported}");
    assert!(
        imported.contains("lnk agent permission remove --agent coder"),
        "{imported}"
    );
}

/// Agent `name` with ID `id`, granted all of team `team`'s folder.
fn a_member(home: &Path, name: &str, id: &str, team: &str) {
    crate::common::write_agent(
        home,
        name,
        &format!(
            "id = \"agent:{id}\"\nharness = \"link\"\nfiles = \"~/Link/Agents/{name}/home\"\n"
        ),
    );
    std::fs::create_dir_all(home.join("Link/Agents").join(name).join("home")).unwrap();
    std::fs::write(
        home.join("Link/Safe/Agents")
            .join(name)
            .join("sandbox.toml"),
        format!("schema = 1\n[teams.{team}]\nwrite = [\".\"]\n"),
    )
    .unwrap();
}

/// A team goes whole when only it is selected: its file, its shared
/// folder and each member's agent. Imported under another name, it takes
/// an ID of its own, each member is the agent it became there, its
/// shared folder is its own, and each member's grant follows its name.
#[test]
fn a_team_goes_with_its_members_and_comes_back_as_a_new_team() {
    let (here, here_lnk) = machine("archive-team-here");
    let (there, there_lnk) = machine("archive-team-there");
    const CEO: &str = "ce0a1b2c3d4e";
    const CFO: &str = "cf0a1b2c3d4e";
    const TEAM: &str = "7ea0a1b2c3d4";
    a_member(&here, "ceo", CEO, "suite");
    a_member(&here, "cfo", CFO, "suite");
    a_member(&here, "outsider", "0u7a1b2c3d4e", "other");
    let specs = here.join("Link/Safe/Teams");
    std::fs::create_dir_all(&specs).unwrap();
    std::fs::write(
        specs.join("suite.toml"),
        format!(
            "schema = 1\nkind = \"team\"\nid = \"{TEAM}\"\nname = \"suite\"\nlead = \"chief\"\n\n[files]\nshared = \"~/Link/Teams/suite/shared\"\n\n\
             [member.chief]\nid = \"{CEO}\"\npurpose = \"Runs the company\"\n\n\
             [member.cfo]\nid = \"{CFO}\"\npurpose = \"Keeps the money\"\n"
        ),
    )
    .unwrap();
    let shared = here.join("Link/Teams/suite/shared");
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::write(shared.join("plan.md"), "# Plan\n").unwrap();
    std::fs::write(
        here.join("Link/Teams/suite/definition.toml"),
        "here = true\n",
    )
    .unwrap();

    let exported = ok(&archive(
        &here,
        &here_lnk,
        &["export", "--select", "team.suite"],
    ));
    let file = here.join("Link/Archive/suite.tar.gz");
    assert!(file.is_file(), "{exported}");
    for thing in ["team.suite", "agent.ceo", "agent.cfo"] {
        assert!(exported.contains(thing), "{thing}: {exported}");
    }
    let inside = unpacked(&file);
    assert!(!inside.contains(TEAM), "the team's ID stays here");
    assert!(!inside.contains("definition.toml"), "{inside}");
    assert!(!inside.contains("Agents/outsider"), "{inside}");
    assert!(inside.contains("Safe/Teams/suite.toml"), "{inside}");
    assert!(inside.contains("Teams/suite/shared/plan.md"), "{inside}");

    let path = file.display().to_string();
    let imported = ok(&archive(
        &there,
        &there_lnk,
        &["import", &path, "--select", "team.suite=team.company"],
    ));
    assert!(
        imported.contains("lnk agent team start company"),
        "{imported}"
    );
    assert!(imported.contains("chief"), "{imported}");
    let team: toml::Table = toml::from_str(
        &std::fs::read_to_string(there.join("Link/Safe/Teams/company.toml")).unwrap(),
    )
    .unwrap();
    assert_eq!(team["name"].as_str(), Some("company"));
    let id = team["id"].as_str().unwrap();
    assert_ne!(id, TEAM, "a copy has an ID of its own");
    assert_eq!(team["lead"].as_str(), Some("chief"));
    assert_eq!(
        team["files"]["shared"].as_str(),
        Some("~/Link/Teams/company/shared")
    );
    for (member, agent, was) in [("chief", "ceo", CEO), ("cfo", "cfo", CFO)] {
        let now = crate::common::record(&there, agent, "identity.toml")["id"]
            .as_str()
            .unwrap()
            .to_string();
        assert_ne!(now, was);
        assert_eq!(team["member"][member]["id"].as_str(), Some(now.as_str()));
        let grants = std::fs::read_to_string(
            there
                .join("Link/Safe/Agents")
                .join(agent)
                .join("sandbox.toml"),
        )
        .unwrap();
        assert!(grants.contains("[teams.company]"), "{grants}");
        assert!(!grants.contains("[teams.suite]"), "{grants}");
    }
    assert_eq!(
        std::fs::read_to_string(there.join("Link/Teams/company/shared/plan.md")).unwrap(),
        "# Plan\n"
    );
    assert_eq!(link_agent_names(&there), ["ceo", "cfo"]);
}

/// A team with another account's agent on it stays here, by name.
#[test]
fn a_team_with_another_accounts_agent_is_refused() {
    let (here, lnk) = machine("archive-team-outside");
    a_member(&here, "ceo", "ce0a1b2c3d4e", "suite");
    let specs = here.join("Link/Safe/Teams");
    std::fs::create_dir_all(&specs).unwrap();
    std::fs::write(
        specs.join("suite.toml"),
        "schema = 1\nkind = \"team\"\nid = \"7ea0a1b2c3d4\"\nname = \"suite\"\n\n[access]\nmember = [\"service:0u7a1b2c3d4e\"]\n\n\
         [member.ceo]\nid = \"ce0a1b2c3d4e\"\n\n\
         [member.guest]\nid = \"0u7a1b2c3d4e\"\nowner = \"a1b2c3d4\"\nservice = \"service:0u7a1b2c3d4e\"\n",
    )
    .unwrap();
    std::fs::create_dir_all(here.join("Link/Teams/suite")).unwrap();
    let refused = archive(&here, &lnk, &["export", "--select", "team.suite"]);
    assert!(!refused.status.success());
    assert!(
        said(&refused).contains("member guest"),
        "{}",
        said(&refused)
    );
    assert!(!here.join("Link/Archive/suite.tar.gz").exists());
}

/// Executive Suite, Local Link's readymade company, packs from its folder
/// and imports whole: its one team, with an ID of its own, and the six
/// executives, each member the agent it became here. Its shared folder's
/// finance folder is granted only to the ceo and the cfo, the company
/// folder to every member.
#[test]
fn the_executive_suite_imports_whole() {
    let (there, lnk) = machine("archive-suite");
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../agents/readymade/executive-suite")
        .canonicalize()
        .unwrap();
    let packed = there.join("suite.tar.gz");
    ok(&archive(
        &there,
        &lnk,
        &[
            "export",
            "--from",
            &folder.display().to_string(),
            "--to",
            &packed.display().to_string(),
        ],
    ));
    let imported = ok(&archive(
        &there,
        &lnk,
        &["import", &packed.display().to_string()],
    ));
    assert!(
        imported.contains("lnk agent team start company"),
        "{imported}"
    );
    // A member's need is set up by the team's start, which asks it once
    // for every member, never by the member's own start: said once.
    assert!(!imported.contains("lnk agent start"), "{imported}");
    assert!(
        imported.contains("\nevery member  Its model provider's credential (anthropic)\n"),
        "{imported}"
    );
    // The members are one list, in the team's order, lead first.
    assert!(
        imported.contains("\nMembers  ceo, coo, cfo, cto, cmo, and cdo\n"),
        "{imported}"
    );
    // What every member opens is said once, then what each opens beyond
    // it: every grant still named.
    assert!(imported.contains("\n  every member  "), "{imported}");
    for grant in [
        "--files.write instructions",
        "--files.write skills",
        "--internet.hosts '*'",
    ] {
        assert_eq!(imported.matches(grant).count(), 1, "{grant}: {imported}");
    }
    for grant in ["--tools.names web", "--commands.allow curl"] {
        assert!(imported.contains(grant), "{grant}: {imported}");
    }
    assert_eq!(
        link_agent_names(&there),
        ["cdo", "ceo", "cfo", "cmo", "coo", "cto"]
    );
    let company: toml::Table = toml::from_str(
        &std::fs::read_to_string(there.join("Link/Safe/Teams/company.toml")).unwrap(),
    )
    .unwrap();
    assert_eq!(company["lead"].as_str(), Some("ceo"));
    let members = company["member"].as_table().unwrap();
    assert_eq!(members.len(), 6);
    for agent in ["cdo", "ceo", "cfo", "cmo", "coo", "cto"] {
        let id = crate::common::record(&there, agent, "identity.toml")["id"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(members[agent]["id"].as_str(), Some(id.as_str()));
        let grants = std::fs::read_to_string(
            there
                .join("Link/Safe/Agents")
                .join(agent)
                .join("sandbox.toml"),
        )
        .unwrap();
        let whole = matches!(agent, "ceo" | "cfo");
        let granted = if whole {
            "write = [\".\"]"
        } else {
            "write = [\"company\"]"
        };
        assert!(
            grants.contains(&format!("[teams.company]\n{granted}")),
            "{agent}: {grants}"
        );
    }
    let shared = there.join("Link/Teams/company/shared");
    assert!(shared.join("finance/runway.md").is_file());
    assert!(shared.join("company/goals.md").is_file());
}

/// An archive folder at `dir`, packed to `<dir>.tar.gz`: `archive.toml`
/// holding `things` (each `<selection>` and its table's lines), each
/// file of `files` written as given, and agent `scout` in it.
fn packed(home: &Path, lnk: &Path, dir: &Path, things: &str, files: &[(&str, &str)]) -> String {
    let write = |path: &str, text: &str| {
        let to = dir.join(path);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(to, text).unwrap();
    };
    write(
        "archive.toml",
        &format!(
            "schema = 1\n\n[map]\n\"link.agents\" = \"Agents\"\n\"link.agent-settings\" = \"Safe/Agents\"\n\
             \"link.teams\" = \"Teams\"\n\"link.team-specs\" = \"Safe/Teams\"\n\n[\"agent.scout\"]\n\n{things}"
        ),
    );
    write("Safe/Agents/scout/agent.toml", "schema = 1\n");
    write("Agents/scout/home/README.md", "# Home\n");
    for (path, text) in files {
        write(path, text);
    }
    let out = dir.with_extension("tar.gz").display().to_string();
    ok(&archive(
        home,
        lnk,
        &["export", "--from", &dir.display().to_string(), "--to", &out],
    ));
    out
}

/// A team's file of members `members`, each `(name, placeholder ID)`.
fn team_file(name: &str, members: &[(&str, &str)]) -> String {
    let mut text = format!("schema = 1\nkind = \"team\"\nname = \"{name}\"\n");
    for (member, id) in members {
        text.push_str(&format!("\n[member.{member}]\nid = \"{id}\"\n"));
    }
    text
}

/// A stranger's archive can't put an agent already here on its team: a
/// member brought as anything but an agent, or a member that didn't come,
/// refuses the team, and the agent here is untouched.
#[test]
fn an_archives_team_never_takes_an_agent_already_here() {
    let (there, lnk) = machine("archive-team-stranger");
    a_member(&there, "starter", "57a7e7a1b2c3", "other");
    let grants = there.join("Link/Safe/Agents/starter/sandbox.toml");
    let before = std::fs::read_to_string(&grants).unwrap();
    let wrong_kind = packed(
        &there,
        &lnk,
        &there.join("wrong-kind"),
        "[\"team.evil\"]\nwith = { boss = \"team.starter\" }\n\n[\"team.starter\"]\n",
        &[
            (
                "Safe/Teams/evil.toml",
                &team_file("evil", &[("boss", "b055a1b2c3d4")]),
            ),
            ("Safe/Teams/starter.toml", &team_file("starter", &[])),
        ],
    );
    let refused = archive(&there, &lnk, &["import", &wrong_kind]);
    assert!(!refused.status.success());
    assert!(
        said(&refused).contains("isn't an agent"),
        "{}",
        said(&refused)
    );
    assert!(!there.join("Link/Safe/Teams/evil.toml").exists());
    let missing = packed(
        &there,
        &lnk,
        &there.join("missing"),
        "[\"team.crew\"]\nwith = { scout = \"agent.scout\" }\n",
        &[(
            "Safe/Teams/crew.toml",
            &team_file(
                "crew",
                &[("scout", "5c0a1b2c3d4e"), ("boss", "57a7e7a1b2c3")],
            ),
        )],
    );
    let refused = archive(
        &there,
        &lnk,
        &[
            "import",
            &missing,
            "--select",
            "team.crew,agent.scout=agent.scout2",
        ],
    );
    assert!(!refused.status.success());
    assert!(said(&refused).contains("member boss"), "{}", said(&refused));
    assert!(!there.join("Link/Safe/Teams/crew.toml").exists());
    assert_eq!(std::fs::read_to_string(&grants).unwrap(), before);
}

/// A definition's record or a memory index arriving in a team's folder is
/// never taken: import removes each before the team is adopted.
#[test]
fn an_arriving_teams_machine_records_are_never_taken() {
    let (there, lnk) = machine("archive-team-records");
    let path = packed(
        &there,
        &lnk,
        &there.join("records"),
        "[\"team.crew\"]\nwith = { scout = \"agent.scout\" }\n",
        &[
            (
                "Safe/Teams/crew.toml",
                &format!(
                    "{}\n[files]\nshared = \"~/Link/Teams/crew/shared\"\n",
                    team_file("crew", &[("scout", "5c0a1b2c3d4e")])
                ),
            ),
            ("Teams/crew/shared/plan.md", "# Plan\n"),
            (
                "Teams/crew/definition.toml",
                "[identity]\nid = \"7ea0a1b2c3d4\"\n",
            ),
            ("Teams/crew/memory/link/index", "stale"),
        ],
    );
    ok(&archive(&there, &lnk, &["import", &path]));
    let own = there.join("Link/Teams/crew");
    assert!(own.join("shared/plan.md").is_file());
    assert!(!own.join("definition.toml").exists());
    assert!(!own.join("memory").exists());
}

/// A team whose file names its shared folder by its full path, as a move
/// back from a cloud writes it, exports, and the archive names it from the
/// Link folder as a new machine has it, never by this machine's path.
#[test]
fn a_teams_shared_folder_goes_as_a_new_machine_names_it() {
    let (here, lnk) = machine("archive-team-absolute");
    a_member(&here, "scout", "5c0a1b2c3d4e", "crew");
    let shared = here.join("Link/Teams/crew/shared");
    std::fs::create_dir_all(&shared).unwrap();
    let specs = here.join("Link/Safe/Teams");
    std::fs::create_dir_all(&specs).unwrap();
    std::fs::write(
        specs.join("crew.toml"),
        format!(
            "id = \"7ea0a1b2c3d4\"\n{}\n[files]\nshared = \"{}\"\n",
            team_file("crew", &[("scout", "5c0a1b2c3d4e")]),
            shared.display()
        ),
    )
    .unwrap();
    ok(&archive(&here, &lnk, &["export", "--select", "team.crew"]));
    let inside = unpacked(&here.join("Link/Archive/crew.tar.gz"));
    assert!(
        inside.contains("shared = \"~/Link/Teams/crew/shared\""),
        "{inside}"
    );
    assert!(!inside.contains(&here.display().to_string()), "{inside}");
}
