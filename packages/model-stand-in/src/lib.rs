//! The stand-in model: answers as a model does, with no model, no key
//! and nothing spent, in the format each request asks for (Anthropic's
//! Messages, OpenAI's Chat Completions and Responses, and Ollama's chat),
//! streamed or whole, at once or after a delay.
//!
//! What it says is a [`Script`], declared as data (`types.toml`): its
//! rules, the cues it reads in a turn, the faults it meets first, and how
//! fast its answers come. It keeps every request it's sent
//! ([`StandIn::asked`]).
//!
//! It answers in-process, a [`Request`] to an [`Answer`]
//! ([`StandIn::answer`]), so a caller holding it needs no network; and
//! over HTTP on a port of this machine ([`StandIn::listen`]), or on any
//! stream a caller hands it ([`StandIn::serve`]), for whatever needs an
//! address.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use regex::Regex;
use serde_json::{Value, json};

mod around;
mod cues;
mod deciding;
mod http;
pub mod turn;
mod wire;

pub use deciding::{Call, Said};
pub use http::Listening;

pub mod declared {
    //! The stand-in's shapes, generated from its declarations (`types.toml`).
    include!(concat!(env!("OUT_DIR"), "/declared.rs"));
}

pub use declared::{Cues, Fault, Priced, Recall, Rule, Script, ScriptHeld, Skills, Usage};

/// Link's own route to a model on this machine, which says its window.
pub const SHOW: &str = "/_link/model/show";

/// The model it answers as when its script names none.
pub const MODEL: &str = "stand-in";

/// A request of the model: its method, its path (without a query) and
/// its body.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub body: Vec<u8>,
}

impl Request {
    /// `POST` of `body` to `path`.
    pub fn post(path: &str, body: &Value) -> Self {
        Self {
            method: "POST".into(),
            path: path.into(),
            body: body.to_string().into_bytes(),
        }
    }

    /// `GET` of `path`.
    pub fn get(path: &str) -> Self {
        Self {
            method: "GET".into(),
            path: path.into(),
            body: Vec::new(),
        }
    }
}

/// A piece of an answer's body, and whether it carries the answer's text
/// (a streamed answer's text pieces come `gap` apart).
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub bytes: Vec<u8>,
    pub text: bool,
}

/// What the stand-in answers a request: its status and type, its body in
/// pieces, how long it waits before it begins (`delay`) and between its
/// text's pieces (`gap`), and the fault it met, if one.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub status: u16,
    pub content_type: &'static str,
    pub pieces: Vec<Piece>,
    pub delay: Duration,
    pub gap: Duration,
    pub fault: Option<Fault>,
    /// Which part of it waits over HTTP until let go, if any.
    pub held: Option<Held>,
    /// Whether its stream breaks off after this many pieces, its
    /// connection closed.
    pub cut_after: Option<usize>,
    /// Whether its stream never ends, its first piece of text sent again
    /// and again.
    pub forever: bool,
}

/// What of an answer waits over HTTP until it's let go
/// ([`StandIn::let_go`]), and its number among those held, the first 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Held {
    /// The whole of it.
    Whole(usize),
    /// The rest of it, after its first piece of text.
    Rest(usize),
}

impl Answer {
    /// Its body, whole.
    pub fn body(&self) -> Vec<u8> {
        self.pieces.iter().flat_map(|p| p.bytes.clone()).collect()
    }

    /// Whether it's streamed: server-sent events or JSON lines.
    pub fn streamed(&self) -> bool {
        matches!(
            self.content_type,
            "text/event-stream" | "application/x-ndjson"
        )
    }

    fn json(status: u16, value: &Value) -> Self {
        Self {
            status,
            content_type: "application/json",
            pieces: vec![Piece {
                bytes: value.to_string().into_bytes(),
                text: false,
            }],
            delay: Duration::ZERO,
            gap: Duration::ZERO,
            fault: None,
            held: None,
            cut_after: None,
            forever: false,
        }
    }
}

/// A request it was sent, as it kept it: its body read as JSON where it
/// is, else as text, and its headers, by lowercase name, where it came
/// over HTTP.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub method: String,
    pub path: String,
    pub body: Value,
    pub headers: Vec<(String, String)>,
    /// The usage its answer reported, in Chat Completions' words with its
    /// cost: none where it reported none.
    pub usage: Option<Value>,
    /// When it was asked.
    pub at: std::time::Instant,
}

impl Asked {
    /// Its header `name` (any case), the first if several.
    pub fn header(&self, name: &str) -> Option<&str> {
        let name = name.to_ascii_lowercase();
        (self.headers.iter())
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.as_str())
    }
}

struct State {
    script: Script,
    echo: Option<Regex>,
    /// How many more requests meet the script's fault.
    faults: u64,
    asked: Vec<Asked>,
    /// Whether requests are kept ([`StandIn::lean`]).
    keep: bool,
    /// How many requests asked for an answer: the next one's number,
    /// less one.
    inferences: usize,
    /// How many answers were held, and how many of them are let go.
    held: usize,
    released: usize,
    /// Why each request it must never be sent failed.
    failures: Vec<String>,
    /// The models it lists: the script's, and those pulled since.
    installed: Vec<String>,
    watcher: Option<Watcher>,
}

/// What's called with each request the stand-in is sent, before it's
/// answered ([`StandIn::watch`]).
type Watcher = Arc<dyn Fn(&Asked) + Send + Sync>;

/// The stand-in: its script, and what it was sent. Cloned, it's the same
/// stand-in.
#[derive(Clone)]
pub struct StandIn {
    state: Arc<Mutex<State>>,
    /// Wakes answers held when they're let go.
    released: Arc<std::sync::Condvar>,
}

impl Default for StandIn {
    fn default() -> Self {
        Self::new(Script::default()).expect("the default script")
    }
}

impl StandIn {
    /// A stand-in answering as `script` says: an error for a script its
    /// declaration refuses, or whose `echo` isn't a pattern.
    pub fn new(script: Script) -> anyhow::Result<Self> {
        let state = State {
            script: Script::default(),
            echo: None,
            faults: 0,
            asked: Vec::new(),
            keep: true,
            inferences: 0,
            held: 0,
            released: 0,
            failures: Vec::new(),
            installed: Vec::new(),
            watcher: None,
        };
        let stand_in = Self {
            state: Arc::new(Mutex::new(state)),
            released: Arc::new(std::sync::Condvar::new()),
        };
        stand_in.set(script)?;
        Ok(stand_in)
    }

    /// A stand-in whose script is `text`, a script's TOML.
    pub fn from_toml(text: &str) -> anyhow::Result<Self> {
        Self::new(toml_script(text)?)
    }

    /// Answers as `script` says from now on, its fault met afresh.
    pub fn set(&self, script: Script) -> anyhow::Result<()> {
        link_actions::value::Validate::validate(&script, "script")
            .map_err(|refusal| anyhow::anyhow!("{refusal}"))?;
        let echo = script
            .echo
            .as_deref()
            .map(Regex::new)
            .transpose()
            .map_err(|err| anyhow::anyhow!("script.echo isn't a pattern: {err}"))?;
        deciding::picks(&script).map_err(|why| anyhow::anyhow!("script.rules: {why}"))?;
        let faults = match &script.fault {
            Some(Fault::Status(fault)) => fault.count,
            Some(Fault::Hang(fault)) => fault.count,
            None => 0,
        };
        let mut state = self.lock();
        state.installed = script.models.clone();
        state.script = script;
        state.echo = echo;
        state.faults = faults;
        Ok(())
    }

    /// Keeps no request from now on: a caller sending thousands needs
    /// none of them.
    pub fn lean(&self) {
        let mut state = self.lock();
        state.keep = false;
        state.asked.clear();
    }

    /// Calls `watch` with each request it's sent from now on, before
    /// answering it, as a caller keeping a log of its own does.
    pub fn watch(&self, watch: impl Fn(&Asked) + Send + Sync + 'static) {
        self.lock().watcher = Some(Arc::new(watch));
    }

    /// Every request it was sent and kept, oldest first.
    pub fn asked(&self) -> Vec<Asked> {
        self.lock().asked.clone()
    }

    /// The requests that asked for an answer ([`inference`]), oldest
    /// first.
    pub fn inferences(&self) -> Vec<Asked> {
        (self.asked().into_iter())
            .filter(|a| inference(&a.method, &a.path))
            .collect()
    }

    /// Every answer held lets go, those held later too, as dropping its
    /// [`Listening`] does.
    pub fn let_go(&self) {
        self.lock().released = usize::MAX;
        self.released.notify_all();
    }

    /// The next answer held lets go.
    pub fn let_go_one(&self) {
        let mut state = self.lock();
        state.released = state.released.saturating_add(1);
        self.released.notify_all();
    }

    /// The first `n` answers held let go, and no more.
    pub fn let_go_up_to(&self, n: usize) {
        let mut state = self.lock();
        state.released = state.released.max(n);
        self.released.notify_all();
    }

    /// The first `n` answers held let go, and those after held again,
    /// though all were let go before: a test letting each turn's first
    /// answer go, and holding the rest, one turn after another.
    pub fn let_go_only(&self, n: usize) {
        self.lock().released = n;
        self.released.notify_all();
    }

    /// Waits until the `n`th answer held is let go.
    fn wait_let_go(&self, n: usize) {
        let state = self.lock();
        // A panic holding it left a count, whole.
        let _released = (self.released)
            .wait_while(state, |state| state.released < n)
            .unwrap_or_else(|e| e.into_inner());
    }

    /// Why each request it must never be sent failed (its script's
    /// `forbidden`), oldest first.
    pub fn failures(&self) -> Vec<String> {
        self.lock().failures.clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        // A panic holding it left a script and a list, each whole.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// What it answers `request`, kept among what it was asked. The
    /// caller waits `delay` before the answer and `gap` between its
    /// text's pieces, as [`StandIn::serve`] does.
    pub fn answer(&self, request: &Request) -> Answer {
        self.answer_heard(request, Vec::new())
    }

    /// [`StandIn::answer`], keeping the request's `headers` beside it.
    fn answer_heard(&self, request: &Request, headers: Vec<(String, String)>) -> Answer {
        let path = request.path.split('?').next().unwrap_or_default();
        let body: Value = match serde_json::from_slice(&request.body) {
            Ok(body) => body,
            Err(_) if request.body.is_empty() => Value::Null,
            // Kept as it came, and answered as a request with no turn.
            Err(_) => Value::String(String::from_utf8_lossy(&request.body).into_owned()),
        };
        let asking = inference(&request.method, path);
        let asked = Asked {
            method: request.method.clone(),
            path: path.to_string(),
            body: body.clone(),
            headers,
            usage: None,
            at: std::time::Instant::now(),
        };
        let (script, echo, fault, n, kept, watcher) = {
            let mut state = self.lock();
            let kept = state.keep.then(|| {
                state.asked.push(asked.clone());
                state.asked.len() - 1
            });
            if asking {
                state.inferences += 1;
            }
            let fault = match asking && state.faults > 0 {
                true => {
                    state.faults -= 1;
                    state.script.fault.clone()
                }
                false => None,
            };
            let echo = state.echo.clone();
            let watcher = state.watcher.clone();
            (
                state.script.clone(),
                echo,
                fault,
                state.inferences,
                kept,
                watcher,
            )
        };
        if let Some(watch) = watcher {
            watch(&asked);
        }
        let raw = request.body.len();
        let (mut answer, usage) = match &fault {
            Some(Fault::Status(fault)) => (
                Answer::json(
                    fault.status,
                    &json!({"type": "error", "error": {"type": "api_error",
                        "message": "the stand-in's fault, as its script says"}}),
                ),
                None,
            ),
            _ => self.answered(
                &script,
                echo.as_ref(),
                &request.method,
                path,
                &body,
                (n, raw),
            ),
        };
        if asking {
            answer.delay = Duration::from_millis(script.delay_ms);
            if let Some(Fault::Hang(hang)) = &fault {
                answer.delay += Duration::from_millis(hang.ms);
            }
            if answer.streamed() && answer.gap.is_zero() {
                answer.gap = Duration::from_millis(script.gap_ms);
            }
            let whole = matches!(answer.held, Some(Held::Whole(_)))
                || script.held == declared::ScriptHeld::Whole;
            // Only a stream has a rest to hold.
            let rest = (matches!(answer.held, Some(Held::Rest(_)))
                || script.held == declared::ScriptHeld::Rest)
                && answer.streamed();
            if answer.status == 200 && (whole || rest) {
                let mut state = self.lock();
                state.held += 1;
                answer.held = Some(match whole {
                    true => Held::Whole(state.held),
                    false => Held::Rest(state.held),
                });
            }
        }
        if let Some(i) = kept {
            let mut state = self.lock();
            if let Some(asked) = state.asked.get_mut(i) {
                asked.usage = usage;
            }
        }
        answer.fault = fault;
        answer
    }

    fn answered(
        &self,
        script: &Script,
        echo: Option<&Regex>,
        method: &str,
        path: &str,
        body: &Value,
        (n, raw): (usize, usize),
    ) -> (Answer, Option<Value>) {
        let ok = |value: Value| (Answer::json(200, &value), None);
        if script.forbidden.iter().any(|f| f == path) {
            self.lock().failures.push(format!(
                "{method} {path} was asked, which its script says no client may ask"
            ));
            return (
                Answer::json(404, &json!({"error": {"message": "not found"}})),
                None,
            );
        }
        let installed = {
            let mut state = self.lock();
            let around = around::answer(script, &mut state.installed, method, path, body);
            if let Some(around) = around {
                return (around, None);
            }
            state.installed.clone()
        };
        let listed = || {
            let plain = (installed.iter()).map(|id| {
                json!({"id": id, "type": "model", "object": "model",
                "context_length": script.window, "context_window": script.window})
            });
            plain
                .chain(script.priced.iter().map(wire::priced))
                .collect::<Vec<_>>()
        };
        match (method, path) {
            ("GET", path) if path.trim_end_matches('/').ends_with("/models") => {
                return ok(json!({"object": "list", "has_more": false, "data": listed()}));
            }
            // Ollama's own API, as a harness speaks to a model on this
            // machine: it's here, its version, its models and what one
            // can do.
            ("GET" | "HEAD", "/") if script.ollama => {
                let running = Answer {
                    content_type: "text/plain",
                    pieces: vec![Piece {
                        bytes: b"Ollama is running".to_vec(),
                        text: false,
                    }],
                    ..Answer::json(200, &Value::Null)
                };
                return (running, None);
            }
            ("GET", "/api/version") if script.ollama => return ok(json!({"version": "0.12.0"})),
            ("GET", "/api/tags") if script.ollama => {
                let models: Vec<Value> = (installed.iter())
                    .map(|name| {
                        json!({"name": name, "model": name, "size": 0,
                        "digest": "stand-in", "details": {"family": "stand-in"}})
                    })
                    .collect();
                return ok(json!({"models": models}));
            }
            ("GET", "/api/ps") if script.ollama => return ok(json!({"models": []})),
            // Link's own route to a model on this machine: its name and
            // window.
            ("GET", SHOW) if script.shows => {
                let name = script.models.first().map_or(MODEL, String::as_str);
                return ok(json!({"name": name, "context": script.window}));
            }
            ("POST", path) if path.ends_with("/audio/transcriptions") => {
                return ok(json!({"text": script.heard.replace("{bytes}", &raw.to_string())}));
            }
            ("POST", "/api/show") if script.ollama => {
                return ok(json!({"capabilities": ["completion", "tools"],
                    "details": {"family": "stand-in"},
                    "model_info": {"general.architecture": "stand-in",
                        "stand-in.context_length": script.window}}));
            }
            ("POST", path) if path.ends_with("/messages/count_tokens") => {
                return ok(json!({"input_tokens": deciding::tokens(body)}));
            }
            _ => {}
        }
        if !inference(method, path) {
            return (
                Answer::json(404, &json!({"error": {"message": "not found"}})),
                None,
            );
        }
        let turn = turn::read(path, body);
        let (paced, gap) = cues::paced(script, &turn, body);
        let script = &paced;
        let cued = |cue: &Option<String>| cue.as_deref().is_some_and(|w| turn.text.contains(w));
        let cues = &script.cues;
        if cued(&cues.refuse) {
            let refused = json!({"error": {"message": cues.refusal, "code": 429}});
            return (Answer::json(429, &refused), None);
        }
        if let Some((code, message)) = cues::status(script, &turn) {
            let refused = json!({"error": {"type": "refused", "message": message, "code": code}});
            return (Answer::json(code, &refused), None);
        }
        let given = n.checked_sub(1).and_then(|i| script.answers.get(i));
        if let Some(events) = given.and_then(|given| given.events.as_ref()) {
            return (wire::events(events), None);
        }
        let most = ["max_tokens", "max_completion_tokens", "max_output_tokens"]
            .iter()
            .find_map(|key| body[key].as_u64());
        let fill = most.filter(|_| cued(&cues.fill));
        let said = match (given, fill) {
            (_, Some(most)) => {
                let word = script.otherwise.split_whitespace().next().unwrap_or("ok");
                Said::Text(vec![word; most as usize].join(" "))
            }
            (Some(given), None) if !given.calls.is_empty() => Said::calls(
                (given.calls.iter())
                    .map(|call| Call {
                        name: call.name.clone(),
                        arguments: call.arguments.clone().unwrap_or_else(|| json!({})),
                        id: call.id.clone(),
                    })
                    .collect(),
            ),
            (Some(given), None) => Said::Text(given.say.clone()),
            (None, None) => cues::decide(script, echo, &turn, body),
        };
        let filled = |text: String| {
            text.replace("{n}", &n.to_string())
                .replace("{result}", turn.latest.as_deref().unwrap_or_default())
        };
        let said = match said {
            Said::Text(text) => Said::Text(filled(text)),
            Said::Calls { before, calls } => Said::Calls {
                before: filled(before),
                calls,
            },
        };
        let counts = wire::counts(&script.usage, raw, fill);
        let (pieces, content_type) = if path.ends_with("/messages") {
            wire::anthropic(script, body, &said, &counts, streams(body, false))
        } else if path.ends_with("/chat/completions") {
            wire::chat(script, body, &said, &counts, streams(body, false))
        } else if path.ends_with("/responses") {
            wire::responses(script, body, &said, &counts, streams(body, false))
        } else {
            // Ollama streams unless told not to.
            wire::ollama(script, body, &said, &counts, streams(body, true))
        };
        let streamed = content_type != "application/json";
        let broken = streamed && matches!(said, Said::Text(_)) && cues::broken_off(script, body);
        let mut answer = Answer {
            content_type,
            pieces: match broken {
                true => cues::broken(path, pieces),
                false => pieces,
            },
            gap: gap.filter(|_| streamed).unwrap_or_default(),
            ..Answer::json(200, &Value::Null)
        };
        if cued(&cues.late) {
            answer.held = Some(Held::Whole(0));
        } else if cued(&cues.hold) {
            answer.held = Some(Held::Rest(0));
        }
        if cued(&cues.cut) {
            answer.cut_after = Some(cues.cut_after as usize);
        }
        answer.forever = cued(&cues.forever);
        (answer, counts.reported())
    }

    /// Answers HTTP on `127.0.0.1:<port>`, any free port for 0, until the
    /// [`Listening`] it returns is dropped.
    pub fn listen(&self, port: u16) -> anyhow::Result<Listening> {
        http::listen(self.clone(), port)
    }

    /// Answers each HTTP request on `stream` until it closes, waiting as
    /// each answer says.
    pub fn serve(&self, stream: impl std::io::Read + std::io::Write) -> anyhow::Result<()> {
        http::serve(self, stream)
    }
}

/// A script from its TOML.
pub fn toml_script(text: &str) -> anyhow::Result<Script> {
    Ok(toml::from_str(text)?)
}

fn streams(body: &Value, otherwise: bool) -> bool {
    body["stream"].as_bool().unwrap_or(otherwise)
}

/// Whether a request asks the model for an answer, which takes the
/// model's time: not a list of models or a token count.
pub fn inference(method: &str, path: &str) -> bool {
    method == "POST"
        && ["/messages", "/chat/completions", "/responses", "/api/chat"]
            .iter()
            .any(|end| path.ends_with(end))
}

#[cfg(test)]
mod tests;

#[cfg(test)]
link_test_kit::program!(system);
