//! What the helper says to the sandbox's launcher: each thing whole, after its
//! length, so that no file's name in one is taken for another. What's out of
//! turn, or can't be read, is an error, which stops the program.

use std::io::ErrorKind;
use std::os::fd::OwnedFd;
use std::sync::mpsc;

use anyhow::{Context, ensure};
use link_format::{Note, Report, Sentence, aside, sentence};
use serde::{Deserialize, Serialize};

/// One thing the helper says.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub(super) enum Word {
    /// It has looked at each path, so the program may start.
    Ready,
    /// It looks at them on a timer now.
    Timed,
    /// This machine can't do what it needs. Only before [`Word::Ready`]: no
    /// program runs until then, so none can bring it about.
    Unable,
    /// A file has another name.
    Named(String),
    /// A covered path was replaced, or is gone.
    Replaced(String),
    /// Why it ends.
    Why(String),
}

impl Word {
    /// As it's sent: how long it is, then the word.
    pub(super) fn sent(&self) -> std::io::Result<Vec<u8>> {
        let word = serde_json::to_vec(self)?;
        let long = u32::try_from(word.len()).map_err(std::io::Error::other)?;
        Ok([&long.to_le_bytes(), &word[..]].concat())
    }
}

/// Says one thing on the terminal.
pub(super) type Tells = Box<dyn FnOnce() + Send>;

/// What the helper has said.
#[derive(Debug, Default)]
pub(super) struct Said {
    /// Told once it's ready, or can't be. Closed untold where it failed.
    go: Option<OwnedFd>,
    pub(super) ready: bool,
    pub(super) unable: bool,
    pub(super) why: Option<String>,
    timed: bool,
    /// Where it's said again to whoever started the sandbox: a program may
    /// hold their terminal still, and hearing the helper never waits on that.
    /// None: here.
    tells: Option<mpsc::Sender<Tells>>,
    /// What isn't a whole word yet.
    part: Vec<u8>,
}

impl Said {
    /// Has the program start, by `go`, once it may, and says what's said by
    /// `tells`.
    pub(super) fn telling(go: Option<OwnedFd>, tells: mpsc::Sender<Tells>) -> Self {
        Self {
            go,
            tells: Some(tells),
            ..Self::default()
        }
    }

    /// Has `says` say it, now where nothing else takes it.
    pub(super) fn tell(&self, says: impl FnOnce() + Send + 'static) {
        let says: Tells = Box::new(says);
        let untold = match &self.tells {
            Some(tells) => tells.send(says).err().map(|untold| untold.0),
            None => Some(says),
        };
        if let Some(says) = untold {
            says();
        }
    }

    /// Hears `some` of what the helper sends, wherever it's cut.
    pub(super) fn hear(&mut self, some: &[u8]) -> anyhow::Result<()> {
        self.part.extend(some);
        while let Some((long, rest)) = self.part.split_first_chunk::<4>() {
            let long = u32::from_le_bytes(*long) as usize;
            let Some(word) = rest.get(..long) else { break };
            let word = serde_json::from_slice(word).context("its helper said what isn't a word")?;
            self.part.drain(..4 + long);
            self.word(word)?;
        }
        Ok(())
    }

    /// The helper has nothing more to say.
    pub(super) fn end(&self) -> anyhow::Result<()> {
        ensure!(
            self.part.is_empty(),
            "its helper ended in the middle of a word"
        );
        Ok(())
    }

    fn word(&mut self, word: Word) -> anyhow::Result<()> {
        let turn = match word {
            Word::Why(_) => self.why.is_none(),
            Word::Ready | Word::Unable => !self.ready && !self.unable && self.why.is_none(),
            Word::Timed => !self.timed && !self.unable && self.why.is_none(),
            Word::Named(_) | Word::Replaced(_) => self.ready && self.why.is_none(),
        };
        ensure!(turn, "its helper said {word:?} out of turn");
        match word {
            Word::Ready => {
                self.ready = true;
                self.go_on();
            }
            Word::Unable => {
                self.unable = true;
                self.go_on();
            }
            Word::Timed => {
                self.timed = true;
                self.tell(|| {
                    aside(Note(sentence!(
                        "Linux gives this user no more watches on files (another program may have \
                     taken them), so this run looks at each hidden path many times a second \
                     instead. A hidden file stays open a little longer once it's replaced."
                    )))
                });
            }
            Word::Named(why) => self.tell(move || {
                aside(
                    Report::warning(sentence!("A file has a name that nothing covers."))
                        .why(Sentence::adopt(&why)),
                )
            }),
            Word::Replaced(why) => self.tell(move || {
                aside(
                    Report::warning(sentence!("What this sandbox covers was changed."))
                        .why(Sentence::adopt(&why)),
                )
            }),
            Word::Why(why) => self.why = Some(why),
        }
        Ok(())
    }

    /// Has the first program inside go on.
    fn go_on(&mut self) {
        let Some(go) = self.go.take() else { return };
        match std::io::Write::write_all(&mut std::fs::File::from(go), b".") {
            // The sandbox has ended.
            Err(err) if err.kind() == ErrorKind::BrokenPipe => {}
            told => link_format::Reported::reported(told, "start the sandboxed program"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(words: &[Word], at_once: usize) -> (Said, anyhow::Result<()>) {
        let sent: Vec<u8> = words.iter().flat_map(|word| word.sent().unwrap()).collect();
        let mut said = Said::default();
        let mut some = sent.chunks(at_once);
        let heard = some.try_for_each(|some| said.hear(some));
        let heard = heard.and_then(|()| said.end());
        (said, heard)
    }

    /// A name with every byte a file's may hold is heard as that name, wherever
    /// the pipe cuts it, and says nothing else.
    #[test]
    fn a_name_is_never_another_word() {
        let bytes: Vec<u8> = (1..=255).filter(|byte| *byte != b'/').collect();
        let every = String::from_utf8_lossy(&bytes).into_owned();
        let forged = Word::Unable.sent().unwrap();
        let forged = String::from_utf8_lossy(&forged).into_owned();
        for name in [every, forged, "n\u{4}\u{3}".into(), "\n\"unable\"\n".into()] {
            let words = [
                Word::Ready,
                Word::Named(name.clone()),
                Word::Replaced(name.clone()),
                Word::Why(name.clone()),
            ];
            for at_once in [1, 7, 4096] {
                let (said, heard) = heard(&words, at_once);
                heard.unwrap();
                assert!(said.ready && !said.unable, "{name:?}");
                assert_eq!(said.why, Some(name.clone()));
            }
        }
    }

    /// Nothing unexpected passes: a word out of turn, half of one, or what
    /// isn't one.
    #[test]
    fn what_is_out_of_turn_is_an_error() {
        let (named, why) = (Word::Named("a".into()), Word::Why("b".into()));
        for words in [
            vec![Word::Ready, Word::Unable],
            vec![Word::Ready, Word::Ready],
            vec![Word::Unable, Word::Ready],
            vec![Word::Unable, named.clone()],
            vec![Word::Timed, Word::Timed],
            vec![named.clone()],
            vec![why.clone(), Word::Unable],
            vec![Word::Ready, why.clone(), named],
            vec![why.clone(), why.clone()],
        ] {
            assert!(heard(&words, 4096).1.is_err(), "{words:?}");
        }
        assert!(
            heard(&[Word::Timed, Word::Unable, why.clone()], 1)
                .1
                .is_ok()
        );
        let whole = why.sent().unwrap();
        let mut said = Said::default();
        said.hear(&whole[..whole.len() - 1]).unwrap();
        assert!(said.end().is_err());
        assert!(Said::default().hear(b"\x02\0\0\0{}").is_err());
    }
}
