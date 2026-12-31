//! An agent asleep whose access changed is started anew, and a start that
//! fails is tried again, and said.

use std::time::Duration;

use super::agents_grants::{BROKEN, agent_units, running_with_a_grant};
use super::*;
use link_agent::idle::{Job, Sleep};

/// A fake systemd under which no agent runs, but every one is asked to
/// start anew: each call kept in `systemctl.log`.
const NONE_RUN: &str = r#"#!/bin/sh
echo "$*" >> "$(dirname "$0")/systemctl.log"
case "$*" in *is-active*) exit 3 ;; *) exit 0 ;; esac
"#;

/// An agent asleep, changed so its start fails, is started anew, and
/// again at its next message once that start failed: never left refusing
/// every message until someone starts it. Messages that wait on one start
/// share its failure. Until then `lnk agent show` says why its last start
/// failed.
#[test]
fn a_start_anew_that_failed_is_tried_again_at_the_next_message() {
    let world = World::new("anew");
    running_with_a_grant(&world);
    let unit = agent_units(&world).remove(0);
    let unit = unit.file_stem().unwrap().to_str().unwrap().to_string();
    let key = unit.strip_prefix("lnk-agent-").unwrap().to_string();
    link_test_kit::write_program(&world.bin.join("systemctl"), NONE_RUN).unwrap();
    link_test_kit::write_program(&world.bin.join("lnk-plain"), BROKEN).unwrap();

    // Carried asleep by the machine's one bridge, started with an access
    // that isn't what it has now.
    let port = {
        let here = crate::common::record(&world.home, "main", "here.toml");
        u16::try_from(here["port"].as_i64().unwrap()).unwrap()
    };
    let bridges = link_files::layout::Hidden::SharedBridges.at(&world.home.join(".lnk"));
    let record = link_agent::bridges::Record {
        name: "main".into(),
        runner: None,
        foreground: false,
        sleep: Some(Sleep {
            agent: "main".into(),
            access: "what it had".into(),
            port,
            net: world.root.join("net"),
            after_ms: 60_000,
            run: world.root.join("run"),
            conversations: world.root.join("chats"),
            job: Job::Service {
                label: format!("link.agent.{key}"),
                unit: format!("{unit}.service"),
            },
            handoff: false,
            shared: None,
        }),
    };
    let plan = link_agent::bridge::Plan {
        endpoint: format!("http://127.0.0.1:{port}/v1/chat/completions"),
        ..Default::default()
    };
    let asleep = bridges.join(format!("asleep/{key}"));
    let records = [
        (
            bridges.join(format!("agents/{key}.json")),
            link_files::saved::print_json(&record).unwrap(),
        ),
        (
            world.home.join(".lnk/safe/agents/main/bridge.json"),
            link_files::saved::print_json(&plan).unwrap(),
        ),
        (asleep.clone(), Vec::new()),
    ];
    for (path, bytes) in &records {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    let log = world.bin.join("systemctl.log");
    let starts = || {
        let boot = format!("restart --no-block lnk-boot-{key}");
        read(&log).lines().filter(|l| l.contains(&boot)).count()
    };
    let mut serving = world.command(&["bridges", &bridges.display().to_string()], &[]);
    serving.stdout(Stdio::null()).stderr(Stdio::null());
    let _serving = link_test_kit::ChildGroup::spawn(&mut serving).unwrap();
    link_test_kit::eventually("its first start anew", Duration::from_secs(30), || {
        starts() == 1
    });

    // That start, as its service runs it, fails.
    let said = failed(&world.lnk(&["start", "--agent", "main", "--yes"]));
    assert!(said.contains("broken"), "{said}");
    let shown = world.lnk(&["show", "main"]);
    let shown = format!(
        "{}{}",
        String::from_utf8_lossy(&shown.stdout),
        String::from_utf8_lossy(&shown.stderr)
    );
    assert!(
        shown.contains("asleep")
            && shown.contains("last start failed")
            && shown.contains("installing plain failed"),
        "{shown}"
    );

    // Its next message has it tried again, a moment after that failure.
    let message = || std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let mut waiting = Vec::new();
    link_test_kit::eventually("its next start anew", Duration::from_secs(20), || {
        waiting.push(message());
        starts() == 2
    });

    // Those that wait on that start share its failure: each is let go,
    // and none has it started again.
    waiting.extend((0..5).map(|_| message()));
    failed(&world.lnk(&["start", "--agent", "main", "--yes"]));
    for mut client in waiting {
        client
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        let read = std::io::Read::read(&mut client, &mut [0; 1]);
        assert_eq!(read.unwrap(), 0, "a message is told nothing");
    }
    assert_eq!(starts(), 2, "one more start for each message");
}

/// A name typed with capital letters is taken in small ones, which is what
/// an agent's name is made of, and Link says so.
#[test]
fn a_name_with_capitals_is_taken_in_small_letters() {
    let world = World::new("capitals");
    let made = text(&world.start("dana", &["create", "Dana", "--harness", "plain"]));
    assert!(made.contains("Dana is taken as dana"), "{made}");
    let shown = text(&world.lnk(&["show", "Dana"]));
    assert!(shown.contains("Dana is taken as dana"), "{shown}");
    assert_eq!(
        status(&world, "dana")["beyond_defaults"],
        serde_json::json!([])
    );
    assert_eq!(
        status(&world, "Dana")["beyond_defaults"],
        serde_json::json!([])
    );
}
