//! An agent's conversations: its instructions, a chat in this
//! terminal, its history moved, and skills added.

use std::{
    io::{BufRead, Write},
    path::PathBuf,
};

use anyhow::anyhow;
use link_agent::cli::{self};
use link_agent::{
    adapter::{Adapter, Boxed},
    bridge, service,
    settings::Settings,
};
use link_format::{
    Done, Exit, Foreign, Name, Note, Out, Path, Report, Sentence, Value, WithinExt, cmd, prose,
    sentence,
};

use crate::memory;

/// What the harness printed, as the command's output: with `--json`, the
/// document it printed, replied as one; else its lines, cleaned: a model or
/// a stranger may have written them.
fn passed_on(out: &mut Out, printed: &[u8]) -> Result<(), Report> {
    match out.is_json() {
        true => out.reply(
            &serde_json::from_slice::<serde_json::Value>(printed)
                .within("reading what the harness printed")?,
        ),
        false => out.text(printed),
    }
    Ok(())
}

/// `lnk agent show --instructions`: the prompt its harness sends its model now,
/// as the harness prints it (`lnk-<harness> instructions`), from what its
/// last start configured and the files as they are.
pub(crate) fn instructions(out: &mut Out, settings: &Settings, json: bool) -> Result<Done, Report> {
    let name = settings.harness();
    let adapter = Adapter::find(name)?;
    if !adapter.contract()?.prompt {
        return Err(Report::error(sentence!(
            "{} can't print the prompt it sends its model.",
            Name::new("harness", name)
        ))
        .exit(Exit::Usage)
        .next(cmd!("lnk agent harness set link"), "Link Harness can"));
    }
    let boxed = Boxed::new(settings, name)?;
    let printed = adapter.instructions(&boxed, json)?;
    // Written by the agent and the skills it was given: to a terminal,
    // each line without what could send escapes or hide text.
    let printed = match json {
        true => printed,
        false => String::from_utf8_lossy(&printed)
            .split('\n')
            .map(|line| {
                line.split('\t')
                    .map(link_format::clean)
                    .collect::<Vec<_>>()
                    .join("\t")
            })
            .collect::<Vec<_>>()
            .join("\n")
            .into_bytes(),
    };
    passed_on(out, &printed)?;
    Ok(Done::shown())
}

/// `lnk agent chat show <chat>`: the chat, by its ID or title, or a
/// connection's conversation, as a person reads it, as its harness prints it from its events, wherever they're kept
/// (`lnk-<harness> conversation <thread>`).
pub(crate) fn conversation(
    out: &mut Out,
    settings: &Settings,
    named: &str,
    json: bool,
) -> Result<Done, Report> {
    let thread = &crate::chats::shown(settings, named)?;
    if json {
        return conversation_command(out, settings, &["conversation", thread, "--json"], false);
    }
    let (adapter, boxed) = conversations_harness(settings)?;
    let drivers = store_drivers(settings, &boxed)?;
    let printed = adapter.conversations(&boxed, &["conversation", thread], false, &drivers)?;
    out.text(&printed);
    Ok(Done::shown())
}

/// The typed history and fork contract, using the same confinement and
/// store drivers as the printed conversation.
pub(crate) fn conversation_command(
    out: &mut Out,
    settings: &Settings,
    args: &[&str],
    write: bool,
) -> Result<Done, Report> {
    let printed = harness_conversations(settings, args, write)?;
    passed_on(out, &printed)?;
    Ok(Done::shown())
}

/// What the agent's harness printed for `args` (`conversations list`,
/// `conversation <thread>`), refused where its contract can't list
/// history or, for one that writes (`write`), fork it.
pub(crate) fn harness_conversations(
    settings: &Settings,
    args: &[&str],
    write: bool,
) -> Result<Vec<u8>, Report> {
    let (adapter, boxed) = conversations_harness(settings)?;
    let harness = Name::new("harness", settings.harness());
    if !adapter.contract()?.conversation_history {
        return Err(Report::error(sentence!(
            "{} can't list typed conversation history.",
            harness
        ))
        .exit(Exit::Usage)
        .next(
            cmd!("lnk agent harness set link"),
            "Link Harness keeps every chat to list",
        ));
    }
    if write && !adapter.contract()?.conversation_fork {
        return Err(
            Report::error(sentence!("{} can't fork conversations.", harness)).exit(Exit::Usage),
        );
    }
    let drivers = store_drivers(settings, &boxed)?;
    Ok(adapter.conversations(&boxed, args, write, &drivers)?)
}

/// What an agent's chat can't reach, said as its harness's own connections.
fn own_connections(settings: &Settings) -> Report {
    Report::error(sentence!(
        "{} speaks its own connections, and has no endpoint to send to.",
        Name::new("harness", settings.harness())
    ))
    .why(prose!(
        "Talk to {} on a connection it speaks, or run it on Link Harness.",
        Name::new("agent", &settings.name)
    ))
    .exit(Exit::Usage)
    .next(cmd!("lnk agent connect telegram"), "talk to it there")
    .next(cmd!("lnk agent harness set link"), "run it on Link Harness")
}

/// `lnk agent chat send`: a conversation with the agent in this terminal,
/// or, with `--message` or no terminal, one message for a script
/// (`link_agent::chat`).
pub(crate) async fn chat(
    out: &mut Out,
    settings: &Settings,
    args: &cli::Chat,
) -> Result<Done, Report> {
    use link_agent::chat::Chat;
    let plan = reachable(settings)?;
    // Named once it can be answered, so a chat refused leaves no new one.
    let thread = match args.resolved_chat() {
        Some(thread) => thread.to_string(),
        None => crate::chats::chat_of(settings, args.chat.as_deref(), args.title.as_deref())?,
    };
    talk(
        out,
        Chat::new(settings, &plan, thread),
        &settings.name,
        args,
    )
    .await
}

/// How agent `settings`'s harness is reached here, as its bridge reaches
/// it ([`bridge::Plan`]), or why a message can't reach it now: it never
/// started here, its harness has no endpoint, or it's paused or stopped.
pub(crate) fn reachable(settings: &Settings) -> Result<bridge::Plan, Report> {
    let agent = Name::new("agent", &settings.name);
    // A harness with no endpoint is refused whether or not it runs: one
    // running has a plan, its endpoint empty.
    let Ok(plan) = bridge::Plan::load(&settings.name) else {
        if Adapter::find(settings.harness())?
            .endpoint(settings.port)
            .is_none()
        {
            return Err(own_connections(settings));
        }
        return Err(
            Report::error(sentence!("{} hasn't started here yet.", agent))
                .exit(Exit::Usage)
                .next(cmd!("lnk agent start"), "start it"),
        );
    };
    if plan.endpoint.is_empty() {
        return Err(own_connections(settings));
    }
    if bridge::paused(&settings.name) {
        return Err(Report::error(sentence!(
            "{} is paused, and takes no message until it's resumed.",
            agent
        ))
        .exit(Exit::Usage)
        .next(cmd!("lnk agent resume"), "resume it"));
    }
    if !service::running_anywhere(&settings.name) {
        return Err(Report::error(sentence!("{} is stopped.", agent))
            .exit(Exit::Usage)
            .next(cmd!("lnk agent start"), "start it"));
    }
    Ok(plan)
}

/// `lnk agent chat send` of agent `name`, `id`, hosted by the cloud
/// account `account`, as a typed call through that account's adapter
/// (`agent-call`); or when it may be sent again, refused for now
/// ([`talk_or_later`]).
pub(crate) async fn hosted_chat(
    out: &mut Out,
    account: &str,
    id: String,
    name: &str,
    args: &cli::Chat,
) -> Result<Result<Done, link_agent_place::Later>, Report> {
    use link_agent::chat::Chat;
    let account = link_agent_place::account(account).ok_or_else(|| {
        link_format::refused(anyhow!(
            "{name} runs on your cloud account {account}, which isn't connected here: lnk cloud list"
        ))
    })?;
    let thread = match args.resolved_chat() {
        Some(thread) => thread.to_string(),
        None => {
            link_agent::hosted::chat_of(&account, &id, args.chat.as_deref(), args.title.as_deref())
                .await?
        }
    };
    let agent = link_agent_place::HostedAgent {
        id,
        name: name.to_string(),
        ..link_agent_place::HostedAgent::default()
    };
    talk_or_later(out, Chat::hosted(account, agent, thread), name, args).await
}

/// The pieces of an answer, written to a command's output as they come:
/// as the words of a person's terminal, or, for `--stream-json`, one
/// text record a line.
struct Pieces<'a> {
    out: &'a mut Out,
    stream: bool,
    /// Whether what's typed is read, so a question is answered here.
    live: bool,
}

impl link_agent::chat::Screen for Pieces<'_> {
    fn ask(&mut self, asked: &link_agent::chat::Asked) -> std::io::Result<()> {
        match self.live {
            true => writeln!(self, "\n{}\n", asked.text),
            // Never in the answer a script reads.
            false => {
                link_agent::chat::ask_aside(asked);
                Ok(())
            }
        }
    }

    fn tell(&mut self, notice: &str) -> std::io::Result<()> {
        match self.live {
            true => writeln!(self, "\n{notice}\n"),
            false => {
                link_agent::chat::notice_aside(notice);
                Ok(())
            }
        }
    }

    fn answer(&self) -> link_format::streamed::Answer {
        match self.stream {
            true => link_format::streamed::Answer::plain(),
            false => self.out.streamed(),
        }
    }

    fn show(&mut self, shown: &link_format::streamed::Shown) -> std::io::Result<()> {
        match self.stream {
            true if shown.as_str().is_empty() => {}
            true => self
                .out
                .reply_line(&serde_json::json!({"kind": "text", "text": shown.as_str()})),
            false => self.out.live().show(shown),
        }
        Ok(())
    }
}

impl Write for Pieces<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let text = String::from_utf8_lossy(bytes);
        match self.stream {
            true => self
                .out
                .reply_line(&serde_json::json!({"kind": "text", "text": text})),
            false => self.out.live().piece(&text),
        }
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The message `args` sends: given, or read from stdin; for a live chat,
/// only its first message, when given. Read once, so a message sent again
/// is the same.
pub(crate) fn message_of(args: &cli::Chat) -> Result<Option<String>, Report> {
    use std::io::IsTerminal;
    let stdin = std::io::stdin();
    let message = match args.message() {
        Some(message) => Some(message),
        None if !args.live && !stdin.is_terminal() => {
            let mut message = String::new();
            std::io::Read::read_to_string(&mut stdin.lock(), &mut message)
                .within("reading the message on stdin")?;
            // A line's end is the file's, not the message's.
            Some(message.trim_end_matches(['\n', '\r']).to_string())
        }
        None if args.live => None,
        None => {
            return Err(Report::error(sentence!("Give a message to send."))
                .exit(Exit::Usage)
                .next(
                    cmd!("lnk agent chat send --message TEXT"),
                    "send one message",
                )
                .next(cmd!("lnk agent chat"), "start a live chat"));
        }
    };
    if message.as_ref().is_some_and(|m| m.trim().is_empty()) {
        return Err(Report::error(sentence!("There's no message to send."))
            .exit(Exit::Usage)
            .next(cmd!("lnk agent chat send --message TEXT"), "give one"));
    }
    Ok(message)
}

/// `lnk agent chat send` in `chat`, with agent `name`: one message, from
pub(crate) async fn talk(
    out: &mut Out,
    chat: link_agent::chat::Chat,
    name: &str,
    args: &cli::Chat,
) -> Result<Done, Report> {
    match talk_or_later(out, chat, name, args).await? {
        Ok(done) => Ok(done),
        Err(later) => Err(Report::error(Sentence::adopt(&later.why))),
    }
}

/// [`talk`], or, when the cloud hosting the agent refused the message
/// for now (it's moving), when it may be sent again: nothing was taken.
pub(crate) async fn talk_or_later(
    out: &mut Out,
    mut chat: link_agent::chat::Chat,
    name: &str,
    args: &cli::Chat,
) -> Result<Result<Done, link_agent_place::Later>, Report> {
    use link_agent::chat;
    let message = message_of(args)?;
    // Ctrl-C, from now on, stops waiting for an answer rather than this:
    // caught here, before the chat starts anything, not once a task
    // first runs, so one pressed early never ends this unanswered.
    #[cfg(unix)]
    let mut caught = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())
        .within("catching Ctrl-C")?;
    let (interrupted, mut interrupts) = tokio::sync::mpsc::channel(4);
    // Ctrl-C at an editor's prompt comes as a key, not a signal.
    #[cfg(unix)]
    let (pressed_at_prompt, pressed_unread) = (interrupted.clone(), interrupted.clone());
    tokio::spawn(async move {
        loop {
            #[cfg(unix)]
            let pressed = caught.recv().await.is_some();
            #[cfg(not(unix))]
            let pressed = tokio::signal::ctrl_c().await.is_ok();
            if !pressed || interrupted.send(()).await.is_err() {
                return;
            }
        }
    });
    // Sent to a box, it hears no Ctrl-C of the tool's: only that nobody
    // reads it any more.
    #[cfg(unix)]
    if link_sandbox_contract::run_by_an_agents_tool() {
        let interrupted = pressed_unread;
        std::thread::spawn(move || {
            if link_secretive::process::unread(true) {
                match interrupted.blocking_send(()) {
                    Ok(()) | Err(_) => {} // Unheard: the chat ended first.
                }
            }
        });
    }
    if args.live {
        opening(out, name, chat.thread(), chat.stops());
        // Each line typed, read apart from the answers coming: on a
        // terminal by a line editor, else as it's given.
        let (typed, mut lines) = tokio::sync::mpsc::channel(1);
        let terminal = out.can_ask();
        #[cfg(unix)]
        let edited = match terminal {
            true => crate::prompting::Edited::start(name, typed.clone(), pressed_at_prompt),
            false => None,
        };
        #[cfg(not(unix))]
        let edited: Option<chat::Plain> = None;
        let mut prompt: Box<dyn chat::Prompting> = match edited {
            Some(edited) => {
                drop(typed);
                Box::new(edited)
            }
            None => {
                std::thread::spawn(move || {
                    for line in std::io::stdin().lock().lines() {
                        let Ok(line) = line else { return };
                        if typed.blocking_send(line).is_err() {
                            return;
                        }
                    }
                });
                Box::new(chat::Plain)
            }
        };
        let mut pieces = Pieces {
            out,
            stream: false,
            live: !link_sandbox_contract::run_by_an_agents_tool(),
        };
        chat::converse(
            &mut chat,
            message,
            &mut lines,
            &mut interrupts,
            prompt.as_mut(),
            &mut pieces,
        )
        .await
        .map_err(|err| match is_unproved(&err) {
            true => not_its_harness(&err, name),
            false => err.into(),
        })?;
        return Ok(Ok(Done::shown()));
    }
    let Some(message) = message else {
        return Err(Report::error(sentence!("Give a message to send.")).exit(Exit::Usage));
    };
    let mut pieces = Pieces {
        out,
        stream: args.stream_json,
        live: false,
    };
    let shown: Option<&mut dyn link_agent::chat::Screen> = match args.json {
        true => None,
        false => Some(&mut pieces),
    };
    let chatted = match chat::once(&chat, &message, shown, &mut interrupts).await {
        Ok(chatted) => chatted,
        Err(err) => {
            return match err.downcast::<link_agent_place::Later>() {
                Ok(later) => Ok(Err(later)),
                Err(err) => Err(answered(err, name, chat.thread(), args.sent)),
            };
        }
    };
    let (chatted, handed) = match chatted {
        Ok(chatted) => chatted,
        Err(told) => {
            return Err(
                Report::error(Sentence::adopt(&chat::printable(&told))).exit(Exit::Interrupted)
            );
        }
    };
    if chatted.answer.trim().is_empty() {
        return Err(Report::error(sentence!("The agent didn't answer."))
            .next(cmd!("lnk agent log show"), "see why"));
    }
    // How it ended, the stream's last event: --json's one answer, and
    // --stream-json's last line.
    if args.json || args.stream_json {
        let mut answered = serde_json::to_value(&chatted).within("the answer as JSON")?;
        answered["kind"] = "answered".into();
        match args.json {
            true => {
                link_actions::answer::reply::<link_agent_spec::declared::ChatEvent>(out, &answered)?
            }
            false => {
                link_actions::answer::line::<link_agent_spec::declared::ChatEvent>(out, &answered)?
            }
        }
    }
    chat.shown(handed).await?;
    Ok(Ok(Done::shown()))
}

/// What a live chat opens with: whom it talks to and its keys, then the
/// way back to this conversation as a command of its own, kept whole
/// as every next command is. The conversation's ID is never in the first
/// line, where it read as the agent's name.
fn opening(out: &mut Out, name: &str, thread: &str, stops: bool) {
    let name = Name::new("agent", name);
    out.block(Note(match stops {
        true => sentence!(
            "Talking to {}. Ctrl-C stops an answer; Ctrl-D leaves.",
            name
        ),
        false => sentence!(
            "Talking to {}. Ctrl-C stops waiting for an answer, which goes on there; Ctrl-D leaves.",
            name
        ),
    }));
    let mut back = link_format::Next::default();
    back.push(
        cmd!("lnk agent chat --chat {}", thread),
        "come back to this chat",
    );
    out.block(back);
}

/// `lnk agent chat export --format <way>`: each of its conversations
/// kept another way, moved to `way` by its harness
/// (`lnk-<harness> conversations move <way>`).
/// The agent is stopped, so no turn writes meanwhile.
pub(crate) fn conversations_move(
    out: &mut Out,
    settings: &Settings,
    way: &str,
) -> Result<Done, Report> {
    if service::running_anywhere(&settings.name) {
        return Err(Report::error(sentence!(
            "{} is running, and a turn would write while its conversations move.",
            Name::new("agent", &settings.name)
        ))
        .exit(Exit::Usage)
        .next(cmd!("lnk agent stop"), "stop it first"));
    }
    let (adapter, boxed) = conversations_harness(settings)?;
    // Listing chats is less than keeping them a way Link can move.
    if !adapter.contract()?.conversations {
        return Err(link_format::refused(cant_move(settings.harness())).into());
    }
    let drivers = store_drivers(settings, &boxed)?;
    let (printed, failed) = adapter.conversations_moved(&boxed, way, &drivers)?;
    // What moved, whatever was left.
    out.text(&printed);
    if let Some((plan, _)) = &drivers.storage {
        emptied(settings, plan)?;
    }
    match failed {
        Some(failed) => Err(failed.into()),
        None => Ok(Done::shown()),
    }
}

/// Lets go of each place `plan`'s chats were kept at that a move left
/// empty, so it's asked for none again.
fn emptied(settings: &Settings, plan: &bridge::StoragePlan) -> anyhow::Result<()> {
    for place in &plan.chats {
        match crate::giving_up::held(plan, settings, place) {
            Ok(held) if held.none => {
                link_agent::settings::records::forget_chats_at(&settings.name, place)?;
            }
            Ok(_) => {}
            Err(err) => link_format::aside_failed(
                &format!("ask {place} whether it holds chats still"),
                &format!("{err:#}"),
            ),
        }
    }
    Ok(())
}

/// Why `harness` can't move how its conversations are kept.
fn cant_move(harness: &str) -> anyhow::Error {
    link_format::refused(anyhow!(
        "{harness} can't print or move its conversations; Link Harness can (lnk agent harness set link)"
    ))
}

/// The agent's harness, when it reads its conversations: one that moves
/// them, or lists their typed history.
pub(crate) fn conversations_harness(settings: &Settings) -> anyhow::Result<(Adapter, Boxed)> {
    let name = settings.harness();
    let adapter = Adapter::find(name)?;
    let contract = adapter.contract()?;
    if !contract.conversations && !contract.conversation_history {
        return Err(link_format::refused(cant_move(name)));
    }
    let mut boxed = Boxed::new(settings, name)?;
    keeping_folders(&mut boxed, &adapter, settings)?;
    Ok((adapter, boxed))
}

/// Gives `boxed` the folders its sandbox file has it keep to, as a start
/// does, where its harness keeps to the agent's folder's layout: only such
/// a harness is given a storage bridge ([`bridge::StoragePlan::of`]).
pub(crate) fn keeping_folders(
    boxed: &mut Boxed,
    adapter: &Adapter,
    settings: &Settings,
) -> anyhow::Result<()> {
    if adapter.contract()?.folders {
        boxed.folders = Some(link_agent::sandbox_file::of(&settings.name).folders());
    }
    Ok(())
}

/// What reaches the agent's conversations, wherever they're kept: the
/// programs of the store drivers that keep them or its spec names
/// ([`memory::store_drivers`]), which its harness runs, and the storage
/// bridge for those off this machine, with where they're kept now. A driver not installed is an error.
pub(crate) fn store_drivers(settings: &Settings, boxed: &Boxed) -> anyhow::Result<bridge::Reach> {
    // Handed whatever it says: the settings the harness was last started
    // with may name a place its chats aren't kept at now.
    let storage = bridge::StoragePlan::of(settings, boxed)?.map(|plan| (plan, settings.identity()));
    let programs = memory::store_drivers(settings)?
        .iter()
        .map(|name| store_program(name))
        .collect::<anyhow::Result<_>>()?;
    Ok(bridge::Reach { programs, storage })
}

/// The program of store driver `name`, an error where it isn't installed.
pub(crate) fn store_program(name: &str) -> anyhow::Result<PathBuf> {
    let module = link_store_contract::store::module_for(name);
    let program = link_core::find_module(module).ok_or_else(|| {
        link_format::refused(anyhow!(
            "the store driver {name} (lnk-{module}) isn't installed: lnk module add {module}"
        ))
    })?;
    Ok(program.canonicalize().unwrap_or(program))
}

/// `lnk agent skill add <source>`: the skill copied into the agent's
/// `skills/`, and whether its harness lists it and it can read it.
pub(crate) fn skill_add(
    out: &mut Out,
    settings: &Settings,
    source: &str,
    replace: bool,
) -> Result<Done, Report> {
    use link_agent::skills;
    let name = settings.harness();
    let lists = match Adapter::find(name) {
        Ok(adapter) => adapter.contract()?.instructions,
        Err(_) => false,
    };
    let from = skills::Source::parse(source)?;
    let added = bridge::own_files::by_owner(
        settings,
        || skills::add(&settings.folder().agent, &from, replace),
        |added| (added.skill.name.clone(), added.given.clone()),
    )?;
    if !added.left_out.is_empty() {
        out.block(Report::warning(sentence!(
            "Left out, as neither a file nor a folder: {}.",
            Value::List(
                added
                    .left_out
                    .iter()
                    .map(|f| Foreign::new(f).into())
                    .collect()
            )
        )));
    }
    let done = match added.replaced {
        true => sentence!(
            "Replaced skill {} in {}: {}.",
            Foreign::new(&added.skill.name),
            Path::new(&added.at),
            Foreign::new(&added.skill.description)
        ),
        false => sentence!(
            "Added skill {} in {}: {}.",
            Foreign::new(&added.skill.name),
            Path::new(&added.at),
            Foreign::new(&added.skill.description)
        ),
    };
    let done = Done::success(done);
    Ok(if !lists {
        out.block(Note(sentence!(
            "{} doesn't read skills/; Link Harness lists them in its prompt.",
            Name::new("harness", name)
        )));
        done.next(cmd!("lnk agent harness set link"), "switch to Link Harness")
    } else if settings.memory.is_none() {
        out.block(Note(sentence!(
            "Your agent reads a skill through its memory, which is off."
        )));
        done.next(cmd!("lnk agent memory start"), "turn memory on")
    } else {
        out.block(Note(sentence!("Your agent sees it from its next message.")));
        done
    })
}

/// Agent `name` isn't running, as `err` found when nothing answered it.
pub(crate) fn not_running(err: &anyhow::Error, name: &str) -> Report {
    let agent = Settings::load_without_keys(name)
        .ok()
        .and_then(|settings| settings.agent_id().map(str::to_string))
        .map_or_else(|| name.to_string(), |id| format!("agent:{id}"));
    Report::error(sentence!(
        "{} isn't running, so nothing answered.",
        Name::new("agent", name)
    ))
    .why(Sentence::adopt(&format!("{err:#}.")))
    .next(
        cmd!("lnk agent start --agent {}", Value::from(agent)),
        "start it",
    )
}

fn is_unproved(err: &anyhow::Error) -> bool {
    err.chain()
        .any(|cause| cause.is::<link_connection_contract::Unproved>())
}

/// What answered on agent `name`'s port wasn't its harness, as `err` says.
fn not_its_harness(err: &anyhow::Error, name: &str) -> Report {
    let agent = Name::new("agent", name);
    Report::error(sentence!(
        "Another program answered in place of {}, or its harness kept an old key.",
        &agent
    ))
    .why(Sentence::adopt(&format!("{err:#}.")))
    .next(
        cmd!("lnk agent start --agent {}", &agent),
        "start it again, with a new key",
    )
}

/// `err`, met in conversation `thread`, as the owner reads it: what the
/// agent's harness answered in place of an answer (its model refused, or
/// failed partway) is the agent's outcome, never a fault of Link's to report; offered again where the
/// owner `sent` it, and not where another command asked for it.
fn answered(err: anyhow::Error, name: &str, thread: &str, sent: bool) -> Report {
    let unreached = err
        .chain()
        .any(|cause| cause.is::<link_connection_contract::Unreached>());
    if unreached {
        return not_running(&err, name);
    }
    if is_unproved(&err) {
        return not_its_harness(&err, name);
    }
    let ask = |report: Report| {
        report.next(
            cmd!("lnk agent chat --agent {} --chat {}", name, thread),
            "ask again",
        )
    };
    let log = |report: Report| report.next(cmd!("lnk agent log show"), "see what the agent met");
    match err.downcast_ref::<link_connection_contract::acp::Answered>() {
        // Link's own write a full disk refused, never the agent's words:
        // said as Link's, with what to free, and what the agent said
        // before it stays shown above.
        Some(answered) if link_format::disk_full(&err) => {
            let report = Report::error(Sentence::adopt(
                "Link couldn't save its record of this chat, because this machine's disk is full.",
            ))
            .why(Sentence::adopt(&format!(
                "{}. Free space on that disk, such as large files you no longer need, then send \
                 again: what the agent said before is above.",
                answered.why.trim_end_matches('.')
            )))
            .exit(Exit::Usage);
            if sent { ask(report) } else { log(report) }
        }
        // It may have done what was asked, so what it did is read first.
        Some(answered) if answered.cut && sent => {
            log(Report::error(Sentence::adopt(&answered.to_string())).next(
                cmd!("lnk agent chat show {} --agent {}", thread, name),
                "see what it did before asking again",
            ))
        }
        Some(answered) => {
            let report = Report::error(Sentence::adopt(&answered.to_string()));
            log(if sent { ask(report) } else { report })
        }
        None => err.into(),
    }
}

#[cfg(test)]
mod tests;
