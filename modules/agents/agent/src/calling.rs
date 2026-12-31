//! Every action on an agent a cloud account hosts, as a typed call
//! (`link_actions::Call`) through that account's adapter's `agent-call`:
//! the command a person typed, its action's ID and the arguments given,
//! with the agent named by its ID, `agent:<id>`, and its field flags as
//! the call's specification. The adapter builds the request from the
//! action's declaration and sends it to the account's own API. An action
//! that API doesn't take is refused by name before anything is sent,
//! pointing to a machine of yours or a box.
//!
//! The moves keep their own commands (`move`, `backup`, `restore`,
//! `receive`), creating and listing are the account's and every place's,
//! and a chat goes through [`link_agent::chat::Chat`], which follows the
//! agent as it moves.

use link_agent::cli::{self, Command};
use link_agent::settings::ids;
use link_format::{
    Done, Exit, Foreign, Name, Out, Path, Report, Reported, WithinExt, cmd, prose, sentence,
};

/// Whether `command`, acting on an agent a cloud account hosts, goes to
/// that account as a typed call: every command on one agent but the
/// moves, creating, listing and a chat.
pub(crate) fn routes(command: &Command) -> bool {
    if cli::Chat::of(command).is_some() {
        return false;
    }
    !matches!(
        command,
        Command::AgentMove(_)
            | Command::AgentBackup(_)
            | Command::AgentRestore(_)
            | Command::AgentReceive(_)
            | Command::AgentCreate(_)
            | Command::AgentList(_)
            | Command::AgentMigrate(_)
            | Command::Uninstall(_)
    )
}

/// The agent `delete <name>` names: one with no settings here is looked
/// up live, as `show`'s is, so one a cloud account hosts is deleted
/// there. An ID is looked up as every ID is.
pub(crate) fn deleting(delete: &cli::AgentDeleteArgs) -> String {
    let id = delete.name.starts_with(&format!("{}:", ids::KIND));
    // One this computer's note puts on a box is asked of that box by the
    // delete itself: a live lookup first would forget the note of one
    // already gone from it, and the delete would find nothing to say.
    let noted = match crate::moved::of_name(&delete.name) {
        Ok(note) => note.is_some(),
        Err(why) => {
            Err::<(), _>(why).reported("read where the agent went");
            false
        }
    };
    if !id && !noted && !link_agent::settings::Settings::path_of(&delete.name).exists() {
        crate::naming::lookup_aside(&delete.name, "look up the agent being deleted");
    }
    delete.name.clone()
}

/// Runs `command` on the hosted agent `id`, and once a delete is done
/// there, removes its note of the move from here, so its name never
/// finds it again.
pub(crate) async fn run(
    out: &mut Out,
    account: &str,
    id: &str,
    name: &str,
    command: &Command,
    fields: &link_spec::FieldFlags,
) -> Result<Done, Report> {
    // A delete is asked first, as one here is: the account deletes the
    // agent's files with it.
    if let Command::AgentDelete(given) = command {
        let sure = link_format::Question::confirm(
            sentence!(
                "Delete {} on {} for good?",
                Name::new("agent", name),
                Foreign::new(account)
            ),
            false,
        )
        .why(prose!(
            "Your cloud account deletes its files with it, and the copy of them pulled here, {}, goes too.",
            Path::new(link_agent_contract::agents_dir().join(name))
        ))
        .yes(given.yes);
        if !out.ask(sure)? {
            out.block(link_format::Note(sentence!("Nothing deleted.")));
            return Ok(Done::shown());
        }
    }
    // A move of it that hasn't ended may have it answering elsewhere:
    // ended first, and held until it's deleted, as one here is.
    let _held = match command {
        Command::AgentDelete(_) => {
            let note = link_agent::moved::of_id(id)?;
            let at = note.as_ref().map(|note| &note.to);
            Some(crate::launching::holding::to_delete(out, (name, id), at)?)
        }
        _ => None,
    };
    let done = call(out, account, id, name, command, fields).await?;
    if let Command::AgentDelete(_) = command {
        if let Some(mut note) = link_agent::moved::of_id(id)? {
            for kept in note.gone() {
                out.block(link_format::Note(link_format::Sentence::adopt(&kept)));
            }
        }
        // Its files pulled here are its own: once it's gone, they'd be
        // taken for an agent here.
        let copy = link_agent_contract::agents_dir().join(name);
        if copy.exists() {
            std::fs::remove_dir_all(&copy).within(format!("removing {}", copy.display()))?;
            out.block(link_format::Note(sentence!(
                "Removed its files pulled here, {}.",
                Path::new(&copy)
            )));
        }
    }
    Ok(done)
}

/// `command` on agent `name`, `id`, which the cloud account `account`
/// hosts, sent there as a typed call with its field flags `fields` as its
/// specification; what it answered, shown.
async fn call(
    out: &mut Out,
    account: &str,
    id: &str,
    name: &str,
    command: &Command,
    fields: &link_spec::FieldFlags,
) -> Result<Done, Report> {
    let (action, args) = command
        .call()
        .within("this command acts on no agent a cloud account hosts")?;
    let args = args.within("reading this command's arguments for its call")?;
    let written = ids::written(id);
    let args = with_agent(command, args, &written);
    let connected = link_agent_place::account(account).ok_or_else(|| {
        link_format::refused(anyhow::anyhow!(
            "{name} runs on your cloud account {account}, which isn't connected here: lnk cloud list"
        ))
    })?;
    let args = match command {
        Command::AgentConnect(given) if given.secret.is_none() => {
            let connection = given.connection.as_str();
            let Some(hosted) = HOSTED.0.get(connection) else {
                return Err(unhosted(connection));
            };
            let named = secret_name(&hosted.secret_name, id);
            let secret = match &hosted.connect {
                Connect::Paired(paired_by) => {
                    return paired(out, account, &connected, name, &written, &paired_by.pair).await;
                }
                Connect::Token(token) => {
                    kept_token(
                        out,
                        account,
                        &connected,
                        connection,
                        &token.variable,
                        &named,
                    )
                    .await?
                }
                Connect::App(app) => {
                    kept_app(out, account, &connected, &written, app, &named).await?
                }
            };
            let mut args = args;
            args["secret"] = secret.into();
            args
        }
        _ => args,
    };
    let mut call = link_agent::hosted::call_of(&connected, action, args, Some(written))?;
    if !fields.is_empty() {
        call.spec = serde_json::to_value(fields.table())
            .within("writing the field flags as a specification")?;
    }
    let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let kept = events.clone();
    let sent = link_agent_place::send(&connected, &call, move |event| {
        kept.lock().unwrap_or_else(|e| e.into_inner()).push(event);
        Ok(())
    })
    .await?;
    let output = match link_agent::hosted::output(account, sent) {
        Ok(output) => output,
        Err(err) => return Err(refused(account, name, command, err)),
    };
    for event in events.lock().unwrap_or_else(|e| e.into_inner()).drain(..) {
        out.answer(&event);
    }
    if !output.is_null() {
        out.answer(&output);
    }
    Ok(Done::shown())
}

use link_agent_spec::declared::{
    HostedConnect as Connect, HostedConnectApp as App, HostedConnections,
};

/// Each connection an agent a cloud hosts connects to
/// (`hosted_connections.toml`, its shape `hosted-connections` in
/// `types.toml`).
static HOSTED: std::sync::LazyLock<HostedConnections> = std::sync::LazyLock::new(|| {
    toml::from_str(include_str!("hosted_connections.toml"))
        .expect("checked hosted_connections.toml")
});

/// The name the secret holding `connection`'s needs is kept under for
/// agent `id`: its declared `secret`, `_`, then the agent's ID in
/// capitals, so each agent's has its own.
fn secret_name(secret: &str, id: &str) -> String {
    let id: String = id
        .chars()
        .map(|c| match c.is_ascii_alphanumeric() {
            true => c.to_ascii_uppercase(),
            false => '_',
        })
        .collect();
    format!("{secret}_{id}")
}

/// A connection the cloud account connects only by a secret of yours
/// already kept there.
fn unhosted(connection: &str) -> Report {
    Report::error(sentence!(
        "Your cloud account connects {} by a secret of yours.",
        Foreign::new(connection)
    ))
    .next(
        cmd!(
            "lnk agent connect {} --secret <secret:id>",
            Foreign::new(connection)
        ),
        "name the secret holding what it needs",
    )
    .exit(Exit::Usage)
}

/// Agent `name`, `written`, paired with the cloud account's own bot by
/// its `pair` action: the link that pairs the owner's direct message,
/// which works once and for minutes, shown, waiting on the owner to open
/// it.
async fn paired(
    out: &mut Out,
    account: &str,
    connected: &link_agent_place::Account,
    name: &str,
    written: &str,
    pair: &str,
) -> Result<Done, Report> {
    let args = serde_json::json!({ "agent": written });
    let call = link_agent::hosted::call_of(connected, pair, args, Some(written.into()))?;
    let sent = link_agent_place::send(connected, &call, |_| Ok(())).await?;
    let made = link_agent::hosted::output(account, sent).within(format!(
        "asking {account} for the link that pairs your chat"
    ))?;
    let link = made["link"]
        .as_str()
        .within("the cloud account answered no link to pair your chat")?;
    let until = made["until"]
        .as_str()
        .within("the cloud account answered no time the link works until")?;
    out.now(link_format::Text(link_format::prose!(
        "Open {} on your phone and press Start: it pairs your direct message with {}. \
         The link works once, until {}.",
        link_format::Address::new(link),
        Name::new("agent", name),
        Foreign::new(until)
    )));
    Ok(Done::waiting(sentence!(
        "{} waits for your direct message to be paired.",
        Name::new("agent", name)
    )))
}

/// The page that makes agent `written`'s own app, from the cloud account
/// (`app`'s `link` action), shown; then each secret the app gives, read
/// from its variable or asked for without echo, kept together as one
/// secret of yours on the account named `named`, a JSON object of the
/// fields (`secret.secret.create`): its ID, which the connect then names.
async fn kept_app(
    out: &mut Out,
    account: &str,
    connected: &link_agent_place::Account,
    written: &str,
    app: &'static App,
    named: &str,
) -> Result<String, Report> {
    let args = serde_json::json!({ "agent": written });
    let call = link_agent::hosted::call_of(connected, &app.link, args, None)?;
    let sent = link_agent_place::send(connected, &call, |_| Ok(())).await?;
    let made = link_agent::hosted::output(account, sent)
        .within(format!("asking {account} for the page that makes the app"))?;
    let link = made["link"]
        .as_str()
        .within("the cloud account answered no page to make the app")?;
    out.now(link_format::Text(link_format::prose!(
        "First, make your agent's app: open {}, pick your workspace, create it, and install it. \
         Then enter what it gives below.",
        link_format::Address::new(link)
    )));
    let mut kept = serde_json::Map::new();
    for field in &app.fields {
        let value = out.ask(
            link_format::Question::hidden(sentence!(
                "What is the app's {}?",
                Foreign::new(&field.name)
            ))
            .variable(field.variable.as_str()),
        )?;
        kept.insert(field.field.clone(), trimmed(&value).into());
    }
    let args = serde_json::json!({
        "name": named,
        "value": serde_json::Value::Object(kept).to_string(),
    });
    let call = link_agent::hosted::call_of(connected, "secret.secret.create", args, None)?;
    let sent = link_agent_place::send(connected, &call, |_| Ok(())).await?;
    let kept = link_agent::hosted::output(account, sent)
        .within(format!("keeping the app's secrets on {account}"))?;
    kept["resource"]
        .as_str()
        .map(str::to_string)
        .within("the cloud account kept the app's secrets under no ID")
        .map_err(Report::from)
}

/// `connection`'s bot token, read from `variable` or asked for without
/// echo, never a flag's value, kept as a secret of yours named `named` on
/// the cloud account `account` (`secret.secret.create`): its ID,
/// `secret:<id>`, which the connect then names. A call carries no input,
/// so the value goes in the create's own body.
async fn kept_token(
    out: &mut Out,
    account: &str,
    connected: &link_agent_place::Account,
    connection: &str,
    variable: &'static str,
    named: &str,
) -> Result<String, Report> {
    let token = out.ask(
        link_format::Question::hidden(sentence!(
            "What is the {} bot token?",
            Foreign::new(connection)
        ))
        .variable(variable),
    )?;
    let args = serde_json::json!({
        "name": named,
        "value": trimmed(&token),
    });
    let call = link_agent::hosted::call_of(connected, "secret.secret.create", args, None)?;
    let sent = link_agent_place::send(connected, &call, |_| Ok(())).await?;
    let kept = link_agent::hosted::output(account, sent).within(format!(
        "keeping the {} bot token on {account}",
        link_format::clean(connection)
    ))?;
    kept["resource"]
        .as_str()
        .map(str::to_string)
        .within("the cloud account kept the token under no ID")
        .map_err(Report::from)
}

/// A value asked for, without the spaces around it: the one place a
/// secret asked for here is read, into the create's own body.
fn trimmed(value: &link_secretive::Secret) -> &str {
    value.expose().trim()
}

/// `args` naming the agent by its ID, `written`, as every action on it
/// does: `show <name>` names it by the ID instead, and `delete <name>`,
/// which takes no `--agent`, by the ID in its name, its `--yes` answered
/// here.
fn with_agent(command: &Command, args: serde_json::Value, written: &str) -> serde_json::Value {
    let serde_json::Value::Object(mut args) = args else {
        return args;
    };
    match command {
        Command::AgentShow(_) => {
            args.remove("name");
        }
        Command::AgentDelete(_) => {
            args.remove("yes");
            args.insert("name".into(), written.into());
            return serde_json::Value::Object(args);
        }
        _ => {}
    }
    args.insert("agent".into(), written.into());
    serde_json::Value::Object(args)
}

/// What a call `account` didn't answer comes to: one its API doesn't take,
/// refused by name and pointing to a machine of yours or a box; any other,
/// as the account said it.
fn refused(account: &str, name: &str, command: &Command, err: anyhow::Error) -> Report {
    let Some(unsent) = err.downcast_ref::<link_agent::hosted::Unsent>() else {
        return err.into();
    };
    let typed = command
        .call()
        .map(|(action, _)| action.to_string())
        .unwrap_or_default();
    Report::error(sentence!(
        "{} runs on {}, which doesn't take {}.",
        Name::new("agent", name),
        Foreign::new(account),
        Foreign::new(&typed)
    ))
    .why(prose!(
        "{}. It runs on a machine of yours or a box.",
        Foreign::new(&unsent.0)
    ))
    .exit(Exit::Usage)
    .next(
        cmd!("lnk agent move here --agent {}", Name::new("agent", name)),
        "bring it to this machine",
    )
    .next(
        cmd!(
            "lnk agent move --on <box> --agent {}",
            Name::new("agent", name)
        ),
        "move it to a box",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A command on a hosted agent names it by its ID, and `show`'s own
    /// name goes.
    #[test]
    fn a_call_names_the_agent_by_its_id() {
        let show = Command::AgentShow(Default::default());
        let args = serde_json::json!({"name": "main", "json": true});
        assert_eq!(
            with_agent(&show, args, "agent:k3m4n5p6q7r8"),
            serde_json::json!({"agent": "agent:k3m4n5p6q7r8", "json": true})
        );
    }

    /// Each hosted agent's secret is kept under a name of its own, its
    /// connection's declared name and the agent's ID; Discord's token is
    /// read from the variable its connection reads it from.
    #[test]
    fn a_secret_is_kept_under_its_agents_own_name() {
        assert_eq!(
            secret_name(&HOSTED.0["discord"].secret_name, "k3m4n5p6q7r8"),
            "DISCORD_BOT_TOKEN_K3M4N5P6Q7R8"
        );
        let Connect::Token(token) = &HOSTED.0["discord"].connect else {
            panic!("Discord reads its bot's token")
        };
        assert_eq!(token.variable, "LNK_DISCORD_TOKEN");
    }

    /// Slack's app gives its bot token and signing secret, asked in that
    /// order, kept together; no connection is both an app and a token.
    #[test]
    fn slacks_app_gives_two_secrets_kept_together() {
        let Connect::App(slack) = &HOSTED.0["slack"].connect else {
            panic!("Slack makes its own app")
        };
        assert_eq!(slack.link, "slack.app.get");
        let fields: Vec<&str> = slack.fields.iter().map(|f| f.field.as_str()).collect();
        assert_eq!(fields, ["bot_token", "signing_secret"]);
    }

    /// Telegram with no `--secret` pairs with the cloud's own bot, by its
    /// pairing's connect, and reads no token.
    #[test]
    fn telegram_with_no_secret_pairs_with_the_clouds_own_bot() {
        let Connect::Paired(paired) = &HOSTED.0["telegram"].connect else {
            panic!("Telegram pairs")
        };
        assert_eq!(paired.pair, "telegram.chat.connect");
    }

    /// `delete <name>` takes no `--agent`: its name becomes the agent's
    /// ID, as a cloud account's delete takes it, no `agent` is added, and
    /// its `--yes`, answered here, is never sent.
    #[test]
    fn a_delete_names_the_agent_by_its_id_in_its_name() {
        let delete = Command::AgentDelete(cli::AgentDeleteArgs {
            delete_files: false,
            leave_cloud_key: false,
            during_migration: false,
            name: "first".into(),
            yes: true,
        });
        let args = serde_json::json!({"name": "first", "yes": true});
        assert_eq!(
            with_agent(&delete, args, "agent:k3m4n5p6q7r8"),
            serde_json::json!({"name": "agent:k3m4n5p6q7r8"})
        );
        assert!(routes(&delete));
    }

    #[test]
    fn the_moves_keep_their_own_commands() {
        assert!(routes(&Command::AgentShow(Default::default())));
        assert!(!routes(&Command::AgentList(Default::default())));
    }

    /// Any command on a hosted agent can name what its account's API
    /// doesn't take (`lnk agent file read`'s `--request`, which REST never
    /// takes): each one routed declares where its refusal points, a
    /// machine of yours or a box, so a debug build's check of Next's
    /// graph holds it.
    #[test]
    fn every_routed_command_declares_where_its_refusal_points() {
        let unsent = link_agent::hosted::Unsent("REST never takes request".into());
        let refusal = refused(
            "link",
            "main",
            &Command::AgentShow(Default::default()),
            unsent.into(),
        );
        assert_eq!(refusal.next.0.len(), 2);
        // The commands kept here, never routed, each by its row.
        let kept: Vec<String> = [
            Command::AgentMove(Default::default()),
            Command::AgentBackup(Default::default()),
            Command::AgentRestore(Default::default()),
            Command::AgentReceive(Default::default()),
            Command::AgentList(Default::default()),
            Command::AgentMigrate(Default::default()),
        ]
        .iter()
        .map(|command| {
            assert!(!routes(command));
            let (action, _) = command.call().unwrap();
            let id: link_actions::names::ActionId = action.parse().unwrap();
            id.command()
        })
        .collect();
        let mut undeclared = Vec::new();
        for (command, _, fail) in link_agent::cli::NEXTS {
            if kept.iter().any(|k| k == command) || *command == "lnk agent" {
                continue;
            }
            let fail: Vec<String> = fail.iter().map(|t| t.to_string()).collect();
            let typed = link_format::Command::fill(command, Vec::new());
            for next in &refusal.next.0 {
                if !link_format::nexts::declares(&fail, &next.command, &typed) {
                    undeclared.push(format!("{command}: {}", next.command.text()));
                }
            }
        }
        assert!(undeclared.is_empty(), "undeclared: {undeclared:#?}");
    }
}
