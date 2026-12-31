//! Every team command on a team a cloud account hosts goes there as one
//! typed call through its adapter's `agent-call`, the team named by its
//! ID, `group:<id>`, found in the account's own listing; a team's chat is
//! `agent.chat.send` with `team`, in the chat the cloud keeps for it.

use super::hosted::ok_stdout;
use super::*;

/// Team research's ID.
const RESEARCH_ID: &str = "r3s4e5a6r7c8";

/// Main, moved to the cloud account `host`, and team research, which
/// `host` keeps with main its lead.
fn hosted_research(world: &World) {
    an_agent_with_files(world);
    ok(&world.lnk_agent(&["move", "--cloud", "host", "--yes"]));
    let listed = serde_json::json!([{"id": RESEARCH_ID, "name": "research", "members": [ID]}]);
    write(&world.root.join("host/teams.json"), &listed.to_string());
    write(
        &world.root.join(format!("host/teams/{RESEARCH_ID}.toml")),
        &format!(
            "schema = 1\nid = \"{RESEARCH_ID}\"\nname = \"research\"\nlead = \"main\"\n\
             [member.main]\nid = \"{ID}\"\n"
        ),
    );
}

/// The typed calls of team actions the host was sent, each its action
/// and arguments.
fn team_calls(world: &World) -> Vec<(String, serde_json::Value)> {
    host_calls(world)
        .into_iter()
        .filter_map(|call| {
            let action = call["action"].as_str()?.to_string();
            (action.starts_with("agent.team") || action == "agent.chat.send")
                .then(|| (action, call["args"].clone()))
        })
        .collect()
}

#[test]
fn every_command_on_a_hosted_team_is_a_typed_call_by_its_id() {
    let world = World::new("hosted-teams");
    hosted_research(&world);
    let team = format!("group:{RESEARCH_ID}");

    // Listed and shown as the account answers, by this machine's names.
    let listed = ok_stdout(&world.lnk_agent(&["team", "list", "--json"]));
    let listed: serde_json::Value = serde_json::from_str(listed.trim()).unwrap();
    let hosted = &listed["hosted"][0];
    assert_eq!(hosted["name"], "research", "{listed}");
    assert_eq!(hosted["resource"], team.as_str());
    assert_eq!(hosted["account"], "host");
    assert_eq!(hosted["members"], serde_json::json!(["main"]));
    let shown = ok_stdout(&world.lnk_agent(&["team", "show", "research@host", "--json"]));
    let shown: serde_json::Value = serde_json::from_str(shown.trim()).unwrap();
    assert_eq!(shown["account"], "host", "{shown}");
    assert_eq!(shown["lead"], "main");
    assert_eq!(shown["members"][0]["workload"], format!("agent:{ID}"));

    // Each change, one call naming the team by its ID.
    let written = format!("agent:{ID}");
    for args in [
        vec![
            "team",
            "add",
            "research@host",
            "--member",
            "main",
            "--read",
            ".",
        ],
        vec!["team", "stop", "research@host"],
        vec!["team", "start", "research@host"],
        vec!["team", "backup", "research@host"],
        vec!["team", "restore", "research@host"],
        vec!["team-memory", "start", "research@host"],
        vec!["team-memory", "stop", "research@host"],
        vec!["team", "remove", "research@host", "--member", "main"],
    ] {
        ok(&world.lnk_agent(&args));
    }
    // Deleting with --yes skips its question, never its warning: the
    // folder goes with the team, so it says how to keep its files.
    let deleted = world.lnk_agent(&["team", "delete", "research@host", "--yes"]);
    ok(&deleted);
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&deleted.stdout),
        String::from_utf8_lossy(&deleted.stderr)
    );
    assert!(said.contains("lnk storage pull"), "{said}");
    let calls = team_calls(&world);
    let sent: Vec<&str> = calls
        .iter()
        .map(|(action, _)| action.as_str())
        .filter(|action| *action != "agent.team.list")
        .collect();
    assert_eq!(
        sent,
        [
            "agent.team.show",
            "agent.team.add",
            "agent.team.stop",
            "agent.team.start",
            "agent.team.backup",
            "agent.team.restore",
            "agent.team-memory.start",
            "agent.team-memory.stop",
            "agent.team.remove",
            "agent.team.delete",
        ]
    );
    for (action, args) in calls.iter().filter(|(a, _)| a != "agent.team.list") {
        assert_eq!(args["team"], team.as_str(), "{action}: {args}");
        assert!(args.get("cloud").is_none(), "{action}: {args}");
    }
    let (_, added) = calls.iter().find(|(a, _)| a == "agent.team.add").unwrap();
    assert_eq!(added["member"], written.as_str());
    assert_eq!(added["read"], serde_json::json!(["."]));
    let (_, removed) = calls
        .iter()
        .find(|(a, _)| a == "agent.team.remove")
        .unwrap();
    assert_eq!(
        removed["member"], "main",
        "a member by its name on the team"
    );
    // No team command but the move's own steps reaches `agent-team`.
    assert!(
        !host_log(&world)
            .iter()
            .any(|asked| asked.starts_with("agent-team")),
        "{:?}",
        host_log(&world)
    );
}

#[test]
fn a_hosted_teams_chat_is_a_typed_call_in_the_chat_its_cloud_keeps() {
    let world = World::new("hosted-team-chat");
    hosted_research(&world);
    let said = ok(&world.lnk_agent(&[
        "chat",
        "send",
        "--team",
        "research@host",
        "--member",
        "main",
        "-m",
        "plan it",
    ]));
    assert!(said.contains("you said: plan it"), "{said}");
    let chats = std::fs::read_to_string(world.root.join("host/chats.jsonl")).unwrap();
    let chat: serde_json::Value = serde_json::from_str(chats.lines().last().unwrap()).unwrap();
    assert_eq!(chat["agent"], format!("group:{RESEARCH_ID}/main"));
    assert_eq!(chat["thread"], format!("chat:{RESEARCH_ID}"));
    assert_eq!(chat["text"], "plan it");
}

/// Team finance, here with one shared file: its file and that one's text.
fn finance_here(world: &World) -> (PathBuf, PathBuf) {
    let file = link_files::layout::Home::TeamSpecs
        .at(&world.here.join("Link"))
        .join("finance.toml");
    write(
        &file,
        "schema = 1\nid = \"f1n2a3n4c5e6\"\nname = \"finance\"\n\
         [files]\nshared = \"~/Link/Teams/finance/shared\"\n",
    );
    let ledger = world.here.join("Link/Teams/finance/shared/ledger.csv");
    write(&ledger, "ours");
    (file, ledger)
}

/// A cloud asked for one team that answers with another, by its name or
/// by its ID, is refused before anything is fetched, and the team it named
/// is here as it was.
#[test]
fn a_cloud_that_answers_with_another_team_changes_nothing_here() {
    let world = World::new("hosted-team-other");
    let (file, ledger) = finance_here(&world);
    let kept = std::fs::read_to_string(&file).unwrap();
    let listed = serde_json::json!([{"id": RESEARCH_ID, "name": "research", "members": [ID]}]);
    write(&world.root.join("host/teams.json"), &listed.to_string());
    for (id, name) in [(RESEARCH_ID, "finance"), ("z9y8x7w6v5u4", "research")] {
        let movement = serde_json::json!({
            "id": "0123456789abcdef0123456789abcdef",
            "file": format!(
                "schema = 1\nid = \"{id}\"\nname = \"{name}\"\n\
                 [files]\nshared = \"~/Link/Teams/{name}/shared\"\n[member.main]\nid = \"{ID}\"\n"
            ),
            "folder": "",
            "members": [{"id": ID, "name": "main", "movement": "fedcba9876543210fedcba9876543210"}],
        });
        write(
            &world.root.join("host/team-move.json"),
            &movement.to_string(),
        );
        write(&world.root.join("host/log"), "");
        let moved = world.lnk_agent(&["team", "move", "research@host", "--here", "--no-start"]);
        let said = String::from_utf8_lossy(&moved.stderr).to_string();
        assert!(!moved.status.success(), "{said}");
        assert!(said.contains("another team"), "{name}: {said}");
        let log = host_log(&world);
        assert!(
            !log.iter().any(|asked| asked.starts_with("agent-send")),
            "{log:?}"
        );
        assert_eq!(log.last().unwrap(), "agent-abort", "{log:?}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), kept);
        assert_eq!(std::fs::read_to_string(&ledger).unwrap(), "ours");
    }
}

/// A team moved to a cloud leaves nothing under its name: its folder is
/// put aside, so a new team of its name shares none of it.
#[test]
fn a_team_moved_to_a_cloud_leaves_its_folder_aside() {
    let world = World::new("hosted-team-gone");
    an_agent_with_files(&world);
    let (file, ledger) = finance_here(&world);
    let text = format!(
        "{}[member.main]\nid = \"k3m4n5p6q7r8\"\n",
        std::fs::read_to_string(&file).unwrap()
    );
    write(&file, &text);
    // The cloud took it, and this computer ended before it finished here.
    let finish = serde_json::json!({
        "schema": 1,
        "account": "host",
        "incoming": true,
        "no_start": false,
        "step": "switched",
        "group": {
            "id": "0123456789abcdef0123456789abcdef",
            "file": text,
            "folder": "",
            "members": [{"id": "k3m4n5p6q7r8", "name": "gone", "movement": "fedcba9876543210fedcba9876543210"}],
        },
    });
    let moving = world
        .here
        .join(".lnk/safe/agents/transfers/teams/0123456789abcdef0123456789abcdef");
    std::fs::create_dir_all(&moving).unwrap();
    link_files::write_private(&moving.join("finish.json"), finish.to_string().as_bytes()).unwrap();
    // While the cloud doesn't say so again, nothing here goes.
    let silent = world.lnk_agent(&["team", "move", "finance", "--cloud", "host", "--yes"]);
    assert!(!silent.status.success(), "{}", crate::moving::text(&silent));
    assert!(file.exists() && ledger.exists());
    let record = world
        .root
        .join("host/moves/0123456789abcdef0123456789abcdef.json");
    write(&record, "{\"switched\": true}");
    ok(&world.lnk_agent(&["team", "move", "finance", "--cloud", "host", "--yes"]));
    assert!(!file.exists());
    assert!(!world.here.join("Link/Teams/finance").exists());
    let kept: Vec<PathBuf> = std::fs::read_dir(world.here.join(".lnk/data/agents/move"))
        .unwrap()
        .map(|entry| entry.unwrap().path().join("shared/ledger.csv"))
        .filter(|ledger| ledger.exists())
        .collect();
    assert_eq!(kept.len(), 1, "{kept:?}");
    ok(&world.lnk_agent(&["team", "create", "finance"]));
    assert_eq!(
        std::fs::read_dir(ledger.parent().unwrap()).unwrap().count(),
        0
    );
}
