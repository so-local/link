//! The desktop's dialogs: a question shown whole, and its answer typed.
use crate::questions::{Open, Said, Shown};
use crate::{constants::*, delivery::*, *};
use std::{
    io::Read,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub trait Dialog {
    /// Shows `review`, by way of a private file in `dir`.
    /// None means unavailable, dismissed or closed by another surface. No answer is inferred.
    fn show(
        &self,
        dir: &std::path::Path,
        review: &str,
        cancelled: &dyn Fn() -> bool,
    ) -> anyhow::Result<Option<String>>;
}

pub fn capabilities() -> SurfaceCapabilities {
    crate::capabilities::surface(
        "native",
        crate::capabilities::current_host().unwrap_or(crate::capabilities::Host::Linux),
    )
    .expect("native capability declaration")
    .form()
}

/// Asks `open` in `dialog`, which keeps its review in the folder `dir`,
/// and answers it with what's typed: whether that answer counts. One too
/// long to show whole here is left to the other surfaces.
pub fn present(open: &Open, dir: &std::path::Path, dialog: &dyn Dialog) -> anyhow::Result<bool> {
    present_until(open, dir, dialog, &|| false)
}

/// [`present`], closing its dialog once `stopping` says.
pub fn present_until(
    open: &Open,
    dir: &std::path::Path,
    dialog: &dyn Dialog,
    stopping: &dyn Fn() -> bool,
) -> anyhow::Result<bool> {
    let envelope = match open.shown_on("native:owner", "native", &capabilities()) {
        Ok(envelope) => envelope,
        // Too long, or a shape a dialog can't ask.
        Err(_) => return Ok(false),
    };
    let cancelled = || {
        stopping()
            || !open.waits().unwrap_or_else(|err| {
                let what = format!("read whether the question {} still waits", open.code);
                link_format::aside_failed(&what, &format!("{err:#}"));
                false
            })
    };
    if cancelled() {
        return Ok(false);
    }
    let Some(value) = answered(&envelope, dir, dialog, &cancelled)? else {
        return Ok(false);
    };
    if cancelled() {
        return Ok(false);
    }
    let by = Ingress {
        actor: sources::owner(),
        route: envelope.delivery.route,
        surface: envelope.delivery.surface,
        input_kind: InputKind::Typed,
    };
    let event = TransportEventId::new(link_files::random_token()?).map_err(anyhow::Error::msg)?;
    let said = open.answer(by, value, event, Shown::Here)?;
    Ok(matches!(said, Said::Counted | Said::Unconfirmed(_)))
}

/// The answer typed in `dialog` to `envelope`, shown by way of a file in
/// `dir`: none, it was closed. One that's neither a yes nor a no to
/// something to allow would settle nothing, so it's shown again, saying so.
pub fn answered(
    envelope: &DeliveryEnvelope,
    dir: &std::path::Path,
    dialog: &dyn Dialog,
    cancelled: &dyn Fn() -> bool,
) -> anyhow::Result<Option<ResponseValue>> {
    let question = &envelope.question;
    let asked = format!(
        "{}\n\nContinue opens an empty form. {}",
        render::shown(envelope),
        render::typed_here(question)
    );
    let mut review = asked.clone();
    while let Some(text) = dialog.show(dir, &review, cancelled)? {
        let value = reply::parse(question, &text, false, false, text.trim() == "/dismiss")?;
        let decided = link_approvals::decision(question, &value);
        if decided != approval::EffectState::RequiresClarification {
            return Ok(Some(value));
        }
        review = format!("{UNCLEAR}\n\n{asked}");
    }
    Ok(None)
}

pub struct Desktop;
impl Desktop {
    pub fn available() -> bool {
        cfg!(target_os = "macos")
            || (cfg!(target_os = "linux")
                && DESKTOP_ENV[..2]
                    .iter()
                    .any(|name| std::env::var_os(name).is_some_and(|s| !s.is_empty())))
    }
}

/// A review in a private file its dialog reads: a program's arguments are
/// everyone's on the machine to read.
///
/// Held locked while its dialog shows, so one that no one holds was left by
/// a process that was killed ([`clear_left`]).
struct ReviewFile {
    path: std::path::PathBuf,
    _held: std::fs::File,
}
impl ReviewFile {
    fn holding(dir: &std::path::Path, review: &str) -> anyhow::Result<Self> {
        clear_left(dir);
        let name = format!(
            "{REVIEW_PREFIX}{}{REVIEW_SUFFIX}",
            link_files::random_token()?
        );
        let path = dir.join(name);
        let mut held = link_files::lock_file(&path)?;
        std::io::Write::write_all(&mut held, review.as_bytes())?;
        Ok(Self { path, _held: held })
    }
}

/// How a review's file is named.
const REVIEW_PREFIX: &str = "native-";
const REVIEW_SUFFIX: &str = ".txt";

/// Removes the reviews in `dir` that processes no longer running left.
pub fn clear_left(dir: &std::path::Path) {
    let cleared = (|| -> anyhow::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let review = name
                .to_str()
                .is_some_and(|n| n.starts_with(REVIEW_PREFIX) && n.ends_with(REVIEW_SUFFIX));
            if !review || !entry.file_type()?.is_file() {
                continue;
            }
            let file = std::fs::File::open(entry.path())?;
            // One just made isn't locked yet, and holds nothing.
            if file.metadata()?.len() > 0 && link_files::fs::try_lock(&file)? {
                std::fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    })();
    // Only tidying: the folder may not be made yet, and another process may
    // have cleared one first.
    if let Err(err) = cleared
        && err
            .downcast_ref::<std::io::Error>()
            .map(std::io::Error::kind)
            != Some(std::io::ErrorKind::NotFound)
    {
        link_format::aside_failed("clear the reviews a closed dialog left", &err);
    }
}
impl Drop for ReviewFile {
    fn drop(&mut self) {
        link_format::aside_unless_missing(&self.path, std::fs::remove_file(&self.path));
    }
}

impl Dialog for Desktop {
    fn show(
        &self,
        dir: &std::path::Path,
        review: &str,
        cancelled: &dyn Fn() -> bool,
    ) -> anyhow::Result<Option<String>> {
        let env: Vec<_> =
            link_secretive::process::variables(|name| DESKTOP_ENV.contains(&name)).collect();
        Session(&env).show(dir, review, cancelled)
    }
}

/// What the answer form says.
const INSTRUCTION: &str = "Enter your answer using the form shown in the review. Nothing is selected automatically. Use /dismiss to close the question. Submit sends the whole answer once.";

/// macOS's dialogs: the review, then the answer form.
fn script(file: &ReviewFile, env: &[(String, String)]) -> Command {
    let script = "on run argv\nset reviewed to display dialog (read (POSIX file (item 1 of argv)) as «class utf8») with title \"Link question\" buttons {\"Cancel\", \"Continue\"} default button \"Continue\" cancel button \"Cancel\"\nset submitted to display dialog (item 2 of argv) with title \"Link answer\" default answer \"\" buttons {\"Cancel\", \"Submit\"} default button \"Submit\" cancel button \"Cancel\"\nreturn text returned of submitted\nend run";
    let mut command = command("/usr/bin/osascript", env);
    command.args(["-e", script, "--"]);
    command.arg(&file.path).arg(INSTRUCTION);
    command
}

/// Desktop environment captured by a trusted caller, rather than inherited from a daemon.
pub struct Session<'a>(pub &'a [(String, String)]);
impl Dialog for Session<'_> {
    fn show(
        &self,
        dir: &std::path::Path,
        review: &str,
        cancelled: &dyn Fn() -> bool,
    ) -> anyhow::Result<Option<String>> {
        let available = cfg!(target_os = "macos")
            || (cfg!(target_os = "linux")
                && self.0.iter().any(|(name, value)| {
                    DESKTOP_ENV[..2].contains(&name.as_str()) && !value.is_empty()
                }));
        if !available || review.len() > capabilities().max_review_bytes || cancelled() {
            return Ok(None);
        }
        let file = ReviewFile::holding(dir, review)?;
        if cfg!(target_os = "macos") {
            let command = script(&file, self.0);
            return run(command, cancelled);
        }
        let mut view = command("zenity", self.0);
        view.args([
            "--text-info",
            "--no-markup",
            "--title=Link question",
            "--ok-label=Continue",
            "--filename",
        ]);
        view.arg(&file.path);
        if run(view, cancelled)?.is_some() {
            // An empty editable document supports multiline sets, per-item notes and overall text.
            // The separate frozen review is never edited into new permission scope.
            let mut answer = command("zenity", self.0);
            answer.args([
                "--text-info",
                "--editable",
                "--title=Link answer — Submit sends your whole answer",
                "--ok-label=Submit",
            ]);
            return run(answer, cancelled);
        }
        if cancelled() {
            return Ok(None);
        }
        let mut view = command("kdialog", self.0);
        view.args(["--title", "Link question", "--textbox"]);
        view.arg(&file.path);
        if run(view, cancelled)?.is_none() {
            return Ok(None);
        }
        let mut answer = command("kdialog", self.0);
        answer.args(["--title", "Link answer", "--textinputbox", INSTRUCTION, ""]);
        run(answer, cancelled)
    }
}

fn command(program: &str, env: &[(String, String)]) -> Command {
    let mut command = link_secretive::process::command(program);
    command.env_clear().env("PATH", SYSTEM_PATH);
    command.envs(
        env.iter()
            .filter(|(name, _)| DESKTOP_ENV.contains(&name.as_str()))
            .cloned(),
    );
    command
}

struct Child(std::process::Child);
impl Drop for Child {
    fn drop(&mut self) {
        link_format::Reported::reported(self.0.kill(), "stop the dialog's program");
        link_format::Reported::reported(self.0.wait(), "wait for the dialog's program");
    }
}

/// How much of a dialog program's errors are kept.
const MAX_ERROR_BYTES: u64 = 4096;

#[expect(
    clippy::disallowed_methods,
    reason = "native programs are polled so a winning response elsewhere closes the dialog"
)]
fn run(mut command: Command, cancelled: &dyn Fn() -> bool) -> anyhow::Result<Option<String>> {
    let mut child = match command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => Child(child),
        // A dialog program that isn't here is for the next to answer.
        Err(why) if why.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(why) => {
            link_format::aside_failed(
                &format!("run {}", command.get_program().to_string_lossy()),
                &why,
            );
            return Ok(None);
        }
    };
    let program = command.get_program().to_string_lossy().into_owned();
    // Read as it runs, so a program saying much never stalls on a full pipe.
    let said = child.0.stderr.take().map(|pipe| {
        std::thread::spawn(move || {
            let mut said = Vec::new();
            let read = pipe.take(MAX_ERROR_BYTES).read_to_end(&mut said);
            (said, read)
        })
    });
    let said = move || -> String {
        let Some(reader) = said else {
            return String::new();
        };
        match reader.join() {
            Ok((said, Ok(_))) => String::from_utf8_lossy(&said).trim().to_owned(),
            Ok((_, Err(why))) => format!("its errors couldn't be read: {why}"),
            Err(_) => "its errors couldn't be read: the reader stopped".to_owned(),
        }
    };
    let deadline = Instant::now() + Duration::from_secs(MAX_WAIT_SECS);
    loop {
        match child.0.try_wait()? {
            Some(status) => {
                if !status.success() {
                    // A dialog closed or cancelled says nothing.
                    let said = said();
                    if !said.is_empty() {
                        link_format::aside_failed(
                            &format!("show the question with {program}"),
                            &said,
                        );
                    }
                    return Ok(None);
                }
                let mut text = String::new();
                if let Some(output) = child.0.stdout.take() {
                    output
                        .take(MAX_TEXT_BYTES as u64 + 1)
                        .read_to_string(&mut text)?;
                }
                anyhow::ensure!(text.len() <= MAX_TEXT_BYTES, "native answer is too large");
                return Ok(Some(text));
            }
            None if cancelled() || Instant::now() >= deadline => {
                return Ok(None);
            }
            None => std::thread::sleep(POLL),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fake;
    impl Dialog for Fake {
        fn show(
            &self,
            _: &std::path::Path,
            review: &str,
            _: &dyn Fn() -> bool,
        ) -> anyhow::Result<Option<String>> {
            assert!(review.contains("[Recommended]"));
            assert!(review.contains("Other"));
            Ok(Some("other Keep the detail precise".into()))
        }
    }
    #[test]
    fn a_dialogs_answer_is_the_questions_ending_and_only_the_first() {
        let root = link_test_kit::TempDir::new("native-form");
        let questions = crate::questions::Questions::of(&root, "aaaaaaaaaaa1").unwrap();
        let draft: QuestionDraft = serde_json::from_value(serde_json::json!({"title":"Report", "caller_idempotency_key":"native", "questions":[{
            "id":"format","prompt":"Which format?", "answer_shape":{"kind":"choice","options":[{"id":"brief", "label":"Brief", "recommended":true}],
            "min_selected":1,"max_selected":1,"allow_other":true}}]})).unwrap();
        let question = sources::question(
            sources::requester("agent", "service:m1a2i3n4s5v6", "main").unwrap(),
            sources::owner(),
            DomainId::new("question").unwrap(),
            draft,
            approval::Effect::ReplyOnly,
            None,
            now(),
        )
        .unwrap();
        let asked = crate::questions::Asked::to_reply(question, None).unwrap();
        let waiting = questions.ask(asked).unwrap();
        let open = questions.find(waiting.code()).unwrap().unwrap();
        assert!(present(&open, &root, &Fake).unwrap());
        let ending = waiting.ending().unwrap().unwrap();
        let result = ending.resolution(waiting.asked().question());
        assert_eq!(result.trigger, Trigger::UserSubmission);
        assert!(
            serde_json::to_string(&result)
                .unwrap()
                .contains("Keep the detail precise")
        );
        assert!(
            !present(&open, &root, &Fake).unwrap(),
            "a losing dialog cannot answer twice"
        );
    }

    /// What's neither a yes nor a no closes nothing: the dialog comes again
    /// and says so.
    #[test]
    fn an_unclear_answer_is_asked_again() {
        struct Twice(std::cell::RefCell<Vec<String>>);
        impl Dialog for Twice {
            fn show(
                &self,
                _: &std::path::Path,
                review: &str,
                _: &dyn Fn() -> bool,
            ) -> anyhow::Result<Option<String>> {
                let mut shown = self.0.borrow_mut();
                shown.push(review.into());
                let text = ["yes, but one", "only one", "yes"][shown.len() - 1];
                Ok(Some(text.into()))
            }
        }
        let root = link_test_kit::TempDir::new("native-unclear");
        let questions = crate::questions::Questions::of(&root, "aaaaaaaaaaa1").unwrap();
        let waiting = questions.ask(crate::questions::tests::asks("one")).unwrap();
        let open = questions.find(waiting.code()).unwrap().unwrap();
        let dialog = Twice(Default::default());
        assert!(present(&open, &root, &dialog).unwrap());
        let shown = dialog.0.into_inner();
        assert!(!shown[0].contains(UNCLEAR));
        assert_eq!(shown[1], shown[2]);
        assert!(shown[1].starts_with(UNCLEAR));
        let ending = waiting.ending().unwrap().unwrap();
        assert!(ending.is_yes(open.asked.question()));
    }

    /// A bridge that was killed left its review: the next dialog clears it,
    /// and no review a dialog still shows.
    #[test]
    fn a_review_left_by_a_killed_bridge_is_cleared() {
        let dir = link_test_kit::TempDir::new("native-left");
        let shown = ReviewFile::holding(&dir, "shown").unwrap();
        let left = dir.join("native-left.txt");
        std::fs::write(&left, "left").unwrap();
        let next = ReviewFile::holding(&dir, "next").unwrap();
        assert!(!left.exists());
        assert!(shown.path.exists() && next.path.exists());
    }

    /// Every program on the machine reads another's arguments.
    #[test]
    fn a_mac_dialogs_arguments_hold_no_review() {
        let dir = link_test_kit::TempDir::new("native-arguments");
        let file = ReviewFile::holding(&dir, "send the report").unwrap();
        let command = script(&file, &[]);
        let args: Vec<_> = command.get_args().map(|a| a.to_string_lossy()).collect();
        assert!(
            args.iter().all(|a| !a.contains("send the report")),
            "{args:?}"
        );
        assert!(args.iter().any(|a| *a == file.path.to_string_lossy()));
        assert_eq!(
            std::fs::read_to_string(&file.path).unwrap(),
            "send the report"
        );
    }
}
