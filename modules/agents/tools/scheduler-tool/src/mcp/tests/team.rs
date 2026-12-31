//! An agent on a team: `send`, offered there alone, reaching its
//! teammates.

use super::*;

/// `send` is offered only on a team, names whom it may reach, and
/// sends to a teammate, or each of a team's, from this agent, the
/// answer back to this conversation.
#[test]
fn a_teammate_is_sent_a_message() {
    let (_dir, alone) = tool("alone", CAPS);
    let listed = |tool: &Tool| {
        let line = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
        answer(tool, &line.to_string()).unwrap()["result"]["tools"].clone()
    };
    let names = |tools: &Value| -> Vec<String> {
        tools
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect()
    };
    assert!(!names(&listed(&alone)).contains(&"send".to_string()));
    let line = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
        "name": "send", "arguments": {"to": "writer", "message": "Hi."}}});
    assert!(answer(&alone, &line.to_string()).unwrap()["error"].is_object());

    let (_dir, tool) = on_a_team(CAPS);
    let tools = listed(&tool);
    assert!(names(&tools).contains(&"send".to_string()));
    let send = tools
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "send")
        .unwrap();
    // A teammate asked answers in its reply, which goes back by itself;
    // a send of its own back to the asker is refused
    // (`lead-asks-a-teammate`).
    let described = send["description"].as_str().unwrap();
    assert!(
        described.contains("answered by your reply in that turn")
            && described.contains("a send back to them is refused"),
        "{described}"
    );
    let to: Vec<&str> = send["inputSchema"]["properties"]["to"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap())
        .collect();
    // Two writers on two teams are named by their team.
    assert_eq!(
        to,
        [
            "press",
            "research",
            "research/writer",
            "checker",
            "press/writer",
            "editor"
        ]
    );

    let sent = ask(
        &tool,
        "send",
        json!({"to": "checker", "message": "Check it."}),
        2,
    );
    assert_eq!(sent["isError"], Value::Null, "{sent}");
    let id = sent["structuredContent"]["sent"][0]["id"].as_str().unwrap();
    let job = tool.store.get(id).unwrap();
    assert_eq!(job.kind, Kind::Send);
    assert_eq!(job.thread, "agent-a1b2c3d4e5f6");
    assert_eq!(job.answer, AnswerTo::Thread("telegram:42".into()));
    assert_eq!(job.hops, 3);
    assert_eq!(job.to.as_ref().unwrap().to, "p3q4r5s6t7u8");
    assert_eq!(job.from(), "agent:a1b2c3d4e5f6");
    // The conversation it was sent from lists it, and may cancel it.
    let listed = ask(&tool, "list", json!({}), 0);
    assert_eq!(listed["structuredContent"]["jobs"][0]["id"], id);
    assert_eq!(
        ask_in(&tool, "slack:D9", "list", json!({}), 0)["structuredContent"]["jobs"],
        json!([])
    );

    // The whole team: each of its others once, in the team's
    // conversation.
    let all = ask(
        &tool,
        "send",
        json!({"to": "research", "message": "Status?"}),
        0,
    );
    let sent = all["structuredContent"]["sent"].as_array().unwrap();
    assert_eq!(sent.len(), 2);
    for each in sent {
        let job = tool.store.get(each["id"].as_str().unwrap()).unwrap();
        assert_eq!(job.thread, "team-t4m9q2x7k1ab");
    }
    // A name two teams share asks which; a stranger is refused.
    let both = ask(&tool, "send", json!({"to": "writer", "message": "x"}), 0);
    assert_eq!(both["isError"], true);
    assert!(both.to_string().contains("press/writer"), "{both}");
    let one = ask(
        &tool,
        "send",
        json!({"to": "press/writer", "message": "x"}),
        0,
    );
    assert_eq!(one["isError"], Value::Null, "{one}");
    // The same agent under two names is one teammate.
    let same = ask(&tool, "send", json!({"to": "editor", "message": "x"}), 0);
    assert_eq!(same["isError"], Value::Null, "{same}");
    for bad in [
        json!({"to": "stranger", "message": "x"}),
        json!({"to": "checker"}),
        json!({"message": "x"}),
    ] {
        assert_eq!(ask(&tool, "send", bad.clone(), 0)["isError"], true, "{bad}");
    }
    // Past the hops: not sent, and said.
    let past = ask(&tool, "send", json!({"to": "checker", "message": "x"}), 3);
    assert_eq!(past["isError"], true);
    assert!(past.to_string().contains("hops"), "{past}");
}

/// A send past the cap tells the model what its owner can do, as Newsroom
/// met it: the next message starts a new chain, and a higher cap lets a
/// longer one through. The owner's next ask, a message no agent sent,
/// starts at none, so its first send goes.
#[test]
fn a_send_past_the_cap_says_what_the_owner_can_do() {
    let (_dir, tool) = on_a_team(CAPS);
    let past = ask(&tool, "send", json!({"to": "checker", "message": "x"}), 3);
    assert_eq!(past["isError"], true);
    let said = past.to_string();
    for words in [
        "past the cap of 3",
        "since a person last spoke",
        "Your owner's next message starts a new chain",
        "a higher [tool.scheduler] hops",
    ] {
        assert!(said.contains(words), "{words:?} isn't in {said}");
    }
    let again = ask(&tool, "send", json!({"to": "checker", "message": "x"}), 0);
    assert_eq!(again["isError"], Value::Null, "{again}");
}

/// On the address driver a `send` tells the machine its message is due
/// before it waits for the answer: the machine runs the agent's runner
/// only once told, so told only after the wait, nothing fires the
/// message while its call waits, and every answer comes back late: a
/// lead's send to a teammate on such a machine waited out its whole wait
/// with its message never sent.
#[test]
fn a_send_on_the_address_driver_tells_the_machine_before_it_waits() {
    const ME: &str = "a1b2c3d4e5f6";
    let (dir, mut tool) = on_a_team(CAPS);
    let keys = dir.join("keys");
    let binding = link_store_contract::testing::bound(&keys, ME);
    let socket = dir.join("machine.sock");
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let (told, posts) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (_, action) = link_sandbox_binding::take::<Value>(&stream, &binding).unwrap();
            std::io::Write::write_all(&mut &stream, b"{}\n").unwrap();
            if told.send(action).is_err() {
                return;
            }
        }
    });
    tool.address = Some(crate::Address {
        socket,
        caller: crate::Caller {
            agent: ME.into(),
            keyring: link_sandbox_binding::Keyring::at(&keys),
        },
    });
    tool.wait = std::time::Duration::from_secs(60);
    std::thread::scope(|beside| {
        let sending = beside.spawn(|| {
            ask(
                &tool,
                "send",
                json!({"to": "checker", "message": "Check it."}),
                2,
            )
        });
        // The machine's handshake: told while the call waits, far
        // within its wait.
        let posted = posts
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("the machine was told nothing while the send waited");
        let job = tool.store.jobs().pop().expect("the message kept");
        assert_eq!(posted, json!({"next": job.due}));
        // Its runner fires it, and the teammate answers.
        tool.store.claim(&job.id);
        tool.store
            .finish(&job.id, crate::How::done("Checked."))
            .unwrap();
        let sent = sending.join().unwrap();
        assert_eq!(
            sent["structuredContent"]["sent"][0]["reply"],
            json!({"kind": "answered", "answer": "Checked."}),
            "{sent}"
        );
    });
}

/// A turn answering a teammate's message answers it by its reply: a send
/// to that teammate from it is refused, saying so, and nothing is sent,
/// so two teammates never talk back and forth in each other's
/// conversations while the asker's call waits on the answer
/// (`team-send-waits-for-stopped`). Another teammate may still be asked,
/// and the conversation with a teammate that no message started may
/// send.
#[test]
fn a_teammates_message_is_answered_by_the_reply_never_a_send() {
    let (_dir, tool) = on_a_team(CAPS);
    let checker = "agent-p3q4r5s6t7u8";
    let refused = ask_in(
        &tool,
        checker,
        "send",
        json!({"to": "checker", "message": "Blue."}),
        1,
    );
    assert_eq!(refused["isError"], true, "{refused}");
    let said = refused.to_string();
    assert!(
        said.contains("answering checker's message") && said.contains("in your reply"),
        "{said}"
    );
    // Its whole team holds it too.
    let team = ask_in(
        &tool,
        checker,
        "send",
        json!({"to": "research", "message": "Blue."}),
        1,
    );
    assert_eq!(team["isError"], true, "{team}");
    assert!(tool.store.jobs().is_empty(), "{:?}", tool.store.jobs());
    let other = ask_in(
        &tool,
        checker,
        "send",
        json!({"to": "press/writer", "message": "Is blue fine?"}),
        1,
    );
    assert_eq!(other["isError"], Value::Null, "{other}");
    let unprompted = ask_in(
        &tool,
        checker,
        "send",
        json!({"to": "checker", "message": "Ready?"}),
        0,
    );
    assert_eq!(unprompted["isError"], Value::Null, "{unprompted}");
}
