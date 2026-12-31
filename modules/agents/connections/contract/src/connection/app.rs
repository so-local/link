//! The connection's own app a cloud has its owner make, its messages
//! pushed to the cloud (`describe --json`'s `app`): the platform's page
//! that makes an app from a manifest, the manifest the connection
//! declares, and the secret fields the owner enters from the app, kept
//! together in one secret. Each connection declares its own, as data in
//! its folder (Slack's `src/app.toml`).

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Where the agent's name goes in the manifest's strings.
const NAME: &str = "{name}";
/// Where the address its messages are pushed to goes.
const URL: &str = "{url}";

/// A connection's own app, as `describe --json` says it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct App {
    /// The page that makes an app, over HTTPS, with whatever its query
    /// always holds (`https://api.slack.com/apps?new_app=1`).
    pub page: String,
    /// The query parameter of `page` the manifest goes in, as JSON
    /// (`manifest_json`).
    pub query: String,
    /// The secret fields the owner enters from the app, in order, kept
    /// together in one secret as a JSON object of them
    /// (`bot_token`, `signing_secret`): the first is the bot's token.
    pub fields: Vec<String>,
    /// The one of [`App::fields`] its platform signs each push with,
    /// which checks a push in place of a secret the cloud makes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signs: Option<String>,
    /// What `sift` is handed, with no secret, for a push at the app's
    /// address before its owner connects it: it answers the platform's
    /// check of the address alone.
    #[serde(default)]
    pub unconnected: serde_json::Map<String, Value>,
    /// The app's manifest, `{name}` where the agent's name goes and
    /// `{url}` where the address its messages are pushed to goes, in its
    /// strings.
    pub manifest: Value,
}

impl App {
    /// Its declaration, as a connection keeps it in a TOML file of its
    /// own: an error unless it's whole ([`App::check`]).
    pub fn parse(text: &str) -> anyhow::Result<Self> {
        let app: App = toml::from_str(text)?;
        app.check()?;
        Ok(app)
    }

    /// An error unless its page is over HTTPS, it names a field the
    /// owner enters and signs with one of them, and its manifest holds
    /// the address its messages are pushed to.
    pub fn check(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.page.starts_with("https://"),
            "an app's page is over HTTPS"
        );
        anyhow::ensure!(!self.query.is_empty(), "an app names its query");
        anyhow::ensure!(!self.fields.is_empty(), "an app names its secret fields");
        if let Some(signs) = &self.signs {
            anyhow::ensure!(
                self.fields.contains(signs),
                "an app signs with one of its fields, not {signs:?}"
            );
        }
        anyhow::ensure!(
            self.manifest.to_string().contains(URL),
            "an app's manifest holds {URL}"
        );
        Ok(())
    }

    /// Its manifest for the agent named `name`, its messages pushed to
    /// `url`.
    pub fn manifest(&self, name: &str, url: &str) -> Value {
        filled(&self.manifest, name, url)
    }

    /// The page that makes the app for the agent named `name`, its
    /// messages pushed to `url`, with its manifest filled in.
    pub fn link(&self, name: &str, url: &str) -> String {
        let manifest = self.manifest(name, url).to_string();
        let joint = if self.page.contains('?') { '&' } else { '?' };
        format!(
            "{}{joint}{}={}",
            self.page,
            encoded(&self.query),
            encoded(&manifest)
        )
    }

    /// The secret's value, as the owner's entries kept together: each of
    /// [`App::fields`], none other, each a string.
    pub fn entries(&self, value: &str) -> anyhow::Result<serde_json::Map<String, Value>> {
        let Ok(Value::Object(entries)) = serde_json::from_str::<Value>(value) else {
            anyhow::bail!("the app's secret isn't a JSON object of its fields");
        };
        for field in &self.fields {
            anyhow::ensure!(
                entries
                    .get(field)
                    .and_then(Value::as_str)
                    .is_some_and(|v| !v.is_empty()),
                "the app's secret holds no {field}"
            );
        }
        anyhow::ensure!(
            entries.len() == self.fields.len(),
            "the app's secret holds fields it doesn't declare"
        );
        Ok(entries)
    }

    /// The owner's entries, `field` to its value, as the one secret's
    /// value that keeps them.
    pub fn kept(&self, entries: &[(&str, &str)]) -> anyhow::Result<String> {
        let mut kept = serde_json::Map::new();
        for (field, value) in entries {
            kept.insert((*field).to_string(), Value::String((*value).to_string()));
        }
        let text = Value::Object(kept).to_string();
        self.entries(&text)?;
        Ok(text)
    }
}

/// `value` with `{name}` and `{url}` filled in each string.
fn filled(value: &Value, name: &str, url: &str) -> Value {
    match value {
        Value::String(text) => Value::String(text.replace(NAME, name).replace(URL, url)),
        Value::Array(items) => Value::Array(items.iter().map(|v| filled(v, name, url)).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(k, v)| (k.clone(), filled(v, name, url)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// `text` percent-encoded for a query, every byte but RFC 3986's
/// unreserved ones.
fn encoded(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        App::parse(
            r#"
page = "https://example.com/apps?new_app=1"
query = "manifest_json"
fields = ["bot_token", "signing_secret"]
signs = "signing_secret"
unconnected = { unconnected = true }
[manifest]
name = "Link {name}"
events = { request_url = "{url}" }
"#,
        )
        .unwrap()
    }

    #[test]
    fn the_link_fills_the_manifest_in() {
        let app = app();
        let manifest = app.manifest("k3m4", "https://relay.example/h/abc");
        assert_eq!(manifest["name"], "Link k3m4");
        assert_eq!(
            manifest["events"]["request_url"],
            "https://relay.example/h/abc"
        );
        let link = app.link("k3m4", "https://relay.example/h/abc");
        assert!(
            link.starts_with("https://example.com/apps?new_app=1&manifest_json=%7B"),
            "{link}"
        );
        assert!(
            !link.contains(' ') && !link.contains('"') && !link.contains('{'),
            "{link}"
        );
    }

    #[test]
    fn the_secret_holds_each_field_and_none_other() {
        let app = app();
        let kept = app
            .kept(&[("bot_token", "xoxb-1"), ("signing_secret", "abc")])
            .unwrap();
        assert_eq!(app.entries(&kept).unwrap()["signing_secret"], "abc");
        assert!(app.kept(&[("bot_token", "xoxb-1")]).is_err());
        assert!(app.entries("xoxb-1").is_err());
        assert!(
            app.entries(r#"{"bot_token":"a","signing_secret":"b","other":"c"}"#)
                .is_err()
        );
    }

    #[test]
    fn a_declaration_is_whole() {
        let broken = |text: &str| App::parse(text).is_err();
        assert!(broken(
            "page = \"http://x\"\nquery = \"q\"\nfields = [\"a\"]\nmanifest = { u = \"{url}\" }"
        ));
        assert!(broken(
            "page = \"https://x\"\nquery = \"q\"\nfields = [\"a\"]\nsigns = \"b\"\nmanifest = { u = \"{url}\" }"
        ));
        assert!(broken(
            "page = \"https://x\"\nquery = \"q\"\nfields = [\"a\"]\nmanifest = { u = \"x\" }"
        ));
    }
}
