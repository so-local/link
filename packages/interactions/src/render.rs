use crate::{approval::*, constants::*, delivery::*, *};

/// Full text fallback is also a capable form. Never truncate an authorization.
pub fn text_capabilities() -> SurfaceCapabilities {
    crate::capabilities::surface("cli", crate::capabilities::Host::Linux)
        .expect("CLI capability declaration")
        .form()
}

pub fn domains() -> &'static [DomainDescriptor] {
    crate::validation::domains()
}

/// `q` as it reads anywhere, with the time left from now.
pub fn question(q: &QuestionSet) -> String {
    question_at(q, now())
}

/// `q` as it's shown at `now`: what's asked and its arguments, the
/// question, the time left, then who asks and the rest.
pub fn question_at(q: &QuestionSet, now: u64) -> String {
    written(q, None, now, true)
}

/// A question as the surface it's sent to shows it.
pub fn shown(envelope: &DeliveryEnvelope) -> String {
    written(&envelope.question, place(envelope), now(), true)
}

/// [`shown`] without what it asks, for a surface that asks it under this.
pub fn shown_unasked(envelope: &DeliveryEnvelope) -> String {
    written(&envelope.question, place(envelope), now(), false)
}

/// The chat `envelope` was asked in, as the one it's shown on names it.
fn place(envelope: &DeliveryEnvelope) -> Option<String> {
    let asked_in = envelope.conversation.as_deref()?;
    Some(match asked_in == envelope.delivery.route {
        true => "this chat".to_owned(),
        false => clipped(escaped(asked_in)),
    })
}

/// A chat's name, cut short where it's longer than any connection's.
fn clipped(mut name: String) -> String {
    if name.len() > MAX_PLACE_BYTES {
        name.truncate(name.floor_char_boundary(MAX_PLACE_BYTES - 3));
        name.push_str("...");
    }
    name
}

/// The most [`shown`] writes of `q`, whichever chat it was asked in.
pub fn longest(q: &QuestionSet, now: u64) -> usize {
    written(q, Some("x".repeat(MAX_PLACE_BYTES)), now, true).len()
}

/// `q` as it's shown at `now`, asked in `place`, with what each item asks
/// when `prompts`.
fn written(q: &QuestionSet, place: Option<String>, now: u64, prompts: bool) -> String {
    let review = q.review.as_ref();
    let action = review.map_or(&q.title, |r| &r.capability);
    let mut text = escaped(action);
    if let Some(review) = review {
        text.push_str(&format!("\n{}", escaped(&review.exact_operation)));
    }
    let (mixed, more) = addresses::mixed(q);
    for address in mixed {
        text.push_str(&format!(
            "\n\nLook closely: {} has letters of more than one alphabet, so it may not be the \
             address it looks like.",
            escaped(&address)
        ));
    }
    if more > 0 {
        let addresses = match more {
            1 => "address has",
            _ => "addresses have",
        };
        text.push_str(&format!(
            "\nLook closely: {more} more {addresses} letters of more than one alphabet too."
        ));
    }
    for (n, item) in q.questions.iter().enumerate().filter(|_| prompts) {
        let number = match q.questions.len() {
            1 => String::new(),
            _ => format!("Q{}: ", n + 1),
        };
        text.push_str(&format!("\n\n{number}{}", escaped(&item.prompt)));
        if let AnswerShape::Choice {
            options,
            allow_other,
            ..
        } = &item.answer_shape
        {
            for (n, choice) in options.iter().enumerate() {
                text.push_str(&format!(
                    "\n{}. {}{}",
                    n + 1,
                    escaped(&choice.label),
                    if choice.recommended {
                        " [Recommended]"
                    } else {
                        ""
                    }
                ));
                if let Some(description) = &choice.description {
                    text.push_str(&format!(" — {}", escaped(description)));
                }
            }
            if *allow_other {
                text.push_str("\nOther: supply your own answer.");
            }
            text.push_str("\nAn optional note may accompany or replace selections.");
        }
    }
    text.push_str(&format!(
        "\n\nYou have {}. ",
        time_left(q.expires_at.saturating_sub(now))
    ));
    if matches!(q.effect, Effect::Authorize(_)) {
        text.push_str("No answer means no.");
    } else if q
        .timeout
        .item_fallbacks
        .values()
        .any(|f| *f != Fallback::Expire)
    {
        text.push_str("With no answer, its defaults are used.");
        for item in &q.questions {
            match q.timeout.item_fallbacks.get(&item.id) {
                Some(Fallback::UseDefault) => text.push_str(&format!(
                    "\n{} default: {:?}",
                    escaped(item.id.as_str()),
                    item.default_answer
                )),
                Some(Fallback::UseRecommended) => text.push_str(&format!(
                    "\n{}: use the marked recommendations automatically.",
                    escaped(item.id.as_str())
                )),
                _ => {}
            }
        }
    } else {
        text.push_str("With no answer, it closes.");
    }
    text.push_str(&format!("\n\n{}", asked_by(q, place)));
    text
}

/// Who asks `q`, and what else its review says.
fn asked_by(q: &QuestionSet, place: Option<String>) -> String {
    let outside = match q.requester.source.as_str() == WEBHOOK_SOURCE {
        true => "the webhook ",
        false => "",
    };
    let mut text = format!("Asked by {outside}{}", escaped(&q.requester.label));
    if let Some(place) = place {
        text.push_str(&format!(", in {place}"));
    }
    if let Some(review) = &q.review {
        if q.title != review.capability {
            text.push_str(&format!("\nAbout: {}", escaped(&q.title)));
        }
        // Who asks is its own target, and its question says this once.
        if review.targets != [q.requester.label.as_str()] {
            let targets: Vec<_> = review.targets.iter().map(|s| escaped(s)).collect();
            text.push_str(&format!("\nTargets: {}", targets.join(", ")));
        }
        if review.lifetime != ONCE {
            text.push_str(&format!("\nScope: {}", escaped(&review.lifetime)));
        }
        for consequence in &review.consequences {
            text.push_str(&format!("\n{}", escaped(consequence)));
        }
        if let Some(reason) = &review.requester_reason {
            text.push_str(&format!(
                "\nIts reason, in its own words: {}",
                escaped(reason)
            ));
        }
    }
    text
}

/// `secs` in words, such as `1 hour 5 minutes`: seconds only in the last
/// minute.
pub fn time_left(secs: u64) -> String {
    let words = |n: u64, unit: &str| format!("{n} {unit}{}", if n == 1 { "" } else { "s" });
    match (secs / 3600, secs % 3600 / 60) {
        (0, 0) => words(secs, "second"),
        (0, minutes) => words(minutes, "minute"),
        (hours, 0) => words(hours, "hour"),
        (hours, minutes) => format!("{} {}", words(hours, "hour"), words(minutes, "minute")),
    }
}

/// A question and how to answer it by its code, as plain text.
#[cfg(test)]
fn delivery(envelope: &DeliveryEnvelope) -> String {
    format!("{}\n\n{}", shown(envelope), instructions(envelope))
}

/// What an answer to `q` holds, wherever it's typed.
fn takes(q: &QuestionSet) -> &'static str {
    match q.questions[..] {
        [ref item] => match item.answer_shape {
            AnswerShape::Confirmation => "yes or no",
            AnswerShape::Text { .. } => "your answer",
            AnswerShape::Choice { .. } => {
                "option numbers (1 or 1,3), other <answer>, or free response"
            }
        },
        _ => {
            "free response, or lines such as q1: choice 1, q2: text <answer>, q3: other <answer>, \
             q3: note <note>. A line -- starts overall clarification. Omitted items stay skipped"
        }
    }
}

/// How the owner answers `q` where nothing but its answer is typed.
pub fn typed_here(q: &QuestionSet) -> String {
    let how = format!("Enter {}.", takes(q));
    match q.effect {
        Effect::Authorize(_) => how,
        Effect::ReplyOnly => format!("{how} Enter /dismiss to close it with no answer."),
    }
}

/// How the owner answers the question in `envelope` with a command, whose
/// words before the answer are `command`.
pub fn commanded(envelope: &DeliveryEnvelope, command: &str) -> String {
    let q = &envelope.question;
    let one = |shape: fn(&AnswerShape) -> bool| match q.questions[..] {
        [ref item] => shape(&item.answer_shape),
        _ => false,
    };
    let how = match one(|shape| matches!(shape, AnswerShape::Confirmation)) {
        true => format!("Answer with {command} yes, or {command} no."),
        false => format!(
            "Answer with {command} \"<answer>\", which holds {}.",
            takes(q)
        ),
    };
    match q.effect {
        Effect::Authorize(_) => how,
        Effect::ReplyOnly => {
            format!("{how}\nClose it with no answer with {command} /dismiss.")
        }
    }
}

/// How the owner answers a question with its code: Link's words alone.
pub fn instructions(envelope: &DeliveryEnvelope) -> String {
    let q = &envelope.question;
    let code = &envelope.response_code;
    let instructions = if q.questions.len() == 1 {
        match q.questions[0].answer_shape {
            AnswerShape::Confirmation => format!(
                "Reply {code} for yes, or no {code} for no.{}",
                saying_more(envelope)
            ),
            _ => format!("Reply {code} followed by {}.", takes(q)),
        }
    } else {
        format!("Reply {code} followed by {}.", takes(q))
    };
    // Closing a permission with no answer is what a no does.
    match q.effect {
        Effect::Authorize(_) => instructions,
        Effect::ReplyOnly => {
            format!("{instructions}\nReply cancel {code} to close it with no answer.")
        }
    }
}

/// What words written with an answer to a yes or no do: who reads them,
/// and that they allow nothing.
fn saying_more(envelope: &DeliveryEnvelope) -> String {
    let requester = &envelope.question.requester;
    let code = &envelope.response_code;
    let allows = match envelope.question.effect {
        Effect::Authorize(_) => ", and nothing is allowed",
        Effect::ReplyOnly => "",
    };
    match requester.source.as_str() {
        // It's passed only what comes after a yes or a no.
        WEBHOOK_SOURCE => format!(
            " To say more, reply {code} no and your words: the program that asked is told no, \
             with them."
        ),
        AGENT_SOURCE | SANDBOX_SOURCE => {
            let reader = match requester.routing_agent {
                Some(_) => "the agent",
                None => "the program that asked",
            };
            format!(" To say more, write it after the code: it goes to {reader}{allows}.")
        }
        _ => String::new(),
    }
}

/// `text` with each character that shows nothing itself, or changes how
/// the text around it shows, written as its escape, and each long run of
/// blanks as its count, since it reads as a line break once it wraps. The
/// stored question keeps its exact bytes.
pub fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut before = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if is_blank(c) {
            let mut run = String::from(c);
            while let Some(next) = chars.next_if(|c| is_blank(*c)) {
                run.push(next);
            }
            out.push_str(&blanks(&run));
            before = None;
            continue;
        }
        let after = chars.peek().copied();
        match hidden(c) && !link_format::joins(before, c, after) {
            true => {
                out.extend(c.escape_unicode());
                before = None;
            }
            false => {
                out.push(c);
                before = Some(c);
            }
        }
    }
    out
}

fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n')
}

/// A run of blanks as it is, each stretch too long on a line as its count,
/// or all of it as one when it breaks too many lines.
fn blanks(run: &str) -> String {
    let counted = |run: &str| {
        let what = match run.chars().next() {
            Some(' ') if run.trim_matches(' ').is_empty() => "spaces",
            Some('\t') if run.trim_matches('\t').is_empty() => "tabs",
            Some('\n') if run.trim_matches('\n').is_empty() => "line breaks",
            _ => "blanks",
        };
        format!("[{} {what}]", run.chars().count())
    };
    if run.matches('\n').count() > MAX_LINE_BREAKS {
        return counted(run);
    }
    let stretches = run.split('\n').map(|blank| match blank.len() > MAX_BLANKS {
        true => counted(blank),
        false => blank.to_owned(),
    });
    stretches.collect::<Vec<_>>().join("\n")
}

/// Whether `c` shows nothing, a blank that isn't a space, or a mark some
/// chat leaves out.
fn hidden(c: char) -> bool {
    c.is_control()
        || link_format::invisible(c)
        || matches!(c,
            '\u{2028}' | '\u{2029}'
            // Blanks.
            | '\u{00A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}'
            | '\u{2800}' | '\u{3000}'
            // Controls of music and shorthand.
            | '\u{1D173}'..='\u{1D17A}' | '\u{1BCA0}'..='\u{1BCA3}'
            // Marks Telegram leaves out.
            | '\u{030A}' | '\u{0333}' | '\u{033F}'
            // Marks that strike out or cover what's under them.
            | '\u{0334}'..='\u{0338}' | '\u{20D2}' | '\u{20D3}' | '\u{20D8}'..='\u{20DA}'
            | '\u{20E0}' | '\u{20E5}' | '\u{20E6}' | '\u{20EA}' | '\u{20EB}'
            // A note with no head.
            | '\u{1D159}')
}

mod addresses;

#[cfg(test)]
mod tests {
    use super::*;

    /// What shows nothing itself, or changes how the text around it
    /// shows, is written as its escape.
    #[test]
    fn characters_that_hide_text_show_as_their_escapes() {
        for hidden in [
            '\u{00ad}',
            '\u{034f}',
            '\u{061c}',
            '\u{115f}',
            '\u{1160}',
            '\u{17b4}',
            '\u{180b}',
            '\u{180e}',
            '\u{200b}',
            '\u{200d}',
            '\u{2028}',
            '\u{2029}',
            '\u{202e}',
            '\u{2060}',
            '\u{2066}',
            '\u{3164}',
            '\u{fe0f}',
            '\u{feff}',
            '\u{ffa0}',
            '\u{fff9}',
            '\u{e0041}',
            '\u{e0100}',
            '\u{1b}',
            '\u{7f}',
            '\u{9b}',
            '\r',
        ] {
            let shown = escaped(&format!("a{hidden}b"));
            assert_eq!(shown, format!("a{}b", hidden.escape_unicode()));
        }
        assert_eq!(escaped("a\n\tb \u{e9}"), "a\n\tb \u{e9}");
        let blank = "\u{a0}\u{1680}\u{2000}\u{2005}\u{200a}\u{202f}\u{205f}\u{2800}\u{3000}";
        let silent = "\u{1d173}\u{1d17a}\u{1bca0}\u{1bca3}";
        // Marks Telegram leaves out of what it shows.
        let dropped = "\u{30a}\u{333}\u{33f}";
        // Marks that strike out what's under them, and a note with no head.
        let struck = "\u{335}\u{336}\u{338}\u{20d2}\u{20e0}\u{1d159}";
        for c in [blank, silent, dropped, struck].concat().chars() {
            assert_eq!(
                escaped(&format!("a{c}b")),
                format!("a{}b", c.escape_unicode())
            );
        }
    }

    /// An emoji and a word written joined up read as themselves.
    #[test]
    fn a_joiner_that_joins_shows_as_what_it_joins() {
        for text in [
            "\u{2764}\u{fe0f}",
            "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
            "\u{2764}\u{fe0f}\u{200d}\u{1f525}",
            "\u{645}\u{6cc}\u{200c}\u{62e}",
        ] {
            assert_eq!(escaped(text), text);
        }
        assert_eq!(
            escaped("\u{2764}\u{fe0f}\u{fe0f}"),
            "\u{2764}\u{fe0f}\\u{fe0f}"
        );
    }

    /// A long run of blanks reads as a line break once it wraps, so it
    /// shows as its count.
    #[test]
    fn a_long_run_of_blanks_shows_as_its_count() {
        assert_eq!(escaped(&format!("a{}b", " ".repeat(200))), "a[200 spaces]b");
        assert_eq!(escaped(&format!("a{}b", "\t".repeat(200))), "a[200 tabs]b");
        assert_eq!(
            escaped(&format!("a{}b", "\n".repeat(200))),
            "a[200 line breaks]b"
        );
        assert_eq!(
            escaped(&format!("a{}b", " \n".repeat(100))),
            "a[200 blanks]b"
        );
        let code = "if a {\n        b\n}\n\nc";
        assert_eq!(escaped(code), code);
    }

    fn asked(operation: &str) -> QuestionSet {
        let wait = std::time::Duration::from_secs(600);
        let draft = sources::confirmation(
            "run tool mail's send".into(),
            ALLOW_ONCE.into(),
            "1".into(),
            wait,
        );
        QuestionSet {
            version: PROTOCOL.current,
            id: RequestId::new("one").unwrap(),
            revision: 1,
            domain: DomainId::new("tool.operation").unwrap(),
            requester: sources::requester("sandbox", OWNER, "main-otter").unwrap(),
            recipient: sources::owner(),
            title: draft.title,
            questions: draft.questions,
            effect: Effect::ReplyOnly,
            review: Some(PermissionReview {
                capability: "run tool mail's send".into(),
                targets: vec!["main-otter".into()],
                lifetime: ONCE.into(),
                consequences: vec!["Its effects are its own".into()],
                requester_reason: None,
                exact_operation: operation.into(),
            }),
            timeout: sources::timeout(wait),
            created_at: now(),
            expires_at: now() + 605,
        }
    }

    /// What decides an answer comes first, and once.
    #[test]
    fn a_question_leads_with_the_action_and_its_arguments() {
        let text = question(&asked("With {}"));
        let places: Vec<_> = [
            "run tool mail's send",
            "With {}",
            ALLOW_ONCE,
            "10 minutes",
            "Asked by main-otter",
            "Its effects are its own",
        ]
        .iter()
        .map(|part| text.find(part).unwrap_or_else(|| panic!("{part}: {text}")))
        .collect();
        assert!(places.is_sorted() && places[0] == 0, "{places:?}: {text}");
        assert_eq!(text.matches("run tool mail's send").count(), 1, "{text}");
    }

    fn sent(q: QuestionSet, route: &str) -> DeliveryEnvelope {
        DeliveryEnvelope {
            delivery: Delivery {
                id: DeliveryId::new("sent").unwrap(),
                request: q.id.clone(),
                route: route.into(),
                surface: "telegram".into(),
            },
            question: q,
            conversation: None,
            response_code: "k7m2pq".into(),
        }
    }

    /// Who asks is one line, which names a chat only where it isn't this
    /// one, and says when a program outside asks.
    #[test]
    fn who_asks_is_one_line() {
        let mut q = asked("With {}");
        for (asked_in, route, line) in [
            (None, "telegram:42", "Asked by main-otter"),
            (
                Some("telegram:42"),
                "telegram:42",
                "Asked by main-otter, in this chat",
            ),
            (
                Some("telegram:42"),
                "cli:main",
                "Asked by main-otter, in telegram:42",
            ),
        ] {
            let mut envelope = sent(q.clone(), route);
            envelope.conversation = asked_in.map(Into::into);
            let text = delivery(&envelope);
            assert!(text.lines().any(|l| l == line), "{line}: {text}");
        }
        q.requester =
            sources::requester(WEBHOOK_SOURCE, "service:m1a2i3n4s5v6", "deploys").unwrap();
        let text = question(&q);
        assert!(text.contains("\nAsked by the webhook deploys\n"), "{text}");
    }

    /// What a reply is said to do is what it does: more words allow
    /// nothing, and reach whoever reads them.
    #[test]
    fn how_to_answer_says_what_each_answer_does() {
        let mut q = asked("With {}");
        q.effect = Effect::Authorize(Box::new(
            sources::operation(
                q.requester.source.clone(),
                b"{}",
                q.review.as_ref().unwrap(),
                Scope::OperationOnce,
            )
            .unwrap(),
        ));
        q.requester.routing_agent = Some("main".into());
        let said = |q: &QuestionSet| instructions(&sent(q.clone(), "telegram:42"));
        assert_eq!(
            said(&q),
            "Reply k7m2pq for yes, or no k7m2pq for no. To say more, write it after the code: it \
             goes to the agent, and nothing is allowed."
        );
        let text = question(&q);
        assert!(
            text.contains("\nYou have 10 minutes. No answer means no."),
            "{text}"
        );
        for more in [
            "but only the drafts",
            "yes, but only the drafts",
            "no, ask later",
        ] {
            let value = crate::reply::parse(&q, more, false, false, false).unwrap();
            let state = link_approvals::decision(&q, &value);
            assert_ne!(state, EffectState::Authorized, "{more}");
        }
        q.effect = Effect::ReplyOnly;
        assert!(said(&q).contains("cancel k7m2pq"), "{}", said(&q));
        q.requester =
            sources::requester(WEBHOOK_SOURCE, "service:m1a2i3n4s5v6", "deploys").unwrap();
        assert!(
            said(&q).contains("k7m2pq no and your words"),
            "{}",
            said(&q)
        );
    }

    /// What says nothing new of an ordinary question isn't there: a number
    /// for the only one, who asks as its target, and a scope of this once.
    #[test]
    fn an_ordinary_question_says_each_thing_once() {
        let mut q = asked("With {}");
        let text = question(&q);
        for repeated in ["Q1:", "Targets:", "Scope:"] {
            assert!(!text.contains(repeated), "{repeated}: {text}");
        }
        assert_eq!(text.matches("main-otter").count(), 1, "{text}");
        let review = q.review.as_mut().unwrap();
        review.targets = vec!["another".into()];
        review.lifetime = "Until you change it".into();
        review.requester_reason = Some("it's due".into());
        let second = q.questions[0].clone();
        q.questions.push(second);
        let text = question(&q);
        for said in [
            "Q1: ",
            "Q2: ",
            "Targets: another",
            "Scope: Until you change it",
            "in its own words: it's due",
        ] {
            assert!(text.contains(said), "{said}: {text}");
        }
    }

    /// More addresses than are named are counted.
    #[test]
    fn mixed_addresses_past_the_most_named_are_counted() {
        let of = |most: u8| {
            let many: Vec<_> = (0..most)
                .map(|n| format!("https://p\u{430}ypal{n}.com"))
                .collect();
            question(&asked(&many.join(" ")))
        };
        assert!(of(6).contains("1 more address has"), "{}", of(6));
        let text = of(8);
        assert_eq!(text.matches("Look closely").count(), 6, "{text}");
        assert!(text.contains("3 more addresses"), "{text}");
    }

    /// An address of letters from several alphabets is pointed out, and
    /// words of one beside an address of another aren't.
    #[test]
    fn an_address_of_mixed_alphabets_is_pointed_out() {
        for (address, mixed) in [
            ("https://p\u{430}ypal.com/in", true),
            ("me@\u{430}\u{440}\u{440}.com", true),
            ("p\u{430}ypal.com", true),
            // A whole name of letters that look like another alphabet's.
            ("\u{440}\u{430}\u{443}\u{440}\u{430}.com", true),
            ("\u{430}dmin@paypal.com", true),
            ("first_\u{430}dmin@paypal.com", true),
            ("me@paypal.com", false),
            ("https://paypal.com/\u{43f}\u{443}\u{442}\u{44c}", false),
            ("\u{43e}\u{442}\u{447}\u{451}\u{442}.txt", false),
            ("https://\u{4f8b}\u{3048}.jp", false),
        ] {
            let text = question(&asked(&format!("With {{\"to\":\"{address}\"}}")));
            assert_eq!(
                text.contains("more than one alphabet"),
                mixed,
                "{address}: {text}"
            );
        }
    }
}
