//! Subagents: the work they wait on, their models, tools and listing.

use super::*;

/// A subagent waits only on its own conversation's delegations, and
/// its coordinator is where it was started from, never what the
/// model says: another conversation's job, or a schedule, is refused.
#[test]
fn a_subagent_waits_on_its_own_conversations_work() {
    let caps = Caps {
        subagents: 10,
        ..CAPS
    };
    let (_dir, tool) = tool("after", caps);
    let id = |answer: &Value| {
        answer["structuredContent"]["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let first = id(&ask(&tool, "task", json!({"prompt": "Draft it."}), 0));
    let second = ask(
        &tool,
        "task",
        json!({"prompt": "Review it.", "after": [first]}),
        0,
    );
    assert_eq!(second["isError"], Value::Null, "{second}");
    let second = tool.store.get(&id(&second)).unwrap();
    assert_eq!(second.after, std::slice::from_ref(&first));
    assert_eq!(second.parent, None);
    // From the first's own conversation: it's the coordinator.
    let child = ask_in(
        &tool,
        &format!("task-{first}"),
        "task",
        json!({"prompt": "Check."}),
        0,
    );
    assert_eq!(
        tool.store.get(&id(&child)).unwrap().parent,
        Some(first.clone())
    );
    // Another conversation's, a schedule, or none at all: refused.
    let theirs = id(&ask_in(
        &tool,
        "slack:D42",
        "task",
        json!({"prompt": "Theirs."}),
        0,
    ));
    let later = id(&ask(
        &tool,
        "schedule",
        json!({"prompt": "Later.", "cron": "0 0 1 1 *", "recurring": false}),
        0,
    ));
    for after in [
        json!([theirs]),
        json!([later]),
        json!(["zzzzzzzzzzzz"]),
        json!("x"),
    ] {
        let refused = ask(&tool, "task", json!({"prompt": "No.", "after": after}), 0);
        assert_eq!(refused["isError"], true, "{refused}");
    }
    // Listed with what it waits on, and with how it ended once it has.
    let listed = ask(&tool, "list", json!({}), 0).to_string();
    assert!(
        listed.contains(&format!("\"after\":[\"{first}\"]")),
        "{listed}"
    );
    assert_eq!(
        ask(&tool, "cancel", json!({"id": first}), 0)["isError"],
        Value::Null
    );
    let listed = ask(&tool, "list", json!({}), 0).to_string();
    assert!(listed.contains("\"cancelled\""), "{listed}");
    let read = ask(&tool, "read", json!({"id": second.id}), 0);
    assert!(read.to_string().contains("didn't end done"), "{read}");
}

#[test]
fn subagents_and_schedules() {
    let (_dir, tool) = tool("calls", CAPS);
    let started = ask(&tool, "task", json!({"prompt": "Find three sources."}), 0);
    assert_eq!(started["isError"], Value::Null, "{started}");
    let id = started["structuredContent"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let job = tool.store.get(&id).unwrap();
    assert_eq!(job.thread, format!("task-{id}"));
    assert_eq!(job.answer, AnswerTo::Thread("telegram:42".into()));
    assert_eq!(job.hops, 1);
    ask(&tool, "task", json!({"prompt": "Another."}), 0);
    // At the cap: says so, and nothing more is started.
    let third = ask(&tool, "task", json!({"prompt": "A third."}), 0);
    assert_eq!(third["isError"], true);
    assert!(third.to_string().contains("subagents"), "{third}");
    assert_eq!(tool.store.jobs().len(), 2);

    let later = ask(
        &tool,
        "schedule",
        json!({"prompt": "Stretch.", "cron": "0 0 1 1 *", "recurring": false}),
        0,
    );
    let id = later["structuredContent"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let job = tool.store.get(&id).unwrap();
    // Once, at the cron's next match, keeping no cron.
    let once = crate::cron::Cron::parse("0 0 1 1 *").unwrap();
    assert_eq!(Some(job.due), once.next_after(now()));
    assert_eq!(job.cron, None);
    assert_eq!(job.answer, AnswerTo::Chat);
    let daily = ask(
        &tool,
        "schedule",
        json!({"prompt": "Brief me.", "cron": "0 6 * * *"}),
        0,
    );
    assert_eq!(daily["structuredContent"]["cron"], "0 6 * * *");
    let listed = ask(&tool, "list", json!({}), 0);
    assert_eq!(
        listed["structuredContent"]["jobs"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    let cancelled = ask(&tool, "cancel", json!({"id": id}), 0);
    assert_eq!(cancelled["structuredContent"]["cancelled"], id.as_str());
    assert!(tool.store.get(&id).is_none());
}

fn task_with(tool: &Tool, arguments: Value, tools: Option<Value>) -> Value {
    let mut meta = json!({"link.local/standing": "owner", "link.local/thread": "telegram:42", "link.local/hops": 0});
    if let Some(tools) = tools {
        meta["link.local/tools"] = tools;
    }
    let line = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
        "name": "task", "arguments": arguments, "_meta": meta}});
    answer(tool, &line.to_string()).unwrap()["result"].clone()
}

/// A subagent runs on the model it's started with, a model or an
/// alias, else on the one its parent's conversation runs on.
#[test]
fn a_subagent_runs_on_its_model_or_its_parents() {
    let caps = Caps {
        subagents: 10,
        ..CAPS
    };
    let (_dir, tool) = tool("models", caps);
    let call = |arguments: Value, model: Option<&str>| {
        let mut meta = json!({"link.local/standing": "owner", "link.local/thread": "telegram:42", "link.local/hops": 0});
        if let Some(model) = model {
            meta["link.local/model"] = json!(model);
        }
        let line = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
            "name": "task", "arguments": arguments, "_meta": meta}});
        answer(&tool, &line.to_string()).unwrap()["result"].clone()
    };
    let started = |answer: Value| {
        assert_eq!(answer["isError"], Value::Null, "{answer}");
        let id = answer["structuredContent"]["id"]
            .as_str()
            .unwrap()
            .to_string();
        tool.store.get(&id).unwrap()
    };
    let given = started(call(json!({"prompt": "Go.", "model": "high"}), Some("a")));
    assert_eq!(given.firing().model.as_deref(), Some("high"));
    let parents = started(call(json!({"prompt": "Go."}), Some("claude-opus-5-6")));
    assert_eq!(parents.model.as_deref(), Some("claude-opus-5-6"));
    assert_eq!(started(call(json!({"prompt": "Go."}), None)).model, None);
    let refused = call(json!({"prompt": "Go.", "model": "two words"}), None);
    assert_eq!(refused["isError"], true, "{refused}");
}

/// A subagent gets its parent's tools, or fewer, never more; from a
/// harness that doesn't say its conversation's, all of them, and a
/// list is refused rather than ignored.
#[test]
fn a_subagent_gets_its_parents_tools_or_fewer() {
    let caps = Caps {
        subagents: 10,
        ..CAPS
    };
    let (_dir, tool) = tool("tools", caps);
    let mine = json!(["memory__search", "scheduler__task", "web__fetch"]);
    let started = |answer: &Value| {
        assert_eq!(answer["isError"], Value::Null, "{answer}");
        let id = answer["structuredContent"]["id"].as_str().unwrap();
        tool.store.get(id).unwrap()
    };
    // Fewer: those named, each once.
    let fewer = task_with(
        &tool,
        json!({"prompt": "Look.", "tools": ["memory__search", "memory__search"]}),
        Some(mine.clone()),
    );
    let job = started(&fewer);
    assert_eq!(job.tools, Some(vec!["memory__search".to_string()]));
    assert_eq!(job.firing().tools, job.tools);
    // None at all.
    let none = task_with(
        &tool,
        json!({"prompt": "Think.", "tools": []}),
        Some(mine.clone()),
    );
    assert_eq!(started(&none).tools, Some(Vec::new()));
    // Left out: all of its parent's, a narrowed parent's too.
    let all = task_with(&tool, json!({"prompt": "Go."}), Some(mine.clone()));
    assert_eq!(
        started(&all).tools,
        Some(vec![
            "memory__search".to_string(),
            "scheduler__task".to_string(),
            "web__fetch".to_string()
        ])
    );
    // More than its parent's: refused, naming what isn't.
    let jobs = tool.store.jobs().len();
    let more = task_with(
        &tool,
        json!({"prompt": "Run it.", "tools": ["memory__search", "shell__run"]}),
        Some(mine.clone()),
    );
    assert_eq!(more["isError"], true);
    assert!(more.to_string().contains("shell__run"), "{more}");
    for bad in [json!("memory__search"), json!([1])] {
        let refused = task_with(
            &tool,
            json!({"prompt": "x", "tools": bad}),
            Some(mine.clone()),
        );
        assert_eq!(refused["isError"], true, "{bad}");
    }
    // Said as something that isn't a list: no tools, never all.
    let garbled = task_with(&tool, json!({"prompt": "Go."}), Some(json!("all")));
    assert_eq!(started(&garbled).tools, Some(Vec::new()));
    // A harness that doesn't say: all, and a list refused.
    let today = task_with(&tool, json!({"prompt": "Go."}), None);
    assert_eq!(started(&today).tools, None);
    assert!(
        !tool
            .store
            .get(today["structuredContent"]["id"].as_str().unwrap())
            .map(|j| serde_json::to_string(&j).unwrap())
            .unwrap()
            .contains("tools")
    );
    let refused = task_with(
        &tool,
        json!({"prompt": "x", "tools": ["memory__search"]}),
        None,
    );
    assert_eq!(refused["isError"], true);
    assert!(refused.to_string().contains("fewer tools"), "{refused}");
    assert_eq!(tool.store.jobs().len(), jobs + 2);
}

/// Cancelling a subagent cancels the schedules it made, and once
/// cancelled it starts nothing more; one that ended done still may, its
/// children's answers coming in after its turn.
#[test]
fn a_cancelled_subagent_leaves_nothing_firing() {
    let (_dir, tool) = tool("cancelled", CAPS);
    let started = ask(&tool, "task", json!({"prompt": "Watch the build."}), 0);
    let task = started["structuredContent"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let subagent = format!("task-{task}");
    let later = json!({"prompt": "Look again.", "cron": "0 0 1 1 *", "recurring": false});
    let made = ask_in(&tool, &subagent, "schedule", later.clone(), 1);
    let schedule = made["structuredContent"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        tool.store.get(&schedule).unwrap().parent.as_deref(),
        Some(task.as_str())
    );
    assert!(tool.store.cancel(&task).unwrap());
    assert!(
        tool.store.get(&schedule).is_none(),
        "its schedule went with it"
    );
    for (name, arguments) in [
        ("schedule", later.clone()),
        ("task", json!({"prompt": "Look."})),
    ] {
        let refused = ask_in(&tool, &subagent, name, arguments, 1);
        assert_eq!(refused["isError"], true, "{name}: {refused}");
        assert!(refused.to_string().contains("cancelled"), "{refused}");
    }
    // A subagent that ended done still may: its children answer later.
    let done = ask(&tool, "task", json!({"prompt": "Plan it."}), 0);
    let done = done["structuredContent"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let job = tool.store.get(&done).unwrap();
    assert!(tool.store.claim(&done));
    tool.store
        .finish(&done, crate::How::done("Planned."))
        .unwrap();
    assert!(
        tool.store.get(&done).is_none() && tool.store.ended(&done).is_some(),
        "{job:?}"
    );
    let more = ask_in(&tool, &format!("task-{done}"), "schedule", later.clone(), 1);
    assert_ne!(more["isError"], true, "{more}");
    let left = more["structuredContent"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    // Cancelled after it answered: what it left goes, and it starts no more.
    let stopped = ask(&tool, "cancel", json!({"id": done}), 0);
    assert_ne!(stopped["isError"], true, "{stopped}");
    assert!(tool.store.get(&left).is_none(), "its schedule went with it");
    let refused = ask_in(&tool, &format!("task-{done}"), "schedule", later, 1);
    assert_eq!(refused["isError"], true, "{refused}");
}

/// A subagent's description, as Agent's, is what `list` shows of it.
#[test]
fn a_subagents_description_is_listed() {
    let (_dir, tool) = tool("described", CAPS);
    let started = ask(
        &tool,
        "task",
        json!({"description": "Find sources", "prompt": "Find three sources on tides."}),
        0,
    );
    assert_ne!(started["isError"], true, "{started}");
    let listed = &ask(&tool, "list", json!({}), 0)["structuredContent"]["jobs"][0];
    assert_eq!(listed["description"], "Find sources", "{listed}");
    let long = "x".repeat(limits().description_max + 1);
    let refused = ask(
        &tool,
        "task",
        json!({"description": long, "prompt": "Go."}),
        0,
    );
    assert_eq!(refused["isError"], true, "{refused}");
}

/// Each job a call makes says the number, the call and the conversation it
/// was made by, and whether it's the owner's: only what the call's
/// harness said, and a schedule never as the owner's.
#[test]
fn a_job_says_what_made_it() {
    let caps = Caps {
        subagents: 10,
        ..CAPS
    };
    let (_dir, tool) = tool("made", caps);
    let called = |name: &str, arguments: Value, meta: Value| {
        let mut said = json!({"link.local/thread": "telegram:42"});
        for (key, value) in meta.as_object().unwrap() {
            said[key] = value.clone();
        }
        let line = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": name, "arguments": arguments, "_meta": said}});
        answer(&tool, &line.to_string()).unwrap()["result"].clone()
    };
    let kept = |answer: &Value| {
        let id = answer["structuredContent"]["id"].as_str().expect("made");
        tool.store.get(id).unwrap()
    };
    let task = json!({"prompt": "Draft it."});
    let numbered = json!({"link.local/standing": "owner", "link.local/number": 7,
        "link.local/call": "12"});
    let job = kept(&called("task", task.clone(), numbered.clone()));
    assert_eq!((job.number, job.owners), (Number(7), true));
    let made = job.made.clone().unwrap();
    assert_eq!(
        (made.thread.as_str(), made.call.as_str()),
        ("telegram:42", "12")
    );
    assert_eq!(made.job, job.id);
    assert_eq!(job.firing().made, Some(made));
    assert_eq!(job.firing().number, Number(7));

    // A message to it says its own call.
    let message = json!({"id": job.id, "message": "More."});
    let message = kept(&called("message", message, numbered.clone()));
    assert_eq!(message.thread, job.thread);
    assert_eq!(message.made.unwrap().job, message.id);

    // A schedule keeps what made it, and its firing takes its own number.
    let later = json!({"prompt": "Later.", "cron": "0 0 1 1 *"});
    let later = kept(&called("schedule", later, numbered));
    assert_eq!((later.number, later.owners), (Number(7), false));
    assert_eq!(later.firing().number, Number::default());
    assert!(later.made.is_some() && later.occurrence.is_some());

    // Said by nobody: the lowest number, and no call. One whose turn names
    // a sender isn't the owner's, whatever it stands as.
    let others =
        json!({"link.local/standing": "owner", "link.local/from": "schedule:aaaaaaaaaaa1"});
    let job = kept(&called("task", task.clone(), others));
    assert_eq!((job.number, job.owners), (Number::default(), false));
    assert_eq!(job.made, None);

    // The owner's own command is theirs, and in no harness's log.
    let own = json!({"link.local/standing": "owner", "link.local/number": 8,
        "link.local/call": "owner-cli:one"});
    let job = kept(&called("task", task.clone(), own));
    assert_eq!((job.number, job.owners, job.made), (Number(8), true, None));

    let refused = called("task", task, json!({"link.local/number": "soon"}));
    assert_eq!(refused["isError"], true, "{refused}");
}

/// A message goes to a subagent of this conversation's that wasn't
/// cancelled, and to nothing else.
#[test]
fn a_message_reaches_only_this_conversations_subagents() {
    let (_dir, tool) = tool("message", CAPS);
    let started = ask(&tool, "task", json!({"prompt": "Draft it."}), 0);
    let id = started["structuredContent"]["id"].as_str().unwrap();
    let message = json!({"id": id, "message": "More."});
    let elsewhere = ask_in(&tool, "telegram:43", "message", message.clone(), 0);
    assert_eq!(elsewhere["isError"], true, "{elsewhere}");
    let sent = ask(&tool, "message", message.clone(), 0);
    assert_ne!(sent["isError"], true, "{sent}");
    assert!(tool.store.cancel(id).unwrap());
    let refused = ask(&tool, "message", message, 0);
    assert!(refused.to_string().contains("was cancelled"), "{refused}");
}
