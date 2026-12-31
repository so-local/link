use super::*;
use std::time::Duration;

/// A config for profile `profile`, in Link's sandbox `sandbox`.
fn config(sandbox: Vec<String>, profile: PathBuf) -> Config {
    Config {
        wall: Wall::Link,
        sandbox,
        upstream: None,
        chromium: None,
        agent_write: Vec::new(),
        profile,
        internet_hosts: Vec::new(),
        private_hosts: Vec::new(),
        floor: Standing::Owner,
        idle: None,
        asked_idle: None,
    }
}

#[test]
fn a_browser_startup_failure_keeps_its_diagnostic_and_names_the_next_commands() {
    let home = link_test_kit::TempDir::new("browser-startup-guidance");
    let executable = home.join("failed-browser");
    link_test_kit::write_program(&executable, "#!/bin/sh\nprintf '%s\\n' 'Library not loaded: Chrome Framework; Operation not permitted' >&2\nexit 1\n").unwrap();
    let mut browser = Browser::new(Config {
        chromium: Some(executable.clone()),
        ..config(vec![executable.display().to_string()], home.join("Browser"))
    })
    .unwrap();
    let reply = crate::mcp::answer(&mut browser, &serde_json::json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"open","arguments":{"url":"https://example.org"},"_meta":{"link.local/thread":"t"}}}).to_string()).unwrap();
    assert_eq!(reply["result"]["isError"], true);
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("Library not loaded: Chrome Framework; Operation not permitted"),
        "{text}"
    );
    assert!(
        text.contains("lnk agent restart") && text.contains("lnk agent log show"),
        "{text}"
    );
    assert!(text.contains("No page was opened"), "{text}");
}

#[test]
fn a_private_host_is_a_port_here_or_a_host_of_your_network() {
    assert_eq!(
        Private::parse("localhost:8080").unwrap(),
        Private::Port(8080)
    );
    assert_eq!(
        Private::parse("127.0.0.1:3000").unwrap(),
        Private::Port(3000)
    );
    assert_eq!(Private::parse("[::1]:3000").unwrap(), Private::Port(3000));
    assert_eq!(
        Private::parse("nas.local").unwrap(),
        Private::Lan("nas.local".into())
    );
    assert_eq!(
        Private::parse("192.168.1.20").unwrap(),
        Private::Lan("192.168.1.20".into())
    );
    assert!(Private::parse("localhost").is_err());
    assert!(Private::parse("localhost:0").is_err());
    assert!(Private::parse("127.0.0.1").is_err());
}

fn browser(private: &[&str]) -> Browser {
    Browser::new(Config {
        private_hosts: private.iter().map(|h| h.to_string()).collect(),
        ..config(
            vec!["lnk".into(), "sandbox".into(), "run".into()],
            PathBuf::from("/nowhere/Browser"),
        )
    })
    .unwrap()
}

/// A browser beside Chromium's own sandbox (macOS's), naming `private`.
fn beside(private: &[&str]) -> Browser {
    Browser::new(Config {
        wall: Wall::Chromium,
        private_hosts: private.iter().map(|h| h.to_string()).collect(),
        ..config(Vec::new(), PathBuf::from("/nowhere/Browser"))
    })
    .unwrap()
}

/// Whether `browser` may open `url`.
fn opens(browser: &Browser, url: &str) -> bool {
    guard::allowed(url, &browser.private).is_ok()
}

#[test]
fn only_the_webs_pages_open_and_private_ones_only_named() {
    // This network translates IPv4 under a prefix of its own.
    link_sandbox_contract::nat64::remember(&["2a00:64::c000:aa".parse().unwrap()]);
    let none = browser(&[]);
    assert!(opens(&none, "https://example.com/a"));
    for refused in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "chrome://settings",
        "http://127.0.0.1:8080/",
        "http://localhost/",
        "http://169.254.169.254/latest",
        "http://192.168.1.20/",
        "http://[::1]:80/",
        "http://[2a00:64::a9fe:a9fe]/latest",
        "http://localhost./",
        "http://app.localhost/",
        "http://APP.LOCALHOST.:8080/",
        "not a url",
    ] {
        assert!(!opens(&none, refused), "{refused}");
    }
    let named = browser(&["localhost:8080", "192.168.1.20"]);
    assert!(opens(&named, "http://127.0.0.1:8080/"));
    assert!(opens(&named, "http://localhost:8080/x"));
    assert!(opens(&named, "http://app.localhost:8080/x"));
    assert!(!opens(&named, "http://127.0.0.1:8081/"));
    assert!(!opens(&named, "http://app.localhost:8081/"));
    assert!(opens(&named, "http://192.168.1.20/"));
    assert!(!opens(&named, "http://192.168.1.21/"));
}

/// A range named opens the addresses in it alone, never any private
/// address or name.
#[test]
fn a_private_range_opens_only_its_own_addresses() {
    let range = browser(&["192.168.1.0/24", "fd00::/8"]);
    assert!(opens(&range, "http://192.168.1.77/"));
    assert!(opens(&range, "http://[fd12::1]/"));
    for refused in [
        "http://192.168.2.1/",
        "http://10.0.0.1/",
        "http://127.0.0.1:8080/",
        "http://localhost/",
        "http://169.254.169.254/latest",
        "http://[fe80::1]/",
    ] {
        assert!(!opens(&range, refused), "{refused}");
    }
}

#[test]
fn your_own_browsers_profile_is_refused() {
    let home = std::env::var("HOME").unwrap();
    for own in [
        ".config/google-chrome",
        ".config/chromium/Default",
        ".config/microsoft-edge-beta",
        ".var/app/com.google.Chrome/config",
        "Library/Application Support/Google/Chrome Canary",
    ] {
        let config = config(vec!["lnk".into()], PathBuf::from(&home).join(own));
        assert!(Browser::new(config).is_err(), "{own}");
    }
    let config = config(Vec::new(), PathBuf::from("/nowhere/Browser"));
    assert!(Browser::new(config).is_err(), "no sandbox");
}

#[test]
fn a_page_is_read_a_part_at_a_time() {
    let text = "a\n".repeat(100);
    let (first, next) = part(&text, 0, 51);
    assert_eq!(first.len(), 50);
    assert_eq!(next, Some(50));
    let (rest, next) = part(&text, 50, 1000);
    assert_eq!(rest.len(), 150);
    assert_eq!(next, None);
}

#[test]
fn a_distribution_launcher_selects_its_engine() {
    let Some((launcher, engine)) = constants::PACKAGED_CHROMIUMS
        .iter()
        .find(|(launcher, engine)| Path::new(launcher).is_file() && Path::new(engine).is_file())
    else {
        link_test_kit::gate::lacks(
            "a packaged Chromium launcher",
            "this host has no installed distribution launcher and engine pair",
            None,
        );
        return;
    };
    assert_eq!(
        chromium_program(PathBuf::from(launcher)),
        PathBuf::from(engine)
    );
}

#[test]
fn another_browser_program_keeps_its_path() {
    let custom = PathBuf::from("my-browser-program");
    assert_eq!(chromium_program(custom.clone()), custom);
}

/// A program given (an agent's `[tool.browser] program`) is the one
/// started, whatever this machine has on PATH; none given, the one found
/// here, as before.
#[test]
fn a_given_program_is_started_and_none_keeps_the_search() {
    let custom = PathBuf::from("/opt/custom/chrome");
    let given = chosen(Some(custom.clone()), &[]).unwrap();
    assert_eq!(given, (custom, Vec::new()));
    match find_chromium() {
        Ok(found) => assert_eq!(chosen(None, &[]).unwrap().0, found),
        Err(_) => {
            let refused = format!("{:#}", chosen(None, &[]).unwrap_err());
            assert!(refused.contains("[tool.browser] program"), "{refused}");
        }
    }
}

/// A program given is refused in a folder the agent writes, by the
/// folder's grant or a link in it.
#[test]
fn a_given_program_the_agent_could_change_is_refused() {
    let dir = link_test_kit::TempDir::new("browser-given-written");
    let program = dir.join("chrome");
    link_test_kit::write_program(&program, "#!/bin/sh\n").unwrap();
    let refused = chosen(Some(program), &[dir.to_path_buf()]).unwrap_err();
    assert!(
        format!("{refused:#}").contains("a folder the agent writes"),
        "{refused:#}"
    );
}

/// In Link's sandbox the browser never starts its own, whoever runs it:
/// Link's refuses the user namespace it needs, and Link's is the wall.
/// Beside Chromium's own sandbox, that sandbox is the wall, so it's never
/// turned off.
#[test]
fn chromiums_own_sandbox_is_off_only_inside_links() {
    let chromium = Path::new("/usr/lib/chromium/chromium");
    let inside = browser(&[]).argv(chromium);
    assert!(inside.iter().any(|a| a == "--no-sandbox"), "{inside:?}");
    let own = beside(&[]).chromium(chromium);
    assert!(!own.iter().any(|a| a == "--no-sandbox"), "{own:?}");
}

/// Each wall is given what it needs and nothing else: Link's a sandbox
/// to run in, and Chromium's own none, since Chromium can't start in
/// Link's.
#[test]
fn each_wall_takes_its_own_sandbox() {
    let profile = PathBuf::from("/nowhere/Browser");
    let none = Browser::new(config(Vec::new(), profile.clone()));
    assert!(none.is_err_and(|e| e.to_string().contains("none given")));
    let given = Browser::new(Config {
        wall: Wall::Chromium,
        ..config(vec!["lnk".into()], profile)
    });
    assert!(given.is_err_and(|e| e.to_string().contains("no sandbox after --")));
}

/// Whatever the wall, no page's traffic goes around its proxy: WebRTC
/// sends no UDP, and nothing speaks QUIC.
#[test]
fn no_page_goes_around_the_proxy() {
    let chromium = Path::new("/opt/chromium/chrome");
    for args in [browser(&[]).argv(chromium), beside(&[]).chromium(chromium)] {
        for flag in [
            "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
            "--disable-quic",
        ] {
            assert!(args.iter().any(|a| a == flag), "{flag}: {args:?}");
        }
    }
}

/// Beside Chromium's own sandbox no wall holds this machine's ports, so
/// only the ports `--private-host` names skip the proxy, by each name of
/// the loopback; every other loopback or link-local address, and a host
/// of your network, goes to the proxy, which holds them to the agent's.
#[test]
fn beside_chromiums_sandbox_only_named_ports_skip_the_proxy() {
    assert_eq!(beside(&[]).bypass(), "<-loopback>");
    let named = beside(&["localhost:3000", "nas.local"]).bypass();
    assert_eq!(
        named, "<-loopback>;localhost:3000;127.0.0.1:3000;[::1]:3000",
        "{named}"
    );
}

/// The proxy's address names its password beside Chromium's own
/// sandbox, which Chromium takes no part of in `--proxy-server`: the
/// shell gives it the address alone (`${HTTPS_PROXY#*@}`, the address
/// past its `@`, or all of an address with none).
#[test]
fn chromium_is_given_its_proxys_address_without_its_password() {
    let args = beside(&[]).chromium(Path::new("/opt/chromium/chrome"));
    let script = &args[2];
    assert!(
        script.contains(r#"--proxy-server="${HTTPS_PROXY#*@}""#),
        "{script}"
    );
}

/// The browser's proxy beside Chromium's own sandbox carries what its
/// sandbox would: the agent's internet hosts, and the hosts of your
/// network and ports of this machine named; none, no internet.
#[test]
fn the_proxy_beside_chromium_carries_the_agents_hosts() {
    use link_sandbox_client::spec::Port;
    let browser = Browser::new(Config {
        wall: Wall::Chromium,
        internet_hosts: vec!["example.com".into()],
        private_hosts: vec!["localhost:3000".into(), "nas.local".into()],
        ..config(Vec::new(), PathBuf::from("/nowhere/Browser"))
    })
    .unwrap();
    let spec = browser.spec();
    assert_eq!(spec.internet.unwrap().hosts.unwrap(), ["example.com"]);
    assert_eq!(spec.lan.unwrap().hosts.unwrap(), ["nas.local"]);
    assert_eq!(spec.localhost.unwrap().ports.unwrap(), [Port::Number(3000)]);
    let closed = beside(&[]).spec();
    assert!(closed.internet.is_none() && closed.lan.is_none() && closed.localhost.is_none());
}

/// In Link's sandbox the browser leaves through the agent's route when
/// it has one, as `run`'s calls do. Beside Chromium's own sandbox no wall
/// keeps it to one, so a route is refused before the browser starts.
#[test]
fn a_route_is_followed_in_links_sandbox_and_refused_beside_chromiums() {
    let route = "socks5://127.0.0.1:1080";
    let routed = Browser::new(Config {
        upstream: Some(route.into()),
        ..config(vec!["lnk".into()], PathBuf::from("/nowhere/Browser"))
    })
    .unwrap()
    .argv(Path::new("/opt/chromium/chrome"));
    assert!(
        routed.windows(2).any(|pair| pair == ["--upstream", route]),
        "{routed:?}"
    );
    let home = link_test_kit::TempDir::new("browser-route");
    let executable = home.join("never-run");
    link_test_kit::write_program(&executable, "#!/bin/sh\nexit 1\n").unwrap();
    let mut browser = Browser::new(Config {
        wall: Wall::Chromium,
        upstream: Some(route.into()),
        chromium: Some(executable),
        ..config(Vec::new(), home.join("Browser"))
    })
    .unwrap();
    let who = Who {
        conversation: "t".into(),
        owner: false,
    };
    let said = format!("{:#}", browser.go(&who, "https://example.org").unwrap_err());
    assert!(
        said.contains(route) && said.contains("can't be kept to a route"),
        "{said}"
    );
}

/// The browser keeps no extension and no system keychain, and calls no
/// Google service by itself: its saved sign-ins stay in its profile,
/// which its sandbox writes.
#[test]
fn the_browser_runs_without_extensions_or_the_systems_keychain() {
    let args = browser(&[]).argv(Path::new("/opt/chromium/chrome"));
    for flag in [
        "--disable-extensions",
        "--use-mock-keychain",
        "--password-store=basic",
        "--disable-component-update",
        "--disable-sync",
    ] {
        assert!(args.iter().any(|a| a == flag), "{flag}: {args:?}");
    }
}

/// A page's request to a link-local address, where a cloud's metadata
/// service answers, goes to the sandbox's proxy, which refuses it and
/// pauses the browser's network: Chromium would skip the proxy for it by
/// itself. In Link's sandbox loopback still skips the proxy, to meet the
/// sandbox's wall.
#[test]
fn only_loopback_skips_the_browsers_proxy() {
    let args = browser(&[]).argv(Path::new("/opt/chromium/chrome"));
    let bypass = args
        .iter()
        .find_map(|a| a.strip_prefix("--proxy-bypass-list="))
        .unwrap_or_else(|| panic!("no --proxy-bypass-list: {args:?}"));
    let rules: Vec<&str> = bypass.split(';').collect();
    assert_eq!(rules[0], "<-loopback>", "{bypass}");
    assert!(rules.contains(&"127.0.0.1/8") && rules.contains(&"localhost"));
    assert!(
        !rules
            .iter()
            .any(|r| r.starts_with("169.254") || r.contains("fe80"))
    );
}

/// The browser's crash reporter writes in its profile, the one folder
/// its sandbox lets it write, never the folder under the home Google
/// Chrome picks by itself.
#[test]
fn the_crash_reporter_writes_in_the_profile() {
    let args = browser(&[]).argv(Path::new("/opt/chromium/chrome"));
    let at = args
        .iter()
        .rposition(|a| a == "/opt/chromium/chrome")
        .unwrap();
    let script = args[..at].last().unwrap();
    assert!(script.contains("export BREAKPAD_DUMP_LOCATION"), "{script}");
    assert_eq!(args[at + 1], "/nowhere/Browser/Crash Reports");
    assert_eq!(args[at + 2], "--headless");
}

/// The browser reaches the internet hosts the agent does, and none when
/// it reaches none: never every host.
#[test]
fn the_browser_reaches_the_agents_internet_hosts_alone() {
    let hosts = |given: &[&str]| {
        let browser = Browser::new(Config {
            internet_hosts: given.iter().map(|h| h.to_string()).collect(),
            ..config(vec!["lnk".into()], PathBuf::from("/nowhere/Browser"))
        })
        .unwrap();
        let args = browser.argv(Path::new("/opt/chromium/chrome"));
        args.windows(2)
            .filter(|pair| pair[0] == "--internet.hosts")
            .map(|pair| pair[1].clone())
            .collect::<Vec<_>>()
    };
    assert!(hosts(&[]).is_empty());
    assert_eq!(
        hosts(&["example.com", "*.wikipedia.org"]),
        ["example.com", "*.wikipedia.org"]
    );
    assert_eq!(hosts(&["*"]), ["*"]);
}

/// The browser's program is granted its own folder alone, never the
/// folder a link to it sits in.
#[test]
fn only_the_engines_folder_is_granted() {
    let args = browser(&[]).argv(Path::new("/opt/chromium/chrome"));
    let granted: Vec<_> = args
        .windows(2)
        .filter(|pair| pair[0] == "--files.read" || pair[0] == "--commands.allow")
        .map(|pair| pair[1].as_str())
        .collect();
    assert_eq!(
        granted,
        [
            "/opt/chromium",
            "/bin/sh",
            "/opt/chromium/chrome",
            "/opt/chromium/"
        ]
    );
}

/// A Chromium below the oldest major version supported is refused by
/// name.
#[test]
fn an_old_chromium_is_refused() {
    let least = settings::get().minimum_major;
    let program = Path::new("/opt/chromium/chrome");
    assert!(supported(&format!("HeadlessChrome/{least}.0.1.2"), program).is_ok());
    assert!(supported(&format!("Chrome/{}.0", least + 10), program).is_ok());
    let old = supported(&format!("HeadlessChrome/{}.0.1.2", least - 1), program).unwrap_err();
    assert!(
        format!("{old:#}").contains(&format!("Chromium {least} or newer")),
        "{old:#}"
    );
    assert!(supported("", program).is_err());
}

/// Each call's page is its conversation's and standing's: a member's
/// turn in an owner's chat, or a call claiming more than the floor,
/// never stands as the owner.
#[test]
fn a_call_is_its_conversations_at_its_standing() {
    let who = |meta: Value, floor| Who::of(Some(&meta), floor).unwrap();
    let owner = who(
        serde_json::json!({"link.local/thread": "telegram:42", "link.local/standing": "owner"}),
        Standing::Owner,
    );
    assert_eq!(
        (owner.conversation.as_str(), owner.owner),
        ("telegram:42", true)
    );
    let member = who(
        serde_json::json!({"link.local/thread": "telegram:42", "link.local/standing": "member"}),
        Standing::Owner,
    );
    assert!(!member.owner);
    assert_ne!(owner, member);
    // A claim never goes above the floor, and nonsense is a stranger's.
    assert!(
        !who(
            serde_json::json!({"link.local/thread": "t", "link.local/standing": "owner"}),
            Standing::Member
        )
        .owner
    );
    assert!(
        !who(
            serde_json::json!({"link.local/thread": "t", "link.local/standing": "king"}),
            Standing::Owner
        )
        .owner
    );
    // No claim: the floor.
    let thread = serde_json::json!({"link.local/thread": "t"});
    assert!(who(thread.clone(), Standing::Owner).owner);
    assert!(!who(thread, Standing::Member).owner);
}

/// A call that names no conversation is refused, owner floor or not,
/// before the browser starts: under a harness that names none, every
/// conversation would share one page and its sign-ins.
#[test]
fn a_call_naming_no_conversation_is_refused() {
    for meta in [
        None,
        Some(serde_json::json!({"link.local/standing": "owner"})),
        Some(serde_json::json!({"link.local/thread": ""})),
    ] {
        let err = Who::of(meta.as_ref(), Standing::Owner).unwrap_err();
        assert!(
            format!("{err:#}").contains("names no conversation"),
            "{err:#}"
        );
    }
    let home = link_test_kit::TempDir::new("browser-no-conversation");
    let executable = home.join("never-run");
    link_test_kit::write_program(&executable, "#!/bin/sh\nexit 1\n").unwrap();
    let mut browser = Browser::new(Config {
        chromium: Some(executable.clone()),
        ..config(vec![executable.display().to_string()], home.join("Browser"))
    })
    .unwrap();
    let call = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "open", "arguments": {"url": "https://example.org"}}});
    let reply = crate::mcp::answer(&mut browser, &call.to_string()).unwrap();
    assert_eq!(reply["result"]["isError"], true, "{reply}");
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("names no conversation"), "{text}");
    let next = link_connection_contract::access::NO_TURN_NEXT;
    assert!(text.contains(next), "{text}");
    assert!(!home.join("Browser").exists(), "the browser started");
}

/// Past `pages_max`, the page used least recently is closed, and any
/// unused for its time; the calling conversation's never is.
#[test]
fn idle_and_least_recently_used_pages_are_closed() {
    use crate::resting::{Used, evicted};
    let most = settings::get().pages_max;
    let idle = Duration::from_secs(90);
    let now = Instant::now() + idle * 2;
    let who = |n: usize| Who {
        conversation: format!("c{n}"),
        owner: false,
    };
    let used = |n: usize, ago: Duration| Used {
        who: who(n),
        at: now - ago,
        idle,
    };
    let second = Duration::from_secs(1);
    // A full set, each used a second after the last, the caller's new.
    let full: Vec<Used> = (0..most)
        .map(|n| used(n, second * (most - n) as u32))
        .collect();
    assert_eq!(evicted(&full, Some(&who(99)), now), vec![who(0)]);
    // The caller's own is never closed, however old, and with no caller a
    // full set fits.
    assert!(evicted(&full, Some(&who(0)), now).is_empty());
    assert!(evicted(&full, None, now).is_empty());
    // One unused for its time is closed with room to spare, and one a
    // person is asked about stays for longer.
    let mut old = vec![used(1, idle), used(2, second), used(3, idle)];
    old[2].idle = idle * 2;
    assert_eq!(evicted(&old, None, now), vec![who(1)]);
}

/// A call's arguments are held to its declaration before the browser
/// starts: this one would fail to start, and is never run.
#[test]
fn a_call_breaking_its_declaration_is_refused_before_the_browser_starts() {
    let home = link_test_kit::TempDir::new("browser-declared");
    let executable = home.join("never-run");
    link_test_kit::write_program(&executable, "#!/bin/sh\nexit 1\n").unwrap();
    let mut browser = Browser::new(Config {
        chromium: Some(executable.clone()),
        ..config(vec![executable.display().to_string()], home.join("Browser"))
    })
    .unwrap();
    for (arguments, says) in [
        (serde_json::json!({"url": 5}), "invalid type"),
        (
            serde_json::json!({"url": "https://example.org", "tab": 2}),
            "unknown field `tab`",
        ),
    ] {
        let call = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "open", "arguments": arguments}});
        let reply = crate::mcp::answer(&mut browser, &call.to_string()).unwrap();
        assert_eq!(reply["result"]["isError"], true, "{reply}");
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains(says), "{text}");
    }
}

/// A browser in a folder of the system's programs is allowed alone,
/// never every program beside it; one in a folder of its own allows its
/// helpers there.
#[test]
fn a_browser_in_a_system_program_folder_allows_only_itself() {
    let browser = browser(&[]);
    let allowed = |program: &str| -> Vec<String> {
        browser
            .argv(Path::new(program))
            .windows(2)
            .filter(|pair| pair[0] == "--commands.allow")
            .map(|pair| pair[1].clone())
            .collect()
    };
    let snap = allowed("/usr/bin/chromium");
    assert!(snap.contains(&"/usr/bin/chromium".to_string()), "{snap:?}");
    assert!(!snap.contains(&"/usr/bin/".to_string()), "{snap:?}");
    let own = allowed("/usr/lib/chromium/chromium");
    assert!(own.contains(&"/usr/lib/chromium/".to_string()), "{own:?}");
}

/// While the last browser's sandbox has its way out paused, no other
/// starts in its place, and the call says why and how to resume.
#[test]
fn a_paused_way_out_starts_no_browser() {
    let home = link_test_kit::TempDir::new("browser-paused");
    let executable = home.join("never-run");
    link_test_kit::write_program(&executable, "#!/bin/sh\nexit 1\n").unwrap();
    let mut browser = Browser::new(Config {
        chromium: Some(executable.clone()),
        ..config(vec![executable.display().to_string()], home.join("Browser"))
    })
    .unwrap();
    let sandbox = "run-browser-paused-test-1a2b3c4d";
    let dir = link_sandbox_client::wire_dir().unwrap();
    let paused = link_sandbox_client::pause_file(&dir, sandbox);
    std::fs::create_dir_all(paused.parent().unwrap()).unwrap();
    std::fs::write(&paused, "it reached for a private address\n").unwrap();
    browser.last = Some(crate::startup::Last {
        sandbox: "run-browser-paused-test".into(),
        before: Vec::new(),
    });
    let who = Who {
        conversation: "t".into(),
        owner: false,
    };
    let err = browser.go(&who, "https://example.org").unwrap_err();
    let said = format!("{err:#}");
    assert!(said.contains("it reached for a private address"), "{said}");
    assert!(
        said.contains(&format!("lnk sandbox start {sandbox}")),
        "{said}"
    );
    assert!(!home.join("Browser").exists(), "the browser started");
    // One that was there before it started is another run's, which had the
    // same process number: that one's word is all that tells them apart.
    if let Some(last) = &mut browser.last {
        last.before = vec![sandbox.into()];
    }
    let err = browser.go(&who, "https://example.org").unwrap_err();
    let said = format!("{err:#}");
    assert!(!said.contains("it reached"), "{said}");
    std::fs::remove_file(&paused).unwrap();
}

/// A key is pressed as Playwright's `press` names it: a named key, one
/// character, or either after modifiers joined by `+`, each held in turn;
/// what it types is dropped while Control, Alt or Meta is held.
#[test]
fn a_key_is_pressed_as_playwright_names_it() {
    use crate::keys::pressed;
    let names = |press: &crate::keys::Press| -> Vec<String> {
        press.modifiers.iter().map(|m| m.name.clone()).collect()
    };
    let enter = pressed("Enter").unwrap();
    assert_eq!((enter.key.as_str(), enter.text.as_str()), ("Enter", "\r"));
    assert!(enter.modifiers.is_empty());
    let space = pressed("Space").unwrap();
    assert_eq!((space.key.as_str(), space.code.as_str()), (" ", "Space"));
    let a = pressed("a").unwrap();
    assert_eq!(
        (
            a.key.as_str(),
            a.code.as_str(),
            a.virtual_key,
            a.text.as_str()
        ),
        ("a", "KeyA", 65, "a")
    );
    let select_all = pressed("Control+a").unwrap();
    assert_eq!(names(&select_all), ["Control"]);
    assert_eq!(
        (select_all.code.as_str(), select_all.text.as_str()),
        ("KeyA", "")
    );
    let shifted = pressed("Shift+a").unwrap();
    assert_eq!((shifted.key.as_str(), shifted.text.as_str()), ("A", "A"));
    let back = pressed("Shift+Tab").unwrap();
    assert_eq!(
        (names(&back), back.code.as_str()),
        (vec!["Shift".to_string()], "Tab")
    );
    let both = pressed("Control+Shift+ArrowLeft").unwrap();
    assert_eq!(names(&both), ["Control", "Shift"]);
    assert_eq!(pressed("1").unwrap().code, "Digit1");
    let slash = pressed("/").unwrap();
    assert_eq!((slash.text.as_str(), slash.virtual_key), ("/", 0));
    let plus = pressed("+").unwrap();
    assert_eq!((plus.key.as_str(), plus.modifiers.len()), ("+", 0));
    assert_eq!(names(&pressed("Control++").unwrap()), ["Control"]);
    for bad in ["Hyper+a", "Enterr", "Control+", "ab", "\u{7}"] {
        assert!(pressed(bad).is_err(), "{bad}");
    }
    let refused = format!("{:#}", pressed("Super+a").unwrap_err());
    assert!(refused.contains("Control"), "{refused}");
}

/// A tunnel its proxy refused, to a host the agent's grants allow (any
/// host, or one listed), was refused past this machine: the words say so
/// and never ask for a grant the agent has; a host the grants don't name
/// is the grants' refusal.
#[test]
fn a_refusal_past_the_grants_never_blames_them() {
    use crate::tab::unreached;
    let tunnel = "net::ERR_TUNNEL_CONNECTION_FAILED";
    let any = ["*".to_string()];
    let listed = ["*.nypl.org".to_string()];
    for grants in [&any[..], &listed[..]] {
        let said = unreached(tunnel, "www.nypl.org", grants, None);
        assert!(said.contains("refused past this machine"), "{said}");
        assert!(said.contains("grants allow this host"), "{said}");
        assert!(!said.contains("reaches only the internet hosts"), "{said}");
    }
    let said = unreached(tunnel, "example.com", &listed, None);
    assert!(
        said.contains("reaches only the internet hosts its agent reaches"),
        "{said}"
    );
    assert_eq!(
        unreached("net::ERR_NAME_NOT_RESOLVED", "x.org", &any, None),
        "no such host"
    );
}

/// Behind its owner's proxy (or a route), a refusal past the grants
/// names that proxy as what refused, never the agent's grants nor a name
/// that doesn't resolve.
#[test]
fn a_refusal_past_the_grants_names_the_proxy_it_left_through() {
    use crate::tab::unreached;
    let any = ["*".to_string()];
    let said = unreached(
        "net::ERR_TUNNEL_CONNECTION_FAILED",
        "duckduckgo.com",
        &any,
        Some("http://127.0.0.1:3128"),
    );
    assert!(said.contains("http://127.0.0.1:3128"), "{said}");
    assert!(said.contains("refused past this machine"), "{said}");
    assert!(!said.contains("resolve"), "{said}");
}

/// A page on this machine or its network, refused, names the grant that
/// opens it, as its owner types it: the port of this machine, or the
/// host of the network, never a flag of the browser's own command line
/// alone, which an agent's owner never types.
#[test]
fn a_private_page_refused_names_the_owners_grant() {
    let refusal = |url| format!("{:#}", guard::allowed(url, &[]).unwrap_err());
    let here = refusal("http://127.0.0.1:8765/");
    assert!(
        here.contains("lnk agent permission add --localhost.ports 8765"),
        "{here}"
    );
    let named = refusal("http://localhost/");
    assert!(
        named.contains("lnk agent permission add --localhost.ports 80"),
        "{named}"
    );
    let lan = refusal("http://192.168.1.20:8080/");
    assert!(
        lan.contains("lnk agent permission add --lan.hosts 192.168.1.20"),
        "{lan}"
    );
}

/// A page on this machine, refused, says that a server the agent started
/// with its run tool is that command's own, which no grant lets this
/// browser reach, and where it's seen instead: a browser started in the
/// same background command, on its desktop. A host of the network is
/// never the agent's own.
#[test]
fn a_page_here_refused_says_the_agents_own_server_is_seen_from_its_run_command() {
    let refusal = |url| format!("{:#}", guard::allowed(url, &[]).unwrap_err());
    let here = refusal("http://127.0.0.1:8765/");
    for words in ["your run tool", "background", "desktop"] {
        assert!(here.contains(words), "{words:?} isn't in {here}");
    }
    let lan = refusal("http://192.168.1.20:8080/");
    assert!(!lan.contains("your run tool"), "{lan}");
}

/// With nothing reading the browser's words there's nothing to wait for:
/// no failure is said. A reader that finished is waited for at once.
#[test]
fn no_reader_means_no_wait_for_the_browsers_words() {
    assert_eq!(drained_within(None, Duration::ZERO), Ok(()));
    let (done, drained) = std::sync::mpsc::channel();
    done.send(()).unwrap();
    assert_eq!(drained_within(Some(&drained), Duration::ZERO), Ok(()));
    drop(done);
    assert!(drained_within(Some(&drained), Duration::ZERO).is_err());
}

/// What it says to a model keeps to `tool-texts.toml`.
#[test]
fn it_says_only_how_its_calls_are_used() {
    let mut browser = browser(&[]);
    link_test_kit::tool_texts::check("browser-tool", |line| {
        crate::mcp::answer(&mut browser, line)
    });
}
