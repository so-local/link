//! What a typed answer comes to, and what a surface may ask.

use super::*;
use crate::approval::EffectState;

/// A choice of two, the first recommended, or anything else.
fn format_item() -> QuestionItem {
    let choice = |id: &str, label: &str, recommended| Choice {
        id: ChoiceId::new(id).unwrap(),
        label: label.into(),
        description: None,
        recommended,
    };
    QuestionItem {
        id: ItemId::new("format").unwrap(),
        prompt: "Which format?".into(),
        answer_shape: AnswerShape::Choice {
            options: vec![
                choice("brief", "Brief", true),
                choice("full", "Full", false),
            ],
            min_selected: 1,
            max_selected: 1,
            allow_other: true,
        },
        default_answer: None,
    }
}

/// An agent's own question, which allows nothing.
fn informs(items: Vec<QuestionItem>) -> QuestionSet {
    let mut question = question("agent", "question", 600);
    question.questions = items;
    question
}

fn typed(open: &Open, text: &str, name: &str) -> anyhow::Result<Said> {
    let value = crate::reply::parse(&open.asked.question, text, false, false, false)?;
    open.answer(person(), value, event(name), Shown::Here)
}

#[test]
fn exact_wording_selection_and_a_persons_words_are_kept() {
    let (_root, questions) = folder("wording");
    let audience = QuestionItem {
        id: ItemId::new("audience").unwrap(),
        prompt: "Audience?".into(),
        answer_shape: AnswerShape::Text {
            max_bytes: 100,
            allow_empty: false,
        },
        default_answer: None,
    };
    let asked = informs(vec![format_item(), audience]);
    let asker = asked.requester.actor.clone();
    let waiting = questions
        .ask(Asked::to_reply(asked, None).unwrap())
        .unwrap();
    let open = questions.find(waiting.code()).unwrap().unwrap();
    let text = "q1: choice 1\nq1: note Keep the detail precise.\n--\n  Two pages, please.\n";
    assert_eq!(typed(&open, text, "one").unwrap(), Said::Counted);
    let ending = waiting.ending().unwrap().unwrap();
    assert_eq!(ending.allows(&open.asked.question), EffectState::None);
    let resolution = ending.resolution(&open.asked.question);
    assert_eq!(resolution.comment.unwrap().text, "  Two pages, please.\n");
    let ItemResult::Answered {
        selections, text, ..
    } = &resolution.items[&ItemId::new("format").unwrap()]
    else {
        panic!("not answered")
    };
    assert_eq!(selections[0].supplied_by, asker);
    assert_eq!(selections[0].selected_by, Some(Actor::Owner));
    assert!(selections[0].choice.recommended);
    assert_eq!(text[0].text, "Keep the detail precise.");
    assert!(matches!(
        resolution.items[&ItemId::new("audience").unwrap()],
        ItemResult::Skipped { .. }
    ));
}

#[test]
fn invalid_answers_leave_the_question_open_and_recommendations_do_not_submit() {
    let (_root, questions) = folder("invalid");
    let asked = Asked::to_reply(informs(vec![format_item()]), None).unwrap();
    let waiting = questions.ask(asked).unwrap();
    let open = questions.find(waiting.code()).unwrap().unwrap();
    for text in ["0", "1,1", "1,2", "other ", "1x", ""] {
        assert!(typed(&open, text, "invalid").is_err(), "{text}");
        assert_eq!(waiting.ending().unwrap(), None, "{text}");
    }
    assert!(crate::reply::parse(&open.asked.question, "", true, false, false).is_err());
    assert_eq!(
        typed(&open, "Keep it short.", "comment").unwrap(),
        Said::Counted
    );
}

#[test]
fn a_timeout_takes_the_fallback_and_never_fills_a_partial_answer() {
    let (_root, questions) = folder("fallback");
    let item = ItemId::new("format").unwrap();
    let mut late = informs(vec![format_item()]);
    late.timeout
        .item_fallbacks
        .insert(item.clone(), Fallback::UseRecommended);
    let mut partial = late.clone();
    late.created_at -= 600;
    late.expires_at -= 600;
    let mut waiting = questions.ask(Asked::to_reply(late, None).unwrap()).unwrap();
    let ending = waiting.wait().unwrap().unwrap();
    assert_eq!(ending.how, How::TimedOut);
    let ItemResult::Answered {
        provenance,
        selections,
        ..
    } = ending.resolution(waiting.asked().question()).items[&item].clone()
    else {
        panic!("no fallback")
    };
    assert!(matches!(provenance, Provenance::TimeoutRecommended { .. }));
    assert_eq!(selections[0].selected_by, None);

    partial.id = RequestId::new("partial").unwrap();
    let waiting = questions
        .ask(Asked::to_reply(partial, None).unwrap())
        .unwrap();
    let open = questions.find(waiting.code()).unwrap().unwrap();
    typed(&open, "Use my earlier preferences.", "partial").unwrap();
    let result = waiting
        .ending()
        .unwrap()
        .unwrap()
        .resolution(&open.asked.question);
    assert_eq!(result.trigger, Trigger::UserSubmission);
    let skipped = |item: &ItemResult| matches!(item, ItemResult::Skipped { .. });
    assert!(result.items.values().all(skipped));
}

/// A yes with a condition, or neither a yes nor a no, allows nothing and
/// closes nothing: a plain answer still counts, from anywhere.
#[test]
fn an_answer_thats_neither_a_yes_nor_a_no_leaves_the_question_open() {
    let (_root, questions) = folder("qualified");
    let waiting = questions.ask(asks("one")).unwrap();
    let open = questions.find(waiting.code()).unwrap().unwrap();
    for (n, text) in [
        "yes but only after another review",
        "Yes, only the drafts",
        "yes please, but only the drafts",
        "yes please?",
        "yes, go ahead but only the drafts",
        "yes ok if it's free",
        "yes, do it 2 times",
        "yes, go ahead Ann",
        "yes, sure, after lunch",
        "yes not ok",
        "yes, go ahead?",
        "only the drafts",
        "what's in it?",
    ]
    .into_iter()
    .enumerate()
    {
        let said = typed(&open, text, &n.to_string()).unwrap();
        assert_eq!(said, Said::Unclear, "{text}");
        assert!(waiting.ending().unwrap().is_none(), "{text}");
        assert!(open.waits().unwrap(), "{text}");
    }
    assert_eq!(typed(&open, "yes", "plain").unwrap(), Said::Counted);
    let late = typed(&open, "yes, but one", "late").unwrap();
    assert!(matches!(late, Said::Ended(_)), "{late:?}");
}

/// A no's words are kept for whoever asked.
#[test]
fn a_no_with_words_refuses_and_keeps_them() {
    let (_root, questions) = folder("refused");
    for (n, text) in ["no, not today", "no thanks", "No.", "no!"]
        .into_iter()
        .enumerate()
    {
        let waiting = questions.ask(asks(&n.to_string())).unwrap();
        let open = questions.find(waiting.code()).unwrap().unwrap();
        typed(&open, text, "one").unwrap();
        let ending = waiting.ending().unwrap().unwrap();
        assert_eq!(ending.allows(&open.asked.question), EffectState::Denied);
        let comment = ending.resolution(&open.asked.question).comment;
        let (_, rest) = text.split_once(' ').unwrap_or((text, ""));
        assert_eq!(
            comment.map(|c| c.text).as_deref(),
            (!rest.is_empty()).then_some(rest),
            "{text}"
        );
    }
}

/// Courtesies after a yes are no condition.
#[test]
fn a_polite_yes_is_a_plain_yes() {
    let (_root, questions) = folder("polite");
    for (n, text) in [
        "yes please",
        "Yes, please!",
        "yes, thanks",
        "yes Thank you.",
        "yes.",
        "Yes!",
        "yes! thanks",
        "yes, go ahead",
        "yes ok",
        "yes, sounds good",
        "yes \u{1f44d}",
        "yes, go ahead \u{1f44d}",
    ]
    .into_iter()
    .enumerate()
    {
        let waiting = questions.ask(asks(&n.to_string())).unwrap();
        let open = questions.find(waiting.code()).unwrap().unwrap();
        typed(&open, text, "one").unwrap();
        let ending = waiting.ending().unwrap().unwrap();
        assert!(ending.is_yes(&open.asked.question), "{text}");
        assert_eq!(ending.confirmed(), Some(true), "{text}");
        assert_eq!(
            ending.resolution(&open.asked.question).comment,
            None,
            "{text}"
        );
    }
}

#[test]
fn a_surface_or_a_draft_can_never_reduce_what_a_permission_shows() {
    let (_root, questions) = folder("surface");
    let waiting = questions.ask(asks("one")).unwrap();
    let open = questions.find(waiting.code()).unwrap().unwrap();
    let mut short = crate::render::text_capabilities();
    short.max_review_bytes = 1;
    assert!(open.shown_on("short", "test", &short).is_err());
    let draft = serde_json::json!({
        "title": "t", "questions": [], "caller_idempotency_key": "k", "owner": "someone",
    });
    assert!(serde_json::from_value::<QuestionDraft>(draft).is_err());
    let domains = crate::render::domains();
    for domain in domains {
        if let Some(parent) = &domain.parent {
            let parent = domains.iter().find(|d| d.id == *parent).unwrap();
            assert_eq!(parent.authorization, domain.authorization);
        }
    }
}

#[test]
fn a_linked_question_file_is_never_followed() {
    let (root, questions) = folder("linked");
    let waiting = questions.ask(asks("one")).unwrap();
    let code = waiting.code().to_string();
    let open = root.join("a1/open");
    let name = std::fs::read_dir(&open)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .find(|name| name.to_string_lossy().ends_with(QUESTION))
        .unwrap();
    let outside = root.join("outside");
    std::fs::rename(open.join(&name), &outside).unwrap();
    std::os::unix::fs::symlink(&outside, open.join(&name)).unwrap();
    assert!(questions.find(&code).is_err());
}

#[test]
fn every_source_domain_and_surface_asks_each_shape_or_refuses_it() {
    use crate::capabilities::{accepts, current_host, sources as registered, surfaces};
    let domains = crate::render::domains();
    let asked: std::collections::BTreeSet<_> =
        domains.iter().flat_map(|d| d.sources.clone()).collect();
    assert_eq!(
        registered()
            .iter()
            .map(|s| s.id.clone())
            .collect::<std::collections::BTreeSet<_>>(),
        asked
    );
    let choice = |max| {
        let AnswerShape::Choice { options, .. } = format_item().answer_shape else {
            unreachable!()
        };
        AnswerShape::Choice {
            options,
            min_selected: 1,
            max_selected: max,
            allow_other: true,
        }
    };
    let shapes = [
        AnswerShape::Confirmation,
        AnswerShape::Text {
            max_bytes: 1000,
            allow_empty: false,
        },
        choice(1),
        choice(2),
    ];
    let host = current_host().unwrap();
    let mut cells = 0;
    for declared in surfaces().iter().filter(|s| s.on.contains(&host)) {
        assert!(!declared.inline);
        for domain in domains {
            for source in &domain.sources {
                for (n, shape) in shapes.iter().enumerate() {
                    let (_root, questions) = folder("matrix");
                    let mut set = question(source.as_str(), domain.id.as_str(), 600);
                    set.questions[0].answer_shape = shape.clone();
                    if domain.authorization {
                        let mut bound = asks("matrix").question;
                        let review = bound.review.take().unwrap();
                        let operation = sources::operation(
                            source.clone(),
                            PAYLOAD,
                            &review,
                            Scope::OperationOnce,
                        )
                        .unwrap();
                        set.effect = Effect::Authorize(Box::new(operation));
                        set.review = Some(review);
                    }
                    let asked = questions.ask(Asked::of_call(set, call("matrix")));
                    if !accepts(source, shape) {
                        assert!(asked.is_err(), "unsupported source shape was asked");
                        continue;
                    }
                    let waiting = asked.unwrap();
                    let open = questions.find(waiting.code()).unwrap().unwrap();
                    open.shown_on(CHAT, "telegram", &declared.form()).unwrap();
                    let text = ["yes", "Keep it precise", "other A report", "1,2"][n];
                    let value =
                        crate::reply::parse(&open.asked.question, text, false, false, false)
                            .unwrap();
                    open.answer(person(), value, event("e"), Shown::Here)
                        .unwrap();
                    let ending = waiting.ending().unwrap().unwrap();
                    assert_eq!(
                        ending.allows(&open.asked.question),
                        match domain.authorization {
                            true => EffectState::Authorized,
                            false => EffectState::None,
                        }
                    );
                    cells += 1;
                }
            }
        }
    }
    assert!(cells > 0);
}

#[test]
fn native_sets_and_inline_controls_need_a_standalone_fallback() {
    use crate::capabilities::{Host, surface, surfaces};
    assert!(!surface("native", Host::Macos).unwrap().sets);
    assert!(surface("native", Host::Linux).unwrap().sets);
    assert!(surfaces().iter().all(|declared| !declared.inline));
    assert!(surface("website", Host::Linux).is_none());
    assert!(surface("hosted", Host::Macos).is_none());
    let native = surface("native", Host::Linux).unwrap().form();
    assert_eq!(native.max_review_bytes, 32 * 1024);
}
