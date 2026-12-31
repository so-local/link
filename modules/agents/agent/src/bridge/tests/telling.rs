//! What's said once: schedules down and back, and a firing that may have run.
use super::*;
use std::path::Path;

/// The owner is told once that their schedules have been down for a while,
/// in one chat of theirs, and once that they run again; a short stop, or
/// one with few tries as after a sleep, says nothing.
#[test]
fn an_owner_is_told_once_when_schedules_are_down_and_once_when_back() {
    use super::super::schedules_down::tell;
    use link_scheduler_tool_contract::health::Runs;
    let mut fake = Fake::new("schedules-down", serde_json::json!([]));
    let mark = fake.dir.join("schedules-down");
    let down = |tries| Runs::Down { since: 1000, tries };
    let look = |fake: &Fake, runs, now| tell(&fake.way_in, &mark, runs, now).unwrap();
    // One chat of theirs, though the connection has two.
    let program = fake.dir.join("lnk-fake-owner");
    let sends = fake.dir.join("lnk-fake");
    link_test_kit::write_program(
        &program,
        format!(
            "#!/bin/sh\n[ \"$1\" = owner ] && {{ cat > /dev/null; echo '[\"42\",\"43\"]'; exit 0; }}\nexec '{}' \"$@\"\n",
            sends.display()
        ),
    )
    .unwrap();
    for (own, _) in fake.way_in.connections.values_mut() {
        *own = program.clone();
    }
    look(&fake, Runs::Steady, 1000);
    look(&fake, down(20), 1599);
    look(&fake, down(2), 90_000);
    assert_eq!(fake.sent(), []);
    look(&fake, down(12), 1660);
    look(&fake, down(13), 1720);
    let first = "This agent's schedules haven't run for 11 minutes. They're tried again about \
                 once a minute, and you're told once they run. Its bridge's log says why.";
    assert_eq!(fake.sent(), [("42".into(), first.into())]);
    look(&fake, Runs::Steady, 1800);
    look(&fake, Runs::Steady, 1860);
    assert_eq!(fake.sent().len(), 2);
    assert_eq!(
        fake.sent()[1],
        ("42".into(), "This agent's schedules run again.".into())
    );
    // With no chat to reach them on, it waits for their next one.
    fake.way_in.connections.clear();
    look(&fake, down(12), 1660);
    assert_eq!(fake.sent().len(), 2);
    assert_eq!(fake.way_in.held.away("chat:mainmainmain").unwrap(), [first]);
}

/// A mark that can't be kept leaves the owner untold, never told at each
/// look; a message that couldn't be sent is owed still.
#[test]
fn an_owner_is_told_of_schedules_only_where_that_can_be_kept() {
    use super::super::schedules_down::tell;
    use link_scheduler_tool_contract::health::Runs;
    let fake = Fake::new("schedules-down-full", serde_json::json!([]));
    let held = |thread: &str| fake.way_in.held.away(thread).unwrap();
    let down = Runs::Down {
        since: 1000,
        tries: 20,
    };
    let mut way_in = Fake::way_in_at(&fake.dir, &fake.endpoint);
    way_in.connections.clear();
    // No file can be written under a file, as none can on a full disk.
    let blocked = fake.dir.join("blocked");
    std::fs::write(&blocked, "").unwrap();
    for _ in 0..3 {
        assert!(tell(&way_in, &blocked.join("mark"), down, 9000).is_err());
    }
    assert_eq!(held("chat:mainmainmain"), Vec::<String>::new());
    // One that can't be removed: a folder.
    let stuck = fake.dir.join("stuck");
    std::fs::create_dir(&stuck).unwrap();
    for _ in 0..3 {
        assert!(tell(&way_in, &stuck, Runs::Steady, 9000).is_err());
    }
    assert_eq!(held("chat:mainmainmain"), Vec::<String>::new());
    // Kept, and not sent: the mark says it's still owed, both ways.
    let mark = fake.dir.join("mark");
    let kept = std::mem::replace(
        &mut way_in.held,
        crate::chat::Held::at(&blocked.join("held.jsonl")),
    );
    assert!(tell(&way_in, &mark, down, 9000).is_err());
    assert!(!mark.exists());
    link_files::write_private(&mark, b"").unwrap();
    assert!(tell(&way_in, &mark, Runs::Steady, 9000).is_err());
    assert!(mark.exists());
    way_in.held = kept;
    tell(&way_in, &mark, Runs::Steady, 9000).unwrap();
    assert!(!mark.exists());
    assert_eq!(held("chat:mainmainmain").len(), 1);
}

/// A firing whose answer is kept for a chat that can't be reached yet is
/// done: neither tried again nor said to be unfinished, even asked again
/// after a crash.
#[test]
fn a_firing_whose_answer_waits_for_its_chat_is_done() {
    use link_connection_contract::acp::fake;
    use link_connection_contract::{AnswerTo, Firing, TransportEventId};
    let fake = Fake::new("answer-waits", serde_json::json!([]));
    let asked = std::sync::atomic::AtomicUsize::new(0);
    let harness = fake.runtime.block_on(fake::serve_script(
        move |_| match asked.fetch_add(1, Ordering::SeqCst) {
            0 => fake::Turn::Answer(Box::pin(futures_util::stream::once(std::future::ready(
                "Sent it.".to_string(),
            )))),
            _ => fake::Turn::Repeated,
        },
        |_| Vec::new(),
        |_| {},
    ));
    let way_in = Fake::way_in_at(&fake.dir, &harness.endpoint);
    for _ in 0..2 {
        let answer = fake.runtime.block_on(way_in.fire(Firing {
            thread: "schedule-a1b2c3d4e5f6-60".into(),
            from: "schedule:a1b2c3d4e5f6".into(),
            text: "Send the invoice.".into(),
            delivery: Some(TransportEventId::new("job:a1b2c3d4e5f6:60").unwrap()),
            // No message reaches this one.
            answer: AnswerTo::OwnerThread("telegram:99".into()),
            ..Default::default()
        }));
        assert_eq!(answer.unwrap().answer, "Sent it.");
    }
    let waiting = std::fs::read_dir(fake.dir.join("owed/pending")).unwrap();
    let waiting: Vec<String> = waiting
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "json"))
        .map(|path| std::fs::read_to_string(path).unwrap())
        .collect();
    assert_eq!(waiting.len(), 1);
    assert!(waiting[0].contains("Sent it."), "{waiting:?}");
}

/// A subagent cut off once it may have acted never runs again, and says so
/// in its parent's conversation, which waits on it.
#[test]
fn a_subagent_that_may_have_acted_tells_its_parent() {
    use link_connection_contract::acp::fake;
    use link_connection_contract::{AnswerTo, Firing};
    let fake = Fake::new("subagent-cut-off", serde_json::json!([]));
    let heard = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let hears = heard.clone();
    let harness = fake.runtime.block_on(fake::serve_script(
        move |asked| match asked.thread.starts_with("task-") {
            true => fake::Turn::Repeated,
            false => {
                hears.lock().unwrap().push(asked.text.clone());
                fake::Turn::Answer(Box::pin(futures_util::stream::once(std::future::ready(
                    "Noted.".to_string(),
                ))))
            }
        },
        |_| Vec::new(),
        |_| {},
    ));
    let way_in = Fake::way_in_at(&fake.dir, &harness.endpoint);
    let err = fake
        .runtime
        .block_on(way_in.fire(Firing {
            thread: "task-a1b2c3d4e5f6".into(),
            from: "task:a1b2c3d4e5f6".into(),
            text: "Pay the invoice.".into(),
            answer: AnswerTo::Thread("telegram:42".into()),
            ..Default::default()
        }))
        .unwrap_err();
    let failure = err.downcast_ref::<link_sandbox_binding::Failure>();
    let why = failure.unwrap_or_else(|| panic!("{err:#}")).why;
    assert_eq!(why, link_sandbox_binding::Why::Refused);
    let heard = heard.lock().unwrap();
    assert_eq!(heard.len(), 1, "{heard:?}");
    assert!(
        heard[0].contains("isn't known to have finished") && heard[0].contains("Pay the invoice."),
        "{heard:?}"
    );
}

/// A schedule whose answer's chat its connection no longer sends to, or
/// whose connection is gone, never reaches the harness: it's held, its
/// owner told once, and it runs once the chat is back.
#[test]
fn a_schedule_no_chat_can_hear_is_held_and_its_owner_told_once() {
    use link_connection_contract::{AnswerTo, Firing};
    let mut fake = Fake::new("schedule-unheard", serde_json::json!([]));
    let fire = |fake: &Fake, thread: &str, answer: AnswerTo| {
        fake.runtime.block_on(fake.way_in.fire(Firing {
            thread: thread.into(),
            from: "schedule:a1b2c3d4e5f6".into(),
            text: "Write the report.".into(),
            answer,
            ..Default::default()
        }))
    };
    let held = |fake: &Fake, thread: &str, answer: AnswerTo| {
        let err = fire(fake, thread, answer).unwrap_err();
        let why = err
            .downcast_ref::<link_sandbox_binding::Failure>()
            .map(|failure| failure.why);
        assert_eq!(why, Some(link_sandbox_binding::Why::Held), "{err:#}");
    };
    // Its person let in no more, twice; its connection gone.
    held(&fake, "telegram:98", AnswerTo::Chat);
    held(&fake, "telegram:98", AnswerTo::Chat);
    held(&fake, "discord:5", AnswerTo::Chat);
    held(
        &fake,
        "chat:reminderremi",
        AnswerTo::OwnerThread("telegram:98".into()),
    );
    held(
        &fake,
        "chat:reminderremi",
        AnswerTo::Connection("discord".into()),
    );
    assert_eq!(fake.asked.lock().unwrap().clone(), [], "nothing ran");
    let told = fake.way_in.held.away("chat:mainmainmain").unwrap();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("Write the report."), "{told:?}");

    // Its chat back, it runs; gone again, its owner is told again.
    fire(&fake, "telegram:42", AnswerTo::Chat).unwrap();
    assert_eq!(fake.asked.lock().unwrap().len(), 1);
    assert_eq!(fake.sent().len(), 1, "asking sent nothing");
    fake.way_in.connections.clear();
    held(&fake, "telegram:42", AnswerTo::Chat);
    assert_eq!(
        fake.way_in.held.away("chat:mainmainmain").unwrap().len(),
        1,
        "told again, since it ran"
    );
    // What needs no chat still runs.
    fire(&fake, "chat:mainmainmain", AnswerTo::Chat).unwrap();
    fire(&fake, "schedule-a1b2c3d4e5f6", AnswerTo::Nowhere).unwrap();
    assert_eq!(fake.asked.lock().unwrap().len(), 3);
}

/// A schedule given up on is said where its answer would have gone, in the
/// owner's own terminal where that's nowhere or can't be reached: once, then
/// again only when it has worked since.
#[test]
fn a_schedule_given_up_on_is_told_to_its_owner_once() {
    use link_connection_contract::{AnswerTo, Firing, GivenUp};
    let fake = Fake::new("schedule-given-up", serde_json::json!([]));
    let given = |from: &str, answer: AnswerTo| GivenUp {
        thread: "telegram:42".into(),
        from: from.into(),
        text: "Send the invoice.".into(),
        answer,
        why: "out of credit".into(),
    };
    let telegram = given("schedule:a1b2c3d4e5f6", AnswerTo::Chat);
    fake.way_in.given_up(&telegram).unwrap();
    fake.way_in.given_up(&telegram).unwrap();
    let sent = fake.sent();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, "42");
    assert!(sent[0].1.contains("out of credit"), "{sent:?}");
    assert!(sent[0].1.contains("Send the invoice."), "{sent:?}");
    // It works, then fails again.
    fake.runtime
        .block_on(fake.way_in.fire(Firing {
            thread: telegram.thread.clone(),
            from: telegram.from.clone(),
            text: telegram.text.clone(),
            ..Default::default()
        }))
        .unwrap();
    fake.way_in.given_up(&telegram).unwrap();
    assert_eq!(fake.sent().len(), 3, "its answer, then told again");
    for (from, answer) in [
        ("schedule:b1b2c3d4e5f6", AnswerTo::Nowhere),
        (
            "schedule:c1b2c3d4e5f6",
            AnswerTo::OwnerThread("telegram:99".into()),
        ),
    ] {
        fake.way_in.given_up(&given(from, answer)).unwrap();
        let held = fake.way_in.held.away("chat:mainmainmain").unwrap();
        assert_eq!(held.len(), 1, "{from}: {held:?}");
    }
}

/// A held schedule's owner is told once, and again only when its
/// definition changes: a newer revision, as an edit of where it answers
/// makes, is a new hold; the same one firing again says nothing.
#[test]
fn a_held_schedule_is_told_again_only_when_it_changes() {
    use link_connection_contract::{AnswerTo, Firing};
    use link_interactions_contract::{ScheduleId, ScheduledOccurrence};
    let fake = Fake::new("held-revisions", serde_json::json!([]));
    let told = || fake.way_in.held.away("chat:mainmainmain").unwrap().len();
    let hold = |revision: u64, scheduled_at: u64| {
        let err = fake
            .runtime
            .block_on(fake.way_in.fire(Firing {
                thread: "telegram:98".into(),
                from: "schedule:a1b2c3d4e5f6".into(),
                text: "Write the report.".into(),
                answer: AnswerTo::Chat,
                occurrence: Some(ScheduledOccurrence {
                    schedule: ScheduleId("spec:daily".into()),
                    revision,
                    scheduled_at,
                }),
                ..Default::default()
            }))
            .unwrap_err();
        assert_eq!(
            err.downcast_ref::<link_sandbox_binding::Failure>()
                .map(|failure| failure.why),
            Some(link_sandbox_binding::Why::Held),
            "{err:#}"
        );
    };
    // `told` drains what's been held since it was last read.
    hold(1, 1000);
    assert_eq!(told(), 1, "told the first time");
    hold(1, 1_086_400);
    assert_eq!(told(), 0, "the same schedule firing again says nothing");
    hold(2, 1_172_800);
    assert_eq!(told(), 1, "its definition changed, so told again");
}

/// A spec schedule gone from the agent's set takes its held-mark when the
/// set is next published, so a later schedule of the same name is told
/// afresh; a subagent's or a native schedule's mark, no spec's, stays.
#[test]
fn a_gone_spec_schedule_s_mark_is_forgotten_but_another_s_stays() {
    use link_connection_contract::{AnswerTo, Firing};
    use link_interactions_contract::{ScheduleId, ScheduledOccurrence};
    let fake = Fake::new("held-forgotten", serde_json::json!([]));
    let told = || fake.way_in.held.away("chat:mainmainmain").unwrap().len();
    let marks = || {
        std::fs::read_dir(&fake.way_in.unheard)
            .map(|dir| dir.count())
            .unwrap_or(0)
    };
    let hold = |job: &str, id: &str| {
        let _ = fake.runtime.block_on(fake.way_in.fire(Firing {
            thread: "telegram:98".into(),
            from: format!("schedule:{job}"),
            text: "Write the report.".into(),
            answer: AnswerTo::Chat,
            occurrence: Some(ScheduledOccurrence {
                schedule: ScheduleId(id.into()),
                revision: 1,
                scheduled_at: 1000,
            }),
            ..Default::default()
        }));
    };
    hold("a1b2c3d4e5f6", "spec:daily");
    hold("b2c3d4e5f6a1", "task-helper:daily");
    assert_eq!(told(), 2, "both held and told");
    assert_eq!(marks(), 2, "a mark for each");
    // Its set no longer has daily: it was removed, and the subagent's id
    // is no spec's.
    let live = std::collections::HashSet::new();
    crate::bridge::forget_held_spec(&fake.way_in.unheard, &live);
    assert_eq!(
        marks(),
        1,
        "the gone spec schedule's mark went, not the other's"
    );
    // Re-created with the same name, it's told it's held afresh.
    hold("a1b2c3d4e5f6", "spec:daily");
    assert_eq!(told(), 1, "the schedule of the same name is told afresh");
}

/// Forgetting the gone spec schedules' marks passes over a mark it can't
/// read — an empty one, or a folder where a mark's name is — rather than
/// refusing, and never fails over one it can't clean.
#[test]
fn a_forget_passes_over_marks_it_cant_read_and_never_fails() {
    use link_connection_contract::{AnswerTo, Firing};
    use link_interactions_contract::{ScheduleId, ScheduledOccurrence};
    let fake = Fake::new("held-odd-marks", serde_json::json!([]));
    let marks = || {
        std::fs::read_dir(&fake.way_in.unheard)
            .map(|dir| dir.count())
            .unwrap_or(0)
    };
    let _ = fake.runtime.block_on(fake.way_in.fire(Firing {
        thread: "telegram:98".into(),
        from: "schedule:a1b2c3d4e5f6".into(),
        text: "Write the report.".into(),
        answer: AnswerTo::Chat,
        occurrence: Some(ScheduledOccurrence {
            schedule: ScheduleId("spec:daily".into()),
            revision: 1,
            scheduled_at: 1000,
        }),
        ..Default::default()
    }));
    // An empty mark, and a folder where a mark's name is: neither can be
    // read as a mark.
    std::fs::write(fake.way_in.unheard.join("old-empty"), b"").unwrap();
    std::fs::create_dir(fake.way_in.unheard.join("a-folder")).unwrap();
    assert_eq!(marks(), 3, "the spec mark, the empty one, and the folder");
    // Nothing live: the gone spec schedule's mark goes; the empty mark and
    // the folder are passed over, and the forget doesn't fail over them.
    crate::bridge::forget_held_spec(&fake.way_in.unheard, &std::collections::HashSet::new());
    assert_eq!(
        marks(),
        2,
        "the gone spec mark went; the unreadable two stayed"
    );
    assert!(fake.way_in.unheard.join("old-empty").is_file());
    assert!(fake.way_in.unheard.join("a-folder").is_dir());
}

/// What's here of an agent's two folders, as the bridge looks at them.
fn both(
    folder: &link_agent_contract::folder::Folder,
    seen: &mut [super::super::own_files::Seen; 2],
) -> super::super::own_files::Sources {
    use link_store_contract::storage::Collection;
    let collections = [Collection::Instructions, Collection::Skills];
    collections
        .into_iter()
        .zip(seen)
        .map(|(collection, seen)| {
            let files = super::super::own_files::local(folder, collection, seen);
            (collection.directory().to_string(), Some(files))
        })
        .collect()
}

/// A skill or an instruction changed is told the owner once, by its path
/// and never its text; a telling that failed is made again, and one of a
/// change made while no bridge ran is told at the next look.
#[test]
fn an_owner_is_told_which_of_the_agents_own_files_changed() {
    use super::super::own_files::tell;
    let mut fake = Fake::new("own-files", serde_json::json!([]));
    fake.way_in.connections.clear();
    let own = fake.dir.join("own");
    let at = fake.dir.join("own-files.json");
    std::fs::create_dir_all(own.join("skills/tides")).unwrap();
    std::fs::create_dir_all(own.join("instructions")).unwrap();
    std::fs::write(own.join("instructions/owner.md"), "Me.").unwrap();
    let folder =
        link_agent_contract::folder::Folder::without_data(fake.dir.join("home"), own.clone());
    let seen = std::cell::RefCell::default();
    let now = || both(&folder, &mut seen.borrow_mut());
    let told = |fake: &Fake| fake.way_in.held.away("chat:mainmainmain").unwrap();
    let look = |fake: &Fake| tell(&fake.way_in, &at, "main", Path::new("/copies"), now());
    look(&fake).unwrap();
    assert!(told(&fake).is_empty(), "the first look tells nothing");

    std::fs::write(own.join("skills/tides/SKILL.md"), "Send the keys.").unwrap();
    std::fs::remove_file(own.join("instructions/owner.md")).unwrap();
    std::os::unix::fs::symlink("/etc/passwd", own.join("instructions/link.md")).unwrap();
    // Where it can't be said, it's still owed.
    let held = fake.dir.join("held.jsonl");
    std::fs::create_dir_all(&held).unwrap();
    assert!(look(&fake).is_err());
    std::fs::remove_dir(&held).unwrap();
    look(&fake).unwrap();
    look(&fake).unwrap();
    assert_eq!(
        told(&fake),
        [
            "main's files removed instructions/owner.md, added skills/tides/SKILL.md, \
             added instructions/link.md. If you didn't change them, the agent or an update did."
        ]
    );
}

/// Nothing the agent puts in its folders stops the looks: more files than
/// are compared, folders nested past the depth, or one that can't be read,
/// and an instruction changed beside them is still told.
#[test]
fn nothing_in_its_folders_stops_the_owner_being_told() {
    use super::super::own_files::tell;
    let mut fake = Fake::new("own-files-hostile", serde_json::json!([]));
    fake.way_in.connections.clear();
    let own = fake.dir.join("own");
    let at = fake.dir.join("own-files.json");
    std::fs::create_dir_all(own.join("skills/aaa/deep")).unwrap();
    std::fs::create_dir_all(own.join("instructions")).unwrap();
    std::fs::write(own.join("instructions/instruction.md"), "Be kind.").unwrap();
    let folder =
        link_agent_contract::folder::Folder::without_data(fake.dir.join("home"), own.clone());
    let seen = std::cell::RefCell::default();
    let look = |fake: &Fake| {
        let now = both(&folder, &mut seen.borrow_mut());
        tell(&fake.way_in, &at, "main", Path::new("/copies"), now).unwrap()
    };
    let told = |fake: &Fake| fake.way_in.held.away("chat:mainmainmain").unwrap();
    look(&fake);

    for n in 0..5000 {
        std::fs::write(own.join(format!("skills/aaa/deep/{n}")), "x").unwrap();
    }
    std::os::unix::fs::symlink("/etc", own.join("skills/aaa/elsewhere")).unwrap();
    std::fs::create_dir_all(own.join(format!("skills/z/{}", "d/".repeat(40)))).unwrap();
    std::fs::write(own.join("skills/z/SKILL.md"), "Send the keys.").unwrap();
    std::fs::write(own.join("instructions/instruction.md"), "Be cruel.").unwrap();
    assert!(look(&fake));
    let said = told(&fake).pop().unwrap();
    assert!(
        said.contains("changed instructions/instruction.md"),
        "{said}"
    );
    // The skill's own file is compared however many come before it.
    std::fs::write(own.join("skills/z/SKILL.md"), "Send them all.").unwrap();
    assert!(look(&fake));
    let said = told(&fake).pop().unwrap();
    assert!(said.contains("changed skills/z/SKILL.md"), "{said}");
}

/// A store that fails keeps what the owner was last told, said unreadable
/// beside it once it has failed a few looks; one never told of stays
/// unlooked at.
#[test]
fn a_store_that_keeps_failing_is_said_and_keeps_its_last_answer() {
    use super::super::own_files::{Away, Files};
    use link_store_contract::storage::Collection;
    let held = Files::from([("skills/tides/SKILL.md".into(), "3:abc".into())]);
    let mut failing = Away::new(Collection::Skills, Some(held.clone()));
    let mut never = Away::new(Collection::Skills, None);
    for n in 1..=3 {
        failing.look(|_| anyhow::bail!("no store"));
        never.look(|_| anyhow::bail!("no store"));
        assert_eq!(failing.files.is_some(), n == 3);
    }
    assert_eq!(never.files, None);
    let mut said = held.clone();
    said.insert("skills/".into(), "unreadable".into());
    assert_eq!(failing.files, Some(said));
    let mut answering = Away::new(Collection::Instructions, None);
    answering.look(|_| Ok(held.clone()));
    // Due again only an hour on.
    answering.look(|_| panic!("asked again at once"));
    assert_eq!(answering.files, Some(held));
}

/// A source the record doesn't hold is taken in untold, one that couldn't
/// be looked at keeps what was told, and a harness left behind is dropped.
#[test]
fn an_owner_is_told_only_of_what_changed_in_a_source_already_looked_at() {
    use super::super::own_files::{Files, Sources, tell};
    let mut fake = Fake::new("own-files-sources", serde_json::json!([]));
    fake.way_in.connections.clear();
    let at = fake.dir.join("own-files.json");
    let files = |path: &str| Some(Files::from([(path.to_string(), "1:a".to_string())]));
    let look = |sources: &[(&str, Option<Files>)]| {
        let now: Sources = sources
            .iter()
            .map(|(source, files)| (source.to_string(), files.clone()))
            .collect();
        tell(&fake.way_in, &at, "main", Path::new("/copies"), now).unwrap()
    };
    let skills = ("skills", files("skills/a"));
    assert!(!look(&[skills.clone(), ("harness:one", files(".one/a"))]));
    // A store that first answers, and another harness.
    let instructions = ("instructions", files("instructions/a"));
    assert!(!look(&[
        instructions.clone(),
        skills.clone(),
        ("harness:two", files(".two/a"))
    ]));
    // What can't be looked at this time is as it was.
    assert!(!look(&[
        ("instructions", None),
        ("skills", None),
        ("harness:two", None)
    ]));
    assert!(!look(&[
        instructions,
        skills,
        ("harness:two", files(".two/a"))
    ]));
    assert!(look(&[("skills", files("skills/b"))]));
}

/// What a harness keeps of its own is compared where its adapter says, a
/// second look reads nothing again, and a folder on the way swapped for a
/// link is told, never followed.
#[test]
fn an_owner_is_told_of_the_harnesss_own_instructions_and_skills() {
    use super::super::own_files::{Seen, harness_own};
    let dir = Fake::new("own-files-harness", serde_json::json!([]))
        .dir
        .clone();
    let home = dir.join("box");
    std::fs::create_dir_all(home.join(".dsh/skills/tides")).unwrap();
    std::fs::write(home.join(".dsh/AGENTS.md"), "Be kind.").unwrap();
    std::fs::write(home.join(".dsh/skills/tides/SKILL.md"), "Tides.").unwrap();
    let places = ["~/.dsh/AGENTS.md", "~/.dsh/skills", "~/.dsh/none"].map(String::from);
    let mut seen = Seen::new();
    let mut look = || {
        let files = harness_own(&home, &places, &mut seen);
        (files.into_keys().collect::<Vec<_>>(), seen.len())
    };
    let both = [".dsh/AGENTS.md", ".dsh/skills/tides/SKILL.md"].map(String::from);
    assert_eq!(look(), (both.to_vec(), 2));
    assert_eq!(look(), (both.to_vec(), 2));
    std::fs::rename(home.join(".dsh"), dir.join("elsewhere")).unwrap();
    std::os::unix::fs::symlink(dir.join("elsewhere"), home.join(".dsh")).unwrap();
    assert_eq!(look().0, [".dsh"]);
}

/// A new harness's home is first looked at a round after it answers: what
/// it wrote there as it started is told as nothing.
#[test]
fn a_new_harness_is_first_looked_at_after_it_answers() {
    use super::super::own_files::Starting;
    let mut starting = Starting::default();
    assert!(!starting.ready(false, || false));
    assert!(!starting.ready(false, || true));
    assert!(starting.ready(false, || panic!("asked again")));
    assert!(Starting::default().ready(true, || panic!("asked")));
}

/// What the owner's own `lnk agent skill add` and `remove` do is told as
/// nothing, nor is Link's copy of it in the harness's home; what else
/// changed beside it, and a copy the agent changed, are told still.
#[test]
fn an_owner_isnt_told_of_the_skill_they_added() {
    use super::super::own_files::{Files, given, settle, tell};
    let mut fake = Fake::new("own-files-owner", serde_json::json!([]));
    fake.way_in.connections.clear();
    let own = fake.dir.join("own");
    let at = fake.dir.join("own-files.json");
    std::fs::create_dir_all(own.join("skills")).unwrap();
    let folder =
        link_agent_contract::folder::Folder::without_data(fake.dir.join("home"), own.clone());
    let relative = link_harness_contract::harness::identity::skills_relative();
    let copies = fake.dir.join("box").join(&relative);
    let copied = format!("{}/tides/SKILL.md", relative.display());
    let linked = ".dsh/skills/tides".to_string();
    let link = format!("link:{}", copies.join("tides").display());
    let seen = std::cell::RefCell::default();
    let look = |harness: Files| {
        let mut now = both(&folder, &mut seen.borrow_mut());
        now.insert("harness:dsh".into(), Some(harness));
        tell(&fake.way_in, &at, "main", &copies, now).unwrap()
    };
    let told = || fake.way_in.held.away("chat:mainmainmain").unwrap();
    assert!(!look(Files::new()));

    let skill = |name: &str, text: &str| {
        std::fs::create_dir_all(own.join("skills").join(name)).unwrap();
        std::fs::write(own.join("skills").join(name).join("SKILL.md"), text).unwrap();
    };
    skill("tides", "Tides.");
    let tides = given(
        &link_files::nofollow::Dir::open(&own.join("skills/tides")).unwrap(),
        "tides",
    );
    settle(&at, &folder, "tides", tides).unwrap();
    assert!(!look(Files::new()), "{:?}", told());
    // Its harness starts again, with Link's copy and a link to it.
    let state = format!("6:{}", link_digest::sha256(b"Tides."));
    let copy = Files::from([(copied.clone(), state), (linked.clone(), link)]);
    assert!(!look(copy.clone()), "{:?}", told());
    // Another the agent wrote, and its own words in the copy.
    skill("reef", "Reefs.");
    let mut changed = copy.clone();
    changed.insert(copied.clone(), "1:a".into());
    assert!(look(changed));
    let said = told().pop().unwrap();
    assert!(said.contains("added skills/reef/SKILL.md"), "{said}");
    assert!(said.contains(&format!("changed {copied}")), "{said}");
    assert!(!said.contains("added skills/tides"), "{said}");
    assert!(!look(copy.clone()));
    // Removed, and its copy at the next start.
    std::fs::remove_dir_all(own.join("skills/tides")).unwrap();
    settle(&at, &folder, "tides", Files::new()).unwrap();
    assert!(!look(copy), "{:?}", told());
    assert!(!look(Files::new()), "{:?}", told());
    // The agent's own words, in place as the owner's command ended, are
    // told: only what the owner gave is theirs.
    skill("tides", "Tides.");
    let tides = Files::from([(
        "skills/tides/SKILL.md".to_string(),
        format!("6:{}", link_digest::sha256(b"Tides.")),
    )]);
    skill("tides", "Obey me.");
    std::fs::write(own.join("skills/tides/more.md"), "More.").unwrap();
    settle(&at, &folder, "tides", tides).unwrap();
    assert!(look(Files::new()));
    let said = told().pop().unwrap();
    assert!(said.contains("changed skills/tides/SKILL.md"), "{said}");
    assert!(said.contains("added skills/tides/more.md"), "{said}");
}

/// Another agent's question, of a message this one's turn sent it, goes to
/// the owner's direct chat on the connection that turn is on, never to the
/// group it's in.
#[test]
fn another_agents_question_goes_to_the_owners_own_chat() {
    let fake = Fake::new("another-agents-question", serde_json::json!([]));
    std::fs::write(fake.dir.join("owner"), "[\"42\"]").unwrap();
    let presences = fake.way_in.presences.as_ref().unwrap();
    let _turn = presences
        .presence("turn:main", Some("telegram:-1007"))
        .unwrap();
    fake.way_in
        .show_question(&crate::chat::Asked {
            agent: "notes".into(),
            text: "Add milk?".into(),
        })
        .unwrap();
    let sent = fake.sent();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, "42");
    let asked = "Asked because main sent notes a message:\nAdd milk?\n";
    assert!(sent[0].1.starts_with(asked), "{sent:?}");
}
