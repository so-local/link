//! What `lnk agent show <name> --json` says for a bug report.

use super::*;

/// A diagnosis (`lnk agent show <name> --json`) says each thing by its
/// kind, so an issue made of it stands in for a folder, a host and a name
/// alike, whatever they're called.
#[test]
fn a_diagnosis_says_what_its_names_folders_and_hosts_are() {
    let world = World::new("diagnosis");
    ok(&world.start_on_owned_port("work", &["create", "work", "--harness", "fake"]));
    let home = world.home.join("Link");
    std::fs::write(
        home.join("Safe/Agents/work/sandbox.toml"),
        "schema = 1\n[files]\nread = [\"~/Work docs\"]\n\
         [internet]\nhosts = [\"intranet.example\"]\n\
         [teams.t1e2a3m4i5d6]\nwrite = [\"plans\"]\n",
    )
    .unwrap();
    let skill = home.join("Agents/work/agent/skills/tides");
    std::fs::create_dir_all(&skill).unwrap();
    std::fs::write(
        skill.join("SKILL.md"),
        "---\nname: tides\ndescription: Read a tide table.\n---\n",
    )
    .unwrap();
    let output = world.lnk(&["show", "work", "--json"]);
    let shown: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(shown["blocks"].is_array(), "{shown}");
    let shown = shown.to_string();
    for typed in [
        r#"[{"path":"~/Work docs"}]"#,
        r#"[{"address":"intranet.example"}]"#,
        r#"[{"skill":"tides"}]"#,
        r#"[{"folder":"plans"}]"#,
    ] {
        assert!(shown.contains(typed), "{typed}: {shown}");
    }
    // Whose it is names this computer and its user without a login.
    assert!(
        shown.contains(r#""label":"Owner","value":{"owner":""#),
        "{shown}"
    );
}
