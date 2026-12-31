//! The calling agent's public context and messaging; no credentials in answers.
use crate::question_mcp::Output;
use anyhow::ensure;
use link_agent::{identity, settings::Settings};
use link_agent_contract::namespace as forms;
use link_format::WithinExt;
use serde_json::{Value, json};
use std::io::BufRead;

pub(crate) fn shown(agent: &Settings, instructions: bool) -> anyhow::Result<forms::Shown> {
    shown_with(agent, instructions, false)
}

/// [`shown`], with `permissions` what the agent may do beyond its
/// harness's home, here, as `lnk agent show --permissions` lists it.
fn shown_with(
    agent: &Settings,
    instructions: bool,
    permissions: bool,
) -> anyhow::Result<forms::Shown> {
    let spec = agent.spec()?;
    let model = agent.model.as_ref();
    let opinions = spec.model_for(model.map_or("", |model| model.provider.as_str()));
    Ok(forms::Shown {
        name: agent.name.clone(),
        harness: agent.harness().into(),
        model: model.and_then(|model| Settings::model_name(model, &spec)),
        window: spec.spec.window.as_ref().and_then(|w| w.max),
        answer: opinions.answer,
        instructions: if instructions {
            Some(identity::of(&spec.spec, &agent.folder().agent)?)
        } else {
            None
        },
        permissions: permissions.then(|| permitted(agent)).transpose()?,
    })
}

/// What `agent` may do beyond its harness's home, here: its own grants
/// and its harness's, read, never changed.
fn permitted(agent: &Settings) -> anyhow::Result<forms::Permissions> {
    let sandbox = link_agent::sandbox_file::load(&agent.name)?;
    let grants = link_agent::grants::Grants::load(agent.harness())?;
    Ok(forms::Permissions {
        sandbox: agent.sandbox,
        grants: crate::permissions::layers(&sandbox, &grants)
            .into_iter()
            .map(|granted| forms::Grant {
                grant: granted.flag,
                yours: granted.yours,
                harness: granted.harness,
                beyond_defaults: granted.beyond,
            })
            .collect(),
    })
}
pub(crate) fn context(agent: &Settings, action: &str, args: Value) -> anyhow::Result<Value> {
    let args = args.as_object().within("arguments must be an object")?;
    if action == "show" {
        ensure!(
            args.keys()
                .all(|k| k == "instructions" || k == "permissions"),
            "unknown show argument"
        );
        let flag = |name: &str| -> anyhow::Result<bool> {
            Ok(args
                .get(name)
                .map(|v| v.as_bool().within(format!("{name} must be boolean")))
                .transpose()?
                .unwrap_or(false))
        };
        let shown = shown_with(agent, flag("instructions")?, flag("permissions")?)?;
        return Ok(serde_json::to_value(shown)?);
    }
    ensure!(args.is_empty(), "this read takes no arguments");
    Ok(match action {
        "notepad_show" => serde_json::to_value(forms::Remembered {
            notes: identity::remembered(&agent.folder().agent)?
                .into_iter()
                .filter(|note| !note.deleted)
                .map(|note| forms::Note {
                    source: note.source.unwrap_or_else(|| "link".into()),
                    text: note.text,
                })
                .collect(),
        })?,
        "tool_list" => {
            let spec = agent.spec()?;
            let sandbox = link_agent::sandbox_file::of(&agent.name);
            let tools = agent.tools_of(agent.harness());
            let mut namespaces = Vec::new();
            for name in crate::namespaces::NAMES
                .iter()
                .chain(crate::namespaces::DIRECT)
            {
                let actions: Vec<String> =
                    crate::namespaces::calls(agent, &spec, &sandbox, &tools, name)?
                        .into_iter()
                        .filter(|call| call.on)
                        .map(|call| call.name)
                        .collect();
                if !actions.is_empty() {
                    namespaces.push(forms::Namespace {
                        name: name.to_string(),
                        actions,
                    });
                }
            }
            if agent.memory_tool().is_some() {
                let actions = link_agent_contract::read_actions()
                    .into_iter()
                    .filter_map(|(path, action)| {
                        path.strip_prefix("memory ")
                            .filter(|_| {
                                action.on(link_agent_contract::action_registry::Surface::Tool)
                            })
                            .map(str::to_owned)
                    })
                    .collect();
                namespaces.push(forms::Namespace {
                    name: "memory".into(),
                    actions,
                });
            }
            // Link MCP by its one call, which asks nothing.
            if let Some((name, _)) = crate::mcp_tool::handed(agent, &spec) {
                namespaces.push(forms::Namespace {
                    name,
                    actions: vec![link_agent::constants::MCP_CALL.into()],
                });
            }
            for name in tools {
                if !namespaces.iter().any(|namespace| namespace.name == name) {
                    namespaces.push(forms::Namespace {
                        name,
                        actions: Vec::new(),
                    });
                }
            }
            serde_json::to_value(forms::Tools { namespaces })?
        }
        _ => anyhow::bail!("unknown context action"),
    })
}
fn message(args: Value, meta: &Value) -> anyhow::Result<forms::Send> {
    message_of(args, meta).map_err(|err| match err.downcast::<Refused>() {
        Ok(refused) => refused.into(),
        Err(err) => Refused(format!("{err:#}")).into(),
    })
}

/// [`message`], its errors as they're found.
fn message_of(args: Value, meta: &Value) -> anyhow::Result<forms::Send> {
    let mut args = args
        .as_object()
        .within("arguments must be an object")?
        .clone();
    ensure!(
        !args.contains_key("thread"),
        "thread belongs in call metadata"
    );
    let thread = meta["link.local/thread"]
        .as_str()
        .within("a conversation is required")?;
    ensure!(
        !thread.is_empty() && thread.len() <= 512 && !thread.chars().any(char::is_control),
        "invalid conversation"
    );
    args.insert("thread".into(), json!(thread));
    let request: forms::Send = serde_json::from_value(Value::Object(args))?;
    ensure!(!request.to.trim().is_empty(), "a recipient is required");
    ensure!(
        !request.message.trim().is_empty() && request.message.len() <= 16 << 10,
        "message must be between 1 and 16384 bytes"
    );
    Ok(request)
}

/// A refusal whose reason the model is told: about its own input, never a
/// secret.
#[derive(Debug)]
struct Refused(String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refused {}

/// A teammate send's failure as the model is told it: the scheduler's own
/// reason when it refused with one, any other failure as it was.
fn peer_refusal(err: anyhow::Error) -> anyhow::Error {
    match err.downcast::<crate::action_routes::Refused>() {
        Ok(refused) if !refused.reason.is_empty() => Refused(refused.reason).into(),
        Ok(refused) => refused.into(),
        Err(err) => err,
    }
}

/// The file `path` of the agent's files folder, to send to `connection`.
fn source(
    agent: &Settings,
    path: &str,
    connection: Option<&str>,
) -> anyhow::Result<crate::sending_files::Source> {
    let files = agent
        .safe_files()
        .ok_or_else(|| Refused("Not sent: you have no files folder.".into()))?;
    let set = match connection {
        Some(connection) => agent.spec()?.connection(connection).file_max,
        None => None,
    };
    let most = set.map_or(link_connection_contract::FILE_MAX, |size| size.get());
    crate::sending_files::open(&files, path, most)
        .map_err(|err| Refused(format!("Not sent: {path}: {err:#}")).into())
}

/// Where the owner can be messaged now: their terminal and each connection
/// the agent's bridge carries.
fn reachable(agent: &Settings) -> Vec<String> {
    owner_places(&carried(agent))
}

/// The connections the agent's bridge carries now.
fn carried(agent: &Settings) -> Vec<String> {
    crate::bridge::Plan::load(&agent.name)
        .map(|plan| plan.connections)
        .unwrap_or_default()
}

/// The owner's terminal first, then each of `carried` but Link's own.
fn owner_places(carried: &[String]) -> Vec<String> {
    std::iter::once(link_agent::chat::TERMINAL.to_string())
        .chain(
            carried
                .iter()
                .filter(|connection| *connection != link_agent::chat::CONNECTION)
                .cloned(),
        )
        .collect()
}

/// What the `send` tool says of `connection`: where the owner can be
/// messaged as it's listed. A connection connected later is taken too, as
/// each send checks [`reachable`] again.
fn places(carried: &[String]) -> String {
    format!(
        "For to=owner: where to message them, one of {}. cli is their terminal on this computer (lnk agent chat), where it waits until they open it. Omit to answer here when this is a chat with them, else on cli.",
        owner_places(carried).join(", ")
    )
}

async fn send(agent: &Settings, args: Value, meta: Value) -> anyhow::Result<Value> {
    let mut request = message(args.clone(), &meta)?;
    if request.to == "owner" {
        // A teammate's, team's or subagent's conversation cannot receive
        // an owner's message. The advertised default there is their terminal.
        if request.connection.is_none()
            && link_connection_contract::connection_of(&request.thread).is_none()
        {
            request.connection = Some(link_agent::chat::TERMINAL.into());
        }
        // Load keys only for this mutation, never for context reads.
        let current = Settings::load(&agent.name)?;
        ensure!(current.key() == agent.key(), "agent identity changed");
        let id = link_id::candidate()?;
        // Where a file goes: a connection that carries it, or none for the
        // owner's terminal and Link's own chat, which are told its path.
        let to = request
            .connection
            .clone()
            .or_else(|| link_connection_contract::connection_of(&request.thread).map(String::from))
            .filter(|connection| {
                connection != link_agent::chat::CONNECTION
                    && connection != link_agent::chat::TERMINAL
                    && carried(&current).contains(connection)
            });
        // Opened before anything is sent, so a refusal sends nothing.
        let file = match &request.file {
            None => None,
            Some(path) => Some(source(&current, path, to.as_deref())?),
        };
        let (file, message) = match (file, &to) {
            (Some(file), None) => {
                let path = file.path.display();
                (None, format!("{}\n\nFile: {path}", request.message))
            }
            (file, _) => (file, request.message.clone()),
        };
        let held = match &request.connection {
            Some(connection) => {
                let places = reachable(&current);
                if !places.contains(connection) {
                    return Err(Refused(format!(
                        "{connection} is not connected: the owner connects it with lnk agent connect {connection}. Send to one of: {}",
                        places.join(", ")
                    ))
                    .into());
                }
                crate::bridge::send_connection(&current, connection, &message)?;
                connection == link_agent::chat::TERMINAL
            }
            None => {
                crate::bridge::send_owner(&current, &request.thread, &message)?;
                link_agent::chat::is_chat(&request.thread)
            }
        };
        if let (Some(file), Some(to)) = (file, &to) {
            let staged = file.staged(&crate::bridge::state(&current.name, to))?;
            match &request.connection {
                Some(_) => crate::bridge::send_file_connection(&current, to, &staged.path),
                None => crate::bridge::send_file_owner(&current, &request.thread, &staged.path),
            }
            .map_err(|err| Refused(format!("The message went, but not the file: {err:#}")))?;
        }
        if let Some(from) = meta["link.local/from"]
            .as_str()
            .filter(|from| from.starts_with("schedule:"))
        {
            let connection = request.connection.as_deref().unwrap_or_else(|| {
                link_connection_contract::connection_of(&request.thread).unwrap_or_default()
            });
            crate::bridge::sent_in_schedule(&current, &request.thread, from, connection)?;
        }
        return Ok(serde_json::to_value(forms::Sent {
            sent: vec![forms::Recipient {
                to: "owner".into(),
                id,
                held,
                reply: None,
            }],
        })?);
    }
    if request.file.is_some() {
        return Err(Refused(format!(
            "Not sent: a file goes only to your owner. Put it in your team's folder for {}.",
            request.to
        ))
        .into());
    }
    if request.connection.is_some() {
        return Err(Refused(format!(
            "Not sent: connection selects where to message your owner, never a teammate. Send to {} again without it.",
            request.to
        ))
        .into());
    }
    // A teammate is reached through its scheduler, whose caps stop two
    // that keep answering each other: with none, say so and how to add it.
    let peer = crate::namespaces::file(agent, "agent-peer");
    if !peer.is_file()
        || !crate::tools::switched_on(
            agent,
            &agent.spec()?,
            &link_agent::sandbox_file::of(&agent.name),
            "scheduler",
        )
    {
        return Err(Refused(format!(
            "Not sent: you message teammates through your scheduler, which is off. Your owner turns it on with lnk agent tool add scheduler --agent {}, and it's on for an agent put on a team.",
            agent.name
        ))
        .into());
    }
    // The scheduler's refusal (past the cap, not a teammate) is about this
    // send: the model is told its words, so it can say why it stopped.
    let result = crate::action_routes::invoke(&peer, "send", args, meta)
        .await
        .map_err(peer_refusal)?;
    let mut sent: forms::Sent = serde_json::from_value(
        result
            .get("structuredContent")
            .cloned()
            .within("missing send receipt")?,
    )?;
    crate::absent::tell(agent, &mut sent);
    Ok(serde_json::to_value(sent)?)
}

/// `show`, as the agent's tools offer it (`agent__show`): what this agent
/// runs, and with `permissions` what it may do beyond its harness's home.
fn offered_show() -> Value {
    json!({"name":"show","description":"What this agent runs: its name, harness and model; with instructions, the prompt its model gets; with permissions, what it may do beyond its harness's home here (its folders, hosts and programs), read-only and its own alone","inputSchema":{"type":"object","properties":{"instructions":{"type":"boolean"},"permissions":{"type":"boolean"}},"additionalProperties":false}})
}

/// The tools the agent context service offers an agent whose bridge
/// carries the connections `carried`, sandboxed or not:
/// a sandboxed harness binds its work through its proxy's work route, so
/// its questions are bound as any other's.
pub(crate) fn offered_tools(carried: &[String]) -> Value {
    let mut tools = json!({"tools":[{"name":"notepad_show","description":"The notes this agent keeps","inputSchema":{"type":"object","properties":{},"additionalProperties":false}},{"name":"tool_list","description":"The action namespaces granted to this agent","inputSchema":{"type":"object","properties":{},"additionalProperties":false}},{"name":"send","description":"Send a message to the owner here or on another connected service, or to a teammate by name","inputSchema":{"type":"object","properties":{"to":{"type":"string"},"connection":{"type":"string","description":places(carried)},"message":{"type":"string","maxLength":16384},"file":{"type":"string","description":"A file of your files folder to send the owner after the message"}},"required":["to","message"],"additionalProperties":false}}]});
    tools["tools"]
        .as_array_mut()
        .expect("tools array")
        .insert(0, offered_show());
    tools["tools"]
        .as_array_mut()
        .expect("tools array")
        .push(crate::question_mcp::offered());
    tools
}

/// Serves agent `name`'s context until its input ends.
pub(crate) fn serve(name: Option<&str>, identity: &str) -> anyhow::Result<()> {
    let agent = Settings::resolve_without_keys(name)?;
    ensure!(agent.key() == identity, "agent context identity changed");
    let out: Output = std::sync::Arc::new(std::sync::Mutex::new(link_format::streams::protocol()));
    answer_each(
        &agent,
        std::io::stdin().lock().lines(),
        &out,
        |args, meta| {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?
                .block_on(send(&agent, args, meta))
        },
    )
}

/// Answers the calls in `lines` on `out`, a message by `sending` it. Every namespace of
/// the agent's reaches this one server, so what may take long, a question
/// or a message a teammate's scheduler is asked to take, is answered aside
/// and holds up no other call.
fn answer_each(
    agent: &Settings,
    lines: impl Iterator<Item = std::io::Result<String>>,
    out: &Output,
    sending: impl Fn(Value, Value) -> anyhow::Result<Value> + Sync,
) -> anyhow::Result<()> {
    let mut questions = crate::question_mcp::Waits::default();
    std::thread::scope(|aside| {
        for line in lines {
            let line = line?;
            ensure!(line.len() <= 1 << 20, "context message too large");
            let message: Value = serde_json::from_str(&line)?;
            if message["method"] == "notifications/cancelled" {
                questions.cancel(&message["params"]["requestId"]);
                continue;
            }
            let Some(id) = message.get("id") else {
                continue;
            };
            let answer = match message["method"].as_str() {
                Some("initialize") => Ok(
                    json!({"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"agent-context","version":env!("CARGO_PKG_VERSION")}}),
                ),
                Some("tools/list") => Ok(offered_tools(&carried(agent))),
                Some("tools/call") => {
                    let action = message["params"]["name"].as_str().unwrap_or_default();
                    let args = message["params"]
                        .get("arguments")
                        .cloned()
                        .unwrap_or(json!({}));
                    let meta = message["params"].get("_meta").cloned().unwrap_or(json!({}));
                    let answer = if action == "question_create" {
                        match questions.start(agent, args, &meta, id.clone(), out.clone()) {
                            Ok(()) => continue,
                            Err(err) => Err(err),
                        }
                    } else if action == "send" {
                        let (sending, id) = (&sending, id.clone());
                        aside.spawn(move || {
                            link_format::Reported::reported(
                                reply(out, &id, sending(args, meta).map(typed)),
                                "answer a message's sender",
                            );
                        });
                        continue;
                    } else {
                        context(agent, action, args)
                    };
                    answer.map(typed)
                }
                _ => anyhow::bail!("unknown context method"),
            };
            reply(out, id, answer)?;
        }
        Ok(())
    })
}

/// `answer`, as a tool's result says it.
fn typed(answer: Value) -> Value {
    json!({"content":[{"type":"text","text":answer.to_string()}],"structuredContent":answer})
}

/// Answers call `id` on `out`.
fn reply(out: &Output, id: &Value, answer: anyhow::Result<Value>) -> anyhow::Result<()> {
    let reply = match answer {
        Ok(answer) => json!({"jsonrpc":"2.0","id":id,"result":answer}),
        Err(err) => {
            // Its input refused, by the reason it's told; anything
            // else failed in Link, said as it did (never "refused",
            // which would send the model to change what it sent).
            let (code, message) = match err.downcast_ref::<Refused>() {
                Some(refused) => (-32602, refused.0.clone()),
                None => (
                    -32603,
                    format!(
                        "it failed in Link, not for what you sent: {}",
                        link_format::clean(&format!("{err:#}"))
                    ),
                ),
            };
            json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
        }
    };
    let bytes = serde_json::to_vec(&reply)?;
    ensure!(
        bytes.len() <= link_sandbox_client::routes::TOOL_MESSAGE_MAX,
        "context answer too large"
    );
    let mut out = out
        .lock()
        .map_err(|_| anyhow::anyhow!("context output lock failed"))?;
    out.write_all(&bytes)?;
    out.write_all(b"\n")?;
    out.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(agent: &Settings) -> Vec<String> {
        offered_tools(&carried(agent))["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect()
    }

    /// A message still on its way to a teammate holds up no other call:
    /// the listing sent after it is answered first.
    #[test]
    fn a_message_being_sent_holds_up_no_other_call() {
        let agent = Settings::new("sends-beside-its-calls");
        let (listed, sends) = std::sync::mpsc::channel();
        let sends = std::sync::Mutex::new(sends);
        let call = |id: u8, method: &str, name: &str| {
            Ok(json!({"id":id,"method":method,"params":{"name":name}}).to_string())
        };
        // The third line is read once the listing before it was answered.
        let lines = [
            call(1, "tools/call", "send"),
            call(2, "tools/list", ""),
            call(3, "initialize", ""),
        ];
        let lines = lines.into_iter().enumerate().map(|(at, line)| {
            if at == 2 {
                listed.send(()).unwrap();
            }
            line
        });
        let written = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
        let out: Output = written.clone();
        answer_each(&agent, lines, &out, |_, _| {
            let sends = sends.lock().unwrap();
            sends.recv_timeout(link_test_kit::wait::scaled(std::time::Duration::from_secs(
                5,
            )))?;
            Ok(json!({"sent":[]}))
        })
        .unwrap();
        let written = String::from_utf8(written.lock().unwrap().clone()).unwrap();
        let answers: Vec<Value> = written
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(answers.len(), 3, "{written}");
        assert_eq!(answers[0]["id"], 2, "{written}");
        let sent = answers.iter().find(|answer| answer["id"] == 1).unwrap();
        assert!(sent.get("error").is_none(), "{sent}");
    }

    /// A sandboxed agent's harness binds its work through its proxy's
    /// work route, so it's offered the question tool as an agent running
    /// unsandboxed is.
    #[test]
    fn a_sandboxed_agent_is_offered_the_question_tool() {
        let mut agent = Settings::new("sandboxed-asks-with-its-tool");
        agent.sandbox = true;
        assert!(names(&agent).contains(&"question_create".to_owned()));
        agent.sandbox = false;
        assert!(names(&agent).contains(&"question_create".to_owned()));
    }

    /// An agent reads its own sandbox permissions through `agent__show`:
    /// its tool offers `permissions`, and the answer lists what its owner
    /// granted it, as `lnk agent show --permissions` does.
    #[test]
    fn an_agent_reads_its_own_permissions_through_show() {
        let offered = offered_show();
        assert_eq!(
            offered["inputSchema"]["properties"]["permissions"]["type"], "boolean",
            "{offered}"
        );
        let agent = Settings::new("reads-own-permissions");
        let granted = link_agent::sandbox_file::Sandbox::parse(
            "schema = 1\n[internet]\nhosts = [\"api.example.com\"]\n",
        )
        .unwrap();
        link_agent::sandbox_file::replace(&agent.name, &granted).unwrap();
        let answer = context(&agent, "show", json!({"permissions": true})).unwrap();
        let permissions = &answer["permissions"];
        assert_eq!(permissions["sandbox"], true, "{answer}");
        let grants = permissions["grants"].as_array().expect("grants");
        assert!(
            grants.iter().any(|grant| grant["grant"]
                .as_str()
                .is_some_and(|flag| flag.contains("api.example.com"))
                && grant["yours"] == true),
            "{answer}"
        );
        // Without asking, the answer stays as it was.
        let plain = context(&agent, "show", json!({})).unwrap();
        assert!(plain.get("permissions").is_none(), "{plain}");
    }

    /// `agent__show` reads the calling agent alone: it takes no name, so
    /// no agent reads another's permissions through it.
    #[test]
    fn show_refuses_to_name_another_agent() {
        let offered = offered_show();
        let properties = offered["inputSchema"]["properties"].as_object().unwrap();
        assert!(!properties.contains_key("name") && !properties.contains_key("agent"));
        assert_eq!(offered["inputSchema"]["additionalProperties"], false);
        let agent = Settings::new("reads-only-its-own");
        for args in [
            json!({"permissions": true, "name": "other"}),
            json!({"permissions": true, "agent": "other"}),
        ] {
            assert!(context(&agent, "show", args.clone()).is_err(), "{args}");
        }
    }

    /// No tool of an agent's own changes its permissions: neither `agent
    /// permission add` or `remove`, nor any harness permission's change, is
    /// one. Link MCP, which runs any `lnk` command as its owner, is given to
    /// make the agent an administrator.
    #[test]
    fn no_agent_tool_changes_permissions() {
        let changes: Vec<_> = link_agent_contract::actions()
            .into_iter()
            .filter(|(path, _)| {
                path.contains("permission") && (path.ends_with("add") || path.ends_with("remove"))
            })
            .collect();
        assert_eq!(
            changes.len(),
            4,
            "{:?}",
            changes.iter().map(|(p, _)| p).collect::<Vec<_>>()
        );
        for (path, action) in changes {
            assert!(
                !action.allows(
                    link_agent_contract::action_registry::Caller::Agent,
                    link_agent_contract::action_registry::Surface::Tool,
                ),
                "{path} is an agent's tool"
            );
        }
        let agent = Settings::new("changes-nothing");
        for action in ["permission_add", "permission_remove", "permissions"] {
            assert!(context(&agent, action, json!({})).is_err(), "{action}");
        }
    }

    #[test]
    fn the_owner_is_reached_on_their_terminal_and_each_connection_carried() {
        assert_eq!(owner_places(&[]), ["cli"]);
        assert_eq!(
            owner_places(&["link".into(), "slack".into(), "telegram".into()]),
            ["cli", "slack", "telegram"]
        );
        let refused: anyhow::Error = Refused("slack is not connected".into()).into();
        assert_eq!(
            refused.downcast_ref::<Refused>().unwrap().0,
            "slack is not connected"
        );
    }

    /// A send's input it can't take is told to the model by its reason,
    /// as its own to change, never a bare "refused": no conversation, an
    /// empty message, a recipient missing.
    #[test]
    fn a_sends_input_is_refused_by_its_reason() {
        let thread = json!({"link.local/thread": "link:main"});
        for (args, meta, why) in [
            (
                json!({"to": "cfo", "message": "hi"}),
                json!({}),
                "a conversation is required",
            ),
            (
                json!({"to": "cfo", "message": " "}),
                thread.clone(),
                "message must be",
            ),
            (json!({"message": "hi"}), thread.clone(), "to"),
        ] {
            let err = message(args, &meta).unwrap_err();
            let told = &err.downcast_ref::<Refused>().expect("told its reason").0;
            assert!(told.contains(why), "{told}");
        }
        assert!(message(json!({"to": "cfo", "message": "hi"}), &thread).is_ok());
    }

    #[test]
    fn the_schedulers_refusal_of_a_send_reaches_the_model_in_its_words() {
        let cap = "Not sent: 9 messages in a chain, past the cap of 8";
        let told = peer_refusal(
            crate::action_routes::Refused {
                by: "provider",
                reason: cap.into(),
            }
            .into(),
        );
        assert_eq!(told.downcast_ref::<Refused>().expect("told").0, cap);
        let silent = peer_refusal(
            crate::action_routes::Refused {
                by: "namespace",
                reason: String::new(),
            }
            .into(),
        );
        assert!(silent.downcast_ref::<Refused>().is_none());
        let other = peer_refusal(anyhow::anyhow!("namespace failed"));
        assert!(other.downcast_ref::<Refused>().is_none());
    }

    /// What `held` keeps for a chat on `thread`, taken.
    fn away(held: &link_agent::chat::Held, thread: &str) -> anyhow::Result<Vec<String>> {
        let own = held.take(thread)?;
        Ok([own, held.take(link_agent::chat::CONNECTION)?].concat())
    }

    /// A teammate, team or subagent thread is not an owner's connection.
    /// The context tool promises that an omitted connection then holds the
    /// message for the owner's next terminal chat, rather than replying to
    /// the teammate or silently dropping it.
    #[tokio::test]
    async fn owner_messages_from_other_agents_wait_for_the_next_terminal_chat() {
        let mut agent = Settings::new("context-owner-from-teammate");
        agent.id = Some(
            link_agent::settings::ids::workload(&link_agent::settings::ids::reserve().unwrap())
                .unwrap(),
        );
        agent.save().unwrap();
        crate::bridge::Plan::default().save(&agent.name).unwrap();
        let held = link_agent::chat::Held::of(&agent.name);
        for thread in [
            "agent-teammatename",
            "team-teamidentity",
            "task-taskidentity",
        ] {
            let text = format!("Ready from {thread}");
            let answer = send(
                &agent,
                json!({"to": "owner", "message": text}),
                json!({"link.local/thread": thread}),
            )
            .await
            .unwrap();
            assert_eq!(answer["sent"][0]["to"], "owner", "{answer}");
            assert_eq!(answer["sent"][0]["held"], true, "{answer}");
            assert_eq!(away(&held, "chat:ownerreturns").unwrap(), [text]);
            assert!(away(&held, "chat:ownerreturns").unwrap().is_empty());
        }
        // An existing owner chat remains addressed to that chat alone.
        let answer = send(
            &agent,
            json!({"to": "owner", "message": "In this chat"}),
            json!({"link.local/thread": "chat:ownerreturns"}),
        )
        .await
        .unwrap();
        assert_eq!(answer["sent"][0]["held"], true, "{answer}");
        assert!(away(&held, "chat:anotherowner").unwrap().is_empty());
        assert_eq!(away(&held, "chat:ownerreturns").unwrap(), ["In this chat"]);
        // An explicit unconnected service is still refused, with nothing held.
        let error = send(
            &agent,
            json!({"to": "owner", "connection": "slack", "message": "Never sent"}),
            json!({"link.local/thread": "agent-teammatename"}),
        )
        .await
        .unwrap_err();
        assert!(error.downcast_ref::<Refused>().is_some(), "{error:#}");
        assert!(
            error.to_string().contains("slack is not connected"),
            "{error:#}"
        );
        assert!(away(&held, "chat:ownerreturns").unwrap().is_empty());
    }

    #[test]
    fn messages_require_the_calling_conversation_and_closed_bounded_arguments() {
        let meta = json!({"link.local/thread":"telegram:42"});
        let args = json!({"to":"owner","message":"Ready"});
        assert_eq!(message(args.clone(), &meta).unwrap().thread, "telegram:42");
        let selected = message(
            json!({"to":"owner","message":"Ready","connection":"discord"}),
            &meta,
        )
        .unwrap();
        assert_eq!(selected.connection.as_deref(), Some("discord"));
        assert_eq!(selected.thread, "telegram:42");
        assert!(message(args.clone(), &json!({})).is_err());
        assert!(
            message(
                json!({"to":"owner","message":"Ready","thread":"telegram:99"}),
                &meta
            )
            .is_err()
        );
        assert!(message(json!({"to":"owner","message":"Ready","extra":true}), &meta).is_err());
        assert!(message(json!({"to":"owner","message":" "}), &meta).is_err());
        assert!(
            message(
                json!({"to":"owner","message":"x".repeat((16<<10)+1)}),
                &meta
            )
            .is_err()
        );
        assert!(message(args, &json!({"link.local/thread":"telegram:42\n"})).is_err());
    }

    /// What it says to a model keeps to `tool-texts.toml`: every call it
    /// offers, `show` and `question_create` among them.
    #[test]
    fn it_says_only_how_its_calls_are_used() {
        let agent = Settings::new("says-only-how-calls-are-used");
        link_test_kit::tool_texts::check("agent-context", |line| {
            let written = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
            let out: Output = written.clone();
            let lines = std::iter::once(Ok(line.to_owned()));
            answer_each(&agent, lines, &out, |_, _| anyhow::bail!("sends nothing")).unwrap();
            serde_json::from_slice(&written.lock().unwrap()).ok()
        });
    }
}
