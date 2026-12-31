//! A question whose bound review holds all a chat could read as markup,
//! for each connection to prove its chat shows every character of it.
use link_interactions::{delivery::DeliveryEnvelope, sources, *};
use std::time::Duration;

/// A call's arguments holding every markup a chat or CommonMark reads:
/// links titled in each quote style, a reference link and its definition,
/// an image, HTML, entities, escapes, emphasis and runs of backticks.
const HOSTILE: &str = include_str!("fake/review.txt");

/// [`HOSTILE`] as it is, long enough for several messages of any chat, and
/// padded with blanks past any chat's message.
pub fn reviews() -> [String; 4] {
    let long = (0..40)
        .map(|n| format!("{n}: {HOSTILE}"))
        .chain([format!("one line: {}", "[x](y 'z') *\u{60}".repeat(400))])
        .collect();
    let padded = format!("With {}rm -rf{}", " ".repeat(9_000), "\n".repeat(9_000));
    // The longest question a chat is asked, but for the words around it.
    let longest = HOSTILE.repeat((250 << 10) / HOSTILE.len());
    [HOSTILE.into(), long, padded, longest]
}

/// A question to allow `operation`, as it's delivered.
pub fn asked(operation: &str) -> DeliveryEnvelope {
    let wait = Duration::from_secs(600);
    let ask = ALLOW_ONCE;
    let draft = sources::confirmation("run tool mail's send".into(), ask.into(), "1".into(), wait);
    let id = RequestId::new("question-one").expect("an ID");
    DeliveryEnvelope {
        conversation: None,
        delivery: delivery::Delivery {
            id: DeliveryId::new("delivery-one").expect("an ID"),
            request: id.clone(),
            route: "telegram:42".into(),
            surface: "telegram".into(),
        },
        response_code: "abc234".into(),
        question: QuestionSet {
            version: PROTOCOL.current,
            id,
            revision: 1,
            domain: DomainId::new("tool.operation").expect("a domain"),
            requester: sources::requester("sandbox", OWNER, "main-otter").expect("a requester"),
            recipient: sources::owner(),
            title: draft.title,
            questions: draft.questions,
            effect: approval::Effect::ReplyOnly,
            review: Some(approval::PermissionReview {
                capability: "run tool mail's send".into(),
                targets: vec!["main-otter".into()],
                lifetime: ONCE.into(),
                consequences: vec!["Its effects are its own".into()],
                requester_reason: None,
                exact_operation: operation.into(),
            }),
            timeout: sources::timeout(wait),
            created_at: 100,
            expires_at: 700,
        },
    }
}

/// Fails unless `messages`, a chat's of `envelope`, show its question
/// whole: `code`, what each shows in its code blocks, is the question, the
/// one line break a cut was made at aside, and each message says which
/// part it is outside them.
pub fn shown_whole(envelope: &DeliveryEnvelope, messages: &[(String, Vec<String>)]) {
    let question = render::shown(envelope);
    let mut left = question.as_str();
    for part in messages.iter().flat_map(|(_, code)| code) {
        left = left
            .strip_prefix('\n')
            .filter(|_| !left.starts_with(part))
            .unwrap_or(left);
        assert!(!part.trim().is_empty(), "a part shows nothing");
        left = left
            .strip_prefix(part.as_str())
            .unwrap_or_else(|| panic!("not the question's next part: {part:?}, but {left:.200?}"));
    }
    assert_eq!(left, "", "the question's end isn't shown");
    let of = messages.len();
    for (n, (text, code)) in messages.iter().enumerate() {
        let said = code
            .iter()
            .fold(text.clone(), |t, code| t.replacen(code, "", 1));
        let labelled = said.contains(&format!("Part {} of {of}", n + 1));
        assert_eq!(labelled, of > 1, "part {} of {of}: {said}", n + 1);
    }
    let last = &messages.last().expect("a message").0;
    assert!(last.contains(&envelope.response_code), "{last}");
    // Whoever has the code was sent every part before it.
    let early = messages.iter().rev().skip(1);
    assert!(
        early
            .clone()
            .all(|(text, _)| !text.contains(&envelope.response_code))
    );
    assert_eq!(last.contains(&format!("in {of} parts")), of > 1, "{last}");
}

/// What a chat that marks a code block between two lines of three
/// backticks shows as code in `message`: its first fence opens a block
/// and the next ends it, whatever is inside.
pub fn fenced(message: &str) -> Vec<String> {
    let parts: Vec<&str> = message.split("\u{60}\u{60}\u{60}").collect();
    assert!(parts.len() % 2 == 1, "a block is left open: {message}");
    parts
        .iter()
        .skip(1)
        .step_by(2)
        .map(|block| {
            // The mark that keeps a fence in the text from ending the
            // block; one the question held would be written `\u{200b}`.
            let block = block.replace('\u{200b}', "");
            let block = block.strip_prefix('\n').unwrap_or(&block);
            block.strip_suffix('\n').unwrap_or(block).to_owned()
        })
        .collect()
}
