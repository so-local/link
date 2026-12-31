//! What a teammate is told of its message that this agent couldn't finish.

use super::*;
use link_connection_contract::acp::fake::{self, Turn};
use link_connection_contract::{AnswerTo, Fired, Firing};
use link_model_contract::chat::Failure;
use link_model_contract::chat::refusal::{Keyed, Refusal};

const TEAM: &str = "schema = 1\nid = \"t4m9q2x7k1ab\"\nname = \"research\"\n[member.main]\n\
     id = \"a1b2c3d4e5f6\"\nservice = \"service:s1s2s3s4s5s6\"\n[member.writer]\n\
     id = \"g7h8j9k0m1n2\"\nservice = \"service:s7s8s9s0s1s2\"\n";

/// What came of a teammate's message whose turn went as `turn`, and what a
/// teammate of the same owner (`owners`) is told of a failure.
fn handed(
    name: &str,
    turn: fn() -> Turn,
    owners: bool,
) -> Result<Fired, link_sandbox_binding::Failure> {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let dir = link_test_kit::TempDir::new(name);
        std::fs::create_dir_all(dir.join("teams")).unwrap();
        std::fs::write(dir.join("teams/research.toml"), TEAM).unwrap();
        let harness = fake::serve_script(move |_| turn(), |_| Vec::new(), |_| {}).await;
        let mut way_in = Fake::way_in_at(&dir, &harness.endpoint);
        way_in.endpoint.identity.agent = "a1b2c3d4e5f6".into();
        way_in.terms.me.agent = "a1b2c3d4e5f6".into();
        way_in.endpoint.keyed = Some(Keyed {
            provider: "openai".into(),
            model: "gpt-6.2-sol".into(),
            agent: "main".into(),
        });
        let message = Firing {
            thread: "agent-g7h8j9k0m1n2".into(),
            from: "agent:g7h8j9k0m1n2".into(),
            text: "Draft it.".into(),
            answer: AnswerTo::Nowhere,
            hops: 1,
            standing: link_connection_contract::access::Standing::Owner,
            ..Firing::default()
        };
        way_in.fire(message).await.map_err(|err| {
            way_in
                .told_teammate(err, owners)
                .downcast()
                .expect("a teammate is told in the way in's words")
        })
    })
}

fn refused() -> Turn {
    let mut refusal = Refusal::new(Failure::Unauthorized, Default::default());
    refusal.said = Some("Incorrect API key provided: sk-live-secret".into());
    Turn::Refused(
        Vec::new(),
        String::new(),
        link_connection_contract::acp::Failed {
            why: "401: Incorrect API key provided: sk-live-secret".into(),
            refusal,
            answered: false,
        },
    )
}

/// A teammate of the same owner is told that this agent's key was refused
/// and what fixes it, never what its provider said. Another owner's is told
/// only that it can't answer.
#[test]
fn a_teammate_is_told_a_refused_key() {
    let owners = handed("teammate-refused", refused, true).unwrap_err();
    for word in ["OpenAI", "OPENAI_API_KEY", "--agent main"] {
        assert!(owners.error.contains(word), "{word}: {}", owners.error);
    }
    assert!(!owners.error.contains("sk-live"), "{}", owners.error);
    // Told at once: trying it again changes nothing.
    assert_eq!(owners.why, link_sandbox_binding::Why::Refused);
    let others = handed("teammate-others", refused, false).unwrap_err();
    assert_eq!(others.error, "This agent can't answer now.");
}

/// What another failure said may quote a provider: the teammate is sent to
/// the log that has it.
#[test]
fn a_teammate_is_sent_to_the_log_of_a_failure() {
    let failed = || Turn::Declined("500: token sk-live-secret".into());
    let owners = handed("teammate-failed", failed, true).unwrap_err();
    assert_eq!(owners.why, link_sandbox_binding::Why::Failed);
    assert!(
        owners.error.contains("lnk agent log show"),
        "{}",
        owners.error
    );
    let others = handed("teammate-failed-others", failed, false).unwrap_err();
    for told in [owners.error, others.error] {
        assert!(!told.contains("sk-live"), "{told}");
    }
}

/// A turn stopped before it finished says so, with what it said until then.
#[test]
fn a_stopped_turn_says_it_was() {
    let fired = handed("teammate-stopped", || Turn::Stopped("Half".into()), true).unwrap();
    assert_eq!((fired.answer.as_str(), fired.stopped), ("Half", true));
    let whole = || Turn::once(std::future::ready("Done.".into()));
    assert!(!handed("teammate-done", whole, true).unwrap().stopped);
}
