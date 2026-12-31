//! What a conversation copies and pastes. The browser has one clipboard,
//! which every page may write to, so it's never read or pasted from: what
//! a click or a key copies is taken from the page as it's copied, and kept
//! for that conversation alone.

use std::hash::{BuildHasher, Hasher, RandomState};

use anyhow::Result;
use serde_json::{Value, json};

use crate::cdp::Cdp;
use crate::tab::Page;

/// Refuses every page in browser context `context` (the profile's when
/// none) the browser's clipboard, which the contexts share.
pub(crate) fn deny(cdp: &Cdp, context: Option<&str>) -> Result<()> {
    let mut params = json!({"permission": {"name": "clipboard-read"}, "setting": "denied"});
    if let Some(context) = context {
        params["browserContextId"] = json!(context);
    }
    cdp.call(
        "Browser.setPermission",
        params,
        None,
        crate::settings::get().call(),
    )?;
    Ok(())
}

/// How a note of what was copied begins.
pub(crate) const COPIED: &str = "Copied";

/// The group DevTools keeps every watch's object in, released together, one
/// that began too late to be used with them.
const GROUP: &str = "link-copying";

/// A page being watched for what's copied on it (`copying.js`): its
/// session, the watch as the browser names it, and the function by which
/// the page's copies are told as they're made, since what copies may leave
/// the page too.
pub(crate) struct Watch {
    session: String,
    object: Result<String, Unheard>,
    tells: String,
    /// What each telling begins with, which only the watch was given.
    word: String,
}

/// What a watch heard.
enum Heard {
    Nothing,
    Text(String),
    /// More than is kept.
    Long,
    /// A copy began, its text not there yet.
    Began,
}

impl Heard {
    /// `text`, as its page gives it, where it's short enough to keep.
    fn of(text: &str) -> Self {
        match text.chars().count() > crate::settings::get().copied_chars {
            true => Heard::Long,
            false => Heard::Text(text.to_string()),
        }
    }
}

/// Why a watch says nothing.
#[derive(Clone, Copy, PartialEq)]
enum Unheard {
    /// Its page is gone, and the watch with it.
    Gone,
    Failed,
}

/// What the browser answers of a watch whose page is gone.
const GONE: [&str; 5] = [
    "Cannot find context",
    "Could not find object",
    "navigated or closed",
    "Session with given id not found",
    "Execution context was destroyed",
];

/// The value DevTools `answered`, or why there's none, a failure logged
/// as one to `doing`.
fn value(doing: &str, answered: Result<Value>) -> Result<Value, Unheard> {
    let why = match answered {
        Ok(answer) => match answer.get("exceptionDetails") {
            None => return Ok(answer["result"].clone()),
            Some(thrown) => format!("the page: {thrown}"),
        },
        Err(err) => format!("{err:#}"),
    };
    if GONE.iter().any(|gone| why.contains(gone)) {
        return Err(Unheard::Gone);
    }
    let (why, _) = crate::capped(&why, crate::settings::get().note_bytes);
    link_format::aside_failed(doing, &link_format::clean(why));
    Err(Unheard::Failed)
}

impl Page<'_> {
    /// Watches the page for what a click or a key copies, until
    /// [`Self::copied`]. One too busy to be watched is clicked all the
    /// same.
    pub(crate) fn watch_copying(&mut self) {
        let settings = crate::settings::get();
        let session = self.tab.session.clone();
        // A name no page can expect. The watch takes it from the page and
        // the frames the page can reach; another frame may find it, and the
        // page after this one, and neither knows the word.
        let random = || format!("{:x}", RandomState::new().build_hasher().finish());
        let tells = format!("told{}", random());
        let word = random();
        let object = value(
            "hear what a page copies",
            self.cdp.call(
                "Runtime.addBinding",
                json!({"name": tells}),
                Some(&session),
                settings.copied(),
            ),
        )
        .and_then(|_| {
            let watched = self.cdp.call(
                "Runtime.evaluate",
                json!({"expression": format!("({})({}, {}, {}, {})",
                    include_str!("copying.js").trim(), json!(tells), json!(word), settings.told_chars,
                    settings.watched_ms), "objectGroup": GROUP}),
                Some(&session),
                settings.copied(),
            );
            let made = value("watch a page for what's copied", watched)?;
            let object = made["objectId"].as_str().map(str::to_string);
            object.ok_or(Unheard::Failed)
        });
        self.tab.watching = Some(Watch {
            session,
            object,
            tells,
            word,
        });
    }

    /// The last copy the page told of as it was made, if any.
    fn told(&self, watch: &Watch) -> Option<Heard> {
        let told = self.cdp.take(|e| {
            e["method"] == "Runtime.bindingCalled"
                && e["sessionId"] == watch.session.as_str()
                && e["params"]["name"] == watch.tells.as_str()
        });
        let last = told.iter().rev().find_map(|told| {
            let said = told["params"]["payload"].as_str()?;
            said.strip_prefix(watch.word.as_str())
        })?;
        Some(match last.strip_prefix('=') {
            Some(text) => Heard::of(text),
            None => Heard::Began,
        })
    }

    /// What `watch` has heard, ending it.
    /// The page can answer in its place, so nothing in it is trusted.
    fn heard(&self, watch: &Watch) -> Result<Heard, Unheard> {
        let settings = crate::settings::get();
        let object = watch.object.as_ref().map_err(|why| *why)?;
        let said = self.cdp.call(
            "Runtime.callFunctionOn",
            json!({"objectId": object, "returnByValue": true, "awaitPromise": true,
                "functionDeclaration":
                    "function(most, wait) { return this.end(most, wait); }",
                "arguments": [{"value": settings.copied_chars}, {"value": settings.copied_ms / 2}]}),
            Some(&watch.session),
            settings.copied(),
        );
        let said = value("read what a page copied", said)?;
        let said = &said["value"];
        if said.is_null() {
            return Ok(Heard::Nothing);
        }
        if said["long"] == true {
            return Ok(Heard::Long);
        }
        Ok(match said["text"].as_str() {
            Some(text) => Heard::of(text),
            None => Heard::Began,
        })
    }

    /// Keeps the text copied since the watch began, if any, and says so. A
    /// copy whose text can't be had leaves nothing to paste: what was copied
    /// before is no longer what the page's reader would paste.
    pub(crate) fn copied(&mut self) -> Option<String> {
        let watch = self.tab.watching.take()?;
        let heard = self.heard(&watch);
        for (method, params) in [
            ("Runtime.removeBinding", json!({"name": watch.tells})),
            ("Runtime.releaseObjectGroup", json!({"objectGroup": GROUP})),
        ] {
            let done = self.cdp.call(
                method,
                params,
                Some(&watch.session),
                crate::settings::get().copied(),
            );
            // Its failure is logged there, and a page gone needs neither.
            if value("end a page's watch", done).is_err() {
                break;
            }
        }
        let told = self.told(&watch);
        let heard = heard.or_else(|why| told.ok_or(why));
        let had = self.tab.copied.is_some();
        let most = crate::settings::get().copied_chars;
        let (kept, note) = match heard {
            Ok(Heard::Nothing) | Err(Unheard::Gone) => return None,
            Err(Unheard::Failed) if !had => return None,
            Ok(Heard::Text(text)) if text.is_empty() => (
                None,
                format!("{COPIED} something with no text in it, so there's nothing to paste."),
            ),
            Ok(Heard::Text(text)) => {
                let note = format!(
                    "{COPIED} {} characters, as plain text.",
                    text.chars().count()
                );
                (Some(text), note)
            }
            Ok(Heard::Long) => (
                None,
                format!(
                    "{COPIED} more than {most} characters, too many to keep: copy less at once to \
                     paste it."
                ),
            ),
            Ok(Heard::Began) => (
                None,
                format!(
                    "{COPIED} something whose text couldn't be had in time, so there's nothing to \
                     paste: copy it again, or type it with 'type'."
                ),
            ),
            Err(Unheard::Failed) => (
                None,
                "The page didn't say whether it copied something, so there's nothing to paste \
                 now: copy it again."
                    .to_string(),
            ),
        };
        self.tab.copied = kept;
        Some(note)
    }

    /// Pastes what this conversation copied where the page's focus is, for
    /// key `name`: the page is told of a paste, and what it doesn't take
    /// itself is typed, where there's a field to type it in.
    pub fn paste(&mut self, name: &str) -> Result<Vec<String>> {
        let Some(text) = self.tab.copied.clone() else {
            return Ok(vec![
                "Nothing was pasted: this conversation has copied no text here. Copy it first, or \
                 type it with 'type'."
                    .into(),
            ]);
        };
        self.tab.touch();
        self.forget_loading();
        let focus = self.evaluate(&format!(
            "({})({})",
            include_str!("paste.js").trim(),
            json!(text)
        ))?;
        let chars = text.chars().count();
        let (types, said) = match focus.as_str() {
            Some("taken") => (
                false,
                format!("pasted {chars} characters, as plain text, which the page took itself."),
            ),
            Some("field") => (true, format!("pasted {chars} characters, as plain text.")),
            Some("frame") => (
                true,
                format!(
                    "typed {chars} characters into another site's frame, which has the focus: \
                     whether a field there took them can't be read."
                ),
            ),
            _ => (
                false,
                "Nothing was pasted, as no field has the focus: 'click' one first.".into(),
            ),
        };
        if types {
            self.cdp.call(
                "Input.insertText",
                json!({"text": text}),
                Some(&self.tab.session),
                crate::settings::get().call(),
            )?;
        }
        let mut notes = vec![format!("Pressed {name}: {said}")];
        self.after_input(&mut notes);
        Ok(notes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page that answers past the limit itself is held to it here.
    #[test]
    fn a_page_cant_answer_past_the_limit() {
        let most = crate::settings::get().copied_chars;
        assert!(matches!(Heard::of(&"é".repeat(most)), Heard::Text(_)));
        assert!(matches!(Heard::of(&"x".repeat(most + 1)), Heard::Long));
    }
}
