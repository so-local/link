use clap::Parser;

/// Each command asking a running agent's models names, where it's
/// stopped, the start that it declares.
#[test]
fn a_stopped_agent_s_models_name_a_declared_start() {
    let declared = crate::navigation::navigation();
    let stopped = super::not_running(&anyhow::anyhow!("no socket"), "main");
    let typed = link_format::cmd!("lnk agent model");
    for asks in [
        "show",
        "status",
        "chat",
        "embed",
        "count",
        "context",
        "transcribe",
        "usage",
    ] {
        let fail: Vec<String> = declared[format!("agent model {asks}")]["fail"]
            .as_array()
            .unwrap()
            .iter()
            .map(|next| next.as_str().unwrap().to_owned())
            .collect();
        let next = &stopped.next.0[0].command;
        assert!(
            link_format::nexts::declares(&fail, next, &typed),
            "lnk agent model {asks} offers {}, which it doesn't declare",
            next.text()
        );
    }
}

/// What the agent's harness answered in place of an answer is offered
/// again and never reported as Link's fault; any other failure is.
#[test]
fn an_answered_failure_is_asked_again_never_reported() {
    let answered = anyhow::Error::new(link_connection_contract::acp::Answered {
        why: "the answer was cut short: the model's runtime failed partway: ask again.".into(),
        failed: None,
        answer: None,
        cut: false,
    });
    let report = super::answered(answered, "main", "chat:mainmainmain", true);
    let said = format!("{report:?}");
    assert!(!said.contains("the agent answered"), "{said}");
    assert!(!report.is_bug(), "{report:?}");
    assert!(
        report
            .next
            .0
            .iter()
            .any(|next| next.command.text().starts_with("lnk agent chat --agent")),
        "{report:?}"
    );
    let other = super::answered(
        anyhow::anyhow!("the bridge's socket is gone"),
        "main",
        "chat:mainmainmain",
        true,
    );
    assert!(other.is_bug(), "{other:?}");
}

/// Each command a harness answers fails with Nexts that it declares:
/// asked again by `chat send` only where a message was sent.
#[test]
fn each_chat_command_s_failure_has_declared_nexts() {
    let declared = crate::navigation::navigation();
    let show = ["chat", "show", "chat:mainmainmain", "--status"];
    for (words, cut) in [
        &show[..],
        &["chat", "compact", "--chat", "chat:mainmainmain"],
        &["chat", "stop", "--chat", "chat:mainmainmain"],
        &["chat", "send", "-m", "hi"],
        &["chat", "send", "--aside", "-m", "hi"],
    ]
    .iter()
    .flat_map(|words| [(*words, false), (*words, true)])
    {
        let parsed = link_agent::cli::Cli::try_parse_from(["agent"].iter().chain(words)).unwrap();
        let args = link_agent::cli::Chat::of(&parsed.command).unwrap();
        let failed = anyhow::Error::new(link_connection_contract::acp::Answered {
            why: "the model's runtime failed".into(),
            failed: None,
            answer: None,
            cut,
        });
        let report = super::answered(failed, "main", "chat:mainmainmain", args.sent);
        let fail = declared[format!("agent {}", words[..2].join(" "))]["fail"]
            .as_array()
            .unwrap()
            .iter()
            .map(|next| next.as_str().unwrap().to_owned())
            .collect::<Vec<_>>();
        let typed = link_format::cmd!("lnk agent");
        let nexts: Vec<_> = report.next.0.iter().map(|n| n.command.text()).collect();
        assert!(!nexts.is_empty(), "{words:?}");
        // One cut off may have done it: it's looked at, never sent again.
        let (again, look) = (
            "lnk agent chat --agent main --chat chat:mainmainmain",
            "lnk agent chat show chat:mainmainmain --agent main",
        );
        let offers = |next: &str| nexts.iter().any(|offered| offered == next);
        let send = words[1] == "send";
        assert_eq!(offers(again), send && !cut, "{words:?}, {cut}: {nexts:?}");
        assert_eq!(offers(look), send && cut, "{words:?}, {cut}: {nexts:?}");
        for next in &report.next.0 {
            assert!(
                link_format::nexts::declares(&fail, &next.command, &typed),
                "{words:?} offers {}, which it doesn't declare",
                next.command.text()
            );
        }
    }
}

/// What answers in an agent's place without its key names the start
/// that gives both sides one, and is no fault of Link's to report.
#[test]
fn what_isnt_its_harness_names_the_start() {
    let other = anyhow::Error::new(link_connection_contract::Unproved("port 21591".into()))
        .context("asking the agent");
    let report = super::answered(other, "main", "chat:mainmainmain", true);
    assert!(!report.is_bug(), "{report:?}");
    assert!(format!("{report:?}").contains("port 21591"), "{report:?}");
    assert_eq!(
        report.next.0[0].command.text(),
        "lnk agent start --agent main"
    );
}

/// Link's own record a full disk refused, said by the harness, is
/// Link's to say, with what to free, never the agent's words, and the
/// command still fails, as the record wasn't saved
/// (`move-out-of-room`).
#[test]
fn a_full_disk_is_links_to_say_never_the_agents() {
    let full = anyhow::Error::new(link_connection_contract::acp::Answered {
        why: "writing /home/ubuntu/.lnk/safe/link/approvals/chains.json: No space \
              left on device (os error 28)."
            .into(),
        failed: None,
        answer: None,
        cut: false,
    });
    let report = super::answered(full, "main", "chat:mainmainmain", true);
    let said = format!("{report:?}");
    assert!(!said.contains("the agent couldn't answer"), "{said}");
    assert!(said.contains("couldn't save its record"), "{said}");
    assert!(said.contains("chains.json"), "{said}");
    assert!(said.contains("Free space on that disk"), "{said}");
    assert!(!report.is_bug(), "{said}");
    assert_eq!(report.exit, link_format::Exit::Usage);
}

/// A live chat's first line names the agent alone, and the way back is
/// a command on a line of its own. The user read "Talking to
/// vibe-coder in link:a9fb..." as the agent's name on Dec 15 2026.
#[test]
fn a_chat_opens_with_the_agent_then_the_way_back() {
    let (mut out, said) = link_format::Out::capture(false, &["lnk", "agent", "chat"]);
    let thread = "link:a9fb7476711111abafc1af58a7a9c81f";
    super::opening(&mut out, "vibe-coder", thread, true);
    out.finish(Ok(link_format::Done::shown()));
    let shown = said.stdout() + &said.stderr();
    let lines: Vec<&str> = shown.lines().filter(|l| !l.trim().is_empty()).collect();
    assert!(lines[0].contains("Talking to vibe-coder."), "{shown}");
    assert!(!lines[0].contains("link:"), "{shown}");
    let back = lines
        .iter()
        .find(|line| line.contains("--chat"))
        .expect("the way back");
    assert!(
        back.trim()
            .starts_with(&format!("lnk agent chat --chat {thread}")),
        "{shown}"
    );
}

/// Every command sent as a message can fail for its agent not
/// answering, which says to read its log: each declares it, or a debug
/// build panics on that failure instead of reporting it.
#[test]
fn each_chat_command_declares_its_log_on_failure() {
    let actions: toml::Value = crate::navigation::navigation();
    for (line, typed) in [
        (&["chat", "send", "-m", "hi"][..], "agent chat send"),
        (&["chat", "start", "--chat", "work"], "agent chat start"),
        (&["chat", "show", "work", "--status"], "agent chat show"),
        (&["chat", "compact", "--chat", "work"], "agent chat compact"),
        (&["chat", "export"], "agent chat export"),
        (&["chat", "stop", "--chat", "work"], "agent chat stop"),
        (&["chat", "get", "goal", "--chat", "work"], "agent chat get"),
        (
            &["chat", "set", "goal", "--clear", "--chat", "work"],
            "agent chat set",
        ),
        (
            &["model", "set", "fast", "--chat", "work"],
            "agent model set",
        ),
    ] {
        let command = link_agent::cli::Cli::try_parse_from(
            std::iter::once("lnk-agent").chain(line.iter().copied()),
        )
        .unwrap()
        .command;
        assert!(
            link_agent::cli::Chat::of(&command).is_some(),
            "{line:?} is a chat"
        );
        let declared: Vec<String> = actions[typed]["fail"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap().to_owned())
            .collect();
        let given = link_format::Command::fill("lnk agent log show", vec![]);
        let typed_command = link_format::Command::fill(&format!("lnk {typed}"), vec![]);
        assert!(
            link_format::nexts::declares(&declared, &given, &typed_command),
            "{typed} doesn't declare lnk agent log show on failure"
        );
    }
}
