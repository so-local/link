//! The questions that wait, for the command line and the terminal a
//! sandbox was started from.
use super::*;

/// The most lines and bytes of a review a terminal is taken to show at
/// once. Past them, its action is there again just above the prompt.
const SCREEN: (usize, usize) = (20, 1600);

/// Every sandbox's questions still to be answered, each with whose it is.
fn open(dir: &Path) -> anyhow::Result<Vec<(Questions, Open)>> {
    let mut found = Vec::new();
    for questions in Questions::everyones(&approvals(dir)?)? {
        found.extend(open_of(&questions));
    }
    Ok(found)
}

/// Those among `questions`. What can't be read is said and left out: it
/// hides no other.
fn open_of(questions: &Questions) -> Vec<(Questions, Open)> {
    let listed = questions.list().unwrap_or_else(|err| {
        link_format::aside_failed("read what waits for an answer", &format!("{err:#}"));
        Vec::new()
    });
    let asks = |open: &Open| -> anyhow::Result<bool> {
        Ok(is_sandboxes(open) && open.is_held()? && open.waits()?)
    };
    let mut found = Vec::new();
    for open in listed {
        match asks(&open) {
            Ok(true) => found.push((questions.clone(), open)),
            Ok(false) => {}
            Err(err) => {
                let what = format!("read the question {}", open.code);
                link_format::aside_failed(&what, &format!("{err:#}"));
            }
        }
    }
    found
}

fn is_sandboxes(open: &Open) -> bool {
    open.asked.question().requester.source.as_str() == SOURCE
}

/// Owner-only command surface, displaying full review and a separate expiring code.
pub fn waiting(dir: &Path) -> anyhow::Result<Vec<DeliveryEnvelope>> {
    open(dir)?
        .iter()
        .map(|(_, open)| on_a_terminal(open))
        .collect()
}

/// Question `open` as the command line delivers it.
fn on_a_terminal(open: &Open) -> anyhow::Result<DeliveryEnvelope> {
    open.shown_on("terminal", "terminal", &render::text_capabilities())
}
/// Answers the question `code`, yes or no: what came of it, or `None` if no
/// sandbox has one.
pub fn answer(dir: &Path, code: &str, yes: bool) -> anyhow::Result<Option<Said>> {
    if !reply::is_code(code) {
        return Err(link_format::refused(anyhow::anyhow!(
            "not a response code (lnk sandbox question list lists them)"
        )));
    }
    let everyones = Questions::everyones(&approvals(dir)?)?;
    let mut found = Vec::new();
    for questions in &everyones {
        if let Some(open) = questions.find(code)? {
            found.push((questions, open));
        }
    }
    // A code is one agent's. Two that drew the same are never guessed at.
    anyhow::ensure!(found.len() < 2, "two agents have a question {code}");
    let Some((questions, open)) = found.pop() else {
        return how_it_ended(&everyones, code);
    };
    anyhow::ensure!(is_sandboxes(&open), "not a sandbox question");
    let envelope = on_a_terminal(&open)?;
    submit(questions, &envelope, yes_or_no(&envelope, yes))
}

/// How the sandbox question `code`, which is over, ended.
fn how_it_ended(everyones: &[Questions], code: &str) -> anyhow::Result<Option<Said>> {
    for questions in everyones {
        if let Some(settled) = questions.settled(&code.to_ascii_lowercase())?
            && settled.requester.source.as_str() == SOURCE
        {
            return Ok(Some(Said::Ended(Box::new(settled.ending))));
        }
    }
    Ok(None)
}

/// Whether an answer that `said` is the one that counts, as far as anyone
/// can tell.
pub fn counts(said: &Option<Said>) -> bool {
    matches!(said, Some(Said::Counted | Said::Unconfirmed(_)))
}

/// Why an answer that `said` isn't the one that counts.
pub fn why_not(said: Option<&Said>) -> &'static str {
    match said {
        Some(Said::Ended(ending)) => how_it_went(ending),
        _ => "it's over, and Link no longer keeps how it ended",
    }
}

/// How a question went, in words that follow another's.
fn how_it_went(ending: &Ending) -> &'static str {
    match (&ending.how, ending.confirmed()) {
        (How::Answered { .. }, Some(true)) => "it was allowed already",
        (How::Answered { .. }, Some(false)) => "it was refused already",
        (how, _) => how.why(),
    }
}

/// A waiting question as the terminal asks it.
pub(super) fn on_terminal(envelope: &DeliveryEnvelope) -> link_format::Question<bool> {
    let text = render::shown(envelope);
    let long = text.lines().count() > SCREEN.0 || text.len() > SCREEN.1;
    let mut about = match long {
        true => shown(envelope),
        // The prompt under it is what it asks.
        false => lines(&render::shown_unasked(envelope)),
    };
    if long && let Some(review) = &envelope.question.review {
        about = about
            .line("")
            .line(render::escaped(&review.capability))
            .line(format!("({} KiB to read above)", text.len().div_ceil(1024)));
    }
    link_format::Question::code(
        link_format::sentence!("Allow this once?"),
        &envelope.response_code,
    )
    .about(about)
}

/// A waiting question as it's written, each of its lines on its own.
pub fn shown(envelope: &DeliveryEnvelope) -> link_format::Verbatim {
    lines(&render::shown(envelope))
}

fn lines(text: &str) -> link_format::Verbatim {
    text.lines()
        .fold(link_format::Verbatim::new(), |block, line| block.line(line))
}

/// Asks the question `open` on `tty`, until it's answered there or it's over
/// otherwise. It says "Allowed once." only of a yes that counts.
pub(super) fn ask_here(
    tty: &mut link_format::streams::Terminal,
    questions: &Questions,
    open: &Open,
) -> anyhow::Result<()> {
    use link_format::{Sentence, sentence};
    let envelope = on_a_terminal(open)?;
    let left = envelope.question.expires_at.saturating_sub(now());
    let ended = || -> Option<Sentence> {
        let how = (|| match open.waits()? {
            true => Ok(None),
            false => match open.ending()? {
                Some(ending) => Ok(Some(Said::Ended(Box::new(ending)))),
                None => how_it_ended(std::slice::from_ref(questions), &open.code),
            }
            .map(|said| Some(why_not(said.as_ref()))),
        })();
        match how {
            Ok(how) => {
                how.map(|how| sentence!("No longer asked: {}.", link_format::Foreign::new(how)))
            }
            Err(err) => {
                link_format::aside_failed(
                    "read whether a question still waits",
                    &format!("{err:#}"),
                );
                Some(sentence!(
                    "Link can't read whether this still waits, so it's not asked here."
                ))
            }
        }
    };
    let mut failed = None;
    let came_of = |yes: &bool| match submit(questions, &envelope, yes_or_no(&envelope, *yes)) {
        Ok(Some(Said::Counted)) if *yes => sentence!("Allowed once."),
        Ok(Some(Said::Counted)) => sentence!("Refused."),
        Ok(Some(Said::Unconfirmed(why))) => sentence!(
            "Your answer is saved, but Link couldn't read whether it came in time: {}.",
            link_format::Foreign::new(&why)
        ),
        Ok(said) => sentence!(
            "Your answer doesn't count: {}.",
            link_format::Foreign::new(why_not(said.as_ref()))
        ),
        Err(err) => {
            failed = Some(err);
            sentence!("Your answer couldn't be saved.")
        }
    };
    on_terminal(&envelope).ask_on_terminal(tty, Duration::from_secs(left), ended, came_of)?;
    failed.map_or(Ok(()), Err)
}

#[expect(
    clippy::disallowed_methods,
    reason = "polls for owner questions outside the sandbox"
)]
pub fn answer_on_terminal(dir: PathBuf, sandbox: String) {
    let Some(mut tty) = link_format::streams::Terminal::open() else {
        return;
    };
    let presence =
        presences(&dir).and_then(|there| there.presence(&format!("sandbox:{sandbox}"), None));
    let presence = match presence {
        Ok(presence) => presence,
        Err(err) => return link_format::aside_failed("ask on this terminal", &format!("{err:#}")),
    };
    let answers = move || {
        let _presence = presence;
        let mut shown = std::collections::BTreeSet::new();
        let mut failing = false;
        let mut looked = Looked::default();
        loop {
            // Only where something changed since: there may be a great many
            // agents, and most ask nothing.
            let changed = approvals(&dir)
                .and_then(|approvals| Questions::changed(&approvals, &mut looked))
                .inspect(|_| failing = false)
                .unwrap_or_else(|err| {
                    // Said once, and looked for again.
                    if !failing {
                        link_format::aside_failed(
                            "read what waits for an answer",
                            &format!("{err:#}"),
                        );
                    }
                    failing = true;
                    Vec::new()
                });
            for (questions, open) in changed.iter().flat_map(open_of) {
                let question = open.asked.question();
                if question.requester.label != sandbox || !shown.insert(question.id.clone()) {
                    continue;
                }
                if let Err(err) = ask_here(&mut tty, &questions, &open) {
                    link_format::aside_failed(
                        "take an answer at the terminal",
                        &format!("{err:#}"),
                    );
                }
            }
            std::thread::sleep(POLL);
        }
    };
    let started = std::thread::Builder::new()
        .name("answering".into())
        .spawn(answers);
    if let Err(err) = started {
        link_format::aside_failed("ask on this terminal", &err);
    }
}
