//! Why a model's provider refused a request, as one closed kind with the
//! facts a person can act on, read from what each provider documents. Link
//! writes the words here, for every place that tells a person.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Failure, credit, wait};
use crate::models::selection::Route;
use crate::route::account::AccountUrl;

/// Which of an account's limits refused a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Limit {
    /// The month's allowance is used up.
    Period,
    Week,
    Day,
    /// This one request could cost more than the whole limit, so waiting
    /// never helps.
    Request,
    /// The most in one go is spent: it works again within minutes.
    Session,
    /// A lot was used in a short time.
    Share,
    /// The provider paused the service.
    Paused,
}

impl Limit {
    /// The HTTP status a limit comes with.
    fn status(self) -> u16 {
        match self {
            Limit::Share | Limit::Paused => 503,
            _ => 402,
        }
    }
}

/// What's known of a refusal besides its [`Failure`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limited {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<Limit>,
    /// When it works again, in seconds since 1970.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub again_at: Option<u64>,
    /// Whether adding credit lets it answer now.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub more: bool,
}

impl Limited {
    /// Whether nothing is known.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// How long from `now` until it works again, as a person is told it.
    fn again(&self, now: SystemTime) -> Option<String> {
        let at = UNIX_EPOCH.checked_add(Duration::from_secs(self.again_at?))?;
        let left = at.duration_since(now).ok()?;
        (!left.is_zero()).then(|| wait::words(left))
    }
}

/// Why a model request was refused, as it's carried to whoever tells a
/// person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Refusal {
    pub kind: Failure,
    #[serde(default, skip_serializing_if = "Limited::is_empty")]
    pub limited: Limited,
    /// Where the agent's owner buys more, as the endpoint's configuration
    /// here names it.
    #[serde(
        default,
        deserialize_with = "crate::route::account::kept",
        skip_serializing_if = "Option::is_none"
    )]
    pub account_url: Option<AccountUrl>,
    /// Whether the model is at an address its owner set, whose key is a
    /// secret of its own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own_address: bool,
    /// Whose key was refused, as the agent's settings name it. Never read
    /// from what a harness sends, whose command could be anything.
    #[serde(skip)]
    pub keyed: Option<Box<Keyed>>,
    /// The provider's own words ([`own_words`]), for the owner's terminal
    /// and the log ([`Refusal::terminal`]). Never for a chat.
    #[serde(
        default,
        deserialize_with = "kept_words",
        skip_serializing_if = "Option::is_none"
    )]
    pub said: Option<String>,
    /// What the refusal's words are known by ([`known_by`]), wherever a
    /// harness quotes them: only ever compared, never shown.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub known_by: Vec<String>,
}

/// The model an agent's own key is for, by the agent's settings: what its
/// owner needs to hand over another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Keyed {
    /// The model's provider and name, as the settings keep them.
    pub provider: String,
    pub model: String,
    /// The agent, as `--agent` takes it. Empty where it isn't known.
    pub agent: String,
}

impl Keyed {
    /// What the agent's owner is told when the provider refuses the key:
    /// whose it is, and the one command and variable that hand over the
    /// right one. The command is followed by words, never by the sentence's
    /// end mark, which a person copying it would copy too.
    pub fn refused(&self) -> String {
        let route = Route::of_saved(&self.provider, &self.model);
        let provider = route.as_ref().map(|route| route.provider);
        let whose = provider.map_or_else(
            || "its provider's".into(),
            |provider| format!("{}'s", provider.title()),
        );
        // One a module adds has none.
        let variable = provider
            .and_then(|provider| provider.variable())
            .map_or_else(String::new, |variable| {
                format!(", or once {variable} holds it")
            });
        let model = route.map_or_else(|| "<model>".into(), |route| route.to_string());
        let named = match self.agent.is_empty() {
            true => String::new(),
            false => format!(" --agent {}", self.agent),
        };
        format!(
            "its provider refused the agent's key, {whose}: run lnk agent model set {model}{named} at a terminal to be asked for the right one{variable}"
        )
    }
}

impl Refusal {
    pub fn new(kind: Failure, limited: Limited) -> Self {
        Self {
            kind,
            limited,
            account_url: None,
            own_address: false,
            keyed: None,
            said: None,
            known_by: Vec::new(),
        }
    }

    /// What the agent's owner is told ([`owner`]), with where to buy more.
    pub fn owner(&self, whose: &str, now: SystemTime) -> String {
        told(self, whose, now)
    }

    /// [`Refusal::owner`] in the owner's terminal, where what the provider
    /// said is shown too, as its words, when Link can't say how long the
    /// refusal lasts.
    pub fn terminal(&self, whose: &str, now: SystemTime) -> String {
        let told = self.owner(whose, now);
        let unsure = matches!(
            self.kind,
            Failure::NoCredit | Failure::RateLimited | Failure::TooLarge
        ) && self.limited.again_at.is_none();
        match &self.said {
            Some(said) if unsure => format!("{told}. The provider's own words: \"{said}\""),
            _ => told,
        }
    }

    /// Whether `text`, what a harness said, is known to hold nothing of
    /// this refusal's words. Where those aren't known, nor is that.
    pub fn is_not_in(&self, text: &str) -> bool {
        !self.known_by.is_empty() && !self.is_in(text)
    }

    /// Whether `text` is known to hold this refusal's words.
    pub fn is_in(&self, text: &str) -> bool {
        holds(text, &self.known_by)
    }

    /// What of `text`, all a harness said in the turn this ended, its chat
    /// may be shown: all of it, where none is this refusal's. Else what came
    /// before the turn's last call, whose text ends at `called`.
    pub fn answer_in<'a>(&self, text: &'a str, called: usize) -> Option<&'a str> {
        let shown = match self.is_not_in(text) {
            true => text,
            false => text.get(..called).filter(|before| !self.is_in(before))?,
        };
        (!shown.trim().is_empty()).then_some(shown)
    }

    /// What anyone else in a chat is told: that the agent can't answer
    /// and, where it's known, when it can, or that their message was too
    /// much. Never why, which is its owner's business.
    pub fn others(&self, now: SystemTime) -> String {
        if matches!(self.kind, Failure::TooLarge | Failure::TooLong) {
            return "This agent can't take this much at once. A shorter message or fewer files \
                    help."
                .into();
        }
        match (self.limited.again(now), self.limited.kind) {
            (Some(again), _) => format!("This agent can't answer now. It can in {again}."),
            (None, Some(Limit::Session)) => {
                "This agent can't answer now. It can within minutes.".into()
            }
            (None, _) => "This agent can't answer now.".into(),
        }
    }
}

/// The most characters of a provider's own words that are kept.
const SAID_MAX: usize = 300;

/// The longest a provider's error code is, in bytes.
const CODE_MAX: usize = 64;

/// What ends a provider's words that were cut.
const CUT: &str = "...";

/// `said`, a provider's own words, as they may be shown: cleaned and cut to
/// [`SAID_MAX`], and none at all where they hold a link, which nobody here
/// vouches for.
pub fn own_words(said: &str) -> Option<String> {
    let said = link_format::clean(said);
    let said = said.trim();
    if said.is_empty() || said.split_whitespace().any(links) {
        return None;
    }
    Some(match said.char_indices().nth(SAID_MAX) {
        Some((end, _)) => format!("{}{CUT}", said[..end].trim_end()),
        None => said.to_string(),
    })
}

/// Whether `text` holds any of the words that refusals are `known_by`.
fn holds(text: &str, known_by: &[String]) -> bool {
    let text = letters(text);
    known_by.iter().any(|words| text.contains(words))
}

/// How many letters and digits a refusal's words are known by at most, from
/// their start: a harness may cut them. Fewer than the least may be in any
/// answer.
const KNOWN_MOST: usize = 40;
const KNOWN_LEAST: usize = 8;

/// The most words of one refusal that are kept to know it by.
const KNOWN_WORDS: usize = 16;

/// What a refusal's words are known by in what a harness says: the start of
/// each text in its `body`, one a text holds as JSON too. None where the
/// body isn't JSON, as a page, which a harness may tell in any words.
pub fn known_by(body: &Value) -> Vec<String> {
    let mut known = Vec::new();
    let mut texts = vec![body.clone()];
    while let Some(at) = texts.pop() {
        match at {
            Value::Array(each) => texts.extend(each),
            Value::Object(each) => texts.extend(each.into_iter().map(|(_, value)| value)),
            Value::String(text) => {
                // Most texts are no JSON of their own.
                if let Ok(held @ (Value::Array(_) | Value::Object(_))) = serde_json::from_str(&text)
                {
                    texts.push(held);
                    continue;
                }
                known.extend(known_text(&text));
            }
            _ => {}
        }
    }
    known.truncate(KNOWN_WORDS);
    known
}

/// What `text` is known by, unless it's too short or a single word, as a
/// code or a model's name, which an answer may hold.
pub fn known_text(text: &str) -> Option<String> {
    let known: String = letters(text).chars().take(KNOWN_MOST).collect();
    let words = text.split_whitespace().nth(1).is_some();
    (words && known.chars().count() >= KNOWN_LEAST).then_some(known)
}

/// The letters and digits of `text` alone, whatever is around them, with
/// JSON's escapes undone however often it was quoted.
fn letters(text: &str) -> String {
    let text = link_format::clean(text);
    let mut kept = String::with_capacity(text.len());
    let mut rest = text.chars();
    while let Some(next) = rest.next() {
        if next != '\\' {
            kept.extend(next.is_alphanumeric().then_some(next));
            continue;
        }
        let escaped = rest.as_str().trim_start_matches('\\');
        rest = escaped.chars();
        if escaped.starts_with(['n', 'r', 't', 'b', 'f']) {
            rest.next();
        } else if let Some(code) = escaped.strip_prefix('u').and_then(|code| code.get(..4))
            && let Ok(code) = u32::from_str_radix(code, 16)
        {
            // Half of a pair is of no letter Link compares.
            kept.extend(char::from_u32(code).filter(|c| c.is_alphanumeric()));
            rest = escaped[5..].chars();
        }
    }
    kept
}

/// Whether `word` holds a link: an address with its scheme, or a name with
/// a dot before letters, as a domain has.
fn links(word: &str) -> bool {
    let mut parts = word.split('.');
    let mut before = parts.next().unwrap_or_default();
    word.contains("://")
        || parts.any(|after| {
            let named = before.ends_with(char::is_alphanumeric)
                && after.chars().take(2).filter(|c| c.is_alphabetic()).count() == 2;
            before = after;
            named
        })
}

fn kept_words<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Option<String>, D::Error> {
    let said = Option::<String>::deserialize(de)?;
    Ok(said.and_then(|said| own_words(&said)))
}

/// What an agent's model bridge says of the time it's asked about
/// ([`crate::route::refusal`]).
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Refused {
    /// The refusal that ended the agent's work then, when it's known to be
    /// what did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusal: Option<Refusal>,
    /// Whether no other chat was answered then, so what the harness gave
    /// as an answer is no model's.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alone: bool,
    /// Whether any call was answered then, one of the refused chat's too,
    /// so what the harness said may be a model's answer all the same.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub answered: bool,
    /// What the words of every refusal then are known by, of whichever
    /// chat, also where which one ended the work can't be told.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub known_by: Vec<String>,
}

impl Refused {
    /// Whether `text` is known to hold a refusal's words, whosever it was.
    pub fn is_in(&self, text: &str) -> bool {
        holds(text, &self.known_by) || self.refusal.as_ref().is_some_and(|one| one.is_in(text))
    }
}

/// The provider's refusal for its account or the model: its kind and what
/// it says of it, from its `status`, its `body`, and how long its headers
/// ask to be left alone. None when it's a refusal of another kind.
pub fn read(
    status: u16,
    body: &Value,
    asked: Option<Duration>,
    now: SystemTime,
) -> Option<(Failure, Limited)> {
    let error = &body["error"];
    let agreed = agreed(status, &error["limit"]);
    let spent = credit::spent(status, body);
    let kind = match status {
        _ if spent.is_some() => Failure::NoCredit,
        402 => Failure::NoCredit,
        429 => Failure::RateLimited,
        503 | 529 => Failure::Overloaded,
        500..=599 => Failure::Failing,
        404 if names_no_model(body) => Failure::ModelGone,
        413 => match too_long(status, error["message"].as_str().unwrap_or_default()) {
            true => Failure::TooLong,
            false => Failure::TooLarge,
        },
        _ => return None,
    };
    let limit = agreed.or(spent.and_then(|spent| spent.limit));
    // A 429's wait is a rate limit's, which never says when an account can
    // pay again.
    let asked = asked.filter(|_| kind != Failure::NoCredit || status == 402);
    let again_at = match limit {
        Some(Limit::Request) => None,
        _ => at(&error["limit"]["again_at"])
            .or_else(|| resets(&error["metadata"]["resets_at"]))
            .or_else(|| now.checked_add(asked?))
            .and_then(|at| believed(at, now)),
    };
    let more = match error["limit"]["more"].as_bool() {
        Some(more) => more,
        None => spent.is_some_and(|spent| spent.more),
    };
    let more = more && kind == Failure::NoCredit;
    let limited = Limited {
        kind: limit,
        again_at,
        more,
    };
    Some((kind, limited))
}

/// The limit named in the refusal's own `limit`, one Link knows and that
/// comes with `status`.
fn agreed(status: u16, limit: &Value) -> Option<Limit> {
    // One that Link doesn't know is told in the general words.
    let kind = Limit::deserialize(&limit["kind"]).ok()?;
    (kind.status() == status).then_some(kind)
}

fn at(seconds: &Value) -> Option<SystemTime> {
    UNIX_EPOCH.checked_add(Duration::from_secs(seconds.as_u64()?))
}

fn resets(date: &Value) -> Option<SystemTime> {
    link_format::time::parse_rfc3339(date.as_str()?)
}

/// `at` in whole seconds since 1970, if it's still to come and no later
/// than any limit lasts.
fn believed(at: SystemTime, now: SystemTime) -> Option<u64> {
    let left = at.duration_since(now).ok()?;
    let since = at.duration_since(UNIX_EPOCH).ok()?;
    (!left.is_zero() && left <= wait::MOST).then_some(since.as_secs())
}

/// Whether a refusal with `status`, saying `why`, is of a prompt with more
/// tokens than the model's window.
pub fn too_long(status: u16, why: &str) -> bool {
    let why = why.to_ascii_lowercase();
    matches!(status, 400 | 413 | 422)
        && [
            "prompt is too long",
            "context length",
            "context_length",
            "context window",
            "maximum context",
            "too many tokens",
        ]
        .iter()
        .any(|said| why.contains(said))
}

/// What a refusal is known by with none of its words, which may quote the
/// chat: its `status` and, where its `body` names one, its code, a single
/// word of a provider's own (`400, invalid_request_error`).
pub fn cause(status: u16, body: &Value) -> String {
    let error = &body["error"];
    let word = |named: &&str| {
        let of_a_code = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
        named.starts_with(|c: char| c.is_ascii_lowercase())
            && named.len() <= CODE_MAX
            && named.chars().all(of_a_code)
    };
    let code = [&error["code"], &error["type"]]
        .into_iter()
        .filter_map(Value::as_str)
        .find(word);
    match code {
        Some(code) => format!("{status}, {code}"),
        None => status.to_string(),
    }
}

/// Whether a 404's `body` says it's the model that isn't there, as OpenAI,
/// Anthropic and OpenRouter each do.
fn names_no_model(body: &Value) -> bool {
    let error = &body["error"];
    error["code"] == "model_not_found"
        || error["type"] == "not_found_error"
        || error["metadata"]["error_type"] == "not_found"
        || error["error_type"] == "not_found"
}

/// What the agent's owner is told: what went wrong, whose doing it is and
/// what to do. `whose` is the provider's name as an owner's ("OpenAI's"),
/// or "its provider's".
pub fn owner(kind: Failure, limited: &Limited, whose: &str, now: SystemTime) -> String {
    told(&Refusal::new(kind, *limited), whose, now)
}

fn told(refusal: &Refusal, whose: &str, now: SystemTime) -> String {
    let limited = &refusal.limited;
    let again = limited.again(now);
    let later = match &again {
        Some(again) => format!("try again in {again}"),
        None => "it can't answer now".into(),
    };
    match refusal.kind {
        Failure::NoCredit => spent(refusal, again, whose),
        Failure::Overloaded => match limited.kind {
            Some(Limit::Share) => format!("the account used a lot in a short time: {later}"),
            Some(Limit::Paused) => {
                format!("its provider paused the service, which isn't your doing: {later}")
            }
            _ => format!("its provider is busy, or you've used a lot in a short time: {later}"),
        },
        Failure::RateLimited => {
            let wait = again.map_or_else(String::new, |again| format!("try again in {again}, or "));
            format!(
                "its provider refused it over your rate limit: {wait}raise the limit with the provider, and lnk agent log show has what it said"
            )
        }
        Failure::Unreached => {
            "its provider wasn't reached: lnk agent show shows whether the model answers".into()
        }
        Failure::TooLong => "the prompt is longer than the model's window: a shorter message or a new conversation helps".into(),
        Failure::TooLarge => {
            "the request holds more than the model takes at once: a shorter message or fewer files help, and waiting doesn't".into()
        }
        Failure::Failing => {
            "its provider is failing: its status page says when it's back, and lnk agent log show has what it said".into()
        }
        Failure::ModelGone => {
            "its provider doesn't have the model, or the key can't use it: lnk agent model set picks another".into()
        }
        Failure::Unauthorized if refusal.own_address => {
            "the address its model is at refused the key it was sent, or needs one: lnk agent show shows the address and the secret that goes there, and lnk agent model set <model> --base-url <address> --secret <secret> names another".into()
        }
        Failure::Unauthorized if let Some(keyed) = &refusal.keyed => keyed.refused(),
        Failure::Unauthorized => {
            "its provider refused the agent's key: lnk agent show shows the model, and lnk agent model set hands over another key".into()
        }
        Failure::DataRule => {
            "no host of the model keeps your data rule, so nothing was sent: lnk agent model set picks another".into()
        }
        Failure::Refused => {
            "its provider refused the request: lnk agent show shows whether the model answers, and lnk agent model set picks another".into()
        }
    }
}

/// [`owner`], of an account that can't pay for the request.
fn spent(refusal: &Refusal, again: Option<String>, whose: &str) -> String {
    let limited = &refusal.limited;
    let used = |up: &str| format!("the account used up its limit for {up}, {whose}");
    let what = match limited.kind {
        Some(Limit::Request) => {
            return format!(
                "this one request could cost more than the account's limit, {whose}: a shorter message or a new conversation helps, and waiting doesn't"
            );
        }
        Some(Limit::Period) => used("the month"),
        Some(Limit::Week) => used("the week"),
        Some(Limit::Day) => used("the day"),
        Some(Limit::Session) => format!("the account spent the most it can in one go, {whose}"),
        _ if limited.more => format!("the account is out of credit, {whose}"),
        // It may have no plan, or no way to pay.
        _ => format!("its provider says the account can't pay for the request, {whose}"),
    };
    let again = match (again, limited.kind) {
        (Some(again), _) => format!("it works again in {again}, "),
        (None, Some(Limit::Session)) => "it works again within minutes, ".into(),
        (None, None) if !limited.more => "see its plan and how it pays there, ".into(),
        (None, _) => String::new(),
    };
    let more = match (limited.more, &refusal.account_url) {
        (true, Some(url)) => format!("add credit at {url} to go on now, "),
        (true, None) => "add credit there to go on now, ".into(),
        (false, _) => String::new(),
    };
    let or = match again.is_empty() && more.is_empty() {
        true => "",
        false => "or ",
    };
    format!("{what}: {again}{more}{or}lnk agent model set picks another model")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const DAY: u64 = 24 * 60 * 60;

    fn now() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_797_958_800)
    }

    fn agreed(status: u16, limit: Value) -> (Failure, Limited) {
        read(status, &json!({"error": {"limit": limit}}), None, now()).unwrap()
    }

    #[test]
    fn a_time_is_believed_for_a_month_and_no_longer() {
        let start = 1_797_958_800;
        for (at, kept) in [
            (start + 32 * DAY, true),
            (start + 32 * DAY + 1, false),
            (start, false),
            (start - 1, false),
            (u64::MAX, false),
        ] {
            let (_, limited) = agreed(402, json!({"kind": "period", "again_at": at}));
            assert_eq!(limited.again_at, kept.then_some(at), "{at}");
        }
        // The provider's own time wins over a header's.
        let body = json!({"error": {"limit": {"kind": "day", "again_at": start + 60}}});
        let asked = Some(Duration::from_secs(DAY));
        let (_, limited) = read(402, &body, asked, now()).unwrap();
        assert_eq!(limited.again_at, Some(start + 60));
    }

    #[test]
    fn a_limit_comes_only_with_its_own_status() {
        assert_eq!(agreed(402, json!({"kind": "paused"})).1.kind, None);
        assert_eq!(agreed(503, json!({"kind": "day"})).1.kind, None);
        assert_eq!(
            agreed(503, json!({"kind": "paused"})),
            (
                Failure::Overloaded,
                Limited {
                    kind: Some(Limit::Paused),
                    ..Default::default()
                }
            )
        );
        assert_eq!(read(400, &json!({"error": "no"}), None, now()), None);
        assert_eq!(read(404, &json!([]), None, now()), None);
    }

    /// A refusal's cause holds a code alone, never words that may be the
    /// chat's.
    #[test]
    fn a_cause_is_a_status_and_a_code_alone() {
        for (error, said) in [
            (
                json!({"type": "invalid_request_error"}),
                "400, invalid_request_error",
            ),
            (
                json!({"code": "invalid_image", "type": "invalid_request_error"}),
                "400, invalid_image",
            ),
            (json!({"code": 400, "message": "my secret"}), "400"),
            (json!({"code": "Hello, my secret"}), "400"),
            (json!({"code": "a".repeat(65)}), "400"),
            (json!("my secret"), "400"),
        ] {
            assert_eq!(cause(400, &json!({"error": error})), said);
        }
    }

    /// Someone who isn't the owner learns no reason, for any refusal.
    #[test]
    fn others_are_never_told_why() {
        for kind in [
            None,
            Some(Limit::Period),
            Some(Limit::Request),
            Some(Limit::Share),
            Some(Limit::Paused),
        ] {
            for (again_at, told) in [
                (None, "This agent can't answer now."),
                (
                    Some(1_797_958_800 + 3 * DAY),
                    "This agent can't answer now. It can in 3 days.",
                ),
            ] {
                let limited = Limited {
                    kind,
                    again_at,
                    more: true,
                };
                assert_eq!(Refusal::new(Failure::NoCredit, limited).others(now()), told);
            }
        }
    }

    /// A 402 that names no limit may mean no plan or no way to pay, so no
    /// allowance is said to be used up, and buying more isn't suggested.
    #[test]
    fn a_402_that_names_no_limit_claims_none() {
        let hour = Some(Duration::from_secs(60 * 60));
        for (body, asked) in [
            (json!({"error": {"message": "m", "code": 402}}), None),
            (json!({"error": {"type": "insufficient_quota"}}), hour),
            (json!("not one Link reads"), hour),
        ] {
            let (kind, limited) = read(402, &body, asked, now()).unwrap();
            let told = owner(kind, &limited, "its provider's", now());
            assert!(told.contains("can't pay for the request"), "{told}");
            assert_eq!(told.contains("again in 60 minutes"), asked.is_some());
            for never in ["used up", "out of credit", "add credit"] {
                assert!(!told.contains(never), "{told}");
            }
        }
    }

    /// An answer that says buying more doesn't help is believed over words
    /// that mean it does, and one with no time promises none.
    #[test]
    fn more_is_never_suggested_when_it_doesnt_help() {
        let body = json!({"error": {"message": "Your credit balance is too low",
            "limit": {"kind": "period", "more": false}}});
        let (kind, limited) = read(402, &body, None, now()).unwrap();
        assert!(!limited.more);
        assert_eq!(
            owner(kind, &limited, "its provider's", now()),
            "the account used up its limit for the month, its provider's: lnk agent model set picks another model"
        );
    }

    /// The owner is told where to buy more only where buying more helps.
    #[test]
    fn an_owner_is_told_where_to_buy_more() {
        for (more, told) in [
            (
                true,
                "the account used up its limit for the week, its provider's: it works again in 3 days, add credit at https://gw.example/more to go on now, or lnk agent model set picks another model",
            ),
            (
                false,
                "the account used up its limit for the week, its provider's: it works again in 3 days, or lnk agent model set picks another model",
            ),
        ] {
            let mut refusal = Refusal::new(
                Failure::NoCredit,
                Limited {
                    kind: Some(Limit::Week),
                    again_at: Some(1_797_958_800 + 3 * DAY),
                    more,
                },
            );
            refusal.account_url = Some(AccountUrl::new("https://gw.example/more").unwrap());
            assert_eq!(refusal.owner("its provider's", now()), told);
        }
    }

    /// A refused key is told with whose it is, the command and the variable
    /// that hand over the right one, by the agent's settings alone: what a
    /// harness sends can't name them.
    #[test]
    fn a_refused_key_names_what_fixes_it() {
        let mut refusal = Refusal::new(Failure::Unauthorized, Limited::default());
        let unknown = refusal.owner("its provider's", now());
        assert!(unknown.contains("lnk agent show"), "{unknown}");
        refusal.keyed = Some(Box::new(Keyed {
            provider: "openai".into(),
            model: "gpt-6.2-sol".into(),
            agent: "work".into(),
        }));
        let told = "its provider refused the agent's key, OpenAI's: run lnk agent model set \
                    openai/gpt-6.2-sol --agent work at a terminal to be asked for the right one, \
                    or once OPENAI_API_KEY holds it";
        assert_eq!(refusal.owner("its provider's", now()), told);
        assert_eq!(refusal.terminal("its provider's", now()), told);
        assert!(!refusal.others(now()).contains("key"));
        let sent = serde_json::to_value(&refusal).unwrap();
        assert!(sent.get("keyed").is_none(), "{sent}");
        let added = Keyed {
            provider: "acme".into(),
            model: "one".into(),
            agent: "work".into(),
        };
        assert!(
            added.refused().ends_with("for the right one"),
            "{}",
            added.refused()
        );
        let at_its_own = Refusal {
            own_address: true,
            ..refusal
        };
        let told = at_its_own.owner("its provider's", now());
        assert!(
            told.contains("--base-url") && !told.contains("OpenAI"),
            "{told}"
        );
    }

    /// A time that passed before it's told is left out.
    #[test]
    fn a_time_that_passed_is_never_told() {
        let limited = Limited {
            kind: Some(Limit::Day),
            again_at: Some(1_797_958_800),
            more: false,
        };
        assert_eq!(
            owner(Failure::NoCredit, &limited, "OpenAI's", now()),
            "the account used up its limit for the day, OpenAI's: lnk agent model set picks another model"
        );
    }

    /// A provider's own words are shown only as its words, in a terminal,
    /// where no time is known, and never when they hold a link.
    #[test]
    fn a_providers_words_are_bounded_and_hold_no_link() {
        for link in [
            "Pay at https://pay.example/now",
            "Visit pay.example.",
            "See (www.pay.example) for more",
            "p\u{e4}y.example",
        ] {
            assert_eq!(own_words(link), None, "{link}");
        }
        assert_eq!(
            own_words(" No plan.\u{1b}[31m Try gpt-6.2, or v1.5... "),
            Some(link_format::clean(
                "No plan.\u{1b}[31m Try gpt-6.2, or v1.5..."
            ))
        );
        assert_eq!(own_words("\n"), None);
        let long = own_words(&"\u{e9}".repeat(SAID_MAX + 1)).unwrap();
        assert_eq!(long.chars().count(), SAID_MAX + 3);

        let mut refusal = Refusal::new(Failure::NoCredit, Limited::default());
        refusal.said = own_words("This team has no plan");
        let told = refusal.terminal("its provider's", now());
        assert!(
            told.ends_with(r#"The provider's own words: "This team has no plan""#),
            "{told}"
        );
        let owner = refusal.owner("its provider's", now());
        assert!(!owner.contains("no plan"), "{owner}");
        refusal.limited.again_at = Some(now().duration_since(UNIX_EPOCH).unwrap().as_secs() + DAY);
        let told = refusal.terminal("its provider's", now());
        assert!(!told.contains("no plan"), "{told}");
        // One that arrives with a link is dropped as it's read.
        let mut sent = serde_json::to_value(&refusal).unwrap();
        sent["said"] = json!("Pay at pay.example");
        let read: Refusal = serde_json::from_value(sent).unwrap();
        assert_eq!(read.said, None);
    }

    /// A refusal's words are known however a harness quotes them, and the
    /// chat is shown only what holds none of them.
    #[test]
    fn a_refusals_words_are_known_wherever_theyre_quoted() {
        let theirs = json!({"error": {"code": "no_plan", "message": "No plan \u{2014} pay at:\n\"https://pay.example/\u{e9}t\u{e9}\"",
            "metadata": {"raw": r#"{"error": {"message": "Quota was used up"}}"#}}});
        let mut refusal = Refusal::new(Failure::NoCredit, Limited::default());
        refusal.known_by = known_by(&theirs);
        assert_eq!(refusal.known_by.len(), 2, "{:?}", refusal.known_by);
        let message = theirs["error"]["message"].as_str().unwrap();
        let once = json!(message).to_string();
        let ascii = r#"No plan \\u2014 pay at:\\n\\\"https:\\/\\/pay.example\\/\\u00e9t\\u00e9"#;
        for told in [
            message.to_string(),
            message.replace('\n', " "),
            once.clone(),
            json!(once).to_string(),
            ascii.to_string(),
            "API error 402: Quota was used up.".to_string(),
        ] {
            let told = format!("402: {told}");
            assert!(refusal.is_in(&told), "{told}");
            assert_eq!(refusal.answer_in(&told, 0), None, "{told}");
            let whole = format!("Six. {told}");
            assert_eq!(refusal.answer_in(&whole, 5), Some("Six. "));
            assert_eq!(refusal.answer_in(&whole, whole.len()), None);
        }
        let answer = "The tide turns at six. No plan was needed.";
        assert_eq!(refusal.answer_in(answer, 0), Some(answer));
        // A page, or nothing, says nothing to compare.
        for nothing in [
            Value::Null,
            json!({}),
            json!({"error": {"code": "no_plan"}}),
        ] {
            refusal.known_by = known_by(&nothing);
            assert!(refusal.known_by.is_empty(), "{nothing}");
        }
        assert_eq!(refusal.answer_in(answer, 23), Some(&answer[..23]));
        assert_eq!(refusal.answer_in(answer, 0), None);
    }

    /// A message that was too much is its sender's to shorten, whoever
    /// they are.
    #[test]
    fn a_message_too_large_is_told_to_be_shorter() {
        let refusal = Refusal::new(Failure::TooLarge, Limited::default());
        let owner = refusal.owner("its provider's", now());
        assert!(owner.contains("fewer files"), "{owner}");
        assert!(refusal.others(now()).contains("fewer files"));
    }
}
