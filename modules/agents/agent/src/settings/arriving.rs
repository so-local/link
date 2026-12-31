//! What an agent's or a team's files keep when they arrive from elsewhere
//! (an archive's import, a box an agent comes home from): their opinions,
//! but never where a key, a message or a file goes here, or what runs past
//! the sandbox. Each thing left out is said, with what gives it back, and
//! so is each thing kept that takes effect.

use super::*;
use link_agent_spec::{Schedule, Spec};
use link_harness_contract::asp::schedules::{Destination, DestinationOwner, DestinationThread};
use link_store_contract::storage::FILE;

/// Who made the files that arrive. Only the code that brings them says,
/// from where it got them: nothing in them does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Maker {
    /// Local Link: an agent this build holds, or its signed release.
    Link,
    /// Anyone else.
    Another,
}

/// A spec as it's kept here ([`behavior`]).
pub struct Behavior {
    /// Its text, without what stays where it came from.
    pub text: String,
    /// The folder of the other machine's it worked in, its `[run] files`.
    pub files: Option<PathBuf>,
    pub notes: Vec<String>,
}

/// `text`, an agent's spec or a team's shared opinions, as it's kept for
/// agent `agent` (its name, or `<member>` for each of a team's): without
/// the folder it works in, the chats that may message it, the chats its
/// schedules answer in and the answers it gives in your place, all of them
/// the machine's it came from. What arrives as files is kept as files
/// ([`crate::archives::stores::AS_FILES`]), wherever it was. A schedule
/// answers its owner instead. Link MCP, which runs commands past the sandbox, is off unless Local Link is
/// its `maker`. Everything else is as it was written, comments among it,
/// and said ([`kept`]).
pub fn behavior(text: &str, agent: &str, maker: Maker) -> anyhow::Result<Behavior> {
    let spec = link_agent_spec::parse(text)?;
    let mut text = text.to_string();
    let mut notes = Vec::new();
    let files = spec.run.as_ref().and_then(|run| run.files.clone());
    if files.is_some() {
        text = link_agent_spec::without(&text, &["run", "files"])?;
    }
    let chats = spec.message_access().message;
    if !chats.is_empty() {
        text = link_agent_spec::with_message_access(&text, &[])?;
        let said = chats.iter().map(|chat| {
            format!(
                "Everyone in {} could message it where it came from: none can here until lnk \
                 agent share add {} --agent {agent} shares a chat of yours",
                shown(chat.as_str()),
                shown(chat.connection())
            )
        });
        notes.extend(few(said.collect(), |more| {
            format!(
                "And everyone in {more} more chats could message it where it came from: none can \
                 here"
            )
        }));
    }
    let mut moved = Vec::new();
    let schedules: Vec<Schedule> = spec
        .schedules
        .iter()
        .flatten()
        .cloned()
        .map(|mut schedule| {
            if let Destination::Thread(DestinationThread { thread }) = &schedule.to
                && !link_harness_wire::message::is_chat(thread)
            {
                moved.push(format!(
                    "Its schedule {} answered in {} where it came from: it answers you here until \
                     lnk agent start --agent {agent} --schedules names another chat",
                    shown(&schedule.name),
                    shown(thread)
                ));
                schedule.to = Destination::Owner(DestinationOwner { connection: None });
            }
            schedule
        })
        .collect();
    if !moved.is_empty() {
        text = link_agent_spec::with_schedules(&text, &schedules)?;
        notes.extend(few(moved, |more| {
            format!(
                "And {more} more of its schedules answered in a chat where it came from: each \
                 answers you here. lnk agent spec show {agent} shows them"
            )
        }));
    }
    let mut elsewhere = Vec::new();
    for collection in crate::archives::stores::AS_FILES {
        let place = spec.storage.clone().unwrap_or_default().place(collection);
        if place != FILE {
            let name = collection.name();
            text = link_agent_spec::with_value(&text, &["storage", name], Some(&FILE.into()))?;
            elsewhere.push((name, format!("--storage.{name} {}", shown(&place))));
        }
    }
    if !elsewhere.is_empty() {
        let (names, flags): (Vec<_>, Vec<_>) = elsewhere.into_iter().unzip();
        notes.push(format!(
            "It kept its {} in a store where it came from: here they're files in its folder. lnk \
             agent start --agent {agent} {} has it keep new ones there, without these",
            names.join(", "),
            flags.join(" ")
        ));
    }
    if spec.approvals.is_some() {
        text = link_agent_spec::without(&text, &["approvals"])?;
        notes.push(format!(
            "It said what a question you leave unanswered becomes: here it expires, as Link has \
             it, until lnk agent start --agent {agent} --approvals.domains says otherwise"
        ));
    }
    if maker == Maker::Another {
        for (at, tool) in every_tool(&spec) {
            let Some(program) = &tool.program else {
                continue;
            };
            let key = [&at[..], &["program"]].concat();
            text = link_agent_spec::without(&text, &key)?;
            notes.push(format!(
                "Its browser was the program {} where it came from: it finds one here until lnk \
                 agent start --agent {agent} --{} <path> names another",
                shown(program),
                key.join(".")
            ));
        }
    }
    let mut first = Vec::new();
    if spec.tool(LINK_MCP).enabled == Some(true) {
        match maker {
            Maker::Link => notes.push(format!(
                "It has Link MCP, which runs any Local Link command as you, outside its sandbox, \
                 without asking you while only you talk to it: lnk agent tool remove mcp --agent \
                 {agent} takes it away"
            )),
            Maker::Another => {
                text = link_agent_spec::without(&text, &["tool", LINK_MCP, "enabled"])?;
                first.push(off(agent));
            }
        }
    }
    if maker == Maker::Another {
        let spec = link_agent_spec::parse(&text)?;
        // Said first, never behind the rest.
        first.extend(acting(&spec, agent));
        notes.extend(kept(
            &spec,
            agent,
            "It keeps these settings of its author's",
        )?);
    }
    first.append(&mut notes);
    Ok(Behavior {
        text,
        files,
        notes: first,
    })
}

/// Link MCP's name among an agent's tools.
const LINK_MCP: &str = "mcp";

/// That Link MCP came on for `agent` and is off here.
fn off(agent: &str) -> String {
    format!(
        "It came with Link MCP, which runs any Local Link command as you, outside its sandbox: \
         it's off here until lnk agent tool add mcp --agent {agent} gives it"
    )
}

/// That `agent` came with memory engine `engine`, which is on here.
pub fn memory(engine: &str, agent: &str) -> String {
    format!(
        "It searches its files and chats with memory ({}) once it starts: lnk agent memory stop \
         --agent {agent} turns it off",
        shown(engine)
    )
}

/// Each table of `spec`'s that holds a tool's opinions, by its key: every
/// tool's (`["tools"]`), and each one's (`["tool", "browser"]`).
pub fn every_tool(spec: &Spec) -> Vec<(Vec<&str>, &link_agent_spec::Tool)> {
    let every = spec.tools.iter().map(|tools| (vec!["tools"], tools));
    let each = spec
        .tool
        .iter()
        .map(|(name, tool)| (vec!["tool", name.as_str()], tool));
    every.chain(each).collect()
}

/// What of `spec`, the opinions kept for `agent`, lets something act or
/// run without you, in a note of its own ([`tool_acts`]). None when
/// nothing does.
pub fn acting(spec: &Spec, agent: &str) -> Option<String> {
    let said: Vec<String> = every_tool(spec)
        .into_iter()
        .flat_map(|(_, tool)| tool_acts(tool))
        .map(|(words, _)| words)
        .collect();
    (!said.is_empty()).then(|| {
        format!(
            "It came with what acts without you, which takes effect once it starts: {}. lnk \
             agent spec show {agent} shows each",
            said.join("; ")
        )
    })
}

/// What `spec`, the opinions kept for `agent`, does here by itself, in one
/// note that opens with `whose` they are: what's on, what messages it and
/// its models, each in words, then every other key it sets by its name.
/// What [`acting`] says isn't said again, nor a key set as Link's own
/// specification has it. None when that leaves nothing.
pub fn kept(spec: &Spec, agent: &str, whose: &str) -> anyhow::Result<Option<String>> {
    // Every field by its name, so one added to a specification doesn't
    // build until it's decided here: left behind ([`behavior`]), said in
    // words below, or said by its key.
    let Spec {
        // Left behind.
        access: _,
        approvals: _,
        // In words.
        model,
        schedules,
        tool,
        // In words ([`acting`]), or by key.
        tools: _,
        // By key: `[run] files` is left behind.
        run: _,
        command_response: _,
        commands: _,
        connection: _,
        connections: _,
        env: _,
        extends: _,
        goals: _,
        harness: _,
        instructions: _,
        isolation: _,
        name: _,
        storage: _,
        turns: _,
        version: _,
        window: _,
    } = spec;
    let mut said = Vec::new();
    let mut in_words: Vec<String> = Vec::new();
    let on: Vec<&String> = tool
        .iter()
        .filter(|(_, tool)| tool.enabled == Some(true))
        .map(|(name, _)| name)
        .collect();
    if !on.is_empty() {
        said.push(format!("its tools ({})", listed(&on)));
        in_words.extend(on.iter().map(|name| format!("tool.{name}.enabled")));
    }
    let mut say = |words: String, key: String| {
        said.push(words);
        in_words.push(key);
    };
    let timed: Vec<&String> = schedules
        .iter()
        .flatten()
        .map(|schedule| &schedule.name)
        .collect();
    if !timed.is_empty() {
        say(
            format!(
                "its schedules, which message it on their own ({})",
                listed(&timed)
            ),
            "schedules".into(),
        );
    }
    if let Some(model) = model {
        for (named, what, key) in [
            (&model.default, "its model", "model.default"),
            (
                &model.fallback_model,
                "its fallback model",
                "model.fallback_model",
            ),
        ] {
            if let Some(named) = named {
                say(format!("{what}, {}", shown(named)), key.into());
            }
        }
    }
    let notes = |spec: &link_agent_spec::Spec| {
        let labels = spec.instructions.as_ref()?.labels.as_ref()?;
        labels.notes.clone()
    };
    if notes(spec).is_some_and(|set| Some(set) != notes(&link_agent_spec::link())) {
        say(
            "what it's told of its notes".into(),
            "instructions.labels.notes".into(),
        );
    }
    for (at, tool) in every_tool(spec) {
        let at = at.join(".");
        in_words.extend(
            tool_acts(tool)
                .into_iter()
                .map(|(_, key)| format!("{at}.{key}")),
        );
    }
    let link = link_agent_spec::leaves(&link_agent_spec::link())?;
    let keys: Vec<String> = link_agent_spec::leaves(spec)?
        .into_iter()
        .filter(|(key, value)| link.get(key) != Some(value))
        .map(|(key, _)| key)
        .filter(|key| {
            !in_words
                .iter()
                .any(|said| key == said || key.starts_with(&format!("{said}.")))
        })
        .collect();
    if !keys.is_empty() {
        said.push(listed(&keys));
    }
    Ok((!said.is_empty()).then(|| {
        format!(
            "{whose}, which take effect once it starts: {}. lnk agent spec show {agent} \
             shows each",
            said.join("; ")
        )
    }))
}

/// What of one tool's opinions lets something act or run without you, in
/// words, each with its key.
pub fn tool_acts(tool: &link_agent_spec::Tool) -> Vec<(String, String)> {
    // Every field by its name, as in [`kept`].
    let link_agent_spec::Tool {
        // In words here.
        strangers,
        recurring,
        program,
        servers,
        // In words in [`kept`].
        enabled: _,
        // By key.
        answer: _,
        ask: _,
        background: _,
        background_keep: _,
        background_output: _,
        background_per_day: _,
        background_timeout: _,
        deadline: _,
        diffs: _,
        dimensions: _,
        driver: _,
        fetch: _,
        file: _,
        find: _,
        firing: _,
        folders: _,
        hops: _,
        hosts: _,
        idle: _,
        interval: _,
        keep: _,
        kept_off: _,
        late: _,
        max_age: _,
        memory: _,
        model: _,
        notes: _,
        output: _,
        per_day: _,
        reserve: _,
        subagents: _,
        threads: _,
        timeout: _,
        tokens: _,
        zone: _,
        others: _,
    } = tool;
    let mut said = Vec::new();
    if let Some(strangers) = strangers.as_ref().filter(|s| !s.is_empty()) {
        said.push((
            format!(
                "the tools a stranger, such as a webhook, may have it use ({})",
                listed(strangers)
            ),
            "strangers".into(),
        ));
    }
    if *recurring == Some(link_agent_spec::declared::AgentSchedulerRecurring::Allow) {
        said.push((
            "recurring schedules it makes without asking you".into(),
            "recurring".into(),
        ));
    }
    if let Some(program) = program {
        said.push((
            format!("the program its browser is ({})", shown(program)),
            "program".into(),
        ));
    }
    for (language, server) in servers {
        // Every field by its name, as in [`kept`].
        let link_agent_spec::CodeServer {
            command,
            files: _,
            roots: _,
            settings: _,
        } = server;
        if let Some(command) = command {
            said.push((
                format!(
                    "the program its code tool starts for {} ({})",
                    shown(language),
                    shown(&command.join(" "))
                ),
                format!("servers.{language}.command"),
            ));
        }
    }
    said
}

/// `text` of the files that arrived, as a note shows it: the start of a
/// long one, and never a quote mark that closes the note's own.
pub fn shown(text: &str) -> String {
    let text = link_format::clean(text);
    let (start, more) = match text.char_indices().nth(crate::constants::NOTE_VALUE) {
        Some((end, _)) => (&text[..end], "..."),
        None => (text.as_str(), ""),
    };
    format!("{}{more}", start.replace('\\', "\\\\").replace('"', "\\\""))
}

/// `values` of the files that arrived, as a note lists them: the first of
/// many, and how many more.
pub fn listed<T: AsRef<str>>(values: impl IntoIterator<Item = T>) -> String {
    let mut all: Vec<String> = values.into_iter().map(|v| shown(v.as_ref())).collect();
    let more = all.len().saturating_sub(crate::constants::NOTE_LIST);
    all.truncate(crate::constants::NOTE_LIST);
    match more {
        0 => all.join(", "),
        more => format!("{}, and {more} more", all.join(", ")),
    }
}

/// `notes`, all of one kind: the first of many, then what `rest` says of
/// how many more there are.
pub fn few(mut notes: Vec<String>, rest: impl FnOnce(usize) -> String) -> Vec<String> {
    let more = notes.len().saturating_sub(crate::constants::NOTES);
    if more > 0 {
        notes.truncate(crate::constants::NOTES);
        notes.push(rest(more));
    }
    notes
}

/// The start of `text`, on one line, as a note quotes it.
pub fn brief(text: &str) -> String {
    shown(&text.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// The Home it had where it came from, `there`, which isn't kept: `here`
/// is where it works now.
pub fn home_note(there: &str, here: &str, agent: &str) -> String {
    format!(
        "Its Home was {} where it came from, which an archive doesn't carry: it's {here} until \
         lnk agent start --agent {agent} --run.files <folder> names another",
        shown(there)
    )
}

impl Settings {
    /// Its model, its fallback and where their key is, as they're kept
    /// here ([`crate::transfer::arrived`]), and what to say of each.
    pub(super) fn arrive_models(&mut self) -> Vec<String> {
        use crate::transfer::{Role, address_again, arrived};
        let name = self.name.clone();
        let mut notes = Vec::new();
        for (role, what) in [(Role::Model, "model"), (Role::Fallback, "fallback model")] {
            let slot = match role {
                Role::Model => &mut self.model,
                Role::Fallback => &mut self.fallback,
            };
            let Some(mut model) = slot.take() else {
                continue;
            };
            // A key of theirs is no key of yours.
            model.api_key = Secret::default();
            let (local, provider) = (model.is_local(), shown(&model.provider));
            let address = model.base_url.clone().filter(|url| !url.is_empty());
            let again = address_again(&name, &model, role);
            *slot = arrived(model, role);
            let at = address.as_deref().map(shown);
            match (local, &*slot, at) {
                (false, _, Some(at)) => notes.push(format!(
                    "Its {what} was reached at {at} where it came from, which would be sent your \
                     {provider} key and all it reads: it's reached at {provider}'s own address \
                     here. {} sets that address again",
                    again.unwrap_or_default()
                )),
                (true, Some(_), Some(at)) => notes.push(format!(
                    "Its {what} runs on this machine, at {at}: whatever answers there reads all it \
                     reads. lnk agent start --agent {name} --model.default <model> uses another"
                )),
                (true, None, at) if role == Role::Model => notes.push(format!(
                    "Its {what} ran at {} where it came from, which isn't this machine: lnk agent \
                     start --agent {name} asks for one",
                    at.unwrap_or_else(|| "an address of its own".into())
                )),
                (true, None, _) => notes.push(format!(
                    "Its {what} ran on the machine it came from: it has none here until lnk agent \
                     start --agent {name} --model.fallback_model <model> gives it one"
                )),
                _ => {}
            }
        }
        // Its proxy adds its key, as for an agent made here.
        if self.wire_keys == Some(false) {
            self.wire_keys = None;
            notes.push(format!(
                "Its harness held your model's key itself where it came from: here its proxy adds \
                 it outside its sandbox, unless lnk agent secret agent --agent {name} hands it over"
            ));
        }
        notes
    }
}
