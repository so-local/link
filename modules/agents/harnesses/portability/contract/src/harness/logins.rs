//! What `lnk-<name> logins <home>` answers: each provider the harness
//! could send prompts to with a login of its own, which Link neither
//! hands it nor sees used.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// The most bytes of a provider's name.
const MAX_PROVIDER: usize = 64;

/// The providers a harness keeps a login of its own for in one home: a
/// sign-in, or a key a person gave the harness itself. Never one Link
/// handed it, nor one that can only reach the address Link sets. Names
/// alone: no token, account or email.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Logins {
    pub providers: BTreeSet<Provider>,
}

/// A provider by the name Link knows it by (`anthropic`, `openai`), or
/// the harness's own for one Link doesn't: lowercase letters, digits,
/// `.`, `_` and `-`, so an email can't be one.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct Provider(String);

impl Provider {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Never what was given: it may be a secret in the wrong place.
#[derive(Debug, PartialEq, Eq)]
pub struct NotAProvider;

impl std::fmt::Display for NotAProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "a login's provider isn't a name of at most {MAX_PROVIDER} lowercase letters, digits, '.', '_' and '-'"
        )
    }
}

impl std::error::Error for NotAProvider {}

impl TryFrom<String> for Provider {
    type Error = NotAProvider;

    fn try_from(name: String) -> Result<Self, NotAProvider> {
        let named = !name.is_empty()
            && name.len() <= MAX_PROVIDER
            && name
                .bytes()
                .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-'));
        match named {
            true => Ok(Provider(name)),
            false => Err(NotAProvider),
        }
    }
}

impl Logins {
    /// Logins for each of `names`, each once.
    pub fn of<N: Into<String>>(names: impl IntoIterator<Item = N>) -> Result<Self, NotAProvider> {
        Ok(Logins {
            providers: names
                .into_iter()
                .map(|name| Provider::try_from(name.into()))
                .collect::<Result<_, _>>()?,
        })
    }

    /// The answer in `said`. An error says where it breaks and never what
    /// is there, since an adapter at fault may have printed a secret.
    pub fn read(said: &[u8]) -> anyhow::Result<Self> {
        serde_json::from_slice(said).map_err(|err| {
            anyhow::anyhow!(
                "its answer isn't a list of providers (line {}, column {})",
                err.line(),
                err.column()
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::Contract;

    #[test]
    fn logins_are_providers_each_once() {
        let logins = Logins::of(["openai", "anthropic", "openai"]).unwrap();
        let said = serde_json::to_string(&logins).unwrap();
        assert_eq!(said, r#"{"providers":["anthropic","openai"]}"#);
        assert_eq!(Logins::read(said.as_bytes()).unwrap(), logins);
        assert_eq!(
            Logins::read(br#"{"providers":[]}"#).unwrap(),
            Logins::default()
        );
    }

    /// An account, a token's shape or a field more is refused, and the
    /// refusal repeats none of it.
    #[test]
    fn an_answer_naming_more_than_providers_is_refused_unrepeated() {
        for said in [
            r#"{"providers":["owner@example.com"]}"#,
            r#"{"providers":["sk-ant-SECRET"]}"#,
            r#"{"providers":"SECRET"}"#,
            r#"{"providers":[],"SECRET":1}"#,
            "SECRET",
            "",
            "{}",
        ] {
            let err = format!("{:#}", Logins::read(said.as_bytes()).unwrap_err());
            assert!(!err.contains("SECRET") && !err.contains('@'), "{err}");
        }
    }

    /// An adapter that doesn't take the question says nothing of it, and that
    /// reads apart from one that answers it.
    #[test]
    fn a_contract_without_logins_does_not_answer_them() {
        let old: Contract = serde_json::from_str(r#"{"version": 3, "proxy": true}"#).unwrap();
        assert!(!old.logins);
        let answers: Contract =
            serde_json::from_str(r#"{"version": 4, "proxy": true, "logins": true}"#).unwrap();
        assert!(answers.logins);
    }
}
