//! The shapes a `credentials.toml` declares, and what of a text matches
//! one. It uses nothing else of this crate, so a program that isn't a test
//! can hold it as its own module and read the same list the same way.

use std::collections::BTreeMap;

/// The shapes, read from a `credentials.toml`.
pub struct Shapes {
    shapes: Vec<Shape>,
    /// An OpenSSH private key's, in a file's text less what may part it.
    key: regex::Regex,
    /// The files that may hold one.
    fixtures: Vec<String>,
}

/// The shape of one provider's credential.
struct Shape {
    provider: String,
    shape: regex::Regex,
    /// What its `value` is in an example.
    example: Option<regex::Regex>,
}

/// The name of the part of a shape an example may stand in for.
const VALUE: &str = "value";

impl Shapes {
    /// The shapes `text`, a `credentials.toml`, declares.
    pub fn parse(text: &str) -> Result<Self, String> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct File {
            shapes: BTreeMap<String, String>,
            examples: BTreeMap<String, String>,
            key: Key,
        }
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Key {
            shape: String,
            fixtures: Vec<String>,
        }
        let read =
            |of: &str, shape: &str| regex::Regex::new(shape).map_err(|e| format!("{of}: {e}"));
        let mut file: File = toml::from_str(text).map_err(|e| e.to_string())?;
        let shapes = file
            .shapes
            .into_iter()
            .map(|(provider, shape)| {
                let example = file.examples.remove(&provider);
                Ok(Shape {
                    shape: read(&provider, &shape)?,
                    example: example
                        .map(|example| read(&provider, &format!("^({example})$")))
                        .transpose()?,
                    provider,
                })
            })
            .collect::<Result<_, String>>()?;
        if let Some(provider) = file.examples.keys().next() {
            return Err(format!("an example of {provider}, which has no shape"));
        }
        Ok(Shapes {
            shapes,
            key: read("key", &file.key.shape)?,
            fixtures: file.key.fixtures,
        })
    }

    /// The provider whose credential `line` holds, if any.
    pub fn provider(&self, line: &str) -> Option<&str> {
        let real = |shape: &&Shape| {
            shape.shape.captures_iter(line).any(|found| {
                let value = found.name(VALUE).map(|value| value.as_str());
                let example = shape.example.as_ref().zip(value);
                !example.is_some_and(|(example, value)| example.is_match(value))
            })
        };
        let found = self.shapes.iter().find(real);
        found.map(|shape| shape.provider.as_str())
    }

    /// The line of `text` an OpenSSH private key begins on, if it holds one:
    /// its lines whole, broken in two, or a string's parts.
    pub fn key(&self, text: &str) -> Option<usize> {
        if !text.contains("BEGIN") {
            return None;
        }
        let mut whole = String::with_capacity(text.len());
        // Each line, by where in `whole` it begins.
        let mut lines = Vec::new();
        for line in text.lines() {
            lines.push(whole.len());
            let line = line.replace("\\n", "").replace("\\r", "");
            whole.extend(
                line.chars()
                    .filter(|c| !c.is_whitespace() && !"\"',\\".contains(*c)),
            );
        }
        let at = self.key.find(&whole)?.start();
        Some(lines.partition_point(|begins| *begins <= at))
    }

    /// Whether `file`, by its path from the tree's root, is one the list
    /// names, which may hold an OpenSSH private key.
    pub fn fixture(&self, file: &str) -> bool {
        self.fixtures.iter().any(|named| named == file)
    }

    /// Each line of `text` holding a credential, by its number, with the
    /// provider.
    pub fn lines<'a>(&'a self, text: &'a str) -> impl Iterator<Item = (usize, &'a str)> + 'a {
        text.lines()
            .enumerate()
            .filter_map(|(at, line)| self.provider(line).map(|p| (at + 1, p)))
    }
}
