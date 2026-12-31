//! What a message brings its harness of the owner's stops, and what
//! happens when that starts nothing.

use std::sync::Mutex;

use link_connection_contract::acp::fake::{self, Turn};
use link_connection_contract::acp::{Made, NotStarted, Said};
use link_connection_contract::{AnswerTo, Firing};
use link_interactions::stops::{Change, Holds, News, Number, Stops};
use link_interactions::{Ingress, InputKind};

use super::*;

const ME: &str = "f0e1d2c3b4a5";
const MATE: &str = "g7h8j9k0m1n2";

fn change(dir: &std::path::Path, thread: &str, change: Change) -> News {
    let stops = Stops::of(&dir.join("approvals"), ME).unwrap();
    stops.make().unwrap();
    let by = Ingress {
        actor: link_interactions::sources::owner(),
        route: thread.into(),
        surface: "terminal".into(),
        input_kind: InputKind::Typed,
    };
    stops.change(thread, change, by).unwrap()
}

/// Has teammate [`MATE`] on a team with this agent.
fn teamed(way_in: &mut WayIn) {
    way_in.endpoint.identity.agent = ME.into();
    std::fs::create_dir_all(&way_in.teams).unwrap();
    std::fs::write(
        way_in.teams.join("research.toml"),
        format!(
            "schema = 1\nid = \"t4m9q2x7k1ab\"\nname = \"research\"\n\n[member.main]\nid = \"{ME}\"\nservice = \"service:s1s2s3s4s5s6\"\n\n\
             [member.writer]\nid = \"{MATE}\"\nservice = \"service:s7s8s9s0s1s2\"\n"
        ),
    )
    .unwrap();
}

/// A harness whose turns go as `turn` says, and its way in.
fn harness(fake: &Fake, turn: impl Fn() -> Turn + Send + Sync + 'static) -> (fake::Fake, WayIn) {
    let harness =
        fake.runtime
            .block_on(fake::serve_script(move |_| turn(), |_| Vec::new(), |_| {}));
    let mut way_in = Fake::way_in_at(&fake.dir, &harness.endpoint);
    teamed(&mut way_in);
    (harness, way_in)
}

fn said(harness: &fake::Fake) -> Vec<(String, Said)> {
    let asked = harness.asked.lock().unwrap();
    asked
        .iter()
        .map(|asked| (asked.thread.clone(), asked.said.clone()))
        .collect()
}

fn task(number: Number) -> Firing {
    Firing {
        thread: "task-aaaaaaaaaaa1".into(),
        from: "task:aaaaaaaaaaa1".into(),
        text: "Look.".into(),
        answer: AnswerTo::Thread("telegram:42".into()),
        hops: 1,
        number,
        made: Some(Made {
            thread: "telegram:42".into(),
            call: "12".into(),
            job: "aaaaaaaaaaa1".into(),
        }),
        ..Firing::default()
    }
}

/// A subagent's message keeps its job's number and call, and its answer
/// comes back under the same number: what was stopped since is still
/// after both. Each brings what holds where it goes.
#[test]
fn a_subagents_number_is_its_jobs_there_and_back() {
    let fake = Fake::new("numbered", serde_json::json!([]));
    let number = change(&fake.dir, "telegram:43", Change::Pause).number;
    let paused = change(&fake.dir, "telegram:42", Change::Pause);
    let (harness, way_in) = harness(&fake, || Turn::once(std::future::ready("Done.".into())));
    fake.runtime.block_on(way_in.fire(task(number))).unwrap();
    let said = said(&harness);
    assert_eq!(said.len(), 2);
    let ((_, asked), (chat, answered)) = (&said[0], &said[1]);
    assert_eq!(asked.number, number);
    assert_eq!(asked.made, task(number).made);
    assert_eq!(asked.stops.as_ref().unwrap().number, paused.number);
    assert_eq!(chat, "telegram:42");
    assert_eq!((answered.number, &answered.made), (number, &None));
    assert_eq!(answered.stops, Some(paused));
}

/// What isn't this agent's own work is numbered as it's received.
#[test]
fn a_teammates_message_is_numbered_as_it_comes() {
    let fake = Fake::new("numbered-teammate", serde_json::json!([]));
    let now = change(&fake.dir, "telegram:43", Change::Stop).number;
    let (harness, way_in) = harness(&fake, || Turn::once(std::future::ready("Done.".into())));
    let message = Firing {
        thread: format!("agent-{MATE}"),
        from: format!("agent:{MATE}"),
        text: "Draft it.".into(),
        hops: 1,
        ..Firing::default()
    };
    fake.runtime.block_on(way_in.fire(message)).unwrap();
    assert_eq!(said(&harness)[0].1.number, now);
}

/// Nothing another agent says of a number or of a call is taken from it.
#[test]
fn another_agents_word_on_stops_is_not_taken() {
    let firing = task(Number(u64::MAX)).of_another(true);
    assert_eq!((firing.number, firing.made), (Number::default(), None));
}

/// An agent of another owner's never stands on this one's word, whatever it
/// says: its owner is someone else here.
#[test]
fn another_owners_agent_has_no_owners_word() {
    use link_connection_contract::access::Standing;
    for (same, says, stands) in [
        (true, Standing::Owner, Standing::Owner),
        (false, Standing::Owner, Standing::Member),
        (false, Standing::Stranger, Standing::Stranger),
    ] {
        let firing = Firing {
            standing: says,
            ..Firing::default()
        };
        assert_eq!(firing.of_another(same).standing, stands);
    }
}

/// A message that starts no turn sends no answer anywhere, says why, and
/// gives a teammate back what it counted. Its answer stays owed only when
/// its harness keeps it, until nothing holds it.
#[test]
fn a_message_that_starts_nothing_says_why() {
    for (why, kept) in [
        (NotStarted::NotYet, false),
        (NotStarted::NeverMade, false),
        (NotStarted::Held(Holds::Stopped), false),
        (NotStarted::Held(Holds::Paused), false),
        (NotStarted::Kept(Holds::Paused), true),
        (NotStarted::Unsettled, true),
    ] {
        let fake = Fake::new("starts-nothing", serde_json::json!([]));
        let answer = Mutex::new(why.clone());
        let (harness, mut way_in) = harness(&fake, move || {
            Turn::NotStarted(answer.lock().unwrap().clone())
        });
        way_in.per_day = Some(1);
        let fired = fake.runtime.block_on(way_in.fire(task(Number(3)))).unwrap();
        assert_eq!(fired.not_started, Some(why.clone()));
        assert_eq!(fired.answer, "");
        assert_eq!(said(&harness).len(), 1, "an answer was sent");
        // One a day is all a teammate has, and neither spent it.
        for _ in 0..2 {
            let message = Firing {
                thread: format!("agent-{MATE}"),
                from: format!("agent:{MATE}"),
                text: "Draft it.".into(),
                hops: 1,
                ..Firing::default()
            };
            let fired = fake.runtime.block_on(way_in.fire(message)).unwrap();
            assert_eq!(fired.not_started, Some(why.clone()));
            let owed = way_in.owed_path(&format!("agent-{MATE}"));
            assert_eq!(owed.exists(), kept, "{why:?}");
        }
    }
}
