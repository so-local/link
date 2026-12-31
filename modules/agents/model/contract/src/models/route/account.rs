//! Where an endpoint's owner buys more, as the endpoint's configuration
//! here names it. Link never takes one from an answer.

use serde::{Deserialize, Deserializer, Serialize};

/// The longest one a person is shown.
const MOST: usize = 200;

/// A page over HTTPS, at a public name, that's safe to show whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct AccountUrl(String);

impl AccountUrl {
    /// `url`, unless a person couldn't tell from it where it goes.
    pub fn new(url: &str) -> anyhow::Result<Self> {
        let rest = url.strip_prefix("https://").unwrap_or_default();
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        anyhow::ensure!(
            url.len() <= MOST
                && super::is_public_name(host)
                && path
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_./".contains(&b)),
            "it isn't a plain address over HTTPS"
        );
        Ok(Self(url.to_owned()))
    }
}

impl std::fmt::Display for AccountUrl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// One read where it's configured: a bad one is left out and logged, and
/// what it's beside still works.
pub fn kept<'de, D: Deserializer<'de>>(from: D) -> Result<Option<AccountUrl>, D::Error> {
    let Some(url) = Option::<String>::deserialize(from)? else {
        return Ok(None);
    };
    match AccountUrl::new(&url) {
        Ok(url) => Ok(Some(url)),
        Err(why) => {
            link_format::aside_failed("use an endpoint's account_url", &why);
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::At;
    use super::*;

    #[test]
    fn only_a_plain_page_over_https_is_shown() {
        for good in ["https://gw.example", "https://pay.gw.example/account/more"] {
            assert_eq!(AccountUrl::new(good).unwrap().to_string(), good);
        }
        let long = format!("https://gw.example/{}", "a".repeat(MOST));
        for bad in [
            "http://gw.example",
            "gw.example",
            "https://",
            "https://localhost/more",
            "https://127.0.0.1/more",
            "https://gw.example:8443/more",
            "https://gw.example@other.example/more",
            "https://gw.example/more?to=other",
            "https://gw.example/more now",
            "https://gw.example/\u{202e}more",
            "javascript:alert(1)",
            &long,
        ] {
            assert!(AccountUrl::new(bad).is_err(), "{bad}");
        }
    }

    /// A bad one is dropped alone, so its endpoint still answers.
    #[test]
    fn a_bad_one_is_dropped_alone() {
        let read = |url: &str| -> At {
            let at = serde_json::json!({"host": "gw.example", "account_url": url});
            serde_json::from_value(at).unwrap()
        };
        let good = read("https://gw.example/more");
        assert_eq!(
            good.account_url.unwrap().to_string(),
            "https://gw.example/more"
        );
        let bad = read("http://gw.example/more");
        assert_eq!((bad.host.as_str(), bad.account_url), ("gw.example", None));
    }
}
