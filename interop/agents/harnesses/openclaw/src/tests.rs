use link_secretive::Duplicate;

use super::*;

#[test]
fn a_stopping_agent_starts_no_gateway() {
    let gateway = std::sync::Mutex::new(Gateway(None));
    let stopping = std::sync::atomic::AtomicBool::new(true);
    let refused = start_gateway("/", false, &gateway, &stopping).unwrap_err();
    assert_eq!(refused.kind(), std::io::ErrorKind::Interrupted);
    assert!(gateway.lock().unwrap().0.is_none());
}

#[test]
fn an_unadvertised_native_connection_is_refused_by_the_real_handler() {
    use clap::FromArgMatches;
    let parser = link_openclaw::cli::command();
    let matches = parser
        .clone()
        .try_get_matches_from(["lnk-openclaw", "connections"])
        .unwrap();
    let parsed = link_openclaw::cli::Cli::from_arg_matches(&matches).unwrap();
    let (mut out, captured) = Out::capture(false, &["lnk-openclaw", "connections"]);
    assert!(dispatch(&mut out, parsed.command).is_ok());
    assert_eq!(captured.stdout(), "[]\n");
    for again in [false, true] {
        let mut argv = vec!["lnk-openclaw", "link", "signal"];
        if again {
            argv.push("--again");
        }
        let matches = parser.clone().try_get_matches_from(&argv).unwrap();
        let parsed = link_openclaw::cli::Cli::from_arg_matches(&matches).unwrap();
        let (mut out, captured) = Out::capture(false, &argv);
        let report =
            dispatch(&mut out, parsed.command).expect_err("unsupported native link succeeded");
        assert_eq!(report.exit, Exit::Usage);
        assert!(captured.stdout().is_empty());
    }
}

#[test]
fn a_gateway_is_ready_only_after_its_database_is_admitted() {
    assert!(!gateway_log_usable("gateway http server listening"));
    assert!(gateway_log_usable("gateway ready"));
    assert!(!gateway_log_usable(
        "has not completed startup inspection and preparation\ngateway ready"
    ));
    assert!(gateway_log_usable(
        "has not completed startup inspection and preparation\n\
         http server listening\ngateway ready\n\
         agent database recovered after background inspection"
    ));
    // A recovered restart can omit the one-time `gateway ready`
    // record, but its admitted database is usable once the listener
    // for that boot is present.
    assert!(gateway_log_usable(
        "has not completed startup inspection and preparation\n\
         http server listening\n\
         agent database recovered after background inspection"
    ));
}

/// The version that last wrote an install is read from its settings,
/// JSON or JSON5, whether older or newer than the OpenClaw Link runs.
#[test]
fn its_version_is_read_whatever_it_is() {
    let dir = link_test_kit::TempDir::new("written");
    assert_eq!(written(&dir), traces::Written::default());
    for (text, version) in [
        (
            r#"{"meta": {"lastTouchedVersion": "2026.1.2"}}"#,
            "2026.1.2",
        ),
        ("{ meta: { lastTouchedVersion: '2099.1.1' } }", "2099.1.1"),
    ] {
        std::fs::write(dir.join("openclaw.json"), text).unwrap();
        let said = written(&dir);
        assert_eq!(said.version.as_deref(), Some(version));
    }
}

/// On Linux its file helper runs on its own fallbacks, in the gateway
/// and in each `openclaw` command Link runs: natively it opens with
/// `openat2`, which the sandbox answers as unsupported, and fails.
#[test]
fn its_file_helper_never_needs_openat2() {
    let given = |command: &std::process::Command| {
        command
            .get_envs()
            .find(|(k, _)| *k == "FS_SAFE_NATIVE_MODE")
            .and_then(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()))
    };
    // On a Mac, natively: Seatbelt has no openat2 to refuse, and the
    // fallback can't make a private file there.
    let mode = cfg!(target_os = "linux").then_some("off");
    assert_eq!(
        launch().env.get("FS_SAFE_NATIVE_MODE").map(String::as_str),
        mode
    );
    assert_eq!(given(&configuring::openclaw()).as_deref(), mode);
}

#[test]
fn it_needs_only_its_programs_whatever_its_model() {
    let mut settings = Settings::default();
    settings.model.provider = "anthropic".into();
    // Any program, whatever else.
    let mac = harness::Needs {
        needs: vec![harness::Need::runs(&installing::programs_root(), PROGRAMS)],
        install_runs_downloads: true,
        ..Default::default()
    };
    let mut linux = mac.clone();
    let commands = linux.needs[0].spec.commands.as_mut().unwrap();
    // OpenClaw starts every command its agent runs through prlimit.
    commands.allow.as_mut().unwrap().push("prlimit".into());
    assert_eq!(needs(&settings, true), mac);
    // Slack and Discord ask nothing: Link's bridge carries them.
    settings.slack = Some(harness::Slack::default());
    settings.discord = Some(harness::Discord::default());
    settings.proxied = true;
    assert_eq!(needs(&settings, false), linux);
    // OpenAI asks for nothing more, on a Mac or on Linux: no harness
    // asks to run with no sandbox.
    settings.model.provider = "openai".into();
    assert_eq!(needs(&settings, true), mac);
    assert_eq!(needs(&settings, false), linux);
}

/// On a Mac, where a sandboxed program listens only on the ports it
/// serves, its gateway's port is served beside its endpoint, or the
/// gateway can't listen (`listen EPERM`); on Linux, where it listens
/// in the sandbox's own network, only its endpoint is. The endpoint
/// stays first: Link reaches the agent there.
#[test]
fn on_a_mac_its_gateway_s_port_is_served() {
    assert_eq!(served(true), [endpoint_port(), port()]);
    assert_eq!(served(false), [endpoint_port()]);
    for macos in [true, false] {
        assert!(served(macos).iter().all(|p| ports().contains(p)));
    }
}

/// Its gateway has opened once anything found it listening, and still has
/// after it stops: what ran since may be work.
#[test]
fn a_gateway_once_seen_listening_has_opened() {
    let opened = std::sync::atomic::AtomicBool::new(false);
    let has = || opened.load(std::sync::atomic::Ordering::SeqCst);
    let held = link_test_kit::net::HeldNumber::port();
    assert!(!listening(held.port_number(), &opened) && !has());
    let gateway = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    assert!(listening(gateway.local_addr().unwrap().port(), &opened) && has());
    assert!(!listening(held.port_number(), &opened) && has());
}

/// Outside its proxy, its managed browser's ports ask for no
/// credential on the machine's loopback: it's off unless the user
/// allowed it.
#[test]
fn outside_its_proxy_its_browser_is_off_unless_allowed() {
    let mut settings = Settings::default();
    settings.model.provider = "anthropic".into();
    settings.proxied = true;
    // Sandboxed, behind its proxy: on, and nothing asked.
    for macos in [true, false] {
        assert!(needs(&settings, macos).risks.is_empty());
        assert_eq!(browser(&settings, macos), json!({"enabled": true}));
    }
    // On a Mac in the sandbox, behind its proxy or not: on.
    let mut mac = settings.duplicate();
    mac.proxied = false;
    assert!(needs(&mac, true).risks.is_empty());
    assert_eq!(browser(&mac, true), json!({"enabled": true}));
    // With no sandbox, and on Linux with
    // `lan` (granted already, or from a Link that doesn't say): asked,
    // as one it runs without, and off until allowed.
    let mut openai = settings.duplicate();
    openai.model.provider = "openai".into();
    let mut lan = settings.duplicate();
    lan.proxied = false;
    let mut open_mac = settings.duplicate();
    open_mac.unsandboxed = true;
    open_mac.proxied = false;
    settings.unsandboxed = true;
    settings.proxied = false;
    for (settings, macos) in [
        (&mut settings, false),
        (&mut open_mac, true),
        (&mut lan, false),
    ] {
        let asked = needs(settings, macos);
        asked.checked().unwrap();
        assert_eq!(asked.risks.len(), 1);
        assert_eq!(asked.risks[0].name, BROWSER_RISK);
        assert!(asked.risks[0].without.is_some());
        assert_eq!(browser(settings, macos), json!({"enabled": false}));
        settings.allowed = vec![BROWSER_RISK.into()];
        assert_eq!(browser(settings, macos), json!({"enabled": true}));
    }
    // OpenAI runs in its sandbox, on Linux and on a Mac alike.
    for macos in [true, false] {
        assert!(needs(&openai, macos).risks.is_empty());
        assert_eq!(browser(&openai, macos), json!({"enabled": true}));
    }
}

/// A profile of OpenClaw's is an install of its own beside the first,
/// found as another agent of it.
#[test]
fn a_profile_is_found_as_another_agent() {
    let home = std::path::Path::new("/home/me");
    let found: Vec<PathBuf> = TRACES
        .iter()
        .filter(|t| t.kind == Kind::Profile)
        .map(|t| t.of(home, "1", Some("side")))
        .collect();
    assert_eq!(found, [home.join(".openclaw-side")]);
}

/// What the agent made in its home goes with it, and what OpenClaw would run
/// there by itself, or sign in with, doesn't.
#[test]
fn what_the_agent_made_is_its_data() {
    let home = link_test_kit::TempDir::new("openclaw-made");
    let write = |path: &&str| {
        let path = home.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "made").unwrap();
    };
    [
        ".openclaw/workspace/project/x.rs",
        ".openclaw/workspace/report.pdf",
        ".openclaw/workspace/DREAMS.md",
        ".openclaw/workspace/MEMORY.md",
        ".openclaw/media/inbound/photo.png",
        ".openclaw/memory/main.sqlite",
    ]
    .iter()
    .for_each(write);
    let left = [
        ".openclaw/credentials",
        ".openclaw/openclaw.json",
        ".openclaw/workspace/.git",
        ".openclaw/workspace/.openclaw",
        ".openclaw/workspace/hooks",
    ];
    left.iter().for_each(write);
    let found = SET_ASIDE.undeclared(&home, &[]).unwrap();
    let found: Vec<_> = found.iter().map(|f| f.path.to_str().unwrap()).collect();
    assert_eq!(found, left);
}
