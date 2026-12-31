//! Applying a desired roster is resumable and never replaces an agent ID.
use link_test_kit::{TempDir, env, gate};
use std::{path::PathBuf, process::Output};

const DEFINITION: &str = r#"# Keep this roster
schema = 1
name = "research"
lead = "scout"
[member.scout.agent.turns]
rounds = 12
[member.writer.agent.model]
default = "openrouter/test/model"
[files]
shared = "~/Link/Teams/research/shared"
[settings.agent.turns]
calls = 8
"#;

struct Fixture {
    home: TempDir,
    spec: PathBuf,
    bin: PathBuf,
}
impl Fixture {
    fn new(test: &str) -> Option<Self> {
        let home = TempDir::new(test);
        let spec = home.join("team.toml");
        link_files::write_private(&spec, DEFINITION.as_bytes()).unwrap();
        // The production reader owns this prerequisite; do not relax it
        // for a CLI fixture whose ancestor ownership the host cannot supply.
        if let Err(err) = link_spec::read::<toml::Table>(&spec) {
            gate::lacks("trusted spec filesystem", err, None);
            return None;
        }
        if let Err(err) = link_files::settings::read::<toml::Table>(
            &home.join(".lnk/safe/link/installation.toml"),
        ) {
            gate::lacks("trusted settings filesystem", err, None);
            return None;
        }
        let bin = home.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        // The core answers the release's history, empty here, which a
        // spec's names follow; it refuses everything else.
        link_test_kit::write_core(
            &bin.join("lnk"),
            "#!/bin/sh\necho 'fixture refuses installing external modules' >&2\nexit 1\n",
        )
        .unwrap();
        Some(Self { home, spec, bin })
    }
    fn run(&self, args: &[&str]) -> Output {
        let args = ["team"]
            .into_iter()
            .chain(args.iter().copied())
            .collect::<Vec<_>>();
        self.run_agent(&args)
    }
    fn run_agent(&self, args: &[&str]) -> Output {
        env::command(env!("CARGO_BIN_EXE_lnk-agent"), &self.home)
            .args(args)
            .env("PATH", format!("{}:/usr/bin:/bin", self.bin.display()))
            .env("LNK_EXE", self.bin.join("lnk"))
            .env("LNK_SERVICES", "off")
            .output()
            .unwrap()
    }
    fn apply(&self) -> Output {
        self.run(&["create", "--spec", self.spec.to_str().unwrap()])
    }
    fn kept(&self) -> PathBuf {
        link_files::layout::Home::TeamSpecs
            .at(&self.home.join("Link"))
            .join("research.toml")
    }
    fn agent(&self, name: &str) -> PathBuf {
        self.home
            .join(format!("Link/Safe/Agents/{name}/agent.toml"))
    }
}

fn success(output: Output) -> String {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn a_roster_applies_repeats_and_stands_down_without_losing_identity_or_files() {
    let Some(fixture) = Fixture::new("team-definition-lifecycle") else {
        return;
    };
    let first = success(fixture.apply());
    let first = link_agent_spec::parse_team(&first).unwrap();
    assert_eq!(first.lead.as_deref(), Some("scout"));
    let scout = fixture.agent("scout");
    assert!(scout.is_file(), "{}", scout.display());
    let identity = crate::common::record(&fixture.home, "scout", "identity.toml");
    assert_eq!(
        identity["id"].as_str(),
        Some(first.members["scout"].id.as_str())
    );
    let effective = success(fixture.run_agent(&["spec", "show", "scout"]));
    assert!(effective.contains("rounds = 12"), "{effective}");
    // The team's spec, by its name, is the file it was made from.
    let team = success(fixture.run(&["spec", "show", "research"]));
    assert!(team.contains("lead = \"scout\""), "{team}");
    assert!(
        std::fs::read_to_string(&fixture.spec)
            .unwrap()
            .contains("# Keep this roster")
    );
    let report = fixture.home.join("Link/Teams/research/shared/report.md");
    link_files::write_private(&report, b"work survives standing down").unwrap();
    let second = link_agent_spec::parse_team(&success(fixture.apply())).unwrap();
    assert_eq!(first, second);
    success(fixture.run(&["stop", "research"]));
    assert_eq!(
        std::fs::read_to_string(report).unwrap(),
        "work survives standing down"
    );
    assert!(scout.exists() && fixture.agent("writer").exists() && fixture.kept().exists());
    let kept = std::fs::read_to_string(fixture.kept()).unwrap();
    assert_eq!(link_agent_spec::parse_team(&kept).unwrap(), first);
}

#[test]
fn a_collision_is_refused_before_publishing_and_partial_apply_reuses_ids() {
    let Some(fixture) = Fixture::new("team-definition-recovery") else {
        return;
    };
    crate::common::write_agent(&fixture.home, "scout", "harness = 'link'\n");
    let original = std::fs::read(fixture.agent("scout")).unwrap();
    assert!(!fixture.apply().status.success());
    assert!(!fixture.kept().exists());
    assert_eq!(std::fs::read(fixture.agent("scout")).unwrap(), original);

    let Some(retry) = Fixture::new("team-definition-retry") else {
        return;
    };
    let failing = DEFINITION.replace("[member.writer.agent.model]", "[member.writer.agent]\nharness = { name = 'unavailable-fixture' }\n[member.writer.agent.model]");
    link_files::write_private(&retry.spec, failing.as_bytes()).unwrap();
    assert!(!retry.apply().status.success());
    let saved =
        link_agent_spec::parse_team(&std::fs::read_to_string(retry.kept()).unwrap()).unwrap();
    assert!(retry.agent("scout").exists());
    link_files::write_private(&retry.spec, DEFINITION.as_bytes()).unwrap();
    let resumed = link_agent_spec::parse_team(&success(retry.apply())).unwrap();
    assert_eq!(resumed.id, saved.id);
    for (name, member) in saved.members {
        assert_eq!(resumed.members[&name].id, member.id);
    }
}

/// A team ID a definition gives is reserved as a new one is: refused while
/// the ledger holds it, as for a team moved to a hosted account.
#[test]
fn a_given_team_id_the_ledger_holds_is_refused() {
    let Some(fixture) = Fixture::new("team-definition-held-id") else {
        return;
    };
    let given = DEFINITION.replacen("schema = 1\n", "schema = 1\nid = \"t1e2a3m4i5d6\"\n", 1);
    link_files::write_private(&fixture.spec, given.as_bytes()).unwrap();
    link_files::write_private(
        &fixture.home.join(".lnk/safe/agents/group-ids.toml"),
        b"schema = 1\nlive = [\"t1e2a3m4i5d6\"]\n",
    )
    .unwrap();
    let refused = fixture.apply();
    assert!(!refused.status.success(), "{refused:?}");
    let said = String::from_utf8_lossy(&refused.stderr);
    assert!(said.contains("exists"), "{said}");
    assert!(!fixture.kept().exists());
    // Claimed once its identity is saved, the refused claim takes the
    // identity with it: once the ledger lets it go, a retry takes the ID.
    assert_eq!(identities(&fixture.home), Vec::<PathBuf>::new());
    link_files::write_private(
        &fixture.home.join(".lnk/safe/agents/group-ids.toml"),
        b"schema = 1\n",
    )
    .unwrap();
    let applied = link_agent_spec::parse_team(&success(fixture.apply())).unwrap();
    assert_eq!(applied.id, "t1e2a3m4i5d6");
}

/// A team ID the team's kept definition names is checked as its
/// identity's is: refused once it's retired here.
#[test]
fn a_kept_definitions_retired_team_id_is_refused() {
    let Some(fixture) = Fixture::new("team-definition-kept-id") else {
        return;
    };
    let given = DEFINITION.replacen("schema = 1\n", "schema = 1\nid = \"t1e2a3m4i5d6\"\n", 1);
    link_files::write_private(&fixture.kept(), given.as_bytes()).unwrap();
    link_files::write_private(
        &fixture.home.join(".lnk/safe/agents/group-ids.toml"),
        b"schema = 1\nretired = [\"t1e2a3m4i5d6\"]\n",
    )
    .unwrap();
    let refused = fixture.apply();
    assert!(!refused.status.success(), "{refused:?}");
    assert_eq!(identities(&fixture.home), Vec::<PathBuf>::new());
}

/// Every team identity saved under `home`.
fn identities(home: &std::path::Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![home.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path
                .file_name()
                .is_some_and(|name| name == "definition.toml")
            {
                found.push(path);
            }
        }
    }
    found
}

/// Adds `[teams.research]`'s whole folder to agent `name`'s sandbox file,
/// as `lnk agent team add --write .` grants it.
fn grant_all(fixture: &Fixture, name: &str) -> PathBuf {
    let path = fixture
        .home
        .join(format!("Link/Safe/Agents/{name}/sandbox.toml"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|_| "schema = 1\n".into());
    link_files::write_private(
        &path,
        format!("{text}\n[teams.research]\nwrite = [\".\"]\n").as_bytes(),
    )
    .unwrap();
    path
}

/// A member a new file leaves out loses the team's folder though another
/// agent here can't be read, which is said, never the end of the apply.
#[test]
fn an_unreadable_agent_never_keeps_a_member_left_out_granted() {
    let Some(fixture) = Fixture::new("team-definition-torn") else {
        return;
    };
    success(fixture.apply());
    let grants = grant_all(&fixture, "writer");
    crate::common::write_agent(&fixture.home, "aside", "harness = 'link'\n");
    grant_all(&fixture, "aside");
    link_files::write_private(&fixture.agent("aside"), b"schema = [\n").unwrap();
    let identity = fixture.home.join(".lnk/safe/agents/aside/identity.toml");
    link_files::write_private(&identity, b"schema = [\n").unwrap();
    let without = DEFINITION.replace(
        "[member.writer.agent.model]\ndefault = \"openrouter/test/model\"\n",
        "",
    );
    link_files::write_private(&fixture.spec, without.as_bytes()).unwrap();
    let applied = fixture.apply();
    let said = String::from_utf8_lossy(&applied.stderr).to_string();
    assert!(applied.status.success(), "{said}");
    let grants = std::fs::read_to_string(grants).unwrap();
    assert!(!grants.contains("[teams.research]"), "{grants}\n{said}");
    assert!(said.contains("aside"), "{said}");
}

/// A member a new file leaves out loses the team's folder though a member
/// it adds can't be set up, which fails the apply.
#[test]
fn a_member_that_cannot_be_set_up_never_keeps_one_left_out_granted() {
    let Some(fixture) = Fixture::new("team-definition-provision") else {
        return;
    };
    success(fixture.apply());
    let grants = grant_all(&fixture, "writer");
    let without = DEFINITION.replace(
        "[member.writer.agent.model]\ndefault = \"openrouter/test/model\"\n",
        "[member.checker.agent]\nharness = { name = 'unavailable-fixture' }\n",
    );
    link_files::write_private(&fixture.spec, without.as_bytes()).unwrap();
    let applied = fixture.apply();
    let said = String::from_utf8_lossy(&applied.stderr).to_string();
    assert!(!applied.status.success(), "{said}");
    assert!(said.contains("retry this apply"), "{said}");
    let grants = std::fs::read_to_string(grants).unwrap();
    assert!(!grants.contains("[teams.research]"), "{grants}\n{said}");
}

/// A team's shared folder is never where Link keeps what it knows of a
/// team, nor another team's: its own folder, one holding it, and any in
/// another team's are refused before anything is made.
#[test]
fn a_shared_folder_over_a_teams_own_is_refused() {
    let Some(fixture) = Fixture::new("team-definition-shared") else {
        return;
    };
    let teams = fixture.home.join("Link/Teams");
    std::fs::create_dir_all(&teams).unwrap();
    let around = fixture.home.join("around");
    std::os::unix::fs::symlink(&teams, &around).unwrap();
    for shared in [
        "~/Link/Teams/research",
        "~/Link/Teams/research/memory",
        "~/Link/Teams",
        "~/Link",
        "~/Link/Teams/finance/shared",
        "~/around/research",
    ] {
        let text = DEFINITION.replace("~/Link/Teams/research/shared", shared);
        link_files::write_private(&fixture.spec, text.as_bytes()).unwrap();
        let refused = fixture.apply();
        let said = String::from_utf8_lossy(&refused.stderr).to_string();
        assert!(!refused.status.success(), "{shared}: {said}");
        assert!(said.contains("shared folder"), "{shared}: {said}");
        assert!(!fixture.kept().exists(), "{shared}");
    }
}

/// A folder left under a team's name with no team is put aside when a
/// definition makes the team, but never one an apply that didn't finish
/// left, whose IDs the next apply takes.
#[test]
fn a_definition_shares_nothing_left_under_its_name() {
    let Some(fixture) = Fixture::new("team-definition-left") else {
        return;
    };
    let shared = fixture.home.join("Link/Teams/research/shared");
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::write(shared.join("old.md"), "old").unwrap();
    success(fixture.apply());
    assert_eq!(std::fs::read_dir(&shared).unwrap().count(), 0);
}

/// A grant left under a team's name, from an earlier team of it, is no
/// grant of a new one: a member it takes in reaches none of its folder.
#[test]
fn a_grant_left_under_a_teams_name_gives_a_new_member_nothing() {
    let Some(fixture) = Fixture::new("team-definition-leftover") else {
        return;
    };
    success(fixture.apply());
    let without = DEFINITION.replace(
        "[member.writer.agent.model]\ndefault = \"openrouter/test/model\"\n",
        "",
    );
    link_files::write_private(&fixture.spec, without.as_bytes()).unwrap();
    success(fixture.apply());
    let grants = grant_all(&fixture, "writer");
    let identity = crate::common::record(&fixture.home, "writer", "identity.toml");
    let id = identity["id"].as_str().unwrap();
    let with_id = DEFINITION.replace(
        "[member.writer.agent.model]",
        &format!("[member.writer]\nid = \"{id}\"\n[member.writer.agent.model]"),
    );
    link_files::write_private(&fixture.spec, with_id.as_bytes()).unwrap();
    success(fixture.apply());
    let text = std::fs::read_to_string(&grants).unwrap();
    assert!(!text.contains("[teams.research]"), "{text}");
    // Granted once it's a member, it keeps that when the file is applied again.
    grant_all(&fixture, "writer");
    success(fixture.apply());
    let text = std::fs::read_to_string(&grants).unwrap();
    assert!(text.contains("[teams.research]"), "{text}");
}

/// A delete that can't finish has taken the folder off its members' grants
/// first, so none keeps a grant of a team half gone.
#[test]
fn a_delete_takes_the_grants_before_anything_that_can_fail() {
    let Some(fixture) = Fixture::new("team-definition-half-gone") else {
        return;
    };
    success(fixture.apply());
    let grants = grant_all(&fixture, "writer");
    let ledger = link_files::layout::Hidden::GroupIds.in_home(&fixture.home);
    link_files::write_private(&ledger, b"schema = [\n").unwrap();
    let out = fixture.run(&["delete", "research", "--yes"]);
    assert!(!out.status.success(), "{out:?}");
    let text = std::fs::read_to_string(&grants).unwrap();
    assert!(!text.contains("[teams.research]"), "{text}");
}
