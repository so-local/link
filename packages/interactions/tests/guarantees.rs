//! What asking and looking may cost, whatever an agent or another has done
//! before. Each goes through the public interface alone.
//!
//! The costs are counted, never timed. The bytes a thread reads and
//! writes come from Linux's own count of them, and syncs from `strace`.

#![cfg(target_os = "linux")]

use std::path::Path;
use std::time::Duration;

use link_interactions::approval::Effect;
use link_interactions::questions::{Asked, Outcome, Questions};
use link_interactions::reached::{self, Ask};
use link_interactions::stops::{Change, Going, Stops, Work};
use link_interactions::*;
use link_test_kit::TempDir;
use link_test_kit::{deadline::Deadline, env, gate};

link_test_kit::program!(system);

const CHAT: &str = "cli:main";

/// The owner's stop of `chat`.
fn stop(stops: &Stops, chat: &str) {
    let by = Ingress {
        actor: sources::owner(),
        route: chat.into(),
        surface: "test".into(),
        input_kind: InputKind::Typed,
    };
    stops.change(chat, Change::Stop, by).unwrap();
}

/// A question that was asked and settled.
fn asked(questions: &Questions) {
    let question = sources::question(
        sources::requester("agent", "service:m1a2i3n4s5v6", "main").unwrap(),
        sources::owner(),
        DomainId::new("question").unwrap(),
        sources::confirmation(
            "A question".into(),
            "Go on?".into(),
            "k".into(),
            Duration::from_secs(600),
        ),
        Effect::ReplyOnly,
        None,
        now(),
    )
    .unwrap();
    let asked = Asked::to_reply(question, None).unwrap();
    let waiting = questions.ask(asked).unwrap();
    waiting.end(questions::How::CallerLeft).unwrap();
    waiting.settle(Outcome::NoCall).unwrap();
}

/// `count` old conversations of `agent`, each stopped and each with a
/// settled question.
fn history(approvals: &Path, agent: &str, count: usize) {
    let stops = Stops::of(approvals, agent).unwrap();
    stops.make().unwrap();
    let questions = Questions::of(approvals, agent).unwrap();
    for n in 0..count {
        stop(&stops, &format!("cli:old-{n:05}"));
        if n < 100 {
            asked(&questions);
        }
    }
}

/// The bytes this thread has read and written, of any file.
fn moved() -> (u64, u64) {
    let text = std::fs::read_to_string("/proc/thread-self/io").unwrap();
    let of = |name: &str| -> u64 {
        let line = text.lines().find_map(|line| line.strip_prefix(name));
        line.unwrap().trim().parse().unwrap()
    };
    (of("rchar:"), of("wchar:"))
}

/// The bytes one call of `main`'s reads and writes to be looked at, after
/// `before`.
fn one_call(before: impl FnOnce(&Path)) -> (u64, u64) {
    let dir = TempDir::in_memory("call-cost");
    before(dir.path());
    let stops = Stops::of(dir.path(), "main").unwrap();
    let number = stops.make().unwrap().number;
    let work = Work {
        number,
        owners: true,
    };
    let start = moved();
    assert!(matches!(stops.go_out(CHAT, work).unwrap(), Going::Out(_)));
    let end = moved();
    (end.0 - start.0, end.1 - start.1)
}

fn about_the_same(few: (u64, u64), many: (u64, u64), what: &str) {
    assert!(
        many.0 < few.0 + 4096 && many.1 < few.1 + 4096,
        "(read, written) was {few:?} bytes and {many:?} {what}"
    );
}

#[test]
fn a_call_costs_the_same_after_many_conversations() {
    let few = one_call(|dir| history(dir, "main", 10));
    let many = one_call(|dir| history(dir, "main", 200));
    about_the_same(few, many, "after 200 conversations");
}

/// A call that asks nothing leaves nothing behind, so however long a turn
/// or many its chats, the next one pays for none of them.
#[test]
fn calls_that_ask_nothing_leave_nothing() {
    let dir = TempDir::in_memory("calls-left");
    let stops = Stops::of(dir.path(), "main").unwrap();
    let number = stops.make().unwrap().number;
    let call = |chat: &str| {
        let work = Work {
            number,
            owners: true,
        };
        assert!(matches!(stops.go_out(chat, work).unwrap(), Going::Out(_)));
    };
    call(CHAT);
    let kept = kept(dir.path());
    for n in 0..3_000 {
        call(CHAT);
        call(&format!("cli:chat-{n}"));
    }
    assert_eq!(self::kept(dir.path()), kept);
}

/// Every file under `dir`, and its size.
fn kept(dir: &Path) -> std::collections::BTreeMap<std::path::PathBuf, u64> {
    let mut found = std::collections::BTreeMap::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let data = entry.metadata().unwrap();
        match data.is_dir() {
            true => found.extend(kept(&entry.path())),
            false => {
                found.insert(entry.path(), data.len());
            }
        }
    }
    found
}

/// Another agent's work, however much, isn't this one's to pay for.
#[test]
fn a_call_costs_the_same_beside_a_busy_agent() {
    let alone = one_call(|_| ());
    let beside = one_call(|dir| history(dir, "other", 200));
    about_the_same(alone, beside, "beside a busy agent");
}

/// A program in one agent's sandbox can ask its approvals route about as
/// many conversations as it likes, under any name. It pays for that alone.
#[test]
fn a_call_costs_the_same_whatever_a_sandbox_asks_of_its_route() {
    let alone = one_call(|_| ());
    let beside = one_call(|dir| {
        let conversations = (0..20)
            .map(|n| format!("{n}{}", "x".repeat(10_000)))
            .collect();
        let body = serde_json::json!({
            "protocol": reached::PROTOCOL.current,
            "ask": Ask::News { conversations },
        });
        // Refusing some, or all, is as good an answer.
        reached::serve(dir, "other", &serde_json::to_vec(&body).unwrap());
    });
    about_the_same(alone, beside, "after another's sandbox asked");
}

/// The folder a counted program runs in. Run by hand, anywhere else, it
/// does nothing.
const STATE: &str = "state";

/// The syncs, and the locks taken alone, of this program's `measured` run
/// in a folder `ready` made; nothing where `strace` can't run.
fn counted(measured: &str, ready: impl FnOnce(&Path)) -> Option<(usize, usize)> {
    if !gate::program("strace", &["-qq", "true"]) {
        return None;
    }
    let dir = TempDir::new("counted");
    let state = dir.join(STATE);
    std::fs::create_dir(&state).unwrap();
    ready(&state);
    let trace = dir.join("trace");
    let mut command = env::command("strace", &dir);
    command
        .args(["-f", "-e", "trace=fsync,fdatasync,flock", "-o"])
        .arg(&trace)
        .arg(link_secretive::process::program().unwrap())
        .args(["--exact", measured, "--ignored"])
        .current_dir(&state);
    let ran = Deadline::new(measured, Duration::from_secs(60)).output(&mut command);
    let said = String::from_utf8_lossy(&ran.stdout);
    assert!(ran.status.success() && said.contains("1 passed"), "{said}");
    let trace = std::fs::read_to_string(trace).unwrap();
    let count = |name: &str| trace.lines().filter(|line| line.contains(name)).count();
    Some((count("fsync(") + count("fdatasync("), count("LOCK_EX")))
}

#[test]
#[ignore = "a_call_that_asks_nothing_syncs_at_most_once runs it under strace"]
fn measured_call() {
    if !std::env::current_dir().unwrap().ends_with(STATE) {
        return;
    }
    let stops = Stops::of(Path::new("."), "main").unwrap();
    let number = std::fs::read_to_string("number").unwrap().parse().unwrap();
    let work = Work {
        number: link_interactions::stops::Number(number),
        owners: true,
    };
    assert!(matches!(stops.go_out(CHAT, work).unwrap(), Going::Out(_)));
}

#[test]
fn a_call_that_asks_nothing_syncs_at_most_once() {
    let ready = |dir: &Path| {
        let stops = Stops::of(dir, "main").unwrap();
        let number = stops.make().unwrap().number;
        std::fs::write(dir.join("number"), number.0.to_string()).unwrap();
    };
    if let Some((syncs, _)) = counted("measured_call", ready) {
        assert!(syncs <= 1, "one call synced {syncs} times");
    }
}

#[test]
#[ignore = "a_look_for_questions_holds_nobody_up runs it under strace"]
fn measured_look() {
    if !std::env::current_dir().unwrap().ends_with(STATE) {
        return;
    }
    let questions = Questions::of(Path::new("."), "main").unwrap();
    assert!(questions.list().unwrap().is_empty());
}

#[test]
fn a_look_for_questions_holds_nobody_up() {
    let ready = |dir: &Path| history(dir, "main", 1);
    if let Some(counts) = counted("measured_look", ready) {
        assert_eq!(counts, (0, 0), "(syncs, locks taken alone)");
    }
}
