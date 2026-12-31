//! The folder and the route give the same answers, and the route only
//! those of the agent it was proved for.

use super::*;
use crate::stops::{Change, Number};
use link_test_kit::TempDir;

const AGENT: &str = "mainagent";
const CHAT: &str = "telegram:42";

/// Asks as the route's two ends do, with nothing between them.
fn routed(approvals: &Path, agent: &str, ask: Ask) -> Told {
    let body = serde_json::to_vec(&Request {
        protocol: PROTOCOL.current,
        ask,
    })
    .unwrap();
    read::<Answer>(&serve(approvals, agent, &body), "the route")
        .unwrap()
        .told
}

fn stopped(approvals: &Path, agent: &str) -> News {
    let stops = Stops::of(approvals, agent).unwrap();
    stops.make().unwrap();
    let by = crate::Ingress {
        actor: crate::sources::owner(),
        route: CHAT.into(),
        surface: "telegram".into(),
        input_kind: crate::InputKind::Typed,
    };
    stops.change(CHAT, Change::Stop, by).unwrap()
}

#[test]
fn a_stop_is_heard_and_holds_what_came_before_it() {
    let root = TempDir::new("reached");
    let news = stopped(&root, AGENT);
    let work = |number| Work {
        number,
        owners: true,
    };
    let ask = |work| Ask::Look {
        conversation: CHAT.into(),
        work,
    };
    let before = work(Number(news.stopped.0 - 1));
    for told in [
        routed(&root, AGENT, ask(before)),
        tell(&root, AGENT, ask(before)).unwrap(),
    ] {
        let holds = Some(Holds::Stopped);
        let news = news.clone();
        assert_eq!(told, Told::Looked { holds, news });
    }
    let after = routed(&root, AGENT, ask(work(news.stopped)));
    assert!(matches!(after, Told::Looked { holds: None, .. }));
    // Another agent's isn't stopped by it, and one asked of twice is said
    // twice, in order.
    let ask = Ask::News {
        conversations: vec!["other".into(), CHAT.into()],
    };
    let Told::News { news: both } = routed(&root, AGENT, ask) else {
        panic!("no news")
    };
    assert_eq!(both[0].stopped, Number::default());
    assert_eq!(both[1], news);
    let other = routed(
        &root,
        "another",
        Ask::Look {
            conversation: CHAT.into(),
            work: work(Number::default()),
        },
    );
    assert!(matches!(other, Told::Looked { holds: None, .. }));
}

#[test]
fn a_call_given_up_is_never_made() {
    let root = TempDir::new("reached-give-up");
    let call = Call {
        conversation: Some(CHAT.into()),
        log: "log".into(),
        id: "7".into(),
    };
    let ask = || Ask::GiveUp { call: call.clone() };
    let never = Told::Fate {
        fate: Fate::NotKnown,
    };
    assert_eq!(routed(&root, AGENT, ask()), never);
    let questions = Questions::of(&root, AGENT).unwrap();
    assert!(questions.is_given_up(&call).unwrap());
    let elsewhere = Questions::of(&root, "another").unwrap();
    assert!(!elsewhere.is_given_up(&call).unwrap());
}

#[test]
fn what_cant_be_read_is_refused_and_says_why() {
    let root = TempDir::new("reached-refused");
    for body in [
        &b"{}"[..],
        br#"{"protocol":99,"ask":{"ask":"news","conversations":[]}}"#,
        br#"{"protocol":1,"ask":{"ask":"resume","conversation":"a"}}"#,
    ] {
        let answer: Answer = read(&serve(&root, AGENT, body), "the route").unwrap();
        assert!(matches!(answer.told, Told::Refused { .. }));
    }
}
