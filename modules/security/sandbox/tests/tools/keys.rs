//! Where a tool's key goes once it's added again.

use std::os::unix::fs::PermissionsExt;

use super::*;

/// A tool added again with a secret it had, renewed, keeps what else it
/// was given. With another secret, the address it has is where that would
/// go or not, so it's asked, and with no one to answer nothing changes.
#[test]
fn a_renewed_secret_goes_where_it_went() {
    let root = TempDir::new("tools-renewed");
    let add = |args: &[&str], server: &str| {
        let args = [&["tool", "add", "git"], args, &["--", server, "serve"]].concat();
        ran(lnk(&root, &args).env("A_TOKEN", "a").env("B_TOKEN", "b"))
    };
    let has = || {
        let file = root.join(".lnk/safe/sandboxes/tools/git.json");
        let tool: serde_json::Value =
            serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        ["A_TOKEN", "B_TOKEN", "GIT_API", "GIT_HOST", "MODE"]
            .map(|name| tool["env"][name].as_str().unwrap_or("-").to_string())
            .join(" ")
    };
    let given = [
        "A_TOKEN",
        "GIT_API=https://git.example/api?x=1",
        "GIT_HOST=git.example",
        "MODE=fast",
    ];
    let all: Vec<&str> = given.iter().flat_map(|each| ["--env", each]).collect();
    let (ok, text) = add(&all, "/opt/one/git-mcp");
    assert!(ok, "{text}");
    let whole = "a - https://git.example/api?x=1 git.example fast";
    // The same program, wherever a new version of it is.
    let (ok, text) = add(&["--env", "A_TOKEN"], "/opt/two/git-mcp");
    assert!(ok && has() == whole, "{} {text}", has());
    assert!(
        text.contains("GIT_API") && text.contains("https://git.example"),
        "{text}"
    );
    assert!(!text.contains("x=1"), "{text}");
    let (ok, text) = add(&["--env", "B_TOKEN"], "/opt/two/git-mcp");
    assert!(!ok && has() == whole, "{} {text}", has());
    for word in ["B_TOKEN", "GIT_API", "GIT_HOST", "https://git.example"] {
        assert!(text.contains(word), "{word}: {text}");
    }
    let said = [
        "--env",
        "B_TOKEN",
        "--env",
        "GIT_API=https://b.example",
        "--env",
        "GIT_HOST=b.example",
    ];
    let (ok, text) = add(&said, "/opt/two/git-mcp");
    assert!(
        ok && has() == "- b https://b.example b.example -",
        "{} {text}",
        has()
    );
    // No secret goes anywhere, and another program is another tool.
    let (ok, text) = add(&["--env", "MODE=slow"], "/opt/two/git-mcp");
    assert!(ok && has() == "- - - - slow", "{} {text}", has());
    let (ok, text) = add(&all, "/opt/two/git-mcp");
    assert!(ok, "{text}");
    let (ok, text) = add(&["--env", "B_TOKEN"], "other-mcp");
    assert!(ok && has() == "- b - - -", "{} {text}", has());
}

/// One program runs many servers (`npx`): another it's told to run isn't
/// the one a secret was renewed for, so its key isn't sent to that one's
/// address unasked, and nothing of it is kept.
#[test]
fn another_server_of_one_program_is_another_tool() {
    let root = TempDir::new("tools-servers");
    let add = |env: &[&str], server: &str| {
        let env: Vec<&str> = env.iter().flat_map(|each| ["--env", each]).collect();
        let args = [
            &["tool", "add", "git"],
            &env[..],
            &["--", "npx", "-y", server],
        ]
        .concat();
        ran(lnk(&root, &args).env("TOKEN", "a"))
    };
    let file = root.join(".lnk/safe/sandboxes/tools/git.json");
    let (ok, text) = add(
        &["TOKEN", "MODE=fast", "API=https://one.example"],
        "server-a",
    );
    assert!(ok, "{text}");
    let first = std::fs::read(&file).unwrap();
    let (ok, text) = add(&["TOKEN"], "server-b");
    assert!(!ok && std::fs::read(&file).unwrap() == first, "{text}");
    assert!(text.contains("https://one.example"), "{text}");
    let (ok, text) = add(&["TOKEN", "API=https://two.example"], "server-b");
    assert!(ok, "{text}");
    let tool: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(tool["env"]["API"], "https://two.example");
    assert!(tool["env"]["MODE"].is_null(), "{text}");
}

/// A local server takes its token from the environment. A token the owner
/// keeps in Link's secrets reaches it too, after their yes, printed
/// nowhere: without this there was no way at all to add such a server
/// from a chat (own-tool games, Dec 24 2026).
#[test]
fn a_stored_secret_reaches_a_tools_server_after_your_yes() {
    let root = TempDir::new("tools-stored");
    let add = |more: &[&str]| {
        let args = [
            &["tool", "add", "notes", "--env", "NOTES_TOKEN"],
            more,
            &["--", "notes-mcp"],
        ]
        .concat();
        ran(lnk(&root, &args).env_remove("NOTES_TOKEN"))
    };
    let definition = root.join(".lnk/safe/sandboxes/tools/notes.json");
    // Kept nowhere: the refusal's Next keeps it.
    let (ok, text) = add(&["--yes"]);
    assert!(!ok && !definition.exists(), "{text}");
    assert!(text.contains("lnk secret create NOTES_TOKEN"), "{text}");

    let secrets = root.join(".lnk/safe/secrets/secrets.toml");
    std::fs::create_dir_all(secrets.parent().unwrap()).unwrap();
    std::fs::write(
        &secrets,
        "schema = 1\n[entry.notestoken00]\nkind = \"named\"\nname = \"NOTES_TOKEN\"\n\
         value = \"lantern-test-value\"\nto = []\n",
    )
    .unwrap();
    std::fs::set_permissions(&secrets, std::fs::Permissions::from_mode(0o600)).unwrap();
    // No one to answer, and no --yes: nothing is given.
    let (ok, text) = add(&[]);
    assert!(!ok && !definition.exists(), "{text}");
    assert!(text.contains("--yes"), "{text}");
    assert!(!text.contains("lantern-test-value"), "{text}");

    let (ok, text) = add(&["--yes"]);
    assert!(ok, "{text}");
    assert!(!text.contains("lantern-test-value"), "{text}");
    let tool: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&definition).unwrap()).unwrap();
    assert_eq!(tool["env"]["NOTES_TOKEN"], "lantern-test-value");
}

/// A tool's server runs outside every sandbox, so it never runs a file an
/// agent can write, however the folder is written and whenever.
#[test]
fn a_tool_isnt_added_over_what_an_agent_writes_without_your_yes() {
    let root = TempDir::new("tools-written");
    let add = |name: &str, server: &str| {
        let args = ["tool", "add", name, "--", "/bin/sh", server];
        ran(&mut lnk(&root, &args))
    };
    let definition = |name: &str| root.join(format!(".lnk/safe/sandboxes/tools/{name}.json"));
    let script = |at: &str| {
        let file = root.join(at);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "exit 0\n").unwrap();
        file.display().to_string()
    };
    // An agent's own folder; a folder granted to one; a link in such a
    // folder leading out.
    let own = script("Link/Agents/coder/home/server.sh");
    let proj = script("proj/server.sh");
    let outside = script("tools/server.sh");
    let settings = root.join("Link/Safe/Agents/coder");
    std::fs::create_dir_all(&settings).unwrap();
    let grants = |write: &str| {
        std::fs::write(
            settings.join("sandbox.toml"),
            format!("[files]\nwrite = [{write}]\n"),
        )
        .unwrap();
    };
    grants("\"~/proj\"");
    let link = root.join("Link/Agents/coder/home/link.sh");
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    for (name, server) in [
        ("own", own.as_str()),
        ("granted", &proj),
        ("linked", &link.display().to_string()),
    ] {
        // With no one to show the copy to, nothing is added, --yes or not.
        let (ok, text) = add(name, server);
        assert!(!ok && !definition(name).exists(), "{name}: {text}");
        assert!(text.contains("an agent writes"), "{name}: {text}");
    }
    // Added from elsewhere, then its folder is granted: what you added
    // still starts, and only its own end stops it here.
    grants("");
    let (ok, text) = add("late", &proj);
    assert!(ok, "{text}");
    grants("\"~/proj\"");
    let (_, text) = ran(&mut lnk(&root, &["tool-call", "list", "late"]));
    assert!(!text.contains("add it again"), "{text}");
}

/// At a terminal, a script an agent wrote is shown and copied where no
/// agent writes, and what the agent makes of the original later never runs.
#[test]
fn a_script_an_agent_wrote_runs_from_a_copy_you_allow() {
    let root = TempDir::new("tools-copied");
    let file = root.join("Link/Agents/coder/home/server.sh");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "echo first\n").unwrap();
    let server = file.display().to_string();
    let terminal = link_test_kit::terminal::Terminal::open().unwrap();
    let mut command = lnk(&root, &["tool", "add", "notes", "--", "/bin/sh", &server]);
    command
        .stdin(terminal.stdio().unwrap())
        .stderr(terminal.stdio().unwrap());
    let mut adding = command.spawn().unwrap();
    // Its ends of the terminal close with the child's.
    drop(command);
    let mut terminal = terminal;
    terminal.shows("[y/N]", Duration::from_secs(30));
    terminal.types(&["y"]).unwrap();
    let ended = link_test_kit::wait::exited("tool add", &mut adding, Duration::from_secs(30));
    let said = terminal.said(Duration::from_secs(10));
    assert!(ended.success(), "{said}");
    std::fs::write(&file, "echo changed\n").unwrap();
    let definition = root.join(".lnk/safe/sandboxes/tools/notes.json");
    let tool: serde_json::Value =
        serde_json::from_slice(&std::fs::read(definition).unwrap()).unwrap();
    let copy = tool["argv"][1].as_str().unwrap();
    assert_ne!(copy, server, "{said}");
    assert_eq!(std::fs::read_to_string(copy).unwrap(), "echo first\n");
    let (ok, text) = ran(&mut lnk(&root, &["tool", "remove", "notes"]));
    assert!(ok && !Path::new(copy).exists(), "{text}");
}

/// An agent's tool adds no program and says no yes, whatever it passes; and
/// no flag of the tool's own hides an agent's folder from the check.
#[test]
fn an_agents_tool_adds_no_program_and_says_no_yes() {
    let root = TempDir::new("tools-by-agent");
    let told = |args: &[&str]| {
        let mut command = lnk(&root, args);
        command.env("LNK_SANDBOX_CALLER_ID", "a1b2c3d4e5f6");
        ran(&mut command)
    };
    let (ok, text) = told(&["tool", "add", "notes", "--yes", "--", "/bin/sh"]);
    assert!(!ok && text.contains("your own terminal"), "{text}");
    assert!(!root.join(".lnk/safe/sandboxes/tools/notes.json").exists());
    let (ok, text) = told(&["answer", "abcdef", "yes"]);
    assert!(!ok && text.contains("Only you"), "{text}");
    let (_, text) = told(&["answer", "abcdef", "no"]);
    assert!(!text.contains("Only you"), "{text}");
    let ssh = root.join(".ssh").display().to_string();
    let shell = ["run", "--commands.toolchains", "shell", "--files.write"];
    let run = [&shell[..], &[&ssh, "--", "/bin/true"]].concat();
    let (ok, text) = told(&run);
    assert!(!ok && text.contains("Only you"), "{text}");
    let learn = [&["learn"][..], &run[1..]].concat();
    let (ok, text) = told(&learn);
    assert!(!ok && text.contains("Only you"), "{text}");
    let script = root.join("Link/Agents/coder/home/s.sh");
    std::fs::create_dir_all(script.parent().unwrap()).unwrap();
    std::fs::write(&script, "echo x\n").unwrap();
    let inside = format!("exec {}", script.display());
    let add = ["tool", "add", "notes", "--env", "HOME=/nowhere", "--"];
    let add = [&add[..], &["/bin/sh", "-c", &inside]].concat();
    let (ok, text) = ran(&mut lnk(&root, &add));
    assert!(!ok && text.contains("which an agent writes"), "{text}");
}
