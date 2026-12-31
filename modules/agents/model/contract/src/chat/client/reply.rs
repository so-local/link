//! An answer as it streams in, taken in one event at a time.

use super::*;

/// An answer as it streams in.
#[derive(Default)]
pub struct Reply {
    pub text: String,
    pub id: Option<String>,
    pub model: Option<String>,
    pub tokens: Tokens,
    pub cost: Option<f64>,
    /// Why the model stopped, as its provider said.
    pub stop: Option<Stop>,
    /// How long the request asked its prompt cached (a
    /// [`crate::Offer`]'s `lasts`): what a provider's write to the cache
    /// that names no lifetime was written at.
    pub asked: Option<String>,
    /// Whether its provider takes no reasoning back: what it says of it is
    /// passed over as it comes, and never held.
    pub unreturned: bool,
    /// The calls as they stream in, by the provider's index: an id, a
    /// name, and the arguments' JSON so far.
    calls: std::collections::BTreeMap<u64, (String, String, String)>,
    /// Its thinking as it streams in, by the provider's index, each
    /// exactly as its provider returned it: Anthropic's thinking blocks,
    /// Responses' reasoning items, OpenRouter's reasoning details.
    pub thinking: std::collections::BTreeMap<u64, Value>,
    /// How its provider said it ended: none before it says so, which an
    /// answer whose stream closed early never does.
    ended: Option<Ended>,
    /// A Chat Completions answer's reasoning text, where it came with no
    /// reasoning details (`reasoning`, or a runtime's
    /// `reasoning_content`).
    pub reasoning: String,
    /// What the model refused with, where its provider says it apart.
    pub refusal: Option<String>,
    /// The sources it cited, in order.
    pub citations: Vec<Citation>,
    /// The tools its provider ran on its behalf, by the provider's index,
    /// with a streamed input's JSON so far.
    served: std::collections::BTreeMap<u64, (Served, String)>,
    /// What each tool its provider ran gave back, by the tool's ID.
    results: std::collections::BTreeMap<String, Value>,
    /// The service tier that served it.
    pub tier: Option<String>,
}

/// How a provider said an answer ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ended {
    Whole,
    /// Stopped by a limit, partway.
    Cut,
}

impl Ended {
    /// Of a reason a provider gives, Chat Completions' `finish_reason` or
    /// Anthropic's `stop_reason`: one of its limits cuts an answer.
    fn of(reason: &Value) -> Option<Self> {
        const LIMITS: [&str; 7] = [
            "length",
            "max_tokens",
            "model_context_window_exceeded",
            "content_filter",
            "refusal",
            "error",
            "insufficient_system_resource",
        ];
        // Empty while it streams, as some servers say it.
        let reason = reason.as_str().filter(|reason| !reason.is_empty())?;
        Some(match LIMITS.contains(&reason) {
            true => Self::Cut,
            false => Self::Whole,
        })
    }

    /// Of a response of the Responses API's `status`.
    fn of_status(status: &Value) -> Option<Self> {
        match status.as_str()? {
            "completed" => Some(Self::Whole),
            "incomplete" => Some(Self::Cut),
            _ => None,
        }
    }
}

/// Anthropic's `server_tool_use` block: its ID, its tool and its input,
/// whole where it isn't streamed.
fn anthropic_served(block: &Value) -> Served {
    Served {
        id: block["id"].as_str().unwrap_or_default().to_string(),
        name: block["name"].as_str().unwrap_or_default().to_string(),
        input: match &block["input"] {
            Value::Object(input) if input.is_empty() => Value::Null,
            input => input.clone(),
        },
        result: None,
    }
}

/// A citation `v` of any provider's: Anthropic's and Responses' with
/// their fields at their top, Chat Completions' under `url_citation`.
fn citation(v: &Value) -> Citation {
    let inner = match v["url_citation"].is_object() {
        true => &v["url_citation"],
        false => v,
    };
    let text = |keys: &[&str]| {
        keys.iter()
            .find_map(|k| inner[*k].as_str())
            .map(str::to_string)
    };
    Citation {
        kind: v["type"].as_str().unwrap_or("citation").to_string(),
        url: text(&["url"]),
        title: text(&["title", "document_title"]),
        cited: text(&["cited_text", "content"]),
    }
}

/// Whether Anthropic's content block type `kind` is a server tool's
/// result (`web_search_tool_result`, `web_fetch_tool_result`,
/// `code_execution_tool_result`).
fn served_result(kind: &str) -> bool {
    kind.ends_with("_tool_result") && kind != "tool_result"
}

/// The tools Responses runs itself, by their output items' type.
const RESPONSES_SERVED: &[&str] = &[
    "web_search_call",
    "file_search_call",
    "code_interpreter_call",
];

/// A Responses output item of a tool it ran itself: its ID, its type,
/// what it was asked and what it gave back.
fn responses_served(item: &Value) -> Served {
    let first = |keys: &[&str]| {
        keys.iter()
            .map(|k| &item[*k])
            .find(|v| !v.is_null())
            .cloned()
    };
    Served {
        id: item["id"].as_str().unwrap_or_default().to_string(),
        name: item["type"].as_str().unwrap_or_default().to_string(),
        input: first(&["action", "queries", "code"]).unwrap_or(Value::Null),
        result: first(&["results", "outputs"]),
    }
}

impl Reply {
    /// Whether it stopped before its end: at a limit, or its stream closed
    /// with no word that it was done.
    pub fn unfinished(&self) -> bool {
        self.ended != Some(Ended::Whole)
    }

    /// Its stream said it's done (`[DONE]`), which some runtimes send with
    /// no reason of their own.
    pub fn done(&mut self) {
        self.ended = self.ended.or(Some(Ended::Whole));
    }

    /// Its stream closed. Some servers of Chat Completions end one so,
    /// with neither a reason nor `[DONE]`: whole where it made calls and
    /// each one's arguments are whole. Text alone may stop anywhere, so
    /// it's cut. The other APIs always name their end.
    pub fn closed(&mut self, api: Api) {
        let whole = |arguments: &str| serde_json::from_str::<Value>(arguments).is_ok();
        if api == Api::Chat
            && !self.calls.is_empty()
            && self.calls.values().all(|(.., arguments)| whole(arguments))
        {
            self.done();
        }
    }

    /// Takes in one streamed event of `api`'s; the text it adds, if any.
    pub fn take(&mut self, event: &Value, api: Api) -> anyhow::Result<Option<String>> {
        // Its error: Responses' own event names it at its top, and a
        // failed response in the response.
        let failed = [
            &event["error"]["message"],
            &event["response"]["error"]["message"],
        ]
        .into_iter()
        .chain((event["type"] == "error").then_some(&event["message"]))
        .find_map(Value::as_str);
        if let Some(why) = failed {
            let said = format!("the model failed: {}", super::told(why));
            if busy(event) {
                return Err(Overloaded::said(Unavailable::Busy, said).into());
            }
            bail!(said);
        }
        let piece = if api == Api::Responses {
            self.responses_event(event)
        } else if api == Api::Anthropic {
            match event["type"].as_str() {
                Some("message_start") => {
                    let message = &event["message"];
                    self.id = message["id"].as_str().map(str::to_string);
                    self.model = message["model"].as_str().map(str::to_string);
                    self.anthropic_usage(&message["usage"]);
                    None
                }
                Some("message_delta") => {
                    self.ended = Ended::of(&event["delta"]["stop_reason"]).or(self.ended);
                    self.anthropic_usage(&event["usage"]);
                    self.anthropic_stop(&event["delta"]);
                    None
                }
                Some("content_block_start")
                    if event["content_block"]["type"] == "server_tool_use" =>
                {
                    let block = &event["content_block"];
                    let index = event["index"].as_u64().unwrap_or(0);
                    self.served
                        .insert(index, (anthropic_served(block), String::new()));
                    None
                }
                Some("content_block_start")
                    if event["content_block"]["type"]
                        .as_str()
                        .is_some_and(served_result) =>
                {
                    self.anthropic_result(&event["content_block"]);
                    None
                }
                Some("content_block_start") if event["content_block"]["type"] == "text" => {
                    let cited = event["content_block"]["citations"].as_array();
                    self.citations
                        .extend(cited.into_iter().flatten().map(citation));
                    None
                }
                Some("content_block_delta") if event["delta"]["type"] == "citations_delta" => {
                    self.citations.push(citation(&event["delta"]["citation"]));
                    None
                }
                Some("message_stop") => {
                    self.done();
                    None
                }
                Some("content_block_start")
                    if matches!(
                        event["content_block"]["type"].as_str(),
                        Some("thinking" | "redacted_thinking")
                    ) =>
                {
                    let index = event["index"].as_u64().unwrap_or(0);
                    self.thinking.insert(index, event["content_block"].clone());
                    None
                }
                Some("content_block_start") if event["content_block"]["type"] == "tool_use" => {
                    let block = &event["content_block"];
                    let call = self
                        .calls
                        .entry(event["index"].as_u64().unwrap_or(0))
                        .or_default();
                    call.0 = block["id"].as_str().unwrap_or_default().to_string();
                    call.1 = block["name"].as_str().unwrap_or_default().to_string();
                    None
                }
                Some("content_block_delta")
                    if matches!(
                        event["delta"]["type"].as_str(),
                        Some("thinking_delta" | "signature_delta")
                    ) =>
                {
                    let index = event["index"].as_u64().unwrap_or(0);
                    let block = self
                        .thinking
                        .entry(index)
                        .or_insert_with(|| json!({"type": "thinking", "thinking": ""}));
                    let delta = &event["delta"];
                    if let Some(more) = delta["thinking"].as_str() {
                        // Added where it is: a long thought comes in
                        // thousands of pieces.
                        match &mut block["thinking"] {
                            Value::String(so_far) => so_far.push_str(more),
                            other => *other = json!(more),
                        }
                    }
                    if let Some(signature) = delta["signature"].as_str() {
                        block["signature"] = json!(signature);
                    }
                    None
                }
                Some("content_block_delta") => {
                    if let Some(json) = event["delta"]["partial_json"].as_str() {
                        let index = event["index"].as_u64().unwrap_or(0);
                        match self.served.get_mut(&index) {
                            Some((_, input)) => input.push_str(json),
                            None => self.calls.entry(index).or_default().2.push_str(json),
                        }
                    }
                    event["delta"]["text"].as_str()
                }
                _ => None,
            }
        } else {
            if self.id.is_none() {
                self.id = event["id"].as_str().map(str::to_string);
                self.model = event["model"].as_str().map(str::to_string);
            }
            self.openai_usage(&event["usage"]);
            self.ended = Ended::of(&event["choices"][0]["finish_reason"]).or(self.ended);
            self.chat_extras(event);
            // Empty while it streams, as some servers say it.
            if let Some(said) = event["choices"][0]["finish_reason"]
                .as_str()
                .filter(|said| !said.is_empty())
            {
                self.stop = Some(Stop::chat(said));
            }
            let delta = &event["choices"][0]["delta"];
            self.chat_reasoning(delta);
            self.chat_said(delta);
            for (n, part) in delta["tool_calls"]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
            {
                let index = part["index"].as_u64().unwrap_or(n as u64);
                let call = self.calls.entry(index).or_default();
                if let Some(id) = part["id"].as_str() {
                    call.0 = id.to_string();
                }
                if let Some(name) = part["function"]["name"].as_str() {
                    call.1.push_str(name);
                }
                if let Some(arguments) = part["function"]["arguments"].as_str() {
                    call.2.push_str(arguments);
                }
            }
            delta["content"].as_str()
        };
        Ok(piece.filter(|p| !p.is_empty()).map(|piece| {
            self.text.push_str(piece);
            piece.to_string()
        }))
    }

    /// One of Responses' streamed events: its text, its calls by their
    /// place in its output, and its usage once it's done.
    fn responses_event<'a>(&mut self, event: &'a Value) -> Option<&'a str> {
        let index = event["output_index"].as_u64().unwrap_or(0);
        match event["type"].as_str() {
            Some("response.created") => {
                let response = &event["response"];
                self.id = response["id"].as_str().map(str::to_string);
                self.model = response["model"].as_str().map(str::to_string);
                None
            }
            Some("response.output_text.delta") => event["delta"].as_str(),
            Some("response.refusal.delta") => {
                let more = event["delta"].as_str().unwrap_or_default();
                self.refusal.get_or_insert_default().push_str(more);
                None
            }
            Some("response.output_text.annotation.added") => {
                self.citations.push(citation(&event["annotation"]));
                None
            }
            Some("response.output_item.done")
                if event["item"]["type"]
                    .as_str()
                    .is_some_and(|kind| RESPONSES_SERVED.contains(&kind)) =>
            {
                self.served
                    .insert(index, (responses_served(&event["item"]), String::new()));
                None
            }
            Some("response.output_item.added" | "response.output_item.done")
                if event["item"]["type"] == "function_call" =>
            {
                let item = &event["item"];
                let call = self.calls.entry(index).or_default();
                call.0 = item["call_id"].as_str().unwrap_or_default().to_string();
                call.1 = item["name"].as_str().unwrap_or_default().to_string();
                // Done, its arguments whole, in place of their pieces.
                if let Some(arguments) = item["arguments"].as_str().filter(|a| !a.is_empty()) {
                    call.2 = arguments.to_string();
                }
                None
            }
            // Done, the item whole: its summary and, where the request
            // asked, its encrypted content.
            Some("response.output_item.done") if event["item"]["type"] == "reasoning" => {
                self.thinking.insert(index, event["item"].clone());
                None
            }
            Some("response.function_call_arguments.delta") => {
                let call = self.calls.entry(index).or_default();
                call.2.push_str(event["delta"].as_str().unwrap_or_default());
                None
            }
            Some(ended @ ("response.completed" | "response.incomplete")) => {
                self.ended = Some(match ended {
                    "response.completed" => Ended::Whole,
                    _ => Ended::Cut,
                });
                let response = &event["response"];
                self.model = response["model"]
                    .as_str()
                    .map(str::to_string)
                    .or(self.model.take());
                self.responses_usage(&response["usage"]);
                self.responses_stop(response);
                if let Some(tier) = response["service_tier"].as_str() {
                    self.tier = Some(tier.to_string());
                }
                None
            }
            _ => None,
        }
    }

    /// Takes in a whole answer of `api`'s, not streamed.
    pub fn whole(&mut self, body: &Value, api: Api) {
        self.id = body["id"].as_str().map(str::to_string);
        self.model = body["model"].as_str().map(str::to_string);
        if api == Api::Responses {
            let items = body["output"].as_array().into_iter().flatten();
            for (n, item) in items.enumerate() {
                match item["type"].as_str() {
                    Some("message") => {
                        for part in item["content"].as_array().into_iter().flatten() {
                            if let Some(refused) = part["refusal"].as_str() {
                                self.refusal.get_or_insert_default().push_str(refused);
                            }
                            let cited = part["annotations"].as_array().into_iter().flatten();
                            self.citations.extend(cited.map(citation));
                            self.text
                                .push_str(part["text"].as_str().unwrap_or_default());
                        }
                    }
                    Some(kind) if RESPONSES_SERVED.contains(&kind) => {
                        self.served
                            .insert(n as u64, (responses_served(item), String::new()));
                    }
                    Some("reasoning") => {
                        self.thinking.insert(n as u64, item.clone());
                    }
                    Some("function_call") => {
                        let id = item["call_id"].as_str().unwrap_or_default().to_string();
                        let name = item["name"].as_str().unwrap_or_default().to_string();
                        let arguments = item["arguments"].as_str().unwrap_or_default().to_string();
                        self.calls.insert(n as u64, (id, name, arguments));
                    }
                    _ => {}
                }
            }
            self.ended = Ended::of_status(&body["status"]);
            self.responses_usage(&body["usage"]);
            self.responses_stop(body);
            if let Some(tier) = body["service_tier"].as_str() {
                self.tier = Some(tier.to_string());
            }
        } else if api == Api::Anthropic {
            let blocks = body["content"].as_array().into_iter().flatten();
            for (n, block) in blocks.enumerate() {
                match block["type"].as_str() {
                    Some("thinking" | "redacted_thinking") => {
                        self.thinking.insert(n as u64, block.clone());
                    }
                    Some("tool_use") => {
                        let id = block["id"].as_str().unwrap_or_default().to_string();
                        let name = block["name"].as_str().unwrap_or_default().to_string();
                        self.calls
                            .insert(n as u64, (id, name, block["input"].to_string()));
                    }
                    Some("server_tool_use") => {
                        self.served
                            .insert(n as u64, (anthropic_served(block), String::new()));
                    }
                    Some(kind) if served_result(kind) => self.anthropic_result(block),
                    _ => {
                        let cited = block["citations"].as_array().into_iter().flatten();
                        self.citations.extend(cited.map(citation));
                        self.text
                            .push_str(block["text"].as_str().unwrap_or_default());
                    }
                }
            }
            self.ended = Ended::of(&body["stop_reason"]);
            self.anthropic_usage(&body["usage"]);
            self.anthropic_stop(body);
        } else {
            self.ended = Ended::of(&body["choices"][0]["finish_reason"]);
            let message = &body["choices"][0]["message"];
            self.text = message["content"].as_str().unwrap_or_default().to_string();
            self.chat_reasoning(message);
            self.chat_said(message);
            self.chat_extras(body);
            let calls = message["tool_calls"].as_array().into_iter().flatten();
            for (n, call) in calls.enumerate() {
                let id = call["id"].as_str().unwrap_or_default().to_string();
                let function = &call["function"];
                let name = function["name"].as_str().unwrap_or_default().to_string();
                let arguments = match &function["arguments"] {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                };
                self.calls.insert(n as u64, (id, name, arguments));
            }
            self.openai_usage(&body["usage"]);
            if let Some(said) = body["choices"][0]["finish_reason"].as_str() {
                self.stop = Some(Stop::chat(said));
            }
        }
    }

    /// A Chat Completions `delta` or `message`'s reasoning: each of
    /// OpenRouter's `reasoning_details` by its `index`, a streamed one's
    /// text and summary joined piece by piece and its other fields as
    /// the last piece said them, and the plain reasoning text apart.
    fn chat_reasoning(&mut self, part: &Value) {
        if self.unreturned {
            return;
        }
        for (n, detail) in part["reasoning_details"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let index = detail["index"].as_u64().unwrap_or(n as u64);
            let Some(kept) = self.thinking.get_mut(&index) else {
                self.thinking.insert(index, detail.clone());
                continue;
            };
            let (Some(kept), Some(detail)) = (kept.as_object_mut(), detail.as_object()) else {
                continue;
            };
            for (key, more) in detail {
                match (key.as_str(), kept.get_mut(key), more.as_str()) {
                    ("text" | "summary", Some(Value::String(so_far)), Some(more)) => {
                        so_far.push_str(more);
                    }
                    _ => {
                        kept.insert(key.clone(), more.clone());
                    }
                }
            }
        }
        // The details say it whole: the plain text beside them is the same.
        if !self.thinking.is_empty() {
            self.reasoning = String::new();
            return;
        }
        for key in ["reasoning", "reasoning_content"] {
            if let Some(more) = part[key].as_str() {
                self.reasoning.push_str(more);
            }
        }
    }

    /// Its thinking, each as its provider returned it, in order: a Chat
    /// Completions answer's reasoning text alone, with no details, as
    /// the one detail OpenRouter takes back.
    pub fn thought(&mut self) -> Vec<Value> {
        let thinking = std::mem::take(&mut self.thinking);
        if thinking.is_empty() && !self.reasoning.is_empty() {
            let text = std::mem::take(&mut self.reasoning);
            return vec![json!({"type": "reasoning.text", "text": text})];
        }
        thinking.into_values().collect()
    }

    /// Anthropic's `stop_reason`, and the stop sequence it names, in a
    /// `message_delta`'s delta or a whole answer.
    fn anthropic_stop(&mut self, said: &Value) {
        if let Some(reason) = said["stop_reason"].as_str() {
            let mut stop = Stop::anthropic(reason);
            stop.sequence = said["stop_sequence"].as_str().map(str::to_string);
            self.stop = Some(stop);
        }
    }

    /// One of Anthropic's server tool results, set beside the use it
    /// answers.
    fn anthropic_result(&mut self, block: &Value) {
        if let Some(id) = block["tool_use_id"].as_str() {
            self.results
                .insert(id.to_string(), block["content"].clone());
        }
    }

    /// A Chat Completions `delta` or `message`'s refusal and citations.
    fn chat_said(&mut self, part: &Value) {
        if let Some(refused) = part["refusal"].as_str() {
            self.refusal.get_or_insert_default().push_str(refused);
        }
        let cited = part["annotations"].as_array().into_iter().flatten();
        self.citations.extend(cited.map(citation));
    }

    /// A Chat Completions event's or body's service tier.
    fn chat_extras(&mut self, event: &Value) {
        if let Some(tier) = event["service_tier"].as_str() {
            self.tier = Some(tier.to_string());
        }
    }

    /// The tools its provider ran on its behalf, in order, each with what
    /// it was asked, its streamed input read, and what it gave back.
    pub fn served(&mut self) -> Vec<Served> {
        let mut results = std::mem::take(&mut self.results);
        std::mem::take(&mut self.served)
            .into_values()
            .map(|(mut served, input)| {
                if !input.trim().is_empty() {
                    served.input = serde_json::from_str(&input).unwrap_or(Value::String(input));
                }
                if let Some(result) = results.remove(&served.id) {
                    served.result = Some(result);
                }
                served
            })
            .collect()
    }

    /// Responses' `status`, and why an incomplete one stopped.
    fn responses_stop(&mut self, response: &Value) {
        if let Some(status) = response["status"].as_str() {
            let incomplete = response["incomplete_details"]["reason"].as_str();
            self.stop = Some(Stop::responses(status, incomplete));
        }
    }

    /// The calls it made, their arguments read: an object, `{}` for
    /// none, else what was sent, as a string, which the call is refused
    /// for.
    pub fn calls(&self) -> Vec<Call> {
        self.calls
            .values()
            .filter(|(_, name, _)| !name.is_empty())
            .map(|(id, name, arguments)| Call {
                id: id.clone(),
                name: name.clone(),
                arguments: match arguments.trim() {
                    "" => json!({}),
                    text => serde_json::from_str(text).unwrap_or_else(|_| json!(text)),
                },
            })
            .collect()
    }

    /// Anthropic's usage: `input_tokens` is the prompt past its cache,
    /// what was read from the cache and written to it apart, its writes
    /// by lifetime in `cache_creation`. Its `output_tokens` hold its
    /// thinking, which it doesn't count apart.
    pub fn anthropic_usage(&mut self, usage: &Value) {
        let count = |key: &str| usage[key].as_u64();
        // Each count is the answer's so far: a later event's replaces an
        // earlier's, and one an event leaves out stays as it was.
        if let Some(input) = count("input_tokens") {
            self.tokens.uncached = Some(input);
        }
        if let Some(read) = count("cache_read_input_tokens") {
            self.tokens.cache_read = Some(read);
        }
        let by_lifetime = &usage["cache_creation"];
        let lifetimes = [
            ("5m", "ephemeral_5m_input_tokens"),
            ("1h", "ephemeral_1h_input_tokens"),
        ];
        let written: std::collections::BTreeMap<String, u64> = lifetimes
            .iter()
            .filter_map(|(lasts, key)| Some((lasts.to_string(), by_lifetime[key].as_u64()?)))
            .collect();
        match (written.is_empty(), count("cache_creation_input_tokens")) {
            (false, _) => {
                self.tokens.cache_write = written;
                self.tokens.cache_write_unsaid = None;
            }
            // The total alone, as a stream ends, is the writes already said
            // by lifetime: those stay, since each has its own price.
            (true, Some(total)) if self.tokens.written() != Some(total) => self.wrote(total),
            (true, _) => {}
        }
        if let Some(thinking) = usage["output_tokens_details"]["thinking_tokens"].as_u64() {
            self.tokens.thinking = Some(thinking);
        }
        if let Some(output) = count("output_tokens") {
            let thinking = self.tokens.thinking.unwrap_or(0);
            self.tokens.output = Some(output.saturating_sub(thinking));
        }
        if let Some(tier) = usage["service_tier"].as_str() {
            self.tier = Some(tier.to_string());
        }
    }

    /// `total` tokens written to the cache at a lifetime the provider
    /// didn't name: the one asked, where one was.
    fn wrote(&mut self, total: u64) {
        self.tokens.cache_write.clear();
        self.tokens.cache_write_unsaid = None;
        match &self.asked {
            Some(lasts) => {
                self.tokens.cache_write = [(lasts.clone(), total)].into();
            }
            None => self.tokens.cache_write_unsaid = Some(total),
        }
    }

    /// Responses counts its cache's reads and writes among `input_tokens`, and its
    /// reasoning among `output_tokens`, each said apart in its details.
    fn responses_usage(&mut self, usage: &Value) {
        if let Some(input) = usage["input_tokens"].as_u64() {
            let details = &usage["input_tokens_details"];
            let cached = details["cached_tokens"].as_u64();
            let written = details["cache_write_tokens"].as_u64();
            self.tokens.cache_read = cached;
            if let Some(written) = written {
                self.wrote(written);
            }
            let cache = cached.unwrap_or(0).saturating_add(written.unwrap_or(0));
            self.tokens.uncached = Some(input.saturating_sub(cache));
        }
        if let Some(output) = usage["output_tokens"].as_u64() {
            let thinking = usage["output_tokens_details"]["reasoning_tokens"].as_u64();
            self.tokens.thinking = thinking;
            self.tokens.output = Some(output.saturating_sub(thinking.unwrap_or(0)));
        }
    }

    /// Chat Completions' usage, as OpenAI, OpenRouter and the runtimes
    /// write it: the cache's reads (and OpenRouter's writes) among
    /// `prompt_tokens`, the reasoning among `completion_tokens`, each said
    /// apart in its details. A provider that counts its thinking in
    /// `total_tokens` alone (Gemini's) has it counted past the two.
    fn openai_usage(&mut self, usage: &Value) {
        let prompt = usage["prompt_tokens"].as_u64();
        if let Some(input) = prompt {
            let details = &usage["prompt_tokens_details"];
            let cached = details["cached_tokens"].as_u64();
            let written = details["cache_write_tokens"].as_u64();
            self.tokens.cache_read = cached;
            if let Some(written) = written {
                self.wrote(written);
            }
            let cache = cached.unwrap_or(0).saturating_add(written.unwrap_or(0));
            self.tokens.uncached = Some(input.saturating_sub(cache));
        }
        // The whole answer: what it counts, or the rest of the total where
        // that's more, thinking counted past the prompt and the answer.
        let said = usage["completion_tokens"].as_u64();
        let rest = usage["total_tokens"]
            .as_u64()
            .zip(prompt)
            .map(|(total, prompt)| total.saturating_sub(prompt))
            .filter(|rest| *rest > 0);
        if let Some(whole) = said.max(rest) {
            let reasoning = usage["completion_tokens_details"]["reasoning_tokens"].as_u64();
            let past = said
                .map(|said| whole.saturating_sub(said))
                .filter(|past| *past > 0);
            let thinking = reasoning.max(past);
            self.tokens.thinking = thinking;
            self.tokens.output = Some(whole.saturating_sub(thinking.unwrap_or(0)));
        }
        if let Some(cost) = usage["cost"].as_f64().filter(|cost| *cost >= 0.0) {
            self.cost = Some(cost);
        }
    }
}

/// Whether a streamed error `event` says its provider is busy or failing,
/// as a 429 or a 5xx would: Anthropic's `overloaded_error`, `api_error`
/// and `rate_limit_error`, and OpenAI's `server_error` and
/// `rate_limit_exceeded`, by the error's type or code.
fn busy(event: &Value) -> bool {
    const BUSY: &[&str] = &[
        "overloaded_error",
        "api_error",
        "rate_limit_error",
        "server_error",
        "rate_limit_exceeded",
    ];
    [&event["error"], &event["response"]["error"]]
        .into_iter()
        .flat_map(|error| [&error["type"], &error["code"]])
        .filter_map(Value::as_str)
        .any(|said| BUSY.contains(&said))
}

#[cfg(test)]
mod tests;
