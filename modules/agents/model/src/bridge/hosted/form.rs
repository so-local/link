//! A voice note's request, which is a form and not JSON: read strictly,
//! held to the fields its API's list names, and written afresh.

use super::dropped::Dropped;
use super::named::outside;
use super::shapes::{Rules, inline, plain};
use super::tools::{brings_tools, searching};
use link_model_contract::route::models::Models;
use serde_json::json;

/// The one API here that takes a form.
const HEARS: &str = "/v1/audio/transcriptions";

/// A form as it's sent.
#[derive(Debug)]
pub(super) struct Form {
    pub content_type: String,
    pub body: Vec<u8>,
    /// The names of the parts dropped from it.
    pub dropped: Dropped,
}

/// One part of a form.
struct Part<'a> {
    name: &'a str,
    filename: Option<&'a str>,
    kind: Option<&'a str>,
    data: &'a [u8],
}

/// Whether a request to `path`, its `Content-Type` headers `kinds`, is a
/// form its API takes.
pub(in crate::bridge) fn is_form(path: &str, kinds: &[&str]) -> bool {
    path == HEARS
        && kinds
            .iter()
            .any(|kind| kind.to_ascii_lowercase().starts_with("multipart/"))
}

/// The form `body` for a runtime here, held to `models`.
pub(in crate::bridge) fn here(
    models: &Models,
    kinds: &[&str],
    body: &[u8],
) -> Result<Vec<u8>, String> {
    Ok(checked(None, Some(models), kinds, body, false)?.body)
}

/// The form `body` as `rules` have it sent, its unlisted fields dropped
/// as a JSON request's are, or why it may not be. `listed` is as for
/// [`super::prepare`]. With no rules it's for a runtime here, which goes out
/// for nothing: held to `models` alone.
pub(super) fn checked(
    rules: Option<Rules<'_>>,
    models: Option<&Models>,
    kinds: &[&str],
    body: &[u8],
    listed: bool,
) -> Result<Form, String> {
    let [kind] = kinds else {
        return Err("a form with two content types".into());
    };
    let boundary = boundary(kind).ok_or("a form whose boundary can't be read")?;
    let mut dropped = Dropped::default();
    let mut names_one = false;
    let mut out = Vec::with_capacity(body.len());
    for part in parts(boundary, body)? {
        // `field[]` is one of a list's, `field[type]` one of an object's.
        let name = part.name.split('[').next().unwrap_or_default();
        let file = match rules.map(|rules| rules.part(HEARS, name)) {
            Some(Some(file)) => file,
            Some(None) => {
                dropped.add(plain(name).to_string());
                continue;
            }
            // One that a runtime could read as the model it names.
            None if name != "model" && name.trim().eq_ignore_ascii_case("model") => {
                return Err(format!("{} isn't how a form names a model", plain(name)));
            }
            None => false,
        };
        let said = || String::from_utf8_lossy(part.data);
        if name == "model" {
            names_one = true;
            let model = said();
            let allowed = |models: &Models| {
                models.hears.as_deref() == Some(&model)
                    || models.allows(rules.map_or("local", |rules| rules.provider), &model)
            };
            if !models.is_none_or(allowed) {
                return Err(outside(&model));
            }
        }
        // A runtime here is held to its models alone.
        let Some(rules) = rules else {
            write(&mut out, boundary, &part);
            continue;
        };
        if name == "model" {
            let request = json!({"model": said()});
            if let Some(why) = brings_tools(HEARS, &request) {
                return Err(why);
            }
            if let Some(model) = searching(rules.provider, &request).filter(|_| listed) {
                return Err(format!("{model} searches the web by nature"));
            }
        }
        // A voice the form refers to is in it, as its own file is.
        let named = match file || name == "file" && part.filename.is_none() {
            true => !std::str::from_utf8(part.data).is_ok_and(inline),
            false => !matches!(name, "prompt" | "keywords") && web(part.data),
        };
        if named {
            return Err(format!(
                "the provider would fetch {name}'s address for the sandbox \
                 (server-side tools are off)"
            ));
        }
        write(&mut out, boundary, &part);
    }
    if !names_one && models.is_some_and(|models| models.allow.is_some()) {
        return Err("the form names no model: name one in its model field".into());
    }
    out.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Ok(Form {
        content_type: format!("multipart/form-data; boundary=\"{boundary}\""),
        body: out,
        dropped,
    })
}

/// Whether `data` is a web address.
fn web(data: &[u8]) -> bool {
    let start = data.trim_ascii_start();
    ["http://", "https://"].iter().any(|scheme| {
        start
            .get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme.as_bytes()))
    })
}

fn write(out: &mut Vec<u8>, boundary: &str, part: &Part) {
    let mut head = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"",
        part.name
    );
    if let Some(filename) = part.filename {
        head.push_str(&format!("; filename=\"{filename}\""));
    }
    head.push_str("\r\n");
    if let Some(kind) = part.kind {
        head.push_str(&format!("Content-Type: {kind}\r\n"));
    }
    head.push_str("\r\n");
    out.extend_from_slice(head.as_bytes());
    out.extend_from_slice(part.data);
    out.extend_from_slice(b"\r\n");
}

/// The boundary `kind`, a form's content type, names.
fn boundary(kind: &str) -> Option<&str> {
    let (kind, parameters) = kind.split_once(';')?;
    if !kind.trim().eq_ignore_ascii_case("multipart/form-data") {
        return None;
    }
    let (name, value) = parameters.trim().split_once('=')?;
    let value = value
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
        .unwrap_or(value);
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"'()+_,-./:=?".contains(&byte);
    (name.eq_ignore_ascii_case("boundary")
        && (1..=70).contains(&value.len())
        && value.bytes().all(plain))
    .then_some(value)
}

/// The parts of `body`, each between two lines of `boundary`, with nothing
/// before the first or after the last.
fn parts<'a>(boundary: &str, body: &'a [u8]) -> Result<Vec<Part<'a>>, String> {
    const BROKEN: &str = "a form that can't be read";
    let line = format!("--{boundary}");
    let between = format!("\r\n{line}");
    let mut rest = body.strip_prefix(line.as_bytes()).ok_or(BROKEN)?;
    let mut parts = Vec::new();
    loop {
        if let Some(end) = rest.strip_prefix(b"--") {
            return match end {
                b"" | b"\r\n" => Ok(parts),
                _ => Err(BROKEN.into()),
            };
        }
        rest = rest.strip_prefix(b"\r\n").ok_or(BROKEN)?;
        let end = find(rest, between.as_bytes()).ok_or(BROKEN)?;
        parts.push(part(&rest[..end]).ok_or(BROKEN)?);
        rest = &rest[end + between.len()..];
    }
}

fn find(bytes: &[u8], what: &[u8]) -> Option<usize> {
    let first = *what.first()?;
    let mut from = 0;
    while let Some(at) = bytes[from..].iter().position(|byte| *byte == first) {
        if bytes[from + at..].starts_with(what) {
            return Some(from + at);
        }
        from += at + 1;
    }
    None
}

/// One part's head and data. A header other than its two is dropped.
fn part(bytes: &[u8]) -> Option<Part<'_>> {
    let end = find(bytes, b"\r\n\r\n")?;
    let (head, data) = (std::str::from_utf8(&bytes[..end]).ok()?, &bytes[end + 4..]);
    let (mut disposition, mut kind) = (None, None);
    for line in head.split("\r\n") {
        if line.chars().any(char::is_control) || line.starts_with(' ') {
            return None;
        }
        let (name, value) = line.split_once(':')?;
        let seen = match name.to_ascii_lowercase().as_str() {
            "content-disposition" => disposition.replace(value.trim()),
            "content-type" => kind.replace(value.trim()),
            _ => None,
        };
        if seen.is_some() {
            return None;
        }
    }
    let mut rest = disposition?.strip_prefix("form-data")?;
    let (mut name, mut filename) = (None, None);
    while !rest.is_empty() {
        let (key, value) = rest.strip_prefix(';')?.trim_start().split_once('=')?;
        let (value, after) = match value.strip_prefix('"') {
            Some(quoted) => quoted.split_once('"')?,
            None => value.split_at(value.find(';').unwrap_or(value.len())),
        };
        if value.contains('\\') || value.contains('"') {
            return None;
        }
        let seen = match key {
            "name" => name.replace(value),
            "filename" => filename.replace(value),
            // The same name in another writing.
            "filename*" => None,
            _ => return None,
        };
        if seen.is_some() {
            return None;
        }
        rest = after.trim_start();
    }
    Some(Part {
        name: name?,
        filename,
        kind,
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::{key, wired};
    use super::super::{Prepared, prepare};
    use super::HEARS;

    fn asked(provider: &str, kind: &str, body: &[u8]) -> Result<Prepared, String> {
        let head = format!(
            "POST /_link/model{HEARS} HTTP/1.1\r\nContent-Type: {kind}\r\nContent-Length: 1\r\n\r\n"
        );
        prepare(&key(provider), &wired(head.as_bytes()), body, true)
    }

    fn field(name: &str, value: &str) -> String {
        format!("--b1\r\ncontent-disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
    }

    const KIND: &str = "multipart/form-data; boundary=b1";
    const FILE: &str = "--b1\r\nContent-Disposition: form-data; name=\"file\"; \
                        filename=\"voice.ogg\"\r\nContent-Type: audio/ogg\r\n\r\nOggS\r\n--b2\r\n";

    /// A voice note's form reaches its provider with its listed fields, its
    /// file byte for byte, and nothing no list names.
    #[test]
    fn a_form_passes_with_its_listed_fields() {
        let kept = [
            field("model", "whisper-1"),
            field("timestamp_granularities[]", "word"),
        ];
        let body = format!(
            "{}{}{}{FILE}--b1--\r\n",
            kept[0],
            field("tools", "[]"),
            kept[1]
        );
        let prepared = asked("openai", KIND, body.as_bytes()).unwrap();
        let sent = String::from_utf8(prepared.bytes).unwrap();
        let (head, sent) = sent.split_once("\r\n\r\n").unwrap();
        assert_eq!(head.to_lowercase().matches("content-type:").count(), 1);
        assert!(head.contains("Content-Type: multipart/form-data; boundary=\"b1\""));
        assert!(head.contains(&format!("Content-Length: {}", sent.len())));
        let expected = format!("{}{}{FILE}--b1--\r\n", kept[0], kept[1])
            .replace("content-disposition", "Content-Disposition");
        assert_eq!(sent, expected);
    }

    /// What a provider could read another way, or go out for, is refused.
    #[test]
    fn a_form_that_could_mean_something_else_is_refused() {
        let model = field("model", "whisper-1");
        let twice = "--b1\r\nContent-Disposition: form-data; name=\"a\"; name=\"b\"\r\n\r\n\r\n";
        for (kind, body) in [
            (KIND, "{\"model\": \"whisper-1\"}".to_string()),
            (KIND, model.clone()),
            (KIND, format!("before\r\n{model}--b1--")),
            (KIND, format!("{model}--b1--\r\nafter")),
            (KIND, format!("{model}--b1more\r\n\r\n\r\n--b1--")),
            (KIND, format!("{twice}--b1--")),
            (KIND, "--b1\r\n\r\nno name\r\n--b1--".into()),
            (
                KIND,
                format!("{}--b1--", field("model", "maker/model@preset/mine")),
            ),
            (
                KIND,
                format!("{}--b1--", field("file", "https://files.example/a.ogg")),
            ),
            ("multipart/form-data", format!("{model}--b1--")),
            ("multipart/mixed; boundary=b1", format!("{model}--b1--")),
            (
                "multipart/form-data; boundary=b1\r\nContent-Type: multipart/form-data; boundary=b2",
                format!("{model}--b1--"),
            ),
        ] {
            assert!(
                asked("openai", kind, body.as_bytes()).is_err(),
                "{kind}: {body}"
            );
        }
        let whole = format!("{model}--b1--");
        assert!(asked("openai", KIND, whole.as_bytes()).is_ok());
        assert!(asked("openrouter", KIND, whole.as_bytes()).is_err());
    }

    /// A field given part by part passes as its whole does.
    #[test]
    fn a_field_given_in_parts_passes() {
        let parts = [
            field("model", "gpt-transcribe"),
            field("chunking_strategy[type]", "server_vad"),
            field("chunking_strategy[silence_duration_ms]", "200"),
            field("known_speaker_references[]", "data:audio/wav;base64,AAAA"),
        ]
        .concat();
        let body = format!("{parts}{FILE}--b1--\r\n");
        let prepared = asked("openai", KIND, body.as_bytes()).unwrap();
        let sent = String::from_utf8(prepared.bytes).unwrap();
        for name in [
            "chunking_strategy[type]",
            "chunking_strategy[silence_duration_ms]",
        ] {
            assert!(sent.contains(&format!("name=\"{name}\"")), "{sent}");
        }
    }

    /// A voice a form refers to, or its file, is in the form itself.
    #[test]
    fn a_form_names_no_address_of_a_file() {
        for name in ["file", "known_speaker_references[]"] {
            for written in [
                "\u{1}https://x.example/",
                "https:x.example",
                "ht\ntps://x.example/",
                "//x.example/a",
                "gs://bucket/a.ogg",
            ] {
                let body = format!(
                    "{}{}--b1--",
                    field("model", "whisper-1"),
                    field(name, written)
                );
                let why = asked("openai", KIND, body.as_bytes()).expect_err(written);
                assert!(why.contains("would fetch"), "{name} {written:?}: {why}");
            }
        }
    }
}
