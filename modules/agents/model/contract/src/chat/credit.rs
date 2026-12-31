//! What says a model's account is out of credit, as a provider's refusal
//! or a harness relaying it, and how an owner is told.

use std::collections::BTreeMap;

use serde_json::Value;

use super::refusal::Limit;

/// `spent.toml`: the statuses, codes and words of a refusal that says the
/// account can't pay.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Said {
    statuses: Vec<u16>,
    codes: BTreeMap<String, Spent>,
    words: BTreeMap<String, Spent>,
}

/// What a code or words of a refusal mean.
#[derive(Clone, Copy, Debug, Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Spent {
    pub limit: Option<Limit>,
    pub more: bool,
}

static SAID: std::sync::LazyLock<Said> = std::sync::LazyLock::new(|| {
    toml::from_str(include_str!("spent.toml")).expect("spent.toml is a Said")
});

/// What `body`, a refusal with `status`, says of an account that can't
/// pay, by its provider's code for it, else its words; none if it's
/// another refusal.
pub(super) fn spent(status: u16, body: &Value) -> Option<Spent> {
    if !SAID.statuses.contains(&status) {
        return None;
    }
    let error = &body["error"];
    // The closest code to the cause first.
    let codes = [
        &error["metadata"]["reason"],
        &error["metadata"]["limit_source"],
        &error["details"]["error_code"],
        &error["code"],
        &error["type"],
    ];
    let coded = codes
        .iter()
        .find_map(|code| SAID.codes.get(code.as_str()?).copied());
    coded.or_else(|| worded(error["message"].as_str()?))
}

fn worded(why: &str) -> Option<Spent> {
    let why = why.to_lowercase();
    let mut words = SAID.words.iter();
    words
        .find(|(words, _)| why.contains(words.as_str()))
        .map(|(_, spent)| *spent)
}

/// HTTP 402, payment required.
const PAYMENT_REQUIRED: u16 = 402;

/// Whether `said`, what an agent's harness answered when its turn failed,
/// relays its model's provider refusing as out of credit: HTTP 402, which
/// a harness writes between its own words and the provider's body
/// ("turn failed: 402: {...}"), or another status with the words
/// `spent.toml` lists.
pub fn relays_no_credit(said: &str) -> bool {
    let mut parts = said.split(": ");
    parts.any(|part| {
        part.parse::<u16>().is_ok_and(|status| {
            status == PAYMENT_REQUIRED
                || (SAID.statuses.contains(&status) && worded(said).is_some())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_harness_relaying_a_402_or_a_quota_refusal_is_out_of_credit() {
        assert!(relays_no_credit(
            "turn failed: 402: {\"message\":\"more credits\"}"
        ));
        assert!(relays_no_credit(
            "turn failed: 429: {\"error\":\"insufficient_quota\"}"
        ));
        assert!(!relays_no_credit("turn failed: 429: slow down"));
        assert!(!relays_no_credit("turn failed: 500: down"));
        assert!(!relays_no_credit("the harness's output ended"));
    }
}
