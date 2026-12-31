//! Link's own tools an agent is given: `run` and `file` from its sandbox
//! file, and the browser and desktop it adds.

use super::*;

/// A start with another `PATH` gives it to every tool of the agent, as
/// adding each again would.
#[test]
fn a_start_gives_each_tool_the_path_it_has_now() {
    let mut world = World::new("paths");
    if world.skips() {
        return;
    }
    // `lnk` as each start finds it, in a file of one name throughout.
    let core = world.core.clone();
    world.core = world.bin.join("lnk-here");
    let here = world.core.clone();
    let with = |added: &str| {
        let script = format!(
            "#!/bin/sh\nexport PATH=\"$PATH{added}\"\nexec '{}' \"$@\"\n",
            core.display()
        );
        link_test_kit::write_program(&here, &script).unwrap();
    };
    with("");
    let spec = world.everything_on();
    ok(&world.start(
        "main",
        &["create", "main", "--harness", "tidy", "--spec", &spec],
    ));
    with(":/added");
    ok(&world.start("main", &["start"]));
    let mut kept = std::collections::BTreeMap::new();
    for entry in std::fs::read_dir(world.home.join(".lnk/safe/sandboxes/tools")).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        kept.insert(name, !read(&path).contains(":/added"));
    }
    for tool in ["run-", "file-", "namespace-tool-"] {
        assert!(kept.keys().any(|name| name.starts_with(tool)), "{kept:?}");
    }
    assert!(!kept.values().any(|older| *older), "older: {kept:?}");
}

/// The marks a harness is handed of its tools' lists are the same at the
/// next start, so it starts none to be told the same, and another for each
/// tool whose definition, or a provider's, says something else since.
#[test]
fn a_tools_mark_changes_only_with_what_it_lists() {
    let world = World::new("marks");
    if world.skips() {
        return;
    }
    let spec = world.everything_on();
    let marks = || -> std::collections::BTreeMap<String, String> {
        let configured = world
            .home
            .join(".lnk/data/agents/main/harnesses/tidy/configure.in");
        let configured: serde_json::Value = serde_json::from_str(&read(&configured)).unwrap();
        let marks = configured["tool_marks"].as_array().unwrap().iter();
        let marks = marks.map(|mark| {
            assert_eq!(mark["whole"], true, "{mark}");
            let endpoint = mark["endpoint"].as_str().unwrap();
            let tool = endpoint.rsplit('/').next().unwrap();
            let (name, _) = tool.rsplit_once('-').unwrap();
            (name.to_string(), mark["digest"].to_string())
        });
        marks.collect()
    };
    ok(&world.start(
        "main",
        &["create", "main", "--harness", "tidy", "--spec", &spec],
    ));
    let first = marks();
    for tool in ["namespace-file", "namespace-agent", "namespace-question"] {
        assert!(first.contains_key(tool), "{first:?}");
    }
    ok(&world.start("main", &["start"]));
    assert_eq!(marks(), first);

    // What `file` may write is in what it says of itself.
    let sandbox = world.root.join("sandbox.toml");
    std::fs::write(&sandbox, "schema = 1\n[files]\nwrite = [\"notes\"]\n").unwrap();
    let sandbox = sandbox.display().to_string();
    ok(&world.start("main", &["start", "--sandbox", &sandbox]));
    let next = marks();
    assert_ne!(next["namespace-file"], first["namespace-file"]);
    assert_eq!(next["namespace-question"], first["namespace-question"]);

    // A connection made since is a place to reach the owner at this start,
    // not the one after.
    link_test_kit::write_program(
        &world.bin.join("lnk-acme"),
        "#!/bin/sh\n[ \"$1\" = describe ] && { echo '{\"protocol\": 1, \"title\": \"Acme\", \"secret_fields\": [], \"bridged\": true}'; exit 0; }\n[ \"$1\" = bridge ] && exec cat >/dev/null\nexit 0\n",
    )
    .unwrap();
    let settings = world.home.join("Link/Safe/Agents/main/agent.toml");
    let had = read(&settings);
    let connected = link_agent_contract::testing::connection(
        "acme",
        &[],
        "allowed_users = [\"dana\"]",
        "id = \"B1\"",
    );
    std::fs::write(&settings, format!("{had}\n{connected}")).unwrap();
    ok(&world.start("main", &["start"]));
    let connected = marks();
    assert_ne!(connected["namespace-agent"], next["namespace-agent"]);
    assert_eq!(connected["namespace-file"], next["namespace-file"]);
    ok(&world.start("main", &["start"]));
    assert_eq!(marks(), connected);
}

/// A sealed secret granted to an agent is handed to its `run`, which
/// says how a program calls it (host, and header with `$<NAME>`), never
/// its value.
#[test]
fn a_sealed_secret_is_told_to_run_with_how_to_call_it() {
    let world = World::new("sealed-run");
    if world.skips() {
        return;
    }
    let spec = world.everything_on();
    ok(&world.start(
        "main",
        &["create", "main", "--harness", "tidy", "--spec", &spec],
    ));
    crate::agents::grant_stripe_key(&world.home);
    ok(&world.start("main", &["start"]));
    let run = defined(&world, "run-").expect("run is defined");
    assert!(!run.join(" ").contains("sk_live_granted"), "{run:?}");
    let told = run
        .windows(2)
        .find(|w| w[0] == "--sealed")
        .unwrap_or_else(|| panic!("no --sealed in {run:?}"));
    let told: serde_json::Value = serde_json::from_str(&told[1]).unwrap();
    let sealed = r#"{"name":"STRIPE_KEY","host":"api.stripe.com","header":"Authorization","value":"Bearer $STRIPE_KEY"}"#;
    let sealed: serde_json::Value = serde_json::from_str(sealed).unwrap();
    assert_eq!(told, sealed);
}

/// A harness that keeps to the layout gets `run` and `file`, each call
/// in a sandbox made from the agent's sandbox file: the files folder
/// read, `[files] write` written, `[commands]` this machine has. `[commands] allow = []` takes
/// `run` away, and a harness that doesn't keep to the layout has
/// neither.
#[test]
fn run_and_file_are_made_from_the_agents_sandbox_file() {
    let world = World::new("run");
    if world.skips() {
        return;
    }
    let spec = world.everything_on();
    ok(&world.start(
        "main",
        &["create", "main", "--harness", "tidy", "--spec", &spec],
    ));
    let files = world.home.join("Link/Agents/main/home");
    let pair = |flag: &str, value: &Path| [flag.to_string(), value.display().to_string()];
    let run = defined(&world, "run-").expect("run is defined");
    let at = run.iter().position(|a| a == "--").unwrap();
    let (serve, each) = (&run[..at], &run[at + 1..]);
    assert_eq!(serve[1], "serve");
    assert!(serve.windows(2).any(|w| w == ["--program", "*"]), "{run:?}");
    assert!(!serve.iter().any(|a| a == "no-such-program"), "{run:?}");
    // The sandbox's own program beside `lnk`, with no `lnk` before it at
    // each call.
    let beside = Path::new(&each[0]).file_name().unwrap();
    assert_eq!(beside, "lnk-sandbox");
    assert_eq!(each[1], "run");
    for (flag, folder) in [
        ("--files.read", &files),
        ("--files.write", &files.join("work")),
    ] {
        assert!(each.windows(2).any(|w| w == pair(flag, folder)), "{run:?}");
    }
    assert!(
        each.windows(2).any(|w| w == ["--internet.hosts", "*"]),
        "{run:?}"
    );
    assert!(
        each.windows(2).any(|w| w == ["--commands.allow", "*"]),
        "{run:?}"
    );
    // Its own folder's instructions and skills: written, as Link's
    // sandbox file grants; its conversations hidden from every call.
    let own = world.home.join("Link/Agents/main/agent");
    assert!(
        each.windows(2)
            .any(|w| w == pair("--files.hide", &own.join("chats"))),
        "{run:?}"
    );
    for name in ["instructions", "skills"] {
        assert!(
            each.windows(2)
                .any(|w| w == pair("--files.write", &own.join(name))),
            "{run:?}"
        );
        assert!(
            !each
                .windows(2)
                .any(|w| w == pair("--files.read", &own.join(name))),
            "{run:?}"
        );
    }
    // Background commands: kept in its data folder, told through its
    // bridge's way in, to the caps of Link's spec.
    let state = world.home.join(".lnk/data/agents/main/run");
    assert!(
        serve.windows(2).any(|w| w == pair("--state", &state)),
        "{run:?}"
    );
    for pair in [
        ["--background", "16"],
        ["--background-timeout", "24h"],
        ["--background-output", "16777216"],
        ["--background-keep", "1d"],
        ["--background-per-day", "100"],
        ["--hops", "8"],
    ] {
        assert!(serve.windows(2).any(|w| w == pair), "{pair:?} in {run:?}");
    }
    assert!(
        serve
            .windows(2)
            .any(|w| w[0] == "--way-in" && w[1].ends_with("/agent/running/main/way-in.sock")),
        "{run:?}"
    );
    let file = defined(&world, "file-").expect("file is defined");
    assert!(!file.iter().any(|a| a == "--internet.hosts"), "{file:?}");
    assert!(
        file.windows(2).any(|w| w == ["--write", "work"]),
        "{file:?}"
    );
    // The file tool says where the files are, so run doesn't.
    assert!(serve.iter().any(|arg| arg == "--no-path"), "{run:?}");
    // File's descriptions say where a file for the owner is.
    assert!(
        file.windows(2).any(|w| w == pair("--files", &files)),
        "{file:?}"
    );
    // No program here: no run, and none named; file stays.
    let file = world.root.join("sandbox.toml");
    std::fs::write(
        &file,
        "schema = 1\n[commands]\nallow = [\"no-such-program\"]\n\n[files]\nwrite = [\"notes\"]\n",
    )
    .unwrap();
    let file = file.display().to_string();
    ok(&world.start("main", &["start", "--sandbox", &file]));
    assert!(defined(&world, "run-").is_none());
    let file = defined(&world, "file-").expect("file is defined");
    assert!(
        file.windows(2).any(|w| w == ["--write", "notes"]),
        "{file:?}"
    );
    assert!(files.join("notes").is_dir());

    // A harness of its own files: neither. It honors none of the tools'
    // features, so a switch says what won't come along, once, and agreed
    // to, starts without them. A start after warns, naming them all at once
    // and the command that turns each off, never a file to edit.
    let switched = world.lnk(&["harness", "set", "plain", "--yes", "--foreground"]);
    ok(&switched);
    let said = |out: &std::process::Output| {
        String::from_utf8_lossy(&out.stderr).into_owned() + &String::from_utf8_lossy(&out.stdout)
    };
    let switched = said(&switched);
    assert!(switched.contains("won't carry"), "{switched}");
    assert!(!switched.contains("doesn't honor"), "{switched}");
    let warned = world.lnk(&["start", "--agent", "main", "--foreground"]);
    ok(&warned);
    let said = said(&warned);
    assert!(said.contains("which plain doesn't honor"), "{said}");
    for feature in ["shell", "file-read", "lsp"] {
        assert!(said.contains(feature), "{feature}: {said}");
    }
    assert!(!said.contains("agent.toml"), "{said}");
    for tool in ["run", "file", "code"] {
        let command = format!("lnk agent tool remove {tool} --agent main");
        assert!(said.contains(&command), "{command}: {said}");
        ok(&world.lnk(&["-a", "main", "tool", "remove", tool]));
    }
    assert!(defined(&world, "run-").is_none() && defined(&world, "file-").is_none());
}

/// An agent whose grants name a tool Link defines, with none defined here,
/// as after an import, starts with it: Link defines its own at the start,
/// and takes it from no one.
#[test]
fn a_tool_link_defines_at_a_start_stays_granted() {
    let mut world = World::new("web-imported");
    // The core lists this module as the one that keeps grants.
    let core = world.root.join("listing/lnk");
    std::fs::create_dir_all(core.parent().unwrap()).unwrap();
    let agent = world.bin.join("lnk-agent");
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_lnk-agent"), &agent).unwrap();
    let script = format!(
        "#!/bin/sh\ncase \"$1 $2\" in \"module list\") echo '[{{\"name\": \"agent\", \
         \"installed\": true, \"answers\": [\"sandbox.grants\", \"sandbox.tool-removed\"]}}]' ;;\n\
         *) exec {} \"$@\" ;;\nesac\n",
        world.core.display()
    );
    link_test_kit::write_program(&core, script).unwrap();
    world.core = core;
    ok(&world.start("main", &["create", "main", "--harness", "tidy"]));
    ok(&world.lnk(&["-a", "main", "tool", "add", "web"]));
    let kept = world.home.join("Link/Safe/Agents/main/sandbox.toml");
    let before = read(&kept);
    assert!(before.contains("web"), "{before}");
    let tools = world.home.join(".lnk/safe/sandboxes/tools");
    std::fs::remove_file(tools.join("web.json")).unwrap();
    // As a removal that couldn't take every grant leaves.
    std::fs::write(tools.join("web.left"), "").unwrap();
    ok(&world.start("main", &["start"]));
    assert!(tools.join("web.json").exists());
    assert_eq!(read(&kept), before);
}

/// A new search key goes where the last one of its service did: the
/// address of a search service of your own is kept. Another service's key
/// isn't sent there unasked, nor anywhere else, and its address says where.
#[test]
fn a_new_search_key_goes_where_the_last_one_did() {
    let world = World::new("web-key");
    ok(&world.start("main", &["create", "main", "--harness", "tidy"]));
    let add = |vars: &[(&str, &str)]| {
        let vars: Vec<_> = vars.iter().map(|(k, v)| (*k, Path::new(*v))).collect();
        world.lnk_with(&["-a", "main", "tool", "add", "web"], &vars)
    };
    let file = world.home.join(".lnk/safe/sandboxes/tools/web.json");
    let had = || -> serde_json::Value {
        let tool: serde_json::Value = serde_json::from_str(&read(&file)).unwrap();
        tool["env"].clone()
    };
    let own = "https://me:pass@search.example.com/web";
    let address = format!("LNK_WEB_SEARCH_URL={own}");
    let first = link_test_kit::env::command(&world.core, &world.home)
        .args([
            "sandbox", "tool", "add", "web", "--add", "fetch", "--add", "search",
        ])
        .args(["--env", "BRAVE_API_KEY", "--env", &address, "--"])
        .arg(world.bin.join("lnk-web-tool"))
        .arg("serve")
        .env("BRAVE_API_KEY", "one")
        .output()
        .unwrap();
    ok(&first);
    assert_eq!(had()["LNK_WEB_SEARCH_URL"], own);
    let renewed = add(&[("BRAVE_API_KEY", "two")]);
    ok(&renewed);
    assert_eq!(had()["BRAVE_API_KEY"], "two");
    assert_eq!(had()["LNK_WEB_SEARCH_URL"], own);
    let listed = link_test_kit::env::command(&world.core, &world.home)
        .args(["sandbox", "tool", "list", "--json"])
        .output()
        .unwrap();
    ok(&listed);
    let listed = String::from_utf8(listed.stdout).unwrap();
    let web = listed.lines().find(|tool| tool.contains(r#""name":"web""#));
    let listed: serde_json::Value = serde_json::from_str(web.unwrap()).unwrap();
    let origin = "https://search.example.com";
    assert_eq!(listed["addresses"]["LNK_WEB_SEARCH_URL"], origin);
    let refused = add(&[("TAVILY_API_KEY", "three")]);
    assert!(!refused.status.success());
    let said = String::from_utf8_lossy(&refused.stderr)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for word in [
        "https://search.example.com",
        "TAVILY_API_KEY",
        "LNK_WEB_SEARCH_URL",
    ] {
        assert!(said.contains(word), "{word}: {said}");
    }
    assert!(!said.contains("pass@") && !said.contains("three"), "{said}");
    assert_eq!(had()["BRAVE_API_KEY"], "two");
    // One lost on the way isn't no address.
    let empty = add(&[("BRAVE_API_KEY", "four"), ("LNK_WEB_SEARCH_URL", "")]);
    assert!(!empty.status.success());
    assert_eq!(had()["BRAVE_API_KEY"], "two");
    // What the refusal says to run, and then the key's own address.
    assert!(said.contains("lnk sandbox tool remove web"), "{said}");
    let removed = link_test_kit::env::command(&world.core, &world.home)
        .args(["sandbox", "tool", "remove", "web"])
        .output()
        .unwrap();
    ok(&removed);
    ok(&add(&[("TAVILY_API_KEY", "three")]));
    assert!(had()["LNK_WEB_SEARCH_URL"].is_null());
    assert_eq!(had()["TAVILY_API_KEY"], "three");
    assert!(had()["BRAVE_API_KEY"].is_null());
    // Of two keys, the one given again is the one it searches with.
    let both = link_test_kit::env::command(&world.core, &world.home)
        .args(["sandbox", "tool", "add", "web", "--add", "fetch"])
        .args(["--env", "BRAVE_API_KEY", "--env", "TAVILY_API_KEY"])
        .args(["--env", "LNK_WEB_SEARCH=tavily", "--"])
        .arg(world.bin.join("lnk-web-tool"))
        .arg("serve")
        .env("BRAVE_API_KEY", "one")
        .env("TAVILY_API_KEY", "three")
        .output()
        .unwrap();
    ok(&both);
    ok(&add(&[("BRAVE_API_KEY", "five")]));
    assert_eq!(had()["BRAVE_API_KEY"], "five");
    assert_eq!(had()["LNK_WEB_SEARCH"], "brave");
    // A key it had, for the service it doesn't search with: its own
    // address isn't the other's, named or first by default.
    for chosen in [Some("LNK_WEB_SEARCH=tavily"), None] {
        let chosen = chosen.map(|pair| ["--env", pair]);
        let (old, other) = match chosen {
            Some(_) => ("TAVILY_API_KEY", "BRAVE_API_KEY"),
            None => ("BRAVE_API_KEY", "TAVILY_API_KEY"),
        };
        let kept = link_test_kit::env::command(&world.core, &world.home)
            .args(["sandbox", "tool", "remove", "web"])
            .output()
            .unwrap();
        ok(&kept);
        let both = link_test_kit::env::command(&world.core, &world.home)
            .args(["sandbox", "tool", "add", "web", "--add", "fetch"])
            .args(["--env", "BRAVE_API_KEY", "--env", "TAVILY_API_KEY"])
            .args(["--env", &address])
            .args(chosen.iter().flatten())
            .arg("--")
            .arg(world.bin.join("lnk-web-tool"))
            .arg("serve")
            .env("BRAVE_API_KEY", "one")
            .env("TAVILY_API_KEY", "three")
            .output()
            .unwrap();
        ok(&both);
        let before = had();
        let refused = add(&[(other, "six")]);
        assert!(!refused.status.success(), "{old} to {other}: {}", had());
        let said = String::from_utf8_lossy(&refused.stderr)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        for word in [
            "https://search.example.com",
            other,
            "lnk sandbox tool remove web",
        ] {
            assert!(said.contains(word), "{word}: {said}");
        }
        assert_eq!(had(), before);
    }
}

/// `lnk agent tool add browser` defines the browser for the agent alone,
/// shared by its sessions, its profile in the agent's folder and the
/// browser in `lnk sandbox run`; its harness is handed it as `browser`,
/// and `remove` takes it away, the profile kept.
#[test]
fn a_browser_is_the_agents_own() {
    let world = World::new("browser");
    if world.skips() {
        return;
    }
    ok(&world.start("main", &["create", "main", "--harness", "tidy"]));
    assert!(defined(&world, "browser-").is_none());
    // The one Chromium its PATH leads to.
    let chromium = world.bin.join("chromium");
    link_test_kit::write_program(&chromium, b"\x7fELF\x02\x01\x01").unwrap();
    let chromium = std::fs::canonicalize(&chromium).unwrap();
    ok(&world.lnk(&["-a", "main", "tool", "add", "browser"]));
    let browser = defined(&world, "browser-").expect("the browser is defined");
    let profile = world.home.join(".lnk/data/agents/main/browser");
    let at = browser.iter().position(|a| a == "--").unwrap();
    // It's handed the folders the agent writes, where it takes no browser
    // from, the agent's floor and its sandbox file's internet hosts,
    // everything for an agent that names `*`.
    let agent = world.home.join("Link/Agents/main");
    let written = |folder: &str| agent.join(folder).display().to_string();
    assert_eq!(
        browser[1..at],
        [
            "serve".to_string(),
            "--agent-write".into(),
            written("home/work"),
            "--agent-write".into(),
            written("agent/instructions"),
            "--agent-write".into(),
            written("agent/skills"),
            // As long as Link's `[connections] ask_wait`.
            "--asked-idle-ms".into(),
            "600000".into(),
            "--chromium".into(),
            chromium.display().to_string(),
            "--floor".into(),
            "owner".into(),
            "--internet-host".into(),
            "*".into(),
            "--profile".into(),
            profile.display().to_string()
        ]
    );
    assert_eq!(browser[at + 2..], ["sandbox", "run"]);
    assert!(profile.is_dir());
    let tools = world.home.join(".lnk/safe/sandboxes/tools");
    let definition = std::fs::read_dir(&tools)
        .unwrap()
        .flatten()
        .find(|e| e.file_name().to_string_lossy().starts_with("browser-"))
        .unwrap();
    let definition: serde_json::Value = serde_json::from_str(&read(&definition.path())).unwrap();
    assert_eq!(definition["shared"], true, "{definition}");
    let listed = ok(&world.lnk(&["-a", "main", "tool", "list"]));
    let on = |line: &str| line.split_whitespace().take(2).eq(["browser", "on"]);
    assert!(listed.lines().any(on), "{listed}");
    // With `--json`, its granted namespaces instead, typed.
    let granted = ok(&world.lnk(&["-a", "main", "tool", "list", "--json"]));
    let granted: serde_json::Value = serde_json::from_str(&granted).unwrap();
    assert!(granted["namespaces"].is_array(), "{granted}");
    // Handed to its harness by its plain name.
    ok(&world.start("main", &["start"]));
    let configured = read(
        &world
            .home
            .join(".lnk/data/agents/main/harnesses/tidy/configure.in"),
    );
    let configured: serde_json::Value = serde_json::from_str(&configured).unwrap();
    let handed = configured["actions"]["urls"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    assert!(handed.contains_key("browser"), "{configured}");
    assert!(
        !handed.keys().any(|k| k.starts_with("browser-")),
        "{configured}"
    );

    // How long it stays unused is its spec's to say.
    ok(&world.start("main", &["start", "--tool.browser.idle", "5m"]));
    let browser = defined(&world, "browser-").unwrap();
    let idle = browser.iter().position(|arg| arg == "--idle-ms").unwrap();
    assert_eq!(browser[idle + 1], "300000");

    // Its Chromium gone, a start leaves it out, and says so.
    std::fs::remove_file(&chromium).unwrap();
    let missing = format!("/nowhere/{}", chromium.display());
    let without = &["start", "--tool.browser.program", missing.as_str()];
    let said = ok(&world.start("main", without));
    assert!(said.contains("without its browser"), "{said}");
    assert!(said.contains("isn't a file here"), "{said}");
    assert!(defined(&world, "browser-").is_none(), "it still has one");
    let listed = ok(&world.lnk(&["-a", "main", "tool", "list"]));
    assert!(!listed.lines().any(on), "{listed}");
    // Nor is one added that couldn't start.
    let added = world.lnk(&["-a", "main", "tool", "add", "browser", "--yes"]);
    let said = String::from_utf8_lossy(&added.stderr).into_owned();
    assert!(
        !added.status.success() && said.contains("Couldn't give main a browser"),
        "{said}"
    );
    assert!(defined(&world, "browser-").is_none());
    // With one here again, the start its refusal names gives it back.
    let again = world.bin.join("google-chrome");
    link_test_kit::write_program(&again, b"\x7fELF\x02\x01\x01").unwrap();
    let again = again.display().to_string();
    let start = [
        "start",
        "--tool.browser.enabled",
        "true",
        "--tool.browser.program",
        &again,
    ];
    ok(&world.start("main", &start));
    assert!(defined(&world, "browser-").is_some());

    ok(&world.lnk(&["-a", "main", "tool", "remove", "browser"]));
    assert!(profile.is_dir());
}

/// `lnk agent tool add desktop` gives the agent a display of its own,
/// its number kept; each program `run` starts is told it and reads its
/// socket and cookie alone, the variables handed in the sandbox's context.
#[cfg(target_os = "linux")]
#[test]
fn a_desktop_is_the_agents_own_and_its_programs_show_there() {
    let world = World::new("desktop");
    if world.skips() {
        return;
    }
    let spec = world.everything_on();
    ok(&world.start(
        "main",
        &["create", "main", "--harness", "tidy", "--spec", &spec],
    ));
    ok(&world.lnk(&["-a", "main", "tool", "add", "desktop"]));
    let dir = world.home.join(".lnk/data/agents/main/desktop");
    let display = read(&dir.join("display")).trim().to_string();
    let n: u32 = display.parse().unwrap();
    assert!(n >= 100, "{n}");
    let auth = dir.join("auth").display().to_string();
    let desktop = defined(&world, "desktop-").expect("the desktop is defined");
    // Xvfb runs in a sandbox of its own, after `--`.
    assert_eq!(
        desktop[1..6],
        ["serve", "--display", &display, "--xauthority", &auth]
    );
    // Its X server's sandbox, which names its programs itself.
    assert_eq!(desktop[6..].first().map(String::as_str), Some("--"));
    assert_eq!(desktop[8..], ["sandbox", "run"]);
    // Its next start: run's programs are told the display.
    ok(&world.start("main", &["start"]));
    let run = defined(&world, "run-").expect("run is defined");
    let at = run.iter().position(|a| a == "--").unwrap();
    let (serve, each) = (&run[..at], &run[at + 1..]);
    let named = format!("DISPLAY=:{n}");
    assert!(serve.windows(2).any(|w| w == ["--var", &named]), "{run:?}");
    let cookie = format!("XAUTHORITY={auth}");
    assert!(serve.windows(2).any(|w| w == ["--var", &cookie]), "{run:?}");
    let socket = format!("/tmp/.X11-unix/X{n}");
    assert!(
        each.windows(2).any(|w| w == ["--files.read", &socket]),
        "{run:?}"
    );
    assert!(
        each.windows(2).any(|w| w == ["--files.read", &auth]),
        "{run:?}"
    );
    assert!(!each.iter().any(|a| a == "/tmp/.X11-unix"), "{run:?}");
    // Its number is kept: defined again, the same.
    ok(&world.lnk(&["-a", "main", "tool", "add", "desktop"]));
    assert_eq!(read(&dir.join("display")).trim(), display);
    ok(&world.lnk(&["-a", "main", "tool", "remove", "desktop"]));
    assert!(defined(&world, "desktop-").is_none());
    ok(&world.start("main", &["start"]));
    let run = defined(&world, "run-").expect("run is defined");
    assert!(!run.iter().any(|a| a.starts_with("DISPLAY=")), "{run:?}");
}

/// A solo agent's scheduler tool acts as the agent (`--as`), as its
/// runner fires, so a schedule's firings and retries keep one
/// identity; it's told where a schedule's answer may go too.
#[test]
fn a_solo_agents_scheduler_acts_as_the_agent() {
    let world = World::new("scheduler-as");
    if world.skips() {
        return;
    }
    let spec = world.root.join("scheduler-on.toml");
    std::fs::write(
        &spec,
        "schema = 1\nextends = \"link\"\n[tool.scheduler]\nenabled = true\n",
    )
    .unwrap();
    ok(&world.start(
        "main",
        &[
            "create",
            "main",
            "--harness",
            "tidy",
            "--spec",
            &spec.display().to_string(),
        ],
    ));
    let scheduler = defined(&world, "scheduler-").expect("the scheduler is defined");
    let at = scheduler
        .iter()
        .position(|a| a == "--as")
        .unwrap_or_else(|| panic!("no --as: {scheduler:?}"));
    let id = &scheduler[at + 1];
    assert!(link_machine::machine::check_id(id).is_ok(), "{scheduler:?}");
    assert!(
        defined(&world, &format!("scheduler-{id}")).is_some(),
        "acts as the agent whose tool it is: {scheduler:?}"
    );
}

/// `lnk agent cron list` for an agent without the scheduler tool says
/// the tool is off and the command that adds it, never a file the
/// namespace didn't find; added but not yet started with, it names the
/// restart that brings it.
#[test]
fn schedules_without_the_scheduler_name_the_tool() {
    let world = World::new("cron-off");
    if world.skips() {
        return;
    }
    ok(&world.start("main", &["create", "main", "--harness", "tidy"]));
    let listed = world.lnk(&["-a", "main", "cron", "list"]);
    assert!(!listed.status.success());
    let said = text(&listed);
    assert!(said.contains("lnk agent tool add scheduler"), "{said}");
    assert!(!said.contains("No such file"), "{said}");
    ok(&world.lnk(&["-a", "main", "tool", "add", "scheduler", "--yes"]));
    let listed = world.lnk(&["-a", "main", "cron", "list"]);
    let said = text(&listed);
    if !listed.status.success() {
        assert!(said.contains("lnk agent restart"), "{said}");
        assert!(!said.contains("No such file"), "{said}");
    }
}

/// A stand-in Telegram, which keeps what it's handed to send, and the
/// bytes of a file.
const TELEGRAM: &str = r#"#!/bin/sh
[ "$1" = describe ] && { echo '{"protocol": 1, "title": "Telegram", "secret_fields": [], "bridged": true}'; exit 0; }
[ "$1" = bridge ] && exec cat >/dev/null
[ "$1" = send ] || exit 0
said=$(cat)
file=$(printf '%s' "$said" | sed -n 's/.*"file":"\([^"]*\)".*/\1/p')
[ -z "$file" ] || cat "$file" >> "$HOME/got"
echo '{"messages": []}'
"#;

/// `agent__send` with a file, as the agent's harness calls it: the file
/// reaches the owner's chat through its connection, and no teammate.
#[test]
fn a_file_the_agent_sends_goes_to_its_owner_alone() {
    let world = World::new("sends-file");
    if world.skips() {
        return;
    }
    link_test_kit::write_program(&world.bin.join("lnk-telegram"), TELEGRAM).unwrap();
    let spec = world.everything_on();
    ok(&world.start(
        "main",
        &["create", "main", "--harness", "tidy", "--spec", &spec],
    ));
    let settings = world.home.join("Link/Safe/Agents/main/agent.toml");
    let had = read(&settings);
    let connected = link_agent_contract::testing::connection(
        "telegram",
        &[],
        "allowed_users = [42]",
        "id = \"B1\"",
    );
    std::fs::write(&settings, format!("{had}\n{connected}")).unwrap();
    ok(&world.start("main", &["start"]));
    std::fs::write(world.home.join("Link/Agents/main/home/tides.txt"), "six\n").unwrap();

    // How its connections are carried, as a running start leaves it.
    let plan = serde_json::json!({"schema": 1, "endpoint": "http://127.0.0.1:9/v1", "key": "k",
        "proof": false, "connections": ["telegram"], "from": false, "recover": false,
        "tools": false, "parts": false});
    let plans = world.home.join(".lnk/safe/agents/main");
    std::fs::write(plans.join("bridge.json"), plan.to_string()).unwrap();
    // Its ID, as the server its harness is handed is told it.
    let served = read(
        &world
            .home
            .join(".lnk/safe/agents/main/namespace-agent.json"),
    );
    let id = served
        .split_once("\"context-")
        .and_then(|(_, rest)| rest.split('"').next())
        .unwrap_or_else(|| panic!("{served}"));
    // Run from beside its stand-in, so that's found before any built one.
    let built = env!("CARGO_BIN_EXE_lnk-agent");
    let beside = world.bin.join("lnk-agent");
    std::fs::hard_link(built, &beside)
        .or_else(|_| std::fs::copy(built, &beside).map(drop))
        .unwrap();

    let call = |to: &str| {
        let call = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "send", "_meta": {"link.local/thread": "telegram:42"},
                "arguments": {"to": to, "message": "Here", "file": "tides.txt"}}});
        let mut command = world.command(&["--agent", "main", "context-mcp", "--agent-id", id], &[]);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        let mut asks = child.stdin.take().unwrap();
        std::io::Write::write_all(&mut asks, format!("{call}\n").as_bytes()).unwrap();
        drop(asks);
        text(&child.wait_with_output().unwrap())
    };

    let refused = call("teammate:dana");
    assert!(
        refused.contains("a file goes only to your owner"),
        "{refused}"
    );
    assert!(!world.home.join("got").exists(), "{refused}");
    let sent = call("owner");
    assert_eq!(read(&world.home.join("got")), "six\n", "{sent}");
}

/// Vibe Coder as it ships switches to Claude Code and Codex: all it chose
/// and they lack is language servers, which the one command that takes its
/// `code` tool away turns off, so nothing else is skipped.
#[test]
fn vibe_coder_as_shipped_lacks_only_language_servers_on_claude_code_and_codex() {
    use link_harness_contract::harness::features::Feature;

    let shipped: toml::Table = toml::from_str(include_str!(
        "../../../../../agents/readymade/vibe-coder/Safe/Agents/vibe-coder/agent.toml"
    ))
    .unwrap();
    let mut spec = shipped["behavior"].as_table().unwrap().clone();
    spec.insert("schema".into(), shipped["schema"].clone());
    let own = link_agent_spec::parse(&toml::to_string(&spec).unwrap()).unwrap();
    let known = link_agent_spec::Known {
        name: "vibe-coder".into(),
    };
    let resolved = link_agent_spec::resolve(Some(&own), &[], &known).unwrap();
    for harness in ["lnk-claude", "lnk-codex"] {
        let program = link_test_kit::programs().join(harness);
        assert!(
            program.is_file(),
            "build {} before this test",
            program.display()
        );
        let home = link_test_kit::TempDir::new("vibe-coder-contract");
        let said = link_test_kit::env::command(&program, home.path())
            .arg("contract")
            .output()
            .unwrap();
        let contract: link_harness_contract::harness::Contract =
            serde_json::from_slice(&said.stdout).unwrap();
        let lacks = contract.refused(&resolved);
        assert_eq!(lacks, [Feature::Lsp].into(), "{harness}");
    }
}

/// Link's own tools are defined by Link, so an agent's tool that creates or
/// starts an agent still gets them, sandbox and all.
#[test]
fn an_agent_made_by_an_agents_tool_gets_links_tools() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let world = World::at(TempDir::short_out_of_tmp("by"));
    if !link_test_kit::gate::out_of_tmp(&world.root) {
        return;
    }
    let by = [("LNK_SANDBOX_CALLER_ID", Path::new("a1b2c3d4e5f6"))];
    let args = [
        "create",
        "a",
        "--harness",
        "plain",
        "--model.service",
        "anthropic",
    ];
    ok(&world.lnk_with(&args, &by));
    ok(&world.lnk_with(&["-a", "a", "permission", "add", "--files.read", "~"], &by));
    let start = ["-a", "a", "start", "--foreground"];
    let more = ["--model.service", "anthropic"];
    ok(&world.lnk_with(&[&start[..], &more].concat(), &by));
    for tool in ["context-", "namespace-agent-", "namespace-tool-"] {
        assert!(defined(&world, tool).is_some(), "{tool} wasn't defined");
    }
    // What it may not do, it's told, and nothing starts without its sandbox.
    let args = [&start[..], &more, &["--no-sandbox"]].concat();
    let refused = failed(&world.lnk_with(&args, &by));
    assert!(refused.contains("Only you"), "{refused}");
}

/// A grant that would let an agent change what a tool runs is asked, and no
/// agent's tool answers; a files folder refused leaves nothing behind.
#[test]
fn an_agents_tool_grants_nothing_a_tool_runs_from() {
    let world = World::at(TempDir::short_out_of_tmp("grant"));
    let proj = world.home.join("proj");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::write(proj.join("server.sh"), "exit 0\n").unwrap();
    let tools = world.home.join(".lnk/safe/sandboxes/tools");
    std::fs::create_dir_all(&tools).unwrap();
    let tool = serde_json::json!({"schema": 1, "id": "a1b2c3d4e5f6", "name": "notes",
        "argv": ["/bin/sh", proj.join("server.sh")], "env": {}});
    std::fs::write(tools.join("notes.json"), tool.to_string()).unwrap();
    ok(&world.start("a", &["create", "a", "--harness", "plain"]));
    let before = read(&world.sandbox("a"));
    let folder = proj.display().to_string();
    let by = [("LNK_SANDBOX_CALLER_ID", Path::new("a1b2c3d4e5f6"))];
    let add = [
        "-a",
        "a",
        "permission",
        "add",
        "--files.write",
        &folder,
        "--yes",
    ];
    let refused = failed(&world.lnk_with(&add, &by));
    assert!(refused.contains("Only you"), "{refused}");
    assert_eq!(read(&world.sandbox("a")), before);
    let start = ["-a", "a", "start", "--foreground", "--run.files", &folder];
    let refused = failed(&world.lnk_with(&[&start[..], &["--yes"]].concat(), &by));
    assert!(refused.contains("Only you"), "{refused}");
    let spec = ok(&world.lnk(&["-a", "a", "show", "--json"]));
    assert!(!spec.contains(&folder), "{spec}");
}

/// A team's shared folder that meets what you run is no agent's tool's to
/// choose.
#[test]
fn an_agents_tool_shares_no_folder_you_run_programs_from() {
    let world = World::at(TempDir::short_out_of_tmp("team"));
    let bin = world.home.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    ok(&world.start("a", &["create", "a", "--harness", "plain"]));
    let file = world.root.join("team.toml");
    let text = "schema = 1\nname = \"crew\"\n\n[files]\nshared = \"~/bin\"\n\n\
                [member.a.agent]\nharness.name = \"plain\"\n";
    std::fs::write(&file, text).unwrap();
    let by = [("LNK_SANDBOX_CALLER_ID", Path::new("a1b2c3d4e5f6"))];
    let args = ["team", "create", "--spec", file.to_str().unwrap()];
    let refused = failed(&world.lnk_with(&args, &by));
    assert!(refused.contains("Only you share"), "{refused}");
}

/// With no terminal to ask in, adding a tool that needs a grant names the
/// flag that allows it, and changes nothing.
#[test]
fn a_tool_that_needs_a_grant_names_the_flag_that_allows_it() {
    let world = World::new("tool-unasked");
    super::agents_grants::running_in_its_sandbox(&world, "tidy");
    // A sandbox file that lets run start nothing.
    let file = world.sandbox("main");
    let mut sandbox: toml_edit::DocumentMut = read(&file).parse().unwrap();
    assert!(sandbox.remove("commands").is_some(), "{sandbox}");
    std::fs::write(&file, sandbox.to_string()).unwrap();
    let args = ["tool", "add", "run", "--agent", "main"];
    let refused = failed(&world.lnk(&args));
    assert!(
        refused.contains("lnk agent tool add run --agent main --yes"),
        "{refused}"
    );
    assert!(!refused.contains("Something inside Link"), "{refused}");
}

/// An add told no at "Restart main now?" has saved the tool, and the agent
/// runs without it: the same add again offers the restart it still needs.
#[test]
fn a_tool_whose_restart_was_never_answered_is_offered_it_again() {
    let world = World::new("tool-unanswered");
    if world.skips() {
        return;
    }
    super::agents_grants::running_in_its_sandbox(&world, "tidy");
    let args = ["tool", "add", "run", "--agent", "main"];
    let first = ok(&world.in_terminal(&args, "n\n"));
    assert!(first.contains("Restart main now"), "{first}");
    let again = ok(&world.in_terminal(&args, "n\n"));
    assert!(again.contains("Restart main now"), "{again}");
    let unasked = ok(&world.lnk(&args));
    assert!(
        unasked.contains("main runs as it was until it restarts"),
        "{unasked}"
    );
    // Once it has it, nothing's asked.
    ok(&world.lnk(&[&args[..], &["--yes"]].concat()));
    let had = ok(&world.in_terminal(&args, ""));
    assert!(!had.contains("Restart main now"), "{had}");
}

/// A grant given to a tool the agent already runs with, and told no at the
/// restart, is as unanswered as a new tool: the same add offers it again.
#[test]
fn a_grant_whose_restart_was_never_answered_is_offered_it_again() {
    let world = World::new("grant-unsaid");
    if world.skips() {
        return;
    }
    super::agents_grants::running_in_its_sandbox(&world, "tidy");
    let args = ["tool", "add", "file", "--agent", "main"];
    ok(&world.lnk(&[&args[..], &["--yes"]].concat()));
    // It runs with file, which its sandbox file now lets write nothing.
    let file = world.sandbox("main");
    let mut sandbox: toml_edit::DocumentMut = read(&file).parse().unwrap();
    let files = sandbox["files"].as_table_mut().unwrap();
    files.insert("write", toml_edit::value(toml_edit::Array::new()));
    std::fs::write(&file, sandbox.to_string()).unwrap();
    ok(&world.lnk(&["restart", "--agent", "main"]));
    let first = ok(&world.in_terminal(&args, "y\nn\n"));
    assert!(first.contains("Restart main now"), "{first}");
    assert!(first.contains("Sandbox access saved"), "{first}");
    let again = ok(&world.in_terminal(&args, "n\n"));
    assert!(again.contains("Restart main now"), "{again}");
    ok(&world.lnk(&[&args[..], &["--yes"]].concat()));
    let had = ok(&world.in_terminal(&args, ""));
    assert!(!had.contains("Restart main now"), "{had}");
}
