//! The model namespace's request and response shapes.
use crate::Thinks;
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub mod calls;
pub mod credit;
pub mod lines;
pub mod media;
pub mod refusal;
#[cfg_attr(
    not(feature = "client"),
    allow(dead_code, reason = "only a client reads a header")
)]
pub mod wait;
pub use media::{Call, Kind, Media, Tokens};
#[cfg(feature = "client")]
pub mod client;
/// How hard a model thinks, declared in the model's `types.toml`.
pub use crate::declared::Thinking;

impl Thinking {
    pub fn word(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

/// A message of the prompt: the owner's, with the tools' answers to the
/// agent's calls before it, or the agent's, with its calls after.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Message {
    pub role: String,
    pub text: String,
    /// The agent's: the tools it called.
    pub calls: Vec<Call>,
    /// The owner's: the answers to the calls of the message before.
    pub answers: Vec<Answer>,
    /// The agent's: its thinking before them, the provider's own blocks.
    pub thinking: Vec<Value>,
    /// The agent's: who thought its thinking, which goes back to them
    /// alone. None: to whoever takes its shape.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thought_by: Option<ThoughtBy>,
    /// The owner's: the images and documents of its messages, sent
    /// before its text.
    pub parts: Vec<Media>,
}

/// The model a thinking is of: another provider, or another model of the
/// same one, is never sent it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThoughtBy {
    pub provider: String,
    /// The model, by the name it was asked by. None: any of its provider's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// A tool's answer to a call, in the prompt.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    /// The call's id.
    pub call: String,
    pub text: String,
    pub failed: bool,
    /// Its images and documents.
    pub parts: Vec<Media>,
}

/// The most bytes of parts one prompt holds, the latest first; those
/// before them are named and left out. Sent in base64, they take a third
/// more, within the 32 MiB a request through Link's proxy holds.
pub const PARTS_SENT_MAX: u64 = 20 << 20;

/// The most of an image Anthropic takes, in base64.
#[cfg(feature = "client")]
const ANTHROPIC_IMAGE_MAX: usize = 5 << 20;

/// What a call left without an answer is answered with: its turn ended
/// before the tool's answer was kept.
pub const UNANSWERED: &str = "It wasn't answered: the turn ended first.";

/// What a summary at the window's head is introduced with.
pub const SUMMARY_HEAD: &str =
    "[A summary of this conversation before this point, which you wrote as it left your window:]";

/// What the model is asked.
#[derive(Clone, Copy, Serialize)]
pub struct Prompt<'a> {
    pub system: &'a str,
    pub messages: &'a [Message],
    /// The tools it's offered; none, and it's offered none. Every request
    /// of a conversation offers the same, the last of a turn too: a
    /// change to what may be called drops the messages a provider cached,
    /// so a request that may call nothing says so in its own words.
    pub tools: &'a [Tool],
    /// The longest answer the model writes, in tokens: its own
    /// ([`crate::limits`]).
    pub answer: u32,
    /// The window it's sent, in tokens, as the agent's spec and what's
    /// known of the model make it: said when the provider refuses a
    /// prompt as too long.
    pub window: u32,
    /// What the model costs, when it's known: a turn's cost where the
    /// provider doesn't say it, from the tokens the provider counted.
    pub price: Option<crate::Price>,
    /// Where its price jumps for a long prompt (the facts' `above`).
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub above: &'a [crate::Jump],
    /// What its provider's cache offers (the facts' `cache`), which
    /// prices the prompt's writes to it.
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub offers: &'a [crate::Offer],
    /// How it's asked to think: as the model can, as hard as the agent's
    /// spec says.
    pub thinking: Think,
    /// Asked of the provider's faster service, where it offers one
    /// ([`offers_fast`]): sent to no other.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub fast: bool,
    /// The chat it's asked in, by its caller's name for it: what the
    /// bridge keeps its record under ([`crate::context`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat: Option<&'a str>,
    /// The ranges of `system` its caller composed, by name, which the
    /// bridge counts beneath `instructions` ([`crate::context::split`]).
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub spans: &'a [crate::context::Span],
    /// The chat that asked for this one's work (a subagent's, its
    /// compaction's): what the bridge counts it under too.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<&'a str>,
    /// How long the provider's cache is asked to keep the prompt, chosen
    /// by its caller ([`crate::caching`]).
    #[serde(skip_serializing_if = "Cache::is_unasked")]
    pub cache: Cache<&'a str>,
    /// What a host that answers may do with it, where its caller asks:
    /// held to with the owner's own rule, whichever is stricter
    /// ([`crate::policy::held`]). None, and the owner's alone holds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<crate::policy::Data>,
}

/// How long a request asks its provider's cache to keep its prompt: as
/// long as the provider keeps one unasked, as long as one of its offers
/// lasts (a [`crate::Offer`]'s `lasts`), or not at all, with no cache
/// point marked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Cache<S = String> {
    #[default]
    Unasked,
    Lasts(S),
    Off,
}

impl<S: AsRef<str>> Cache<S> {
    /// The same, borrowed.
    pub fn as_deref(&self) -> Cache<&str> {
        match self {
            Self::Unasked => Cache::Unasked,
            Self::Lasts(lasts) => Cache::Lasts(lasts.as_ref()),
            Self::Off => Cache::Off,
        }
    }

    /// The lifetime it asks for by name, where it names one.
    pub fn lasts(&self) -> Option<&str> {
        match self {
            Self::Lasts(lasts) => Some(lasts.as_ref()),
            _ => None,
        }
    }

    pub fn is_unasked(&self) -> bool {
        matches!(self, Self::Unasked)
    }
}

/// Whether `provider` offers a faster service for its model `name`:
/// OpenAI's priority processing for each of its models, Anthropic's fast
/// mode for the models that have it.
pub fn offers_fast(provider: &str, name: &str) -> bool {
    match provider {
        "openai" => true,
        "anthropic" => FAST_ANTHROPIC.contains(&name),
        _ => false,
    }
}

/// Anthropic's models with a fast mode.
const FAST_ANTHROPIC: [&str; 1] = ["claude-opus-5-5"];

/// The beta Anthropic's fast mode is asked under.
pub const FAST_BETA: &str = "fast-mode-2026-02-01";

/// The beta Anthropic's choice of what becomes of thinking that no
/// longer follows what it followed is asked under.
pub const BINDING_BETA: &str = "thinking-binding-controls-2026-08-01";

/// How the model is asked to think: how it can ([`Thinks`]), how hard
/// the agent's spec says (`[model] thinking`), and within how many
/// tokens for a model that takes a budget (`thinking_budget`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Think {
    pub thinks: Thinks,
    pub level: Thinking,
    pub budget: u32,
}

impl Default for Think {
    fn default() -> Self {
        Self {
            thinks: Thinks::No,
            level: Thinking::Off,
            budget: 0,
        }
    }
}

/// A tool offered to the model, in the namespace's shape.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub schema: Value,
}
impl Tool {
    pub fn size(&self) -> usize {
        self.name.len() + self.description.len() + self.schema.to_string().len()
    }
}
/// An owned model/chat request. Unknown arguments are refused.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chat {
    #[serde(default)]
    pub name: Option<String>,
    pub system: String,
    pub messages: Vec<Message>,
    #[serde(default)]
    pub tools: Vec<Tool>,
    pub answer: u32,
    pub window: u32,
    #[serde(default)]
    pub price: Option<crate::Price>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub above: Vec<crate::Jump>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub offers: Vec<crate::Offer>,
    #[serde(default)]
    pub thinking: Think,
    #[serde(default)]
    pub fast: bool,
    pub chat: Option<String>,
    #[serde(default)]
    pub spans: Vec<crate::context::Span>,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub cache: Cache,
    /// The caller's data rule, which may be stricter than the owner's and
    /// never loosens it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<crate::policy::Data>,
}
impl Chat {
    pub fn prompt(&self) -> Prompt<'_> {
        Prompt {
            system: &self.system,
            messages: &self.messages,
            tools: &self.tools,
            answer: self.answer,
            window: self.window,
            price: self.price,
            above: &self.above,
            offers: &self.offers,
            thinking: self.thinking,
            fast: self.fast,
            chat: self.chat.as_deref(),
            spans: &self.spans,
            parent: self.parent.as_deref(),
            cache: self.cache.as_deref(),
            data: self.data,
        }
    }
    pub fn check(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.answer > 0 && self.answer <= self.window,
            "answer must fit the model window"
        );
        for tool in &self.tools {
            anyhow::ensure!(
                (1..=128).contains(&tool.name.len())
                    && tool
                        .name
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
                    && tool.schema.is_object(),
                "a tool needs a plain name and an object schema"
            );
        }
        for message in &self.messages {
            anyhow::ensure!(
                matches!(message.role.as_str(), "user" | "assistant"),
                "unknown message role"
            );
            for part in message
                .parts
                .iter()
                .chain(message.answers.iter().flat_map(|answer| &answer.parts))
            {
                part.check().map_err(anyhow::Error::msg)?;
            }
        }
        Ok(())
    }
}
/// A completed model response, in every provider's same shape.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answered {
    pub text: String,
    pub calls: Vec<Call>,
    pub thinking: Vec<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_id: Option<String>,
    pub tokens: Tokens,
    pub latency_ms: u64,
    /// From sending the request to its first piece of text, at least 1;
    /// none where no text came.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_token_ms: Option<u64>,
    /// The request's own ID, sent in `x-link-request` only to an endpoint
    /// that reads it, where it was sent to a model by its own key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
    pub interrupted: bool,
    /// It stopped before its end, at a limit or as its stream closed: the
    /// calls it holds may not be whole, so none is made ([`CUT_SHORT`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unfinished: bool,
    /// Why the model stopped, as its provider said; none where it said
    /// nothing (a stream that ended without its last event).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<Stop>,
    /// What the model refused with, in place of an answer, where its
    /// provider says it apart (OpenAI's `refusal`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusal: Option<String>,
    /// The sources it cited, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub citations: Vec<Citation>,
    /// The tools its provider ran itself on its behalf, such as a web
    /// search, a fetch or code run, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub served: Vec<Served>,
    /// The provider's service tier that served it (`standard`,
    /// `priority`), where it said one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<String>,
    /// The provider's whole response, as received: a stream's events in
    /// order, or its whole body. None where nothing of one arrived, or its
    /// caller didn't ask for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

/// A source an answer cited, as its provider said it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Citation {
    /// Its kind, as its provider names it (`web_search_result_location`,
    /// `url_citation`, `char_location`).
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The words it cites, where its provider said them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cited: Option<String>,
}

/// A tool a model's provider ran itself on its behalf: what it was
/// asked and what it gave back, each in its provider's shape.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Served {
    /// Its ID, as its provider gave it.
    pub id: String,
    /// The tool, as its provider names it (`web_search`, `web_fetch`,
    /// `code_execution`, `web_search_call`).
    pub name: String,
    /// What it was asked.
    pub input: Value,
    /// What it gave back; none where nothing came.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
}

/// Why a model stopped its answer: the kind, in a list every provider's
/// reasons fall in, and the provider's own word for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stop {
    pub reason: Stopped,
    /// The provider's own word (`end_turn`, `length`, `max_output_tokens`).
    pub said: String,
    /// The stop sequence it wrote, where it stopped at one and its
    /// provider said which.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sequence: Option<String>,
}

/// The kinds of reason a model stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stopped {
    /// It finished its answer.
    Finished,
    /// It reached the longest answer it was asked for.
    Longest,
    /// It wrote a stop sequence it was given.
    Sequence,
    /// It stopped to call its tools.
    Tools,
    /// It paused a long turn, to be asked again to go on (Anthropic's
    /// `pause_turn`).
    Paused,
    /// It, or its provider's filter, refused to go on.
    Refused,
    /// Its window filled before the answer ended.
    Window,
    /// A reason Link doesn't know: `said` names it.
    Other,
}

impl Stop {
    /// Anthropic's `stop_reason`, `said`.
    pub fn anthropic(said: &str) -> Self {
        let reason = match said {
            "end_turn" => Stopped::Finished,
            "max_tokens" => Stopped::Longest,
            "stop_sequence" => Stopped::Sequence,
            "tool_use" => Stopped::Tools,
            "pause_turn" => Stopped::Paused,
            "refusal" => Stopped::Refused,
            "model_context_window_exceeded" => Stopped::Window,
            _ => Stopped::Other,
        };
        Self::of(reason, said)
    }

    /// Chat Completions' `finish_reason`, `said`, as OpenAI, OpenRouter
    /// and the runtimes that speak it write it.
    pub fn chat(said: &str) -> Self {
        let reason = match said {
            "stop" => Stopped::Finished,
            "length" => Stopped::Longest,
            "tool_calls" | "function_call" => Stopped::Tools,
            "content_filter" => Stopped::Refused,
            _ => Stopped::Other,
        };
        Self::of(reason, said)
    }

    /// Responses' `status`, and the reason an incomplete one gives.
    pub fn responses(status: &str, incomplete: Option<&str>) -> Self {
        match (status, incomplete) {
            ("completed", _) => Self::of(Stopped::Finished, status),
            (_, Some(said @ "max_output_tokens")) => Self::of(Stopped::Longest, said),
            (_, Some(said @ "content_filter")) => Self::of(Stopped::Refused, said),
            (_, Some(said)) => Self::of(Stopped::Other, said),
            (said, None) => Self::of(Stopped::Other, said),
        }
    }

    fn of(reason: Stopped, said: &str) -> Self {
        Self {
            reason,
            said: link_format::clean(said),
            sequence: None,
        }
    }
}

/// What a call of an answer that's [`Answered::unfinished`] is answered.
pub const CUT_SHORT: &str = "Not called: your answer was cut short before its end, so this call \
    may not be whole. Make it again, in a shorter answer.";

/// What ends an answer cut short before its end, for whoever reads it.
pub const ANSWER_CUT: &str = "[Link: this answer was cut short before its end.]";
/// What ends a turn whose calls were cut short twice in a row: asked again
/// it would be cut again, and paid for each time.
pub const TURN_CUT: &str = "[Link: this turn ended here, since its calls were cut short twice \
    in a row and none could be made. Ask for less at once, or raise the model's answer limit.]";

/// The answer `text`, and `why` Link ended it there on a line of its own.
pub fn ended_by_link(text: &str, why: &str) -> String {
    match text.trim_end() {
        "" => why.to_string(),
        text => format!("{text}\n\n{why}"),
    }
}

/// A model/chat stream: text followed by one completed response, or an error.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum Stream {
    Text {
        text: String,
    },
    Answer {
        answer: Box<Answered>,
    },
    Error {
        kind: Failure,
        message: String,
        /// What the model's provider or runtime said, for the agent's
        /// log, never shown in the chat.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        said: Option<String>,
        /// What the refusal says of the account's limit, if anything.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limited: Option<refusal::Limited>,
        /// What the attempt used before it failed, as its provider
        /// reported it; none where it reported nothing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tokens: Option<Tokens>,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    Unreached,
    TooLong,
    /// More bytes than its provider takes in one request, a 413.
    TooLarge,
    /// Over its provider's rate limit, a 429.
    RateLimited,
    /// Busy: a 503, Anthropic's 529, or an overloaded event.
    Overloaded,
    /// Failing: any other 5xx.
    Failing,
    /// Its account can't pay for it: out of credit, or a limit used up.
    NoCredit,
    /// Its provider has no such model, or not for this key.
    ModelGone,
    Unauthorized,
    /// The owner's data rule: no host of the model keeps it, so nothing
    /// was sent.
    DataRule,
    Refused,
}
