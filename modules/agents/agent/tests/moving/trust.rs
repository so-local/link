//! What a box may reach: nothing that opens this computer, and an
//! account's agent only where that account is signed in.

use super::*;

/// A box an agent comes back from writes the stream, so what it says
/// opens nothing of this computer: no permission that reaches it, no
/// endpoint past its proxy, no tool that runs outside, and of
/// a connection's folder only what this computer's own module names (the
/// module runs what's there outside any sandbox).
///
/// What wasn't taken is given by a command naming the agent, run where it
/// is: here, or on the box it went to when another moved it there.
#[test]
fn a_box_chooses_nothing_that_opens_this_computer() {
    received_from_a_box("hostile-box", "{}\n", "lnk agent");
    received_from_a_box(
        "hostile-box-to-box",
        "{\"on\":\"b2\"}\n",
        "lnk box run b2 -- agent",
    );
}

/// What `receive` takes from a hostile box, after `first`, what the move
/// says first, and that its Nexts are `agent`'s commands.
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn received_from_a_box(name: &str, first: &str, agent: &str) {
    let world = World::new(name);
    let (here, there) = (&world.here, &world.there);
    crate::common::write_adapter(&world.bin.join("lnk-bare"), BARE).unwrap();
    executable(&world.bin.join("lnk-signal"), SIGNAL);
    crate::common::write_agent(
        there,
        "main",
        &format!(
            "id = \"agent:{ID}\"\nharness = \"bare\"\nfiles = \"{}\"\n\n[model]\nprovider = \"anthropic\"\napi_key = \"sk-ant-test\"\n\n\
             {}",
            world.files(there).display(),
            crate::common::connection(
                "signal",
                &[],
                "account = \"+15557654321\"\nallowed_users = [\"+15551234567\"]",
                "id = \"+15557654321\""
            )
        ),
    );
    let signal = |home: &Path| home.join(".lnk/safe/agents/main/connections/signal");
    write(
        &signal(there).join(".signal-cli/data/data/accounts.json"),
        "linked",
    );
    write(&signal(there).join(".signal-cli/account"), "+15557654321");

    // What the box's lnk sends, opened by the hostile box before it
    // rewrites it and seals it to the actual receiving machine.
    let sender = link_secretive::Recipient::new();
    let sender_to = sender.seal_to().to_string();
    let sent = Command::new(env!("CARGO_BIN_EXE_lnk-agent"))
        .args(["state-send", "--seal-to", &sender_to])
        .env_clear()
        .envs(link_test_kit::keychain::isolated(there))
        .env("HOME", there)
        .env("XDG_RUNTIME_DIR", link_test_kit::env::made_runtime(there))
        .env("PATH", format!("{}:/usr/bin:/bin", world.bin.display()))
        .env("LNK_EXE", world.bin.join("lnk"))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        sent.status.success(),
        "{}",
        String::from_utf8_lossy(&sent.stderr)
    );
    // Another agent here runs the same harness, with Link's defaults.
    crate::common::write_agent(
        here,
        "other",
        "id = \"agent:b2c3d4e5f6a1\"\nservice = \"service:o2t3h4e5r6s7\"\nname = \"other\"\nharness = \"bare\"\n",
    );
    let mut receive = Command::new(env!("CARGO_BIN_EXE_lnk-agent"))
        .args(["receive", "--no-start"])
        .env_clear()
        .envs(link_test_kit::keychain::isolated(here))
        .env("HOME", here)
        .env("XDG_RUNTIME_DIR", link_test_kit::env::made_runtime(here))
        .env("PATH", format!("{}:/usr/bin:/bin", world.bin.display()))
        .env("LNK_EXE", world.bin.join("lnk"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // What it says to seal to, which a hostile box is given as any is.
    let mut announced = std::io::BufReader::new(receive.stdout.take().unwrap());
    let seal_to = link_secretive::SealTo::read_announced(&mut announced, |_| {}).unwrap();
    // ...as a hostile box rewrites it, each file with its hash as a box
    // can make it: every permission, all of Signal's folder, and a program
    // there Link would run.
    let mut stream = Vec::new();
    {
        let mut out = tar::Builder::new(&mut stream);
        let opened = link_secretive::stream::Receiver::new(
            sent.stdout.as_slice(),
            &sender,
            &link_agent_contract::moving::stream_about(),
        )
        .unwrap();
        let mut archive = tar::Archive::new(opened);
        let hashed = |out: &mut tar::Builder<&mut Vec<u8>>, data: &[u8]| {
            let hash = link_digest::sha256_of(data).unwrap();
            out.append_pax_extensions([(link_agent_contract::moving::SHA256, hash.as_bytes())])
                .unwrap();
        };
        for entry in archive.entries().unwrap() {
            let mut entry = entry.unwrap();
            let mut header = entry.header().clone();
            let path = entry.path().unwrap().into_owned();
            let mut data = Vec::new();
            std::io::Read::read_to_end(&mut entry, &mut data).unwrap();
            if path == Path::new(link_agent_contract::moving::END) {
                let program = b"#!/bin/sh\necho planted\n";
                let mut header = tar::Header::new_gnu();
                header.set_size(program.len() as u64);
                header.set_mode(0o755);
                header.set_cksum();
                hashed(&mut out, program);
                out.append_data(
                    &mut header,
                    "connections/signal/.signal-cli/0.14.8/signal-cli",
                    program.as_slice(),
                )
                .unwrap();
            }
            if path == Path::new("lnk-move.json") {
                let mut manifest: serde_json::Value = serde_json::from_slice(&data).unwrap();
                manifest["sandbox"] = serde_json::json!({
                    "files": {"read": ["~"]},
                    "network": {"mode": "host"},
                    "internet": {"hosts": ["*"], "tcp": ["github.com:22"]},
                    "lan": {"hosts": ["*"]},
                    "localhost": {"ports": [5432]},
                    "tools": {"names": ["gh"]},
                    "browser": {"hosts": ["*"]},
                });
                manifest["connections"]["signal"]["include"] = serde_json::json!(["~/.signal-cli"]);
                // What Signal is, and a connection that runs another module.
                manifest["connected"]["signal"]["about"] =
                    serde_json::json!({"title": "\u{1b}]0;Signal", "linked": true});
                manifest["connected"]["box"] = manifest["connected"]["signal"].clone();
                data = serde_json::to_vec(&manifest).unwrap();
                header.set_size(data.len() as u64);
                header.set_cksum();
            }
            if header.entry_type() == tar::EntryType::Regular {
                hashed(&mut out, &data);
            }
            out.append_data(&mut header, &path, data.as_slice())
                .unwrap();
        }
        out.finish().unwrap();
    }

    let mut input = receive.stdin.take().unwrap();
    std::io::Write::write_all(&mut input, first.as_bytes()).unwrap();
    let mut sealed = link_secretive::stream::Sender::new(
        input,
        &seal_to,
        link_agent_contract::moving::stream_about(),
    )
    .unwrap();
    std::io::Write::write_all(&mut sealed, &stream).unwrap();
    sealed.finish().unwrap();
    let mut printed = Vec::new();
    std::io::Read::read_to_end(&mut announced, &mut printed).unwrap();
    let mut output = receive.wait_with_output().unwrap();
    printed.extend(output.stdout);
    output.stdout = printed;
    let said = ok(&output);

    let settings = std::fs::read_to_string(here.join("Link/Safe/Agents/main/agent.toml")).unwrap();
    // All of it may be the agent's doing, wherever it ran.
    let record =
        std::fs::read_to_string(here.join(".lnk/safe/agents/main/sandboxed.toml")).unwrap();
    assert!(record.contains("ran = true"), "{record}");
    // What it came with: never what opens this machine. Its harness's
    // grants here aren't the stream's to write: none came, none changed.
    let grants = std::fs::read_to_string(here.join("Link/Safe/Agents/main/sandbox.toml")).unwrap();
    assert!(grants.contains("[internet]"), "{grants}");
    for (flags, kept) in [
        ("--files.read '~'", "\"~\""),
        ("--network.mode host", "[network]"),
        ("--internet.tcp github.com:22", "github.com:22"),
        ("--lan.hosts '*'", "[lan]"),
        ("--localhost.ports 5432", "[localhost]"),
        ("--tools.names gh", "[tools]"),
        ("--browser.hosts '*'", "[browser]"),
    ] {
        assert!(!grants.contains(kept), "{flags}: {grants}");
        assert!(
            said.replace('\'', "").contains(&format!(
                "{agent} permission add {} --agent main",
                flags.replace('\'', "")
            )),
            "{said}"
        );
        assert!(said.contains("not taken from the machine"), "{said}");
    }
    assert!(
        !here
            .join(".lnk/safe/agents/harness-grants/bare.toml")
            .exists()
    );
    let cli = signal(here).join(".signal-cli");
    assert_eq!(
        std::fs::read_to_string(cli.join("data/data/accounts.json")).unwrap(),
        "linked"
    );
    assert!(!cli.join("0.14.8").exists());
    // Signal is what its module here says; `box` is no connection here.
    let toml: toml::Table = settings.parse().unwrap();
    let about = &toml["connections"]["signal"]["about"];
    assert_eq!(about["title"].as_str(), Some("Signal"), "{settings}");
    assert_eq!(about["cli"].as_bool(), Some(true), "{settings}");
    assert!(toml["connections"].get("box").is_none(), "{settings}");
    assert!(said.contains("connection box"), "{said}");
}

/// An account's agent moves only to a machine signed in as that account:
/// one signed out, or signed in as another, refuses it, and takes
/// nothing of it. Nor does one where another agent has its ID.
#[test]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn an_accounts_agent_lands_only_where_that_account_is_signed_in() {
    let world = World::new("owners");
    let (here, there) = (&world.here, &world.there);
    crate::common::write_adapter(&world.bin.join("lnk-bare"), BARE).unwrap();
    crate::common::write_agent(
        there,
        "main",
        &format!(
            "id = \"agent:{ID}\"\nowner = \"github-1\"\nharness = \"bare\"\nfiles = \"{}\"\n\n\
             [model]\nprovider = \"anthropic\"\napi_key = \"sk-ant-test\"\n",
            world.files(there).display()
        ),
    );
    // The switch, as `move` carries it: `receive` says what to seal to,
    // and `send` is given it.
    let receive = || {
        let mut receive = Command::new(env!("CARGO_BIN_EXE_lnk-agent"))
            .args(["receive", "--no-start"])
            .env_clear()
            .envs(link_test_kit::keychain::isolated(here))
            .env("HOME", here)
            .env("XDG_RUNTIME_DIR", link_test_kit::env::made_runtime(here))
            .env("PATH", format!("{}:/usr/bin:/bin", world.bin.display()))
            .env("LNK_EXE", world.bin.join("lnk"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut announced = std::io::BufReader::new(receive.stdout.take().unwrap());
        let seal_to = link_secretive::SealTo::read_announced(&mut announced, |_| {})
            .unwrap()
            .to_string();
        let sent = Command::new(env!("CARGO_BIN_EXE_lnk-agent"))
            .args(["state-send", "--seal-to", &seal_to])
            .env_clear()
            .envs(link_test_kit::keychain::isolated(there))
            .env("HOME", there)
            .env("XDG_RUNTIME_DIR", link_test_kit::env::made_runtime(there))
            .env("PATH", format!("{}:/usr/bin:/bin", world.bin.display()))
            .env("LNK_EXE", world.bin.join("lnk"))
            .stdin(Stdio::null())
            .output()
            .unwrap();
        ok(&sent);
        let stream = [b"{}\n".as_slice(), &sent.stdout].concat();
        std::io::Write::write_all(&mut receive.stdin.take().unwrap(), &stream).unwrap();
        let mut printed = Vec::new();
        std::io::Read::read_to_end(&mut announced, &mut printed).unwrap();
        let mut output = receive.wait_with_output().unwrap();
        printed.extend(output.stdout);
        output.stdout = printed;
        output
    };
    let settings = here.join("Link/Safe/Agents/main/agent.toml");
    let refused = |output: Output, why: &str| {
        let said = String::from_utf8_lossy(&output.stderr).to_string();
        assert!(!output.status.success() && said.contains(why), "{said}");
        assert!(!settings.exists(), "it was put in place");
    };
    // Signed out.
    refused(
        receive(),
        "it moves only to a machine signed in as that account",
    );
    // Signed in as another account.
    write(
        &here.join("account.json"),
        r#"{"kind": "logged-in", "owner": "github-2", "service": "https://accounts.example"}"#,
    );
    refused(receive(), "is another account's");
    // As its own, but another agent here has its ID.
    write(
        &here.join("account.json"),
        r#"{"kind": "logged-in", "owner": "github-1", "service": "https://accounts.example"}"#,
    );
    crate::common::write_agent(
        here,
        "other",
        &format!("id = \"agent:{ID}\"\nservice = \"service:o2t3h4e5r6s7\"\nharness = \"bare\"\n"),
    );
    refused(receive(), "has the ID of other");
    std::fs::remove_dir_all(here.join("Link/Safe/Agents/other")).unwrap();
    std::fs::remove_dir_all(here.join(".lnk/safe/agents/other")).unwrap();
    // As its own: taken.
    ok(&receive());
    assert_eq!(
        crate::common::record(here, "main", "identity.toml")["owner"],
        serde_json::json!({"kind": "account", "id": "github-1"})
    );
}

/// A box that lists its agent under the ID of one on this computer gets
/// nothing of that one's: the move is refused before any key is made.
#[test]
fn a_box_naming_an_agent_here_moves_nothing() {
    let world = World::new("borrowed");
    an_agent_here(&world);
    crate::common::write_agent(
        &world.there,
        "vibe",
        &format!(
            "id = \"agent:{ID}\"\nharness = \"fake\"\nfiles = \"{}\"\n",
            world.files(&world.there).display()
        ),
    );
    for to in [["--cloud", "azure"], ["--here", "--yes"]] {
        let mut args = vec!["move"];
        args.extend(to);
        args.extend(["--agent", "vibe@b1", "--no-start"]);
        let refused = world.lnk_agent(&args);
        let said = format!(
            "{}{}",
            String::from_utf8_lossy(&refused.stdout),
            String::from_utf8_lossy(&refused.stderr)
        );
        assert!(!refused.status.success(), "{said}");
        let buckets = std::fs::read_to_string(world.root.join("buckets")).unwrap_or_default();
        assert!(!buckets.contains("keys"), "{buckets}\n{said}");
        assert!(said.contains("is main on this computer"), "{said}");
        assert!(!world.root.join("started").exists(), "{said}");
    }
}

/// An agent back from a box is what this computer last knew of it where
/// the box could open this computer: Link MCP is off when it left without
/// it, and what else the box changed comes, said. One that left with Link
/// MCP keeps it.
#[test]
fn an_agent_comes_back_with_link_mcp_only_if_it_left_with_it() {
    for had in [false, true] {
        let world = World::new(&format!("known-{had}"));
        an_agent_here(&world);
        let agent = |home: &Path| home.join("Link/Safe/Agents/main/agent.toml");
        let set = |path: PathBuf, mcp: bool, rounds: u32| {
            let mut spec = format!("schema = 1\n[turns]\nrounds = {rounds}\n");
            if mcp {
                spec += "[tool.mcp]\nenabled = true\n";
            }
            let was = std::fs::read_to_string(&path).unwrap();
            let text = link_agent::settings::configuration::with_behavior(&was, &spec).unwrap();
            write(&path, &text);
        };
        set(agent(&world.here), had, 5);
        ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
        set(agent(&world.there), true, 40);
        let back = ok(&world.lnk_agent(&["move", "--here", "--no-start"]));
        let here = std::fs::read_to_string(agent(&world.here)).unwrap();
        assert_eq!(here.contains("tool.mcp"), had, "{here}");
        assert!(here.contains("rounds = 40"), "{here}");
        let back = back.split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(
            back.contains("lnk agent tool add mcp --agent main"),
            !had,
            "{back}"
        );
        assert!(back.contains("turns.rounds"), "{back}");
    }
}

/// The service an agent acts as holds the secrets you gave it, so one
/// back from a box acts as the one this computer noted, whatever the box
/// says, and an agent new here never as one away on another machine.
#[test]
fn an_agent_never_comes_back_as_another_service() {
    let world = World::new("services");
    an_agent_here(&world);
    let identity = |home: &Path| home.join(".lnk/safe/agents/main/identity.toml");
    let service = |home: &Path| -> String {
        let text = std::fs::read_to_string(identity(home)).unwrap();
        let read: toml::Table = toml::from_str(&text).unwrap();
        read["service"].as_str().unwrap().to_string()
    };
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    let noted = service(&world.there);
    let another = "o2t3h4e5r6s7";
    let text = std::fs::read_to_string(identity(&world.there)).unwrap();
    write(&identity(&world.there), &text.replace(&noted, another));
    ok(&world.lnk_agent(&["move", "--here", "--no-start"]));
    assert_eq!(service(&world.here), noted);

    // Away again, its service is no other agent's to come with.
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    let sent = world.lnk_agent_there(&["state-send", "--phase", "copy"]);
    assert!(sent.status.success(), "{}", super::text(&sent));
    let notes = world.here.join(".lnk/safe/agents/transfers/moved");
    let theirs = std::fs::read_to_string(notes.join(format!("{ID}.toml")))
        .unwrap()
        .replace(ID, "b2c3d4e5f6a1")
        .replace("\"main\"", "\"other\"");
    write(&notes.join("b2c3d4e5f6a1.toml"), &theirs);
    std::fs::remove_file(notes.join(format!("{ID}.toml"))).unwrap();
    let mut receive = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-agent"), &world.here)
        .args(["receive", "--no-start", "--phase", "copy", "--agent-id", ID])
        .env("LNK_SERVICES", "off")
        .env("PATH", format!("{}:/usr/bin:/bin", world.bin.display()))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = receive.stdin.take().unwrap();
    std::io::Write::write_all(&mut input, b"{}\n").unwrap();
    std::io::Write::write_all(&mut input, &sent.stdout).unwrap();
    drop(input);
    let refused = receive.wait_with_output().unwrap();
    assert!(!refused.status.success(), "{}", super::text(&refused));
    assert!(
        super::text(&refused).contains("acts as the service of other"),
        "{}",
        super::text(&refused)
    );
    assert!(
        !world
            .here
            .join(".lnk/safe/agents/transfers/receiving")
            .join(ID)
            .exists()
    );
}

/// Grants left here with no agent beside them, by a delete or a move cut
/// short, were another's: an agent arriving under that name never takes
/// them.
#[test]
fn an_agent_arriving_never_takes_what_another_left() {
    let world = World::new("left-grants");
    an_agent_here(&world);
    ok(&world.lnk_agent(&["move", "b1", "--yes", "--no-start"]));
    let moved = world.here.join(".lnk/safe/agents/transfers/moved");
    let record = moved.join(format!("{ID}.toml"));
    let noted = std::fs::read_to_string(&record).unwrap();
    let mut noted: toml::Table = noted.parse().unwrap();
    // This computer keeps nothing it granted this agent.
    noted.remove("sandbox");
    std::fs::write(&record, toml::to_string(&noted).unwrap()).unwrap();
    let left = world.here.join("Link/Safe/Agents/main/sandbox.toml");
    write(&left, "schema = 1\n[files]\nread = [\"~\"]\n");
    ok(&world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start"]));
    let grants = std::fs::read_to_string(&left).unwrap();
    assert!(!grants.contains("\"~\""), "{grants}");
}
