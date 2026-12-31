//! A team's member moved without its team: refused before anything moves
//! where the team's guarantees can't hold, kept where they do.

use super::*;

/// Team research, kept on this computer, with main its lead.
const RESEARCH: &str = "schema = 1\nid = \"t4m9q2x7k1ab\"\nname = \"research\"\nlead = \"scout\"\n\
    [files]\nshared = \"~/Link/Teams/research/shared\"\n\
    [member.scout]\nid = \"a1b2c3d4e5f6\"\n\
    [member.writer]\nid = \"k3m4n5p6q7r8\"\n";

fn team_file(world: &World) -> PathBuf {
    link_files::layout::Home::TeamSpecs
        .at(&world.here.join("Link"))
        .join("research.toml")
}

/// Its lead, sharing the team's folder, goes to a box or a cloud alone:
/// refused before anything is made there or paused here, the team as it
/// was, the refusal naming the whole team's move.
#[test]
fn a_member_alone_is_refused_before_anything_moves() {
    let world = World::new("member-alone");
    an_agent_here(&world);
    write(&team_file(&world), RESEARCH);
    write(
        &world.here.join("Link/Safe/Agents/main/sandbox.toml"),
        "schema = 1\n[teams.research]\nwrite = [\"drafts\"]\n",
    );
    for to in [&["--on", "b1"][..], &["--cloud", "host"]] {
        let refused =
            world.lnk_agent(&[&["move", "--agent", "main", "--no-start"][..], to].concat());
        assert!(!refused.status.success(), "{}", text(&refused));
        let said = text(&refused);
        assert!(
            said.contains("scout is on team research")
                && said.contains("lnk agent team move research <cloud>"),
            "{said}"
        );
    }
    // Nothing went: not to the box, not to the cloud, and nothing paused.
    assert!(!world.there.join("Link/Agents/main").exists());
    assert!(host_log(&world).is_empty(), "{:?}", host_log(&world));
    assert!(world.here.join("Link/Safe/Agents/main/agent.toml").exists());
    assert!(
        !link_files::layout::Hidden::Moving
            .at(&world.here.join(".lnk"))
            .join(format!("{ID}.toml"))
            .exists()
    );
    assert_eq!(
        std::fs::read_to_string(team_file(&world)).unwrap(),
        RESEARCH
    );
    assert!(
        std::fs::read_to_string(world.here.join("Link/Safe/Agents/main/sandbox.toml"))
            .unwrap()
            .contains("[teams.research]")
    );
}

/// The lead on a box comes back to where its team is kept: kept, with its
/// ID and its place as lead, its folder's grant derived again here, never
/// taken from what the box says.
#[test]
fn a_member_coming_where_its_team_is_kept_stays_on_it() {
    let world = World::new("member-home");
    an_agent_here(&world);
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    // On the box it says it writes all of the team's folder; then the
    // team, kept here, lists it as its lead.
    write(
        &world.there.join("Link/Safe/Agents/main/sandbox.toml"),
        "schema = 1\n[teams.research]\nwrite = [\".\"]\n",
    );
    write(&team_file(&world), RESEARCH);
    let back = ok(&world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start"]));
    let settings =
        std::fs::read_to_string(world.here.join("Link/Safe/Agents/main/agent.toml")).unwrap();
    let identity =
        std::fs::read_to_string(world.here.join(".lnk/safe/agents/main/identity.toml")).unwrap();
    assert!(
        identity.contains(&format!("id = \"{ID}\"")),
        "{settings} {identity}"
    );
    assert_eq!(
        std::fs::read_to_string(team_file(&world)).unwrap(),
        RESEARCH
    );
    // A stream alone grants no team's folder: said, with how to give it.
    let sandbox = std::fs::read_to_string(world.here.join("Link/Safe/Agents/main/sandbox.toml"))
        .unwrap_or_default();
    assert!(!sandbox.contains("[teams.research]"), "{sandbox}");
    assert!(back.contains("team research"), "{back}");
    // Its generation here is the move it came back by.
    let generation =
        std::fs::read_to_string(world.here.join(".lnk/safe/agents/main/generation")).unwrap();
    link_agent_contract::moving::check_move_id(&generation).unwrap();
}

/// Team design's ID.
const DESIGN: &str = "d3e4s5g6n7a8";

/// Team design, which the cloud account `host` keeps, with main its own
/// member: its folder service as `host` lists it, its file there, and a
/// copy of it here, as a member's machine keeps one.
fn hosted_design(world: &World, files: bool) {
    let listed = serde_json::json!([{
        "id": DESIGN,
        "name": "design",
        "members": [ID],
        "owner": "acct-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "files": files.then_some("https://services.example/move"),
    }]);
    write(&world.root.join("host/teams.json"), &listed.to_string());
    let file =
        format!("schema = 1\nid = \"{DESIGN}\"\nname = \"design\"\n[member.main]\nid = \"{ID}\"\n");
    write(&world.root.join(format!("host/teams/{DESIGN}.toml")), &file);
    write(
        &link_files::layout::Home::TeamSpecs
            .at(&world.here.join("Link"))
            .join("design.toml"),
        &file,
    );
}

/// A member of a team a cloud keeps goes alone to a box as a member of a
/// team kept here does: refused, whatever ways the cloud lists, since
/// the team's conversation stays where the team is kept. Nothing moved,
/// and the refusal names the whole team's move; the copy of the team's
/// file here is never taken for a team kept here.
#[test]
fn a_member_of_a_hosted_team_never_goes_alone_to_a_machine() {
    let world = World::new("member-hosted");
    an_agent_here(&world);
    let sandbox = world.here.join("Link/Safe/Agents/main/sandbox.toml");
    let drafts = "schema = 1\n[teams.design]\nwrite = [\"drafts\"]\n";
    for (files, grant, lost) in [
        (true, "schema = 1\n", "conversation"),
        (false, drafts, "shared folder"),
        (true, drafts, "conversation"),
    ] {
        hosted_design(&world, files);
        write(&sandbox, grant);
        let refused = world.lnk_agent(&["move", "--agent", "main", "--no-start", "--on", "b1"]);
        assert!(!refused.status.success(), "{}", text(&refused));
        let said = text(&refused);
        assert!(
            said.contains(&format!("main is on team design, whose {lost}"))
                && said.contains("lnk agent team move design@<cloud> --here"),
            "{said}"
        );
        assert!(!world.there.join("Link/Agents/main").exists());
    }
}
