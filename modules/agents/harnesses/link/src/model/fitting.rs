//! A prompt's images and documents held to what its model takes in one
//! request. A provider that takes less than Link sends refuses the whole
//! request ([`TooLarge`]), and the same photos would be refused at each
//! turn after. So it's asked again at once with half of them, the latest
//! first, until it takes the request or none is left, and what it took is
//! remembered while this process lives.
//!
//! A provider that refuses a request over one file (locked, broken, of a
//! kind it doesn't read) would refuse the chat for good. So a request
//! refused for no reason it names is asked again without its files
//! ([`suspects`]), until it's taken, and those it was taken without are kept
//! out of that chat's later requests to that model for as long.
//!
//! Reasoning a model gave is sent back sealed or signed, and its provider
//! refuses it from another account, as after an agent moves. So a refused
//! request that holds any is asked again without it before its files are
//! tried, and what's thought after that goes back as before.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::*;
use client::{TooLarge, TooLong, declined, thought};
use link_harness_wire::evidence::request::{Contribution, Source};
use suspects::{Refused, Search};

mod suspects;

/// Which images and documents a prompt may hold.
#[derive(Clone, Debug, PartialEq)]
pub struct Room {
    /// How many bytes of them.
    pub bytes: u64,
    /// Those left out as its model refused the request with them in.
    pub refused: Vec<Refused>,
    /// Whether its model takes no more, rather than Link sending no more.
    pub models: bool,
    /// The last event whose reasoning is left out, with all before it, as
    /// its model refused the request with it in.
    pub unthought: Option<u64>,
}

impl Default for Room {
    fn default() -> Self {
        Self {
            bytes: PARTS_SENT_MAX,
            refused: Vec::new(),
            models: false,
            unthought: None,
        }
    }
}

impl Room {
    /// Whether the reasoning of the event numbered `seq` is sent back.
    pub fn thinks(&self, seq: u64) -> bool {
        self.unthought.is_none_or(|last| seq > last)
    }

    /// Whether `part` is left out as its model refused the request with it in.
    pub fn refuses(&self, part: &Part) -> bool {
        self.refused.iter().any(|refused| refused.part == *part)
    }

    /// Why `part` is left out.
    pub fn why(&self, part: &Part) -> String {
        if let Some(refused) = self.refused.iter().find(|refused| refused.part == *part) {
            return refused.why.to_string();
        }
        match self.models {
            true => "this model takes less at once".into(),
            false => format!(
                "a prompt holds at most {} MiB of images and documents, the latest first",
                PARTS_SENT_MAX >> 20
            ),
        }
    }
}

/// A part a prompt had no room for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Left {
    /// The event it came with.
    pub seq: u64,
    pub name: String,
    /// Why ([`Room::why`]).
    pub why: String,
}

/// What a person is told of `left`, the parts they just sent that their
/// model never saw, by why.
pub fn unseen(left: &[&Left]) -> String {
    let without: Vec<String> = left
        .chunk_by(|a, b| a.why == b.why)
        .map(|alike| {
            let names: Vec<&str> = alike.iter().map(|left| left.name.as_str()).collect();
            format!("{}, since {}", names.join(", "), alike[0].why)
        })
        .collect();
    format!(
        "[Link: this answer was written without {}.]",
        without.join("; and without ")
    )
}

/// The bytes of parts a model refused and took in one request.
#[derive(Clone, Copy)]
struct Size {
    /// The fewest it refused.
    refused: u64,
    /// The most it took since.
    taken: u64,
    /// When it last refused one.
    at: Instant,
}

/// The chat [`Shown::chat`] names: the thread, of that agent of that owner's.
pub fn chat(agent: &crate::agent::Agent, thread: &crate::agent::Thread) -> String {
    format!("{}/{}/{}", agent.owner(), agent.id(), thread.name())
}

/// What each model takes in one request, by its name where it's asked:
/// only those that refused one lately, as a provider may take more later.
pub struct Sizes {
    /// How long a refusal is remembered.
    lasts: Duration,
    parts: Mutex<HashMap<String, Size>>,
    /// The fewest bytes of words each refused with no parts beside them.
    words: Mutex<HashMap<String, (u64, Instant)>>,
    /// The files each chat's requests were taken without, by the model and
    /// the chat, as a file's path is its chat's own: groups, each with one at
    /// least that was refused, and when they were last found.
    files: Mutex<HashMap<(String, String), (suspects::Groups, Instant)>>,
    /// The last event whose reasoning each chat's requests were taken
    /// without ([`Room::unthought`]), by the model and the chat.
    unthought: Mutex<HashMap<(String, String), (u64, Instant)>>,
}

impl Default for Sizes {
    fn default() -> Self {
        Self::lasting(crate::limits::refusals_last())
    }
}

impl Sizes {
    /// Each refusal remembered for `lasts`.
    fn lasting(lasts: Duration) -> Self {
        Self {
            lasts,
            parts: Mutex::default(),
            words: Mutex::default(),
            files: Mutex::default(),
            unthought: Mutex::default(),
        }
    }

    fn unthought(&self) -> std::sync::MutexGuard<'_, HashMap<(String, String), (u64, Instant)>> {
        let mut unthought = self.unthought.lock().unwrap_or_else(|e| e.into_inner());
        unthought.retain(|_, (_, at)| at.elapsed() < self.lasts);
        unthought
    }

    fn sizes(&self) -> std::sync::MutexGuard<'_, HashMap<String, Size>> {
        let mut parts = self.parts.lock().unwrap_or_else(|e| e.into_inner());
        parts.retain(|_, size| size.at.elapsed() < self.lasts);
        parts
    }

    fn words(&self) -> std::sync::MutexGuard<'_, HashMap<String, (u64, Instant)>> {
        let mut words = self.words.lock().unwrap_or_else(|e| e.into_inner());
        words.retain(|_, (_, at)| at.elapsed() < self.lasts);
        words
    }

    /// The files `model` refused in `chat`.
    fn groups(&self, model: &str, chat: &str) -> suspects::Groups {
        let mut files = self.files.lock().unwrap_or_else(|e| e.into_inner());
        files.retain(|_, (_, at)| at.elapsed() < self.lasts);
        let found = files.get(&(model.to_string(), chat.to_string()));
        found.map(|(groups, _)| groups.clone()).unwrap_or_default()
    }

    /// Keeps `groups` as those `model` refused in `chat`.
    fn keep(&self, model: &str, chat: &str, groups: suspects::Groups) {
        let mut files = self.files.lock().unwrap_or_else(|e| e.into_inner());
        files.insert((model.into(), chat.into()), (groups, Instant::now()));
    }

    /// The room `model` is asked with first in `chat`, its newest message's
    /// parts `newest` bytes: what it took, or those where it's never refused
    /// as few.
    pub fn room(&self, model: &str, chat: &str, newest: u64) -> Room {
        let refused = Search::of(self.groups(model, chat)).without();
        let unthought = self.unthought();
        let unthought = unthought.get(&(model.to_string(), chat.to_string()));
        let unthought = unthought.map(|(last, _)| *last);
        let Some(size) = self.sizes().get(model).copied() else {
            return Room {
                refused,
                unthought,
                ..Room::default()
            };
        };
        let held = size.taken.max(size.refused / 2);
        let bytes = match newest > held && newest < size.refused {
            true => newest,
            false => held,
        };
        Room {
            bytes,
            refused,
            models: true,
            unthought,
        }
    }

    /// `model` refused `sent` bytes of parts: how many to ask it with again,
    /// always fewer.
    fn refused(&self, model: &str, sent: u64) -> u64 {
        let mut sizes = self.sizes();
        let size = sizes.entry(model.to_string()).or_insert(Size {
            refused: sent,
            taken: 0,
            at: Instant::now(),
        });
        size.at = Instant::now();
        size.refused = size.refused.min(sent);
        if size.taken >= sent {
            size.taken = 0;
        }
        size.taken.max(sent / 2)
    }

    /// `model` took a request with `room`.
    fn took(&self, model: &str, room: &Room) {
        if let Some(size) = self.sizes().get_mut(model) {
            size.taken = size.taken.max(room.bytes);
        }
    }

    fn known(&self, model: &str) -> Option<Size> {
        self.sizes().get(model).copied()
    }

    /// `model`'s size as it was: its refusals were never of its parts.
    fn restore(&self, model: &str, known: Option<Size>) {
        let mut sizes = self.sizes();
        match known {
            Some(size) => sizes.insert(model.to_string(), size),
            None => sizes.remove(model),
        };
    }
}

/// The bytes of the parts of `events` since the last answer: those a turn
/// is about.
pub fn newest(events: &[Event]) -> u64 {
    let since = events
        .iter()
        .rev()
        .take_while(|e| e.role != event::ASSISTANT);
    since
        .flat_map(|e| &e.parts)
        .filter(|part| part.kind != Kind::Voice)
        .map(|part| part.bytes)
        .sum()
}

/// A prompt's conversation, as projected for `room`, and how it's projected
/// again for another.
pub struct Shown<'a> {
    pub projection: &'a Projection,
    pub room: Room,
    pub newest: u64,
    /// Its chat ([`chat`]).
    pub chat: &'a str,
    pub project: &'a (dyn Fn(Room) -> Projection + Send + Sync),
}

/// What records a request before it's sent, and the sources of its messages.
pub type Observer<'a> =
    &'a (dyn Fn(&Model, &Prompt<'_>, &[Contribution]) -> anyhow::Result<u64> + Send + Sync);

/// Asks `model`, known to `sizes` as `key`, to answer `prompt`, whose
/// messages are `shown`'s, with fewer of its parts each time it's refused
/// as too large. The answer, and the parts it was written without.
/// [`TooLong`] when it's too large with none, and at once, with nothing
/// sent, when it holds as many words as were refused with none.
#[expect(
    clippy::too_many_arguments,
    reason = "the model call's inputs and what its parts are held to"
)]
pub async fn answer(
    client: &reqwest::Client,
    model: &Model,
    (sizes, key): (&Sizes, &str),
    prompt: &Prompt<'_>,
    shown: &Shown<'_>,
    pieces: &mpsc::Sender<String>,
    separate: bool,
    cancelled: tokio::sync::watch::Receiver<bool>,
    first: Option<std::time::Duration>,
    observer: Option<Observer<'_>>,
) -> anyhow::Result<(Event, Vec<Left>)> {
    let words = words(prompt);
    let refused = sizes.words().get(key).copied();
    if refused.is_some_and(|(refused, _)| words >= refused) {
        return Err(TooLong("the model refused as many words before".into()).into());
    }
    let known = sizes.known(key);
    let mut room = sizes.room(key, shown.chat, shown.newest);
    let mut again = (room != shown.room).then(|| (shown.project)(room.clone()));
    let mut search = Search::of(sizes.groups(key, shown.chat));
    // The last reasoning left out here, while that alone is what's new.
    let mut left_out = None;
    loop {
        let projection = again.as_ref().unwrap_or(shown.projection);
        let asked = Prompt {
            messages: &projection.messages,
            ..*prompt
        };
        let observing = observer.map(|observer| {
            move |model: &Model, prompt: &Prompt<'_>| observer(model, prompt, &projection.sources)
        });
        let answered = answer_observed(
            client,
            model,
            &asked,
            pieces,
            separate,
            cancelled.clone(),
            first,
            observing.as_ref().map(|o| o as &dyn RequestObserver),
        )
        .await;
        match answered {
            Ok(event) => {
                sizes.took(key, &room);
                if let Some(last) = left_out {
                    let chat = (key.to_string(), shown.chat.to_string());
                    sizes.unthought().insert(chat, (last, Instant::now()));
                }
                if let Some(groups) = search.taken() {
                    sizes.keep(key, shown.chat, groups);
                }
                return Ok((event, projection.left.clone()));
            }
            Err(err) if err.is::<TooLarge>() => {
                let sent = sent(&projection.messages);
                if sent == 0 {
                    // Its words were what was refused, never its parts.
                    sizes.restore(key, known);
                    sizes
                        .words()
                        .insert(key.to_string(), (words, Instant::now()));
                    return Err(TooLong(format!("{err}, with no images or documents in it")).into());
                }
                room.bytes = sizes.refused(key, sent);
                room.models = true;
                again = Some((shown.project)(room.clone()));
            }
            Err(err) if declined(&err) => {
                // Its reasoning first, all at once: an answer loses less
                // without it than without a file.
                if let Some(last) = thought_last(projection, model) {
                    left_out = Some(last);
                    room.unthought = Some(last);
                    again = Some((shown.project)(room.clone()));
                    continue;
                }
                // Refused without it too, so it wasn't why.
                left_out = None;
                // Never the files: said as it was.
                if !search.refused(held(projection)) {
                    return Err(err);
                }
                room.refused = search.without();
                again = Some((shown.project)(room.clone()));
            }
            Err(err) => return Err(err),
        }
    }
}

/// The last event of `projection` whose reasoning goes back to `model`.
fn thought_last(projection: &Projection, model: &Model) -> Option<u64> {
    // not an error: a model with no name is refused when it's asked
    let name = model.named().unwrap_or_default();
    let thinks = |source: &&Contribution| {
        projection
            .messages
            .get(source.message as usize)
            .is_some_and(|message| thought(message, &model.provider, &name).next().is_some())
    };
    let seqs = projection.sources.iter().filter(thinks);
    seqs.filter_map(|source| match source.source {
        Source::Native { seq } | Source::Imported { seq } => Some(seq),
        _ => None,
    })
    .max()
}

/// The files `projection` holds, the latest first, and whether each is
/// locked.
fn held(projection: &Projection) -> Vec<(Part, bool)> {
    let locked: Vec<&Media> = parts(&projection.messages)
        .filter(|media| media.locked())
        .collect();
    let sources = projection.sources.iter().rev();
    sources
        .flat_map(|source| source.media.iter().rev())
        .map(|part| {
            let named =
                |media: &&Media| media.name == part.name && media.bytes.len() as u64 == part.bytes;
            (part.clone(), locked.iter().any(named))
        })
        .collect()
}

/// The bytes of the words `prompt` holds.
fn words(prompt: &Prompt<'_>) -> u64 {
    let messages = prompt.messages.iter().map(|message| {
        let calls = message.calls.iter().map(|c| c.arguments.to_string().len());
        let answers = message.answers.iter().map(|answer| answer.text.len());
        message.text.len() + calls.chain(answers).sum::<usize>()
    });
    (prompt.system.len() + messages.sum::<usize>()) as u64
}

/// The bytes of the parts `messages` hold.
fn sent(messages: &[Message]) -> u64 {
    parts(messages).map(|part| part.bytes.len() as u64).sum()
}

/// The parts `messages` hold.
fn parts(messages: &[Message]) -> impl Iterator<Item = &Media> {
    messages.iter().flat_map(|message| {
        let answers = message.answers.iter().flat_map(|answer| &answer.parts);
        message.parts.iter().chain(answers)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each refusal asks with less, what was taken is where the next turn
    /// starts, and a newer photo between the two is tried.
    #[test]
    fn a_model_is_asked_with_what_it_took() {
        let sizes = Sizes::default();
        assert_eq!(sizes.room("a", "chat", 5), Room::default());
        sizes.took("a", &Room::default());
        assert_eq!(sizes.room("a", "chat", 5), Room::default());
        let bytes = sizes.refused("a", 1000);
        assert_eq!(bytes, 500);
        let room = Room {
            bytes,
            ..Room::default()
        };
        sizes.took("a", &room);
        assert_eq!(sizes.room("a", "chat", 100).bytes, 500);
        assert_eq!(sizes.room("a", "chat", 800).bytes, 800);
        assert_eq!(sizes.room("a", "chat", 1000).bytes, 500);
        assert_eq!(sizes.refused("a", 800), 500);
        assert_eq!(sizes.refused("a", 500), 250);
        assert_eq!(sizes.room("b", "chat", 5), Room::default());
    }

    /// A refusal is forgotten in time, so a provider that takes more later
    /// is sent more.
    #[test]
    fn a_refusal_is_forgotten_in_time() {
        for (lasts, held) in [(Duration::from_secs(3600), true), (Duration::ZERO, false)] {
            let sizes = Sizes::lasting(lasts);
            sizes.refused("a", 1000);
            sizes.words().insert("a".into(), (1000, Instant::now()));
            assert_eq!(sizes.room("a", "chat", 5) != Room::default(), held);
            assert_eq!(sizes.words().contains_key("a"), held);
        }
    }

    /// Photos past what Link sends at once are said to be past Link's own
    /// most, and past what a model takes, to be past that model's.
    #[test]
    fn a_photo_left_out_says_whose_most_it_was_past() {
        let photo = |seq, name: &str| Event {
            seq,
            parts: vec![crate::event::Part {
                kind: Kind::Image,
                file: format!("{seq}.png"),
                name: Some(name.into()),
                media: "image/png".into(),
                bytes: 15 << 20,
            }],
            ..Event::user("Look.")
        };
        let events = [photo(1, "one.png"), photo(2, "two.png")];
        let mut digests = Digests::default();
        for (room, why) in [
            (Room::default(), "a prompt holds at most 20 MiB of images"),
            (
                Room {
                    bytes: 15 << 20,
                    models: true,
                    ..Room::default()
                },
                "this model takes less at once",
            ),
        ] {
            let read = |_: &crate::event::Part| Ok(vec![]);
            let shown = projected_within(&events, true, &read, room, &mut digests);
            let left: Vec<&Left> = shown.left.iter().collect();
            assert_eq!(left.len(), 1);
            let said = unseen(&left);
            assert!(said.contains("one.png") && said.contains(why), "{said}");
        }
    }

    /// A file refused is left out in its own chat with that model alone, and
    /// only for as long as a refusal is remembered.
    #[test]
    fn a_refused_file_is_its_chats_and_forgotten_in_time() {
        let part = Part {
            kind: link_model_contract::chat::media::Kind::Document,
            media: "application/pdf".into(),
            name: None,
            file: "parts/a.pdf".into(),
            bytes: 1,
        };
        let refused = |sizes: &Sizes| {
            let mut search = Search::of(Vec::new());
            assert!(search.refused(vec![(part.clone(), false)]));
            sizes.keep("a", "chat", search.taken().unwrap());
        };
        let sizes = Sizes::lasting(Duration::from_secs(3600));
        refused(&sizes);
        assert!(sizes.room("a", "chat", 0).refuses(&part));
        assert!(!sizes.room("a", "other", 0).refuses(&part));
        assert!(!sizes.room("b", "chat", 0).refuses(&part));
        let forgets = Sizes::lasting(Duration::ZERO);
        refused(&forgets);
        assert!(!forgets.room("a", "chat", 0).refuses(&part));
    }
}
