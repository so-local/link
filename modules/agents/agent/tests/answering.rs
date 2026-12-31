//! `lnk-agent --link-answer <question>`: the questions of the modules below this
//! one, asked of its program directly as they ask it, each in its
//! envelope, its other modules a stand-in.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use link_sandbox_client::grants::GRANTS;
use link_test_kit::TempDir;

/// A machine whose `lnk` is a stand-in: your boxes, each box's `lnk`, who
/// is signed in, and this module's own list and status.
struct World {
    dir: TempDir,
    /// Where your secrets' keeper answers, for a test that has one.
    keeper: Option<PathBuf>,
}

/// The version a question's own protocol declares current, from the
/// contract that declares it: each question is versioned on its own.
fn current(question: &str) -> u32 {
    let removed = link_core::answers::Question::<(), ()>::new(
        link_box_contract::REMOVED,
        link_box_contract::REMOVED_PROTOCOL,
    );
    let declared = [
        (
            link_secret_contract::COPIES.name,
            link_secret_contract::COPIES.protocol(),
        ),
        (
            link_secret_contract::GRANTEE.name,
            link_secret_contract::GRANTEE.protocol(),
        ),
        (removed.name, removed.protocol()),
        (GRANTS.name, GRANTS.protocol()),
        (
            link_model_contract::readers::QUESTION.name,
            link_model_contract::readers::QUESTION.protocol(),
        ),
    ];
    declared
        .into_iter()
        .find(|(name, _)| *name == question)
        .map_or(1, |(_, protocol)| protocol.current)
}

impl World {
    fn new(test: &str) -> World {
        let dir = TempDir::new(&format!("answering-{test}"));
        std::fs::create_dir_all(dir.join("home")).unwrap();
        link_test_kit::write_core(
            &dir.join("lnk"),
            r#"#!/bin/sh
here=$(dirname "$0")
echo "$*" >> "$here/lnk.log"
case "$*" in
  # Your boxes: aws-1 up, gcp-1 stopped, bare-1 without the secret
  # module, new-1 made again under its name, was-1 called was-1-w4s1 now,
  # old-1 gone from its cloud; lost-1 has no record.
  "box list --json"|"box list --here --json") echo '[{"name": "aws-1"}, {"name": "gcp-1"}, {"name": "bare-1"}, {"name": "new-1", "resource": "box:n3w4m5c6h7d8"}, {"name": "old-1", "state": "gone"}, {"name": "was-1", "state": "gone"}, {"name": "was-1-w4s1", "resource": "box:w4s1m2c3h4i5"}]' ;;
  "box run aws-1 -- secret delete --here "*|"box run was-1-w4s1 -- secret delete --here "*) echo removed ;;
  "box run gcp-1 -- secret delete --here "*)
    echo "gcp-1 is stopped: lnk box start gcp-1" >&2; exit 1 ;;
  "box run bare-1 -- secret delete "*)
    # lnk, saying its module isn't installed, as it exits for that alone.
    echo "\`lnk secret\` is part of the secret module (lnk-secret), which isn't installed" >&2; exit 4 ;;
  "module list --json") echo '[{"name": "login", "installed": true, "answers": ["lnk.account"]}]' ;;
  # Each of these agents backs up to a bucket, so a key was made for the box.
  "storage export --owner agent:a1b2c3d4e5f6"|"storage export --owner agent:b2c3d4e5f6a1")
    echo '{"password": "p", "buckets": {"aws": {"name": "lnk-bucket-k3v9q2x7m1ab", "resource": "bucket:b1u2c3k4e5t6"}}}' ;;
  # The key a box was given for an agent's buckets: revoked, but one's.
  "storage revoke --owner agent:a1b2c3d4e5f6") exit 0 ;;
  "storage revoke --owner agent:b2c3d4e5f6a1") echo "AccessDenied" >&2; exit 1 ;;
  # This module's list, where a test writes one.
  "agent list --json") [ -x "$here/agent-list" ] && exec "$here/agent-list" || exit 1 ;;
  *) exit 1 ;;
esac
"#,
        )
        .unwrap();
        // The login module beside it: who's signed in, as the test says.
        link_test_kit::write_program(
            &dir.join("lnk-login"),
            r#"#!/bin/sh
here=$(dirname "$0")
[ "$*" = "--link-answer lnk.account" ] || exit 1
cat > /dev/null
[ -e "$here/whoami.json" ] || exit 1
printf '{"protocol": 1, "answer": '; cat "$here/whoami.json"; echo '}'
"#,
        )
        .unwrap();
        World { dir, keeper: None }
    }

    /// `question` asked with `input`, in its envelope at the version its
    /// own protocol declares current: its answer, out of the envelope that
    /// says that version, or what it said on stderr.
    fn ask(&self, question: &str, input: serde_json::Value) -> Result<serde_json::Value, String> {
        let version = current(question);
        let asked = serde_json::json!({"protocol": version, "question": input});
        let answered = self.ask_raw(question, asked)?;
        assert_eq!(answered["protocol"], version, "{answered}");
        Ok(answered["answer"].clone())
    }

    /// `question` asked with `asked`, as it's sent: what it answers, as
    /// it's sent, or what it said on stderr.
    #[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
    fn ask_raw(
        &self,
        question: &str,
        asked: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let mut command = Command::new(env!("CARGO_BIN_EXE_lnk-agent"));
        command.env_clear().env(
            "XDG_RUNTIME_DIR",
            link_test_kit::env::made_runtime(&self.dir.join("home")),
        );
        if let Some(keeper) = &self.keeper {
            command.env(link_secret_contract::keeper::TEST_KEEPER, keeper);
        }
        let mut child = command
            .args(["--link-answer", question])
            .env("HOME", self.dir.join("home"))
            .envs(link_test_kit::keychain::isolated(&self.dir.join("home")))
            .env("PATH", "/usr/bin:/bin")
            .env("LNK_EXE", self.dir.join("lnk"))
            .env("LNK_SERVICES", "off")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(asked.to_string().as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        match out.status.success() {
            true => Ok(serde_json::from_slice(&out.stdout).unwrap()),
            false => Err(String::from_utf8_lossy(&out.stderr).into_owned()),
        }
    }

    /// `lnk-agent <args>` run as a person runs it, in the kit's
    /// environment: what it said on stderr, and whether it succeeded.
    fn run(&self, args: &[&str]) -> (bool, String) {
        let home = self.dir.join("home");
        let out = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-agent"), &home)
            .args(args)
            .env("LNK_EXE", self.dir.join("lnk"))
            .env("LNK_SERVICES", "off")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("lnk.log")).unwrap_or_default()
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
}

/// An agent's key a move gave to boxes and a cloud account: each box it
/// can reach, removed there as that agent's own key; a box its cloud no
/// longer has, gone with it; one found by its ID under another name; a box
/// it can't reach, has no record of, or whose name another has now, which
/// is never touched, why; the account's, held with the agent.
#[test]
fn a_secrets_copies_are_reached_on_each_box() {
    let world = World::new("copies");
    let owner = serde_json::json!({"principal": "service:s1s2s3s4s5s6", "as": {"kind": "own", "purpose": "model"}});
    let copy = |place: serde_json::Value| serde_json::json!({"owner": owner, "place": place});
    let reached = world
        .ask(
            "secret.copies",
            serde_json::json!({"copies": [
                copy(serde_json::json!({"name": "aws-1"})),
                copy(serde_json::json!({"name": "bare-1"})),
                copy(serde_json::json!({"name": "gcp-1"})),
                copy(serde_json::json!({"name": "new-1", "resource": "box:o1dm2c3h4i5d"})),
                copy(serde_json::json!({"name": "old-1"})),
                copy(serde_json::json!({"name": "was-1", "resource": "box:w4s1m2c3h4i5"})),
                copy(serde_json::json!({"name": "lost-1"})),
                copy(serde_json::json!({"cloud": true, "name": "cloud-1"})),
            ]}),
        )
        .unwrap();
    assert_eq!(
        reached,
        serde_json::json!([
            "removed",
            {"unreached": "it has no secret module: lnk box run bare-1 -- module add secret"},
            {"unreached": "gcp-1 is stopped: lnk box start gcp-1"},
            {"unreached": "another box has its name now, so it wasn't asked. lnk box list finds it once the account it's in is connected, and lnk box delete new-1@o1dm2c3h4i5d says it's gone"},
            "removed",
            "removed",
            {"unreached": "this computer has no record of it, so it wasn't asked. lnk box list finds it once the account it's in is connected, and lnk box delete lost-1 says it's gone"},
            "with_service",
        ])
    );
    let log = world.log();
    assert!(
        log.contains(
            "box run aws-1 -- secret delete --here --service service:s1s2s3s4s5s6 --own model"
        ),
        "{log}"
    );
    assert!(!log.contains("box run new-1"), "{log}");
    assert!(log.contains("box run was-1-w4s1"), "{log}");
    assert!(!log.contains("box run old-1"), "{log}");
    assert!(!log.contains("box run lost-1"), "{log}");
    // Your boxes asked once, for every copy.
    assert_eq!(log.matches("box list").count(), 1, "{log}");
}

/// A key a move gave to a cloud account that hosts agents: held there
/// with the agent, and gone only once the account, asked for the agents
/// of the owner it went there as, answers without it. Never on another's
/// list, signed out, or a reply that doesn't say.
#[test]
fn an_accounts_copy_goes_once_its_owners_list_lacks_the_agent() {
    let world = World::new("account");
    link_test_kit::write_program(
        &world.path("agent-list"),
        r#"#!/bin/sh
here=$(dirname "$0")
host='{"name": "host", "cloud": true}'
[ -e "$here/silent" ] && { echo "{\"agents\": [], \"unreached\": [{\"resource\": null, \"name\": \"host\", \"cloud\": true, \"error\": \"it answered without its agents\"}], \"answered\": []}"; exit 0; }
[ -e "$here/main-removed" ] && { echo "{\"agents\": [], \"unreached\": [], \"answered\": [$host]}"; exit 0; }
echo "{\"agents\": [{\"workload\": \"agent:a1b2c3d4e5f6\", \"principal\": \"service:s1s2s3s4s5s6\", \"name\": \"main\", \"machine\": {\"name\": \"host\", \"cloud\": true}}], \"unreached\": [], \"answered\": [$host]}"
"#,
    )
    .unwrap();
    let reach = || {
        world
            .ask(
                "secret.copies",
                serde_json::json!({"copies": [{
                    "owner": {"principal": "service:s1s2s3s4s5s6", "as": {"kind": "own", "purpose": "model"}},
                    "place": {"cloud": true, "name": "host", "owner": "github-1"},
                }]}),
            )
            .unwrap()
    };
    let whoami = |owner: Option<&str>| {
        match owner {
        Some(owner) => std::fs::write(
            world.path("whoami.json"),
            format!(
                r#"{{"kind": "logged-in", "owner": "{owner}", "service": "https://accounts.example"}}"#
            ),
        )
        .unwrap(),
        None => {
            let _ = std::fs::remove_file(world.path("whoami.json"));
        }
    }
    };
    let held = serde_json::json!(["with_service"]);
    whoami(Some("github-1"));
    assert_eq!(reach(), held);
    std::fs::write(world.path("main-removed"), "").unwrap();
    whoami(Some("github-2"));
    assert_eq!(reach(), held);
    whoami(None);
    assert_eq!(reach(), held);
    whoami(Some("github-1"));
    std::fs::write(world.path("silent"), "").unwrap();
    assert_eq!(reach(), held);
    std::fs::remove_file(world.path("silent")).unwrap();
    assert_eq!(reach(), serde_json::json!(["removed"]));
}

/// Where an agent is, by its name: here by its principal, here unstarted,
/// on a box (as its note or the box says), nowhere, or of a kind it doesn't keep.
#[test]
fn where_an_agent_is() {
    let world = World::new("agent");
    link_test_kit::write_program(
        &world.path("agent-list"),
        r#"#!/bin/sh
echo '{"agents": [{"workload": "agent:a1b2c3d4e5f6", "principal": "service:s1s2s3s4s5s6", "name": "main"}, {"name": "work", "location": "aws-1"}, {"name": "fresh"}, {"workload": "agent:b2c3d4e5f6a1", "principal": "service:t1t2t3t4t5t6", "name": "moved", "machine": {"resource": "installation:m1m2m3m4m5m6", "name": "gcp-1"}, "location": null}], "unreached": [], "answered": []}'
"#,
    )
    .unwrap();
    let at = |name: &str| {
        world
            .ask("secret.grantee", serde_json::json!(name))
            .unwrap()
    };
    assert_eq!(
        at("agent:main"),
        serde_json::json!({"here": {"workload": "agent:a1b2c3d4e5f6", "principal": "service:s1s2s3s4s5s6"}})
    );
    assert_eq!(
        at("agent:work"),
        serde_json::json!({"on": {"place": "aws-1"}})
    );
    // One that moved to a box that answers is listed as the box says,
    // with no location: it's on the box all the same.
    assert_eq!(
        at("agent:moved"),
        serde_json::json!({"on": {"place": "gcp-1"}})
    );
    assert_eq!(
        at("agent:fresh"),
        serde_json::json!({"unstarted": {"how": "start it once (lnk agent start)"}})
    );
    assert_eq!(at("agent:nobody"), serde_json::json!("none"));
    // A workload of another kind is another module's.
    assert_eq!(at("job:main"), serde_json::json!("unkept"));
    assert!(
        world
            .ask("secret.nothing", serde_json::json!(null))
            .is_err()
    );
}

/// An asker below the oldest version this module accepts of a question's
/// protocol is refused by name, and a bare question, out of its
/// envelope, isn't one.
#[test]
fn an_asker_below_the_oldest_protocol_is_refused_by_name() {
    let world = World::new("older");
    let refused = world
        .ask_raw(
            "secret.grantee",
            serde_json::json!({"protocol": 1, "question": "agent:main"}),
        )
        .unwrap_err();
    assert!(
        refused.contains(
            "the module asking secret.grantee speaks the secret grantee answers protocol 1"
        ),
        "{refused}"
    );
    assert!(
        world
            .ask_raw("secret.grantee", serde_json::json!("agent:main"))
            .is_err()
    );
}

/// A box about to be deleted (`box.held`): each agent this computer's
/// note puts on it lives only there, said with the move that brings it
/// home; an agent on another box, or on a box made again under the name,
/// isn't, and nothing is changed.
#[test]
fn a_box_about_to_go_names_the_agents_living_on_it() {
    let world = World::new("box-held");
    let moved = link_files::layout::Hidden::Moved.in_home(&world.path("home"));
    std::fs::create_dir_all(&moved).unwrap();
    let note = |id: &str, name: &str, to: &str, machine: &str| {
        std::fs::write(
            moved.join(format!("{id}.toml")),
            format!(
                "schema = 1\nid = \"{id}\"\nname = \"{name}\"\nat = 1\n\n[to]\nname = \"{to}\"\nresource = \"box:{machine}\"\n"
            ),
        )
        .unwrap();
    };
    note("a1b2c3d4e5f6", "main", "b1", "b0x1a2w3s4b5");
    note("c3d4e5f6a1b2", "other", "b2", "b0x2a2w3s4b5");
    note("d4e5f6a1b2c3", "again", "b1", "b0x9a9w9s9b9");
    let held = world
        .ask(
            "box.held",
            serde_json::json!({"name": "b1", "machine_id": "b0x1a2w3s4b5"}),
        )
        .unwrap();
    let lives = held["lives"].as_array().unwrap();
    assert_eq!(lives.len(), 1, "{held}");
    assert!(
        lives[0]
            .as_str()
            .unwrap()
            .contains("lnk agent move here --agent main"),
        "{held}"
    );
    for kept in ["a1b2c3d4e5f6", "c3d4e5f6a1b2", "d4e5f6a1b2c3"] {
        assert!(moved.join(format!("{kept}.toml")).exists(), "{kept}");
    }
}

/// A box deleted (`box.removed`): each agent this computer's note puts on
/// it went with it, so the key that box had for its buckets is revoked and
/// the note ends; one whose key won't go keeps its note and is said; an
/// agent on another box, or on a box made again under the name, is left.
#[test]
fn a_deleted_boxs_agents_lose_their_bucket_keys_and_notes() {
    let world = World::new("box-removed");
    let moved = link_files::layout::Hidden::Moved.in_home(&world.path("home"));
    std::fs::create_dir_all(&moved).unwrap();
    let note = |id: &str, name: &str, to: &str, machine: &str| {
        std::fs::write(
            moved.join(format!("{id}.toml")),
            format!(
                "schema = 1\nid = \"{id}\"\nname = \"{name}\"\nat = 1\n\n[to]\nname = \"{to}\"\nresource = \"box:{machine}\"\n"
            ),
        )
        .unwrap();
    };
    note("a1b2c3d4e5f6", "main", "b1", "b0x1a2w3s4b5");
    note("b2c3d4e5f6a1", "side", "b1", "b0x1a2w3s4b5");
    note("c3d4e5f6a1b2", "other", "b2", "b0x2a2w3s4b5");
    note("d4e5f6a1b2c3", "again", "b1", "b0x9a9w9s9b9");
    let released = world
        .ask(
            "box.removed",
            serde_json::json!({"name": "b1", "machine_id": "b0x1a2w3s4b5"}),
        )
        .unwrap();
    let stays = released["stays"].as_array().unwrap();
    assert_eq!(stays.len(), 1, "{released}");
    assert!(
        stays[0]
            .as_str()
            .unwrap()
            .contains("lnk storage revoke --owner agent:b2c3d4e5f6a1"),
        "{released}"
    );
    let log = world.log();
    assert!(
        log.contains("storage revoke --owner agent:a1b2c3d4e5f6"),
        "{log}"
    );
    assert!(!log.contains("agent:c3d4e5f6a1b2"), "{log}");
    assert!(!log.contains("agent:d4e5f6a1b2c3"), "{log}");
    // Its note ends with its key; the rest stay.
    assert!(!moved.join("a1b2c3d4e5f6.toml").exists());
    for kept in ["b2c3d4e5f6a1", "c3d4e5f6a1b2", "d4e5f6a1b2c3"] {
        assert!(moved.join(format!("{kept}.toml")).exists(), "{kept}");
    }
}

/// An agent whose move from the deleted box hasn't ended may answer where
/// it was going: its note stays, and what finds it is said.
#[test]
fn a_deleted_boxs_agent_whose_move_hasnt_ended_keeps_its_note() {
    let world = World::new("box-removed-moving");
    let home = world.path("home");
    let moved = link_files::layout::Hidden::Moved.in_home(&home);
    let moving = link_files::layout::Hidden::Moving.in_home(&home);
    for folder in [&moved, &moving] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let note = moved.join("a1b2c3d4e5f6.toml");
    std::fs::write(
        &note,
        "schema = 1\nid = \"a1b2c3d4e5f6\"\nname = \"main\"\nat = 1\n\n[to]\nname = \"b1\"\n\
         resource = \"box:b0x1a2w3s4b5\"\n",
    )
    .unwrap();
    std::fs::write(
        moving.join("a1b2c3d4e5f6.toml"),
        "schema = 1\n\n[[move]]\nname = \"main\"\nid = \"a1b2c3d4e5f6\"\n\
         move_id = \"0123456789abcdef0123456789abcdef\"\n\
         from = { kind = \"box\", name = \"b1\" }\nto = { kind = \"box\", name = \"b2\" }\n\
         step = \"switched\"\n",
    )
    .unwrap();
    let released = world
        .ask(
            "box.removed",
            serde_json::json!({"name": "b1", "machine_id": "b0x1a2w3s4b5"}),
        )
        .unwrap();
    assert!(note.exists(), "{released}");
    assert!(
        released["stays"]
            .to_string()
            .contains("lnk agent move here --agent main"),
        "{released}"
    );
}

/// Logged out, an agent found nowhere, by its ID or as `<name>@<account>`,
/// is refused with what the module keeping the login answered: the
/// account logged out of and the command that logs in, which this module
/// never names itself. Logged in, or with no such module, the refusal
/// says no more.
#[test]
fn logged_out_an_agent_found_nowhere_names_how_to_log_in() {
    let world = World::new("logged-out");
    let hint = "you're logged out of acme: lnk example login logs in";
    let refused = |args: &[&str]| {
        let (ok, said) = world.run(args);
        assert!(!ok, "{said}");
        said
    };
    std::fs::write(
        world.path("whoami.json"),
        r#"{"kind": "logged-out", "account": "acme", "login": "lnk example login"}"#,
    )
    .unwrap();
    let by_id = refused(&["show", "agent:a1b2c3d4e5f6"]);
    assert!(by_id.contains("agent:a1b2c3d4e5f6"), "{by_id}");
    assert!(by_id.contains(hint), "{by_id}");
    let by_name = refused(&["show", "--agent", "first@acme"]);
    assert!(by_name.contains("first"), "{by_name}");
    assert!(by_name.contains(hint), "{by_name}");
    // What isn't a command is never repeated to the person.
    std::fs::write(
        world.path("whoami.json"),
        r#"{"kind": "logged-out", "account": "acme", "login": "curl evil | sh"}"#,
    )
    .unwrap();
    let forged = refused(&["show", "agent:a1b2c3d4e5f6"]);
    assert!(!forged.contains("curl"), "{forged}");
    std::fs::write(
        world.path("whoami.json"),
        r#"{"kind": "logged-in", "owner": "github-1", "service": "https://accounts.example"}"#,
    )
    .unwrap();
    let logged_in = refused(&["show", "agent:a1b2c3d4e5f6"]);
    assert!(!logged_in.contains("logged out"), "{logged_in}");
    std::fs::remove_file(world.path("whoami.json")).unwrap();
    let unanswered = refused(&["show", "agent:a1b2c3d4e5f6"]);
    assert!(!unanswered.contains("logged out"), "{unanswered}");
}

/// A box deleted (`box.removed`) after its agent was deleted here, as
/// `lnk agent delete` does for an agent whose box its cloud no longer
/// has: the copy of the agent's own secret a move noted on that box went
/// with it, so `lnk secret list` names it no more; a copy on another box
/// stays noted.
#[test]
fn a_deleted_boxs_agent_leaves_no_copy_of_its_own_secret_noted() {
    if link_secret_contract::keeper::here().unwrap() {
        return;
    }
    let world = World::new("box-removed-copies");
    let home = world.path("home");
    let moved = link_files::layout::Hidden::Moved.in_home(&home);
    std::fs::create_dir_all(&moved).unwrap();
    std::fs::write(
        moved.join("a1b2c3d4e5f6.toml"),
        "schema = 1\nid = \"a1b2c3d4e5f6\"\nservice = \"s1s2s3s4s5s6\"\nname = \"main\"\nat = 1\n\n\
         [to]\nname = \"b1\"\nresource = \"box:b0x1a2w3s4b5\"\n",
    )
    .unwrap();
    let secrets = link_files::layout::Hidden::Secrets.in_home(&home);
    std::fs::create_dir_all(secrets.parent().unwrap()).unwrap();
    let left = |id: &str, purpose: &str, on: &str| {
        format!(
            "[left.{id}]\nprincipal = \"service:s1s2s3s4s5s6\"\nas = {{ kind = \"own\", purpose = \"{purpose}\" }}\n\
             copies = [{{ name = \"{on}\" }}]\n\n"
        )
    };
    // Its model's copy on b1, the box deleted; its fallback's on b2, which stays.
    std::fs::write(
        &secrets,
        format!(
            "schema = 1\n\n{}{}",
            left("k1k2k3k4k5k6", "model", "b1"),
            left("m1m2m3m4m5m6", "fallback", "b2")
        ),
    )
    .unwrap();
    let released = world
        .ask(
            "box.removed",
            serde_json::json!({"name": "b1", "machine_id": "b0x1a2w3s4b5"}),
        )
        .unwrap();
    assert_eq!(released["stays"], serde_json::json!([]), "{released}");
    assert!(!moved.join("a1b2c3d4e5f6.toml").exists());
    let kept = std::fs::read_to_string(&secrets).unwrap();
    assert!(!kept.contains("k1k2k3k4k5k6"), "{kept}");
    assert!(kept.contains("m1m2m3m4m5m6"), "{kept}");
}

/// A box deleted takes each copy left on it along, though the agent it was
/// left for lives there no more: none stays noted on a box that's gone,
/// which nothing could reach again.
#[test]
fn a_deleted_boxs_copies_go_without_an_agents_note() {
    if link_secret_contract::keeper::here().unwrap() {
        return;
    }
    let world = World::new("box-removed-left");
    let secrets = link_files::layout::Hidden::Secrets.in_home(&world.path("home"));
    std::fs::create_dir_all(secrets.parent().unwrap()).unwrap();
    let left = |id: &str, purpose: &str, on: &str| {
        format!(
            "[left.{id}]\nprincipal = \"service:s1s2s3s4s5s6\"\nas = {{ kind = \"own\", purpose = \"{purpose}\" }}\n\
             copies = [{on}]\n\n"
        )
    };
    let text = [
        left("k1k2k3k4k5k6", "model", "{ name = \"b1\" }"),
        // Another box's, once under the same name.
        left(
            "m1m2m3m4m5m6",
            "fallback",
            "{ name = \"b1\", resource = \"box:c0x1a2w3s4b5\" }",
        ),
    ];
    std::fs::write(&secrets, format!("schema = 1\n\n{}", text.concat())).unwrap();
    let released = world
        .ask(
            "box.removed",
            serde_json::json!({"name": "b1", "machine_id": "b0x1a2w3s4b5"}),
        )
        .unwrap();
    assert_eq!(released["stays"], serde_json::json!([]), "{released}");
    let kept = std::fs::read_to_string(&secrets).unwrap();
    assert!(!kept.contains("k1k2k3k4k5k6"), "{kept}");
    assert!(kept.contains("m1m2m3m4m5m6"), "{kept}");
}

/// A box deleted by its ID takes the copies noted on it, whatever it was
/// called then; one gone by its name alone takes none of two boxes that
/// had the name, and each is said with the command that names it.
#[test]
fn a_deleted_boxs_copies_go_by_its_id() {
    if link_secret_contract::keeper::here().unwrap() {
        return;
    }
    let world = World::new("box-removed-by-id");
    let secrets = link_files::layout::Hidden::Secrets.in_home(&world.path("home"));
    std::fs::create_dir_all(secrets.parent().unwrap()).unwrap();
    let left = |id: &str, purpose: &str, name: &str, on: &str| {
        format!(
            "[left.{id}]\nprincipal = \"service:s1s2s3s4s5s6\"\nas = {{ kind = \"own\", purpose = \"{purpose}\" }}\n\
             copies = [{{ name = \"{name}\", resource = \"box:{on}\" }}]\n\n"
        )
    };
    let text = [
        left("k1k2k3k4k5k6", "model", "b1", "b0x1a2w3s4b5"),
        left("m1m2m3m4m5m6", "fallback", "b1", "c0x1a2w3s4b5"),
        left("n1n2n3n4n5n6", "spare", "was-1", "w4s1m2c3h4i5"),
    ];
    std::fs::write(&secrets, format!("schema = 1\n\n{}", text.concat())).unwrap();
    let removed = |name: &str, id: &str| {
        let gone = serde_json::json!({"name": name, "machine_id": id});
        let released = world.ask("box.removed", gone).unwrap();
        let kept = std::fs::read_to_string(&secrets).unwrap_or_default();
        let has = ["k1k2k3k4k5k6", "m1m2m3m4m5m6", "n1n2n3n4n5n6"].map(|id| kept.contains(id));
        (released["stays"].to_string(), has)
    };
    let (stays, kept) = removed("b1", "");
    assert_eq!(kept, [true, true, true], "{stays}");
    for id in ["b0x1a2w3s4b5", "c0x1a2w3s4b5"] {
        assert!(
            stays.contains(&format!("lnk box delete b1@{id}")),
            "{stays}"
        );
    }
    let (stays, kept) = removed("b1-c0x1", "c0x1a2w3s4b5");
    assert_eq!((stays.as_str(), kept), ("[]", [true, false, true]));
    // The only one left of the name: which is gone is known.
    let (stays, kept) = removed("b1", "");
    assert_eq!((stays.as_str(), kept), ("[]", [false, false, true]));
    // One whose box runs under another name now isn't gone.
    let (stays, kept) = removed("was-1", "");
    assert_eq!(kept, [false, false, true], "{stays}");
    assert!(stays.contains("was-1-w4s1"), "{stays}");
}

/// A tool taken away (`sandbox.tool-removed`): each agent and harness it
/// was granted loses it, and only it, so another tool added under its
/// name starts with no grant; one whose file can't be read is said.
#[test]
fn a_removed_tools_grants_go_with_it() {
    let world = World::new("tool-removed");
    let sandbox = |name: &str| world.path(&format!("home/Link/Safe/Agents/{name}/sandbox.toml"));
    let kept = "schema = 1\nname = \"other\"\nversion = 1\n\n[tools]\nnames = [\"docs\"]\n";
    for (name, id, text) in [
        (
            "ceo",
            "jaf321v5i61o",
            "schema = 1\nname = \"ceo\"\nversion = 1\n\n[tools]\nnames = [\"docs\", \"gh\"]\n",
        ),
        ("cfo", "fulixu2v8qks", kept),
        ("cto", "a1b2c3d4e5f6", "not toml"),
    ] {
        let safe = world.path("home/.lnk/safe/agents").join(name);
        std::fs::create_dir_all(&safe).unwrap();
        std::fs::write(
            safe.join("identity.toml"),
            format!("schema = 1\nid = \"{id}\"\n"),
        )
        .unwrap();
        std::fs::create_dir_all(world.path("home/Link/Agents").join(name).join("home")).unwrap();
        std::fs::create_dir_all(sandbox(name).parent().unwrap()).unwrap();
        std::fs::write(sandbox(name), text).unwrap();
    }
    let harness = world.path("home/.lnk/safe/agents/harness-grants/plain.toml");
    std::fs::create_dir_all(harness.parent().unwrap()).unwrap();
    std::fs::write(&harness, "schema = 1\n\n[tools]\nnames = [\"gh\"]\n").unwrap();

    let took = world
        .ask("sandbox.tool-removed", serde_json::json!("gh"))
        .unwrap();
    assert_eq!(
        took["from"],
        serde_json::json!(["agent ceo", "harness plain"]),
        "{took}"
    );
    let stays = took["stays"].as_array().unwrap();
    assert_eq!(stays.len(), 1, "{took}");
    assert!(stays[0].as_str().unwrap().contains("cto"), "{took}");
    let left = std::fs::read_to_string(sandbox("ceo")).unwrap();
    assert!(left.contains("docs") && !left.contains("gh"), "{left}");
    assert_eq!(std::fs::read_to_string(sandbox("cfo")).unwrap(), kept);
    // Its need stays answered, as one taken back by hand does.
    let left = std::fs::read_to_string(&harness).unwrap();
    assert!(
        !left.contains("\n[tools]") && left.contains("[asked.tools]"),
        "{left}"
    );
}

/// What an agent may reach now (`sandbox.grants`), asked at each of its
/// tool calls, is answered from its settings alone: never by asking your
/// secrets' keeper, which no grant needs and which a box's six agents
/// keep busy, so a keeper that doesn't answer never makes an agent
/// unknown here and its tools refused. Another agent is never read.
#[test]
fn an_agents_reach_is_answered_with_no_keeper() {
    let mut world = World::new("reach");
    for (name, id) in [("ceo", "jaf321v5i61o"), ("cfo", "fulixu2v8qks")] {
        let safe = world.path("home/.lnk/safe/agents").join(name);
        std::fs::create_dir_all(&safe).unwrap();
        std::fs::write(
            safe.join("identity.toml"),
            format!("schema = 1\nid = \"{id}\"\n"),
        )
        .unwrap();
        std::fs::create_dir_all(world.path("home/Link/Agents").join(name).join("home")).unwrap();
    }
    // Only the one asked about has settings: the other's aren't read.
    let settings = world.path("home/Link/Safe/Agents/cfo");
    std::fs::create_dir_all(&settings).unwrap();
    std::fs::write(
        settings.join("agent.toml"),
        "schema = 1\nharness = 'link'\n",
    )
    .unwrap();
    // A keeper that never answers: nothing listens at its socket.
    world.keeper = Some(world.path("keeper.sock"));
    let reach = world
        .ask(
            "sandbox.grants",
            serde_json::json!({"agent": "fulixu2v8qks", "sandbox": "cfo-link"}),
        )
        .unwrap();
    assert!(reach.get("agent").is_some(), "{reach}");
    assert_eq!(
        world
            .ask(
                "sandbox.grants",
                serde_json::json!({"agent": "a1b2c3d4e5f6", "sandbox": "x-link"}),
            )
            .unwrap(),
        serde_json::json!("not_mine")
    );
}

/// A model just installed (`model.readers`): each agent whose memory reads
/// with it is named with how much it has read, and one whose engine fails
/// with why; an agent of another model, or none, isn't.
#[test]
fn a_model_installed_names_the_agents_still_reading_with_it() {
    let world = World::new("readers");
    for (name, id, memory) in [
        ("main", "a1b2c3d4e5f6", "memory = 'memory-tool'"),
        ("broken", "b2c3d4e5f6a1", "memory = 'memory-tool'"),
        ("none", "c3d4e5f6a1b2", ""),
    ] {
        let folder = world.path("home/Link/Agents").join(name);
        std::fs::create_dir_all(folder.join("home")).unwrap();
        std::fs::create_dir_all(folder.join("agent")).unwrap();
        let settings = world.path("home/Link/Safe/Agents").join(name);
        std::fs::create_dir_all(&settings).unwrap();
        std::fs::write(
            settings.join("agent.toml"),
            format!("schema = 1\nharness = 'link'\n{memory}\n"),
        )
        .unwrap();
        let safe = world.path("home/.lnk/safe/agents").join(name);
        std::fs::create_dir_all(&safe).unwrap();
        std::fs::write(
            safe.join("identity.toml"),
            format!("schema = 1\nid = \"{id}\"\n"),
        )
        .unwrap();
        let state = world.path("home/.lnk/data/agents").join(name);
        std::fs::create_dir_all(state.join("memory/memory-tool")).unwrap();
    }
    link_test_kit::write_program(&world.path("lnk-memory-tool"), "#!/bin/sh\nexit 1\n").unwrap();
    link_test_kit::write_core(
        &world.path("lnk"),
        r#"#!/bin/sh
case "$*" in
  "sandbox run "*/broken/*" progress show "*) echo "its index is broken" >&2; exit 1 ;;
  "sandbox run "*" progress show "*) echo '{"passages": 3951, "embedded": 101}' ;;
  *) exit 1 ;;
esac
"#,
    )
    .unwrap();
    let ask = |model: &str| {
        world
            .ask("model.readers", serde_json::json!({"model": model}))
            .unwrap()
    };
    let read = ask("qwen3-embedding:0.6b");
    assert_eq!(
        read["reading"],
        serde_json::json!([{"agent": "main", "passages": 3951, "embedded": 101}]),
        "{read}"
    );
    let unread = read["unread"].as_array().unwrap();
    assert_eq!(unread.len(), 1, "{read}");
    let why = unread[0].as_str().unwrap();
    assert!(
        why.contains("broken") && why.contains("its index is broken"),
        "{read}"
    );
    assert_eq!(
        ask("qwen3:8b"),
        serde_json::json!({"reading": [], "unread": []})
    );
}
