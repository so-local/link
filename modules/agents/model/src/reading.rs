//! What an install says of the agents whose memory reads with the model
//! just installed: how much each can search by meaning so far.

use link_format::{Foreign, Name, Note, clean, cmd, sentence};

/// What is said of each agent whose notes the model just installed hasn't
/// all read, and of any that can't be told.
pub(super) fn still_reading(
    readers: impl IntoIterator<Item = anyhow::Result<link_model_contract::readers::Readers>>,
) -> Vec<Note> {
    let untold = |why: &str| {
        Note(sentence!(
            "How much an agent can search by meaning isn't known: {}.",
            Foreign::new(why.trim_end_matches('.'))
        ))
    };
    let mut notes = Vec::new();
    for answer in readers {
        match answer {
            Ok(readers) => {
                notes.extend(readers.reading.iter().map(|reader| {
                    Note(sentence!(
                        "Your agent {} can search {} of the {} passages of its notes and \
                         conversations by meaning so far. {} says how far it is.",
                        Name::new("agent", clean(&reader.agent)),
                        reader.embedded,
                        reader.passages,
                        cmd!(
                            "lnk agent show --agent {}",
                            Name::new("agent", clean(&reader.agent))
                        )
                    ))
                }));
                notes.extend(readers.unread.iter().map(|why| untold(why)));
            }
            Err(err) => notes.push(untold(&format!("{err:#}"))),
        }
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_format::Out;
    use link_model_contract::readers::{Reader, Readers};

    /// An install names each agent still reading its notes with the model,
    /// how far it is and where to look again, and says what it can't tell.
    #[test]
    fn an_install_says_how_much_can_be_searched_by_meaning() {
        let readers = Readers {
            reading: vec![Reader {
                agent: "main".into(),
                passages: 3951,
                embedded: 0,
            }],
            unread: vec!["agent side: its index is broken".into()],
        };
        let (mut out, captured) = Out::capture(false, &["lnk-model", "model", "install"]);
        for note in still_reading([Ok(readers), Err(anyhow::anyhow!("no answer"))]) {
            out.block(note);
        }
        let said = format!("{}{}", captured.stdout(), captured.stderr());
        let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
        for expected in [
            "0 of the 3,951 passages",
            "lnk agent show --agent main",
            "agent side: its index is broken",
            "no answer",
        ] {
            assert!(said.contains(expected), "{expected:?} in {said}");
        }
        assert!(still_reading([Ok(Readers::default())]).is_empty());
    }
}
