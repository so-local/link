//! What a message holds, fitted to its harness: a text file goes as its
//! text, and what the harness can't take is left out, which the person and
//! the model are told, since a harness drops it without a word.

use std::sync::LazyLock;

use agent_client_protocol::schema::v1::{
    AgentCapabilities, ContentBlock, EmbeddedResourceResource, TextContent,
};
use link_model_contract::chat::media;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Limits {
    text_most: usize,
    name_most: usize,
}

static LIMITS: LazyLock<Limits> =
    LazyLock::new(|| toml::from_str(include_str!("fitting.toml")).expect("the hub's fitting.toml"));

/// `blocks`, each text file among them as its text, and what was left out
/// of them, with why.
pub(crate) fn texts(blocks: &mut Vec<ContentBlock>) -> Vec<String> {
    let mut left = Vec::new();
    blocks.retain_mut(|block| {
        let ContentBlock::Resource(resource) = &*block else {
            return true;
        };
        let EmbeddedResourceResource::BlobResourceContents(file) = &resource.resource else {
            return true;
        };
        // Its sender's words, so quoted and short wherever they're said.
        let said = |text: &str| -> String {
            link_format::clean(text)
                .chars()
                .take(LIMITS.name_most)
                .collect()
        };
        let name = said(file.uri.trim_start_matches("file:///"));
        let kind = said(file.mime_type.as_deref().unwrap_or_default());
        let text =
            (kind.starts_with("text/")).then(|| media::decode(&file.blob).map(String::from_utf8));
        match text {
            Some(Ok(Ok(text))) if text.len() <= LIMITS.text_most => {
                *block = ContentBlock::Text(TextContent::new(format!("[File {name:?}]\n{text}")));
                return true;
            }
            Some(Ok(Ok(_))) => left.push(format!(
                "{name:?} (a text file is passed on up to {} KB)",
                LIMITS.text_most / 1000
            )),
            Some(_) => left.push(format!("{name:?} (it isn't text in UTF-8)")),
            None => left.push(format!("{name:?} (this harness reads no {kind:?})")),
        }
        false
    });
    left
}

/// Drops from `blocks` what a harness of `caps` takes none of, and each
/// image over `image_most` bytes, and says what, with why.
pub(crate) fn taken(
    blocks: &mut Vec<ContentBlock>,
    caps: &AgentCapabilities,
    image_most: Option<usize>,
) -> Vec<String> {
    let takes = &caps.prompt_capabilities;
    let mut left = Vec::new();
    blocks.retain(|block| {
        let why = match block {
            ContentBlock::Image(_) if !takes.image || image_most == Some(0) => {
                "an image (this harness or its model takes none)".into()
            }
            ContentBlock::Image(image) => match image_most {
                // Four characters of base64 hold three bytes.
                Some(most) if image.data.len() / 4 * 3 > most => {
                    format!("an image (one is passed on up to {} KB)", most / 1000)
                }
                _ => return true,
            },
            ContentBlock::Audio(_) if !takes.audio => {
                "a voice note (this harness takes none)".into()
            }
            _ => return true,
        };
        left.push(why);
        false
    });
    left
}

/// How the person is told what was `left` out of their message.
pub(crate) fn told(left: &[String]) -> String {
    format!("(Left out: {}.)", left.join("; "))
}

#[cfg(test)]
mod tests {
    use agent_client_protocol::schema::v1::{
        AudioContent, BlobResourceContents, EmbeddedResource, ImageContent, PromptCapabilities,
    };

    use super::*;

    fn file(name: &str, media: &str, blob: &str) -> ContentBlock {
        let blob = BlobResourceContents::new(blob, format!("file:///{name}"));
        ContentBlock::Resource(EmbeddedResource::new(
            EmbeddedResourceResource::BlobResourceContents(blob.mime_type(media.to_string())),
        ))
    }

    #[test]
    fn a_text_file_goes_as_its_text_and_any_other_is_said_to_be_left_out() {
        let mut blocks = vec![
            "Read these".into(),
            // "HARBOR SIX", then a byte that UTF-8 never has.
            file("n.txt", "text/plain", "SEFSQk9SIFNJWA=="),
            file("b.txt", "text/plain", "/w=="),
            file("n.pdf", "application/pdf", "JVBERi0="),
        ];
        let left = texts(&mut blocks);
        let expected: [ContentBlock; 2] =
            ["Read these".into(), "[File \"n.txt\"]\nHARBOR SIX".into()];
        assert_eq!(blocks, expected);
        assert_eq!(
            told(&left),
            "(Left out: \"b.txt\" (it isn't text in UTF-8); \"n.pdf\" (this harness reads no \
             \"application/pdf\").)"
        );
    }

    #[test]
    fn what_a_harness_takes_none_of_is_left_out() {
        let image = || ContentBlock::Image(ImageContent::new("AAAA".repeat(500), "image/png"));
        let voice = || ContentBlock::Audio(AudioContent::new("AAAA", "audio/ogg"));
        let sees = PromptCapabilities::new().image(true);
        for (takes, most, kept) in [
            (PromptCapabilities::new(), None, 0),
            (sees.clone(), None, 1),
            (sees.clone(), Some(1500), 1),
            (sees.clone(), Some(1000), 0),
            (sees.clone(), Some(0), 0),
            (sees.audio(true), None, 2),
        ] {
            let caps = AgentCapabilities::new().prompt_capabilities(takes);
            let mut blocks = vec![image(), voice()];
            let left = taken(&mut blocks, &caps, most);
            assert_eq!((blocks.len(), left.len()), (kept, 2 - kept), "{left:?}");
        }
    }
}
