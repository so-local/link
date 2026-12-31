//! What a change to an agent's tools says and where it leads.

use super::*;

#[test]
fn web_tool_changes_have_declared_navigation() {
    let actions: toml::Value = crate::navigation::navigation();
    let grant = std::path::Path::new("/fixture/sandbox.toml");
    for (action, typed, done) in [
        (
            "agent tool add",
            cmd!("lnk agent tool add web"),
            added_web("main", "fetches pages", grant, true),
        ),
        (
            "agent tool add",
            cmd!("lnk agent tool add web"),
            added_web("main", "searches with your key", grant, false),
        ),
        (
            "agent tool remove",
            cmd!("lnk agent tool remove web"),
            removed_tool("main", "web", grant),
        ),
    ] {
        let declared: Vec<String> = actions[action]["next"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap().to_owned())
            .collect();
        for next in &done.next.0 {
            assert!(
                link_format::nexts::declares(&declared, &next.command, &typed),
                "{action} offers undeclared navigation: {}",
                next.command.text()
            );
        }
    }
    let declared: Vec<String> = actions["agent tool add"]["fail"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap().to_owned())
        .collect();
    let refused = [
        unknown_tool("not-defined"),
        no_desktop(&Name::new("agent", "main")),
    ];
    for next in refused.iter().flat_map(|report| &report.next.0) {
        assert!(
            link_format::nexts::declares(
                &declared,
                &next.command,
                &cmd!("lnk agent tool add not-defined")
            ),
            "an unknown tool offers undeclared navigation: {}",
            next.command.text()
        );
    }
}

/// Adding Web again carries its arguments over, its private hosts
/// among them, and says it searches only when its definition did.
#[test]
fn adding_web_again_keeps_what_it_had() {
    let argv = |line: &str| line.split(' ').map(String::from).collect::<Vec<_>>();
    // The hosts it had, read back by the contract and written again.
    let had = served(&argv(
        "/x/lnk-web-tool serve --private-host wiki.lan --private-host=10.0.0.2",
    ))
    .unwrap();
    assert_eq!(had.private_host, ["wiki.lan", "10.0.0.2"]);
    assert_eq!(
        had.argv(),
        argv("serve --private-host wiki.lan --private-host 10.0.0.2")
    );
    assert!(
        served(&argv("/x/lnk-web-tool serve"))
            .unwrap()
            .private_host
            .is_empty()
    );
    // A line it can't read is refused, never half read.
    assert!(served(&argv("/x/lnk-web-tool serve --colour red")).is_err());
    assert!(served(&argv("/x/lnk-web-tool")).is_err());
    assert_eq!(
        web_search(None, false),
        ("it fetches pages without search", true)
    );
    assert_eq!(web_search(None, true), ("it searches as it did", false));
    assert_eq!(
        web_search(Some("TAVILY_API_KEY"), false),
        ("it searches with your Tavily key", false)
    );
    assert_eq!(
        web_search(Some("BRAVE_API_KEY"), true),
        ("it searches with your Brave Search key", false)
    );
}

/// The question for Web's search key ends on a whole sentence either
/// way, as a debug build checks.
#[test]
fn the_search_key_question_says_what_no_means() {
    assert!(
        search_why(true, None)
            .to_string()
            .ends_with("keeps the one it has.")
    );
    assert!(
        search_why(false, None)
            .to_string()
            .ends_with("gives it pages only.")
    );
    let there = search_why(true, Some("https://search.example.com")).to_string();
    assert!(there.contains("https://search.example.com"), "{there}");
}

#[test]
fn the_tools_are_asked_once_and_said_once_without_a_terminal() {
    // In a terminal, asked until it has been, whichever start.
    assert_eq!(offering(false, false, true, true), Offer::Ask);
    assert_eq!(offering(false, false, false, true), Offer::Ask);
    // Asked once, or nothing left to offer: never again.
    assert_eq!(offering(true, false, false, true), Offer::Nothing);
    assert_eq!(offering(false, true, true, true), Offer::Nothing);
    // Without a terminal: said at the first start only, not asked.
    assert_eq!(offering(false, false, true, false), Offer::Say);
    assert_eq!(offering(false, false, false, false), Offer::Nothing);
}

/// Every command that may install the memory engine declares the command
/// that installs it, which a failed install names, or a debug build panics
/// on that failure instead of reporting it.
#[test]
fn each_command_that_installs_memory_declares_it_on_failure() {
    let actions = crate::navigation::navigation();
    for command in [
        "agent tool add",
        "agent memory start",
        "agent team-memory start",
    ] {
        let fail = actions[command]["fail"].as_array().unwrap();
        assert!(
            fail.iter()
                .any(|next| next.as_str() == Some("lnk module add <arg>")),
            "{command}: {fail:?}"
        );
    }
}

/// A start offers no tool that can't run on its OS: a Mac's never offers
/// the desktop, which needs Linux.
#[test]
fn a_start_offers_only_tools_that_run_here() {
    let names = |os: &str| -> Vec<&str> {
        let offered = to_offer(os, |tool| tool == "memory");
        offered.iter().map(|offered| offered.name).collect()
    };
    assert!(names("linux").contains(&"desktop"), "{:?}", names("linux"));
    assert!(!names("macos").contains(&"desktop"), "{:?}", names("macos"));
    assert!(names("macos").contains(&"web") && !names("macos").contains(&"memory"));
}
