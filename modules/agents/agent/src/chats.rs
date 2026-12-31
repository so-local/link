//! An agent's chats, each named by its ID (`chat:<id>`) and given a title
//! if its owner chose one: which chat a command names, by its ID or its
//! title, and `lnk agent chat create`, `list`, `show` and `fork`, as its
//! harness keeps them (`lnk-<harness> conversations`).

use link_agent::settings::Settings;
use link_api::types::{RemoteConversation, RemoteConversations};
use link_connection_contract::{check_chat, is_chat};
use link_format::{Done, Exit, Foreign, Name, Out, Report, Table, Value, WithinExt, cmd, sentence};

use crate::conversations::{conversations_harness, store_drivers};

/// Agent `settings`'s chats, as its harness lists them: none when its
/// harness keeps no typed history.
fn listed(settings: &Settings) -> Result<Option<RemoteConversations>, Report> {
    let Ok((adapter, boxed)) = conversations_harness(settings) else {
        return Ok(None);
    };
    if !adapter.contract()?.conversation_history {
        return Ok(None);
    }
    // What a switch is still bringing over is listed once it's in, as a
    // message waits for it.
    arrived(
        &link_connection_contract::arriving(&settings.name),
        link_connection_contract::constants::ARRIVING,
        || {
            link_format::aside(link_format::Note(sentence!(
                "Waiting for the chats from the harness before to arrive."
            )))
        },
    )?;
    let drivers = store_drivers(settings, &boxed)?;
    let printed = adapter.conversations(
        &boxed,
        &["conversations", "list", "--json"],
        false,
        &drivers,
    )?;
    Ok(Some(
        serde_json::from_slice(&printed).within("reading the chats its harness listed")?,
    ))
}

/// Waits while `mark`, that conversations are still arriving, is there and was
/// touched within `fresh`, `most` of that long: one left by a switch that died
/// holds nothing up. `waiting` is told once.
#[expect(
    clippy::disallowed_methods,
    reason = "polls a mark another process removes, which nothing announces"
)]
fn arrived(
    mark: &std::path::Path,
    fresh: std::time::Duration,
    waiting: impl FnOnce(),
) -> anyhow::Result<()> {
    let mut waiting = Some(waiting);
    let started = std::time::Instant::now();
    loop {
        let touched = match std::fs::symlink_metadata(mark) {
            Ok(mark) => mark.modified()?,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(err).within(format!("reading {}", mark.display())),
        };
        let age = touched.elapsed().unwrap_or_default();
        if age >= fresh || started.elapsed() >= fresh {
            return Ok(());
        }
        if let Some(waiting) = waiting.take() {
            waiting();
        }
        std::thread::sleep(link_connection_contract::constants::ARRIVING_LOOK);
    }
}

/// What a harness that keeps no typed history can't do: name a chat by its
/// title.
fn untitled(settings: &Settings) -> Report {
    Report::error(sentence!(
        "{} keeps no chat's title, so a chat is named by its ID, chat:<id>.",
        Name::new("harness", settings.harness())
    ))
    .exit(Exit::Usage)
    .next(
        cmd!("lnk agent harness set link"),
        "Link Harness keeps them",
    )
}

/// The chat `named` names, by its ID or its title, among `listed`: a
/// title two chats share is refused, naming both.
fn named_in(
    settings: &Settings,
    listed: &RemoteConversations,
    named: &str,
) -> Result<String, Report> {
    let agent = Name::new("agent", &settings.name);
    if is_chat(named) {
        return match listed.chats.iter().any(|chat| chat.id.as_str() == named) {
            true => Ok(named.to_string()),
            false => Err(Report::error(sentence!(
                "{} has no chat {}.",
                agent,
                Name::new("chat", named)
            ))
            .exit(Exit::Usage)
            .next(cmd!("lnk agent chat list"), "list its chats")),
        };
    }
    let titled: Vec<&str> = listed
        .chats
        .iter()
        .filter(|chat| chat.title.as_deref().map(String::as_str) == Some(named))
        .map(|chat| chat.id.as_str())
        .collect();
    match titled[..] {
        [one] => Ok(one.to_string()),
        [] => Err(Report::error(sentence!(
            "{} has no chat titled {}.",
            agent,
            Foreign::new(named)
        ))
        .exit(Exit::Usage)
        .next(cmd!("lnk agent chat list"), "list its chats")
        .next(
            cmd!("lnk agent chat --title {}", Foreign::new(named)),
            "start one with that title",
        )),
        _ => Err(Report::error(sentence!(
            "{} chats are titled {}: {}.",
            titled.len(),
            Foreign::new(named),
            Value::List(
                titled
                    .iter()
                    .map(|id| Name::new("chat", *id).into())
                    .collect()
            )
        ))
        .exit(Exit::Usage)
        .next(cmd!("lnk agent chat --chat <chat>"), "name one by its ID")),
    }
}

/// The conversation `named` names of a webhook of agent `settings`'s, where
/// its posts may wait for the owner's word.
fn a_webhooks(settings: &Settings, named: &str) -> Option<String> {
    let hook = named
        .strip_prefix(link_agent::webhooks::PREFIX)?
        .strip_prefix(':')?;
    let has = settings.webhooks.contains_key(hook);
    has.then(|| named.to_string())
}

/// The chat `named` names of agent `settings`, by its ID or its title,
/// which it has; named none, a new chat titled `title`.
pub(crate) fn chat_of(
    settings: &Settings,
    named: Option<&str>,
    title: Option<&str>,
) -> Result<String, Report> {
    if let Some(hook) = named.and_then(|named| a_webhooks(settings, named)) {
        return Ok(hook);
    }
    match (named, listed(settings)?) {
        (Some(named), Some(listed)) => named_in(settings, &listed, named),
        (None, Some(_)) => Ok(create_chat(settings, title)?.id.to_string()),
        // A harness that keeps no typed history keeps no title: a chat is
        // its ID alone, minted here when it's new.
        (Some(named), None) => {
            check_chat(named).map_err(|_| untitled(settings))?;
            Ok(named.to_string())
        }
        (None, None) if title.is_some() => Err(untitled(settings)),
        (None, None) => Ok(link_connection_contract::new_chat()?),
    }
}

/// A new chat of agent `settings`'s, titled `title`, as its harness
/// created it.
fn create_chat(settings: &Settings, title: Option<&str>) -> Result<RemoteConversation, Report> {
    let (adapter, boxed) = conversations_harness(settings)?;
    let drivers = store_drivers(settings, &boxed)?;
    let mut args = vec!["conversations", "create", "--json"];
    if let Some(title) = title {
        args.extend(["--title", title]);
    }
    let printed = adapter.conversations(&boxed, &args, true, &drivers)?;
    Ok(serde_json::from_slice(&printed).within("reading the chat its harness created")?)
}

/// `lnk agent chat create`: a new chat, titled if it's given a title.
pub(crate) fn create(
    out: &mut Out,
    settings: &Settings,
    title: Option<&str>,
) -> Result<Done, Report> {
    if listed(settings)?.is_none() {
        return Err(Report::error(sentence!(
            "{} keeps no chats of its own.",
            Name::new("harness", settings.harness())
        ))
        .exit(Exit::Usage)
        .next(cmd!("lnk agent chat"), "talk in a new chat")
        .next(
            cmd!("lnk agent harness set link"),
            "Link Harness keeps them",
        ));
    }
    let chat = create_chat(settings, title)?;
    if out.is_json() {
        out.reply(&chat);
        return Ok(Done::shown());
    }
    let id = chat.id.to_string();
    Ok(Done::success(sentence!(
        "Created chat {} with {}.",
        Name::new("chat", &id),
        Name::new("agent", &settings.name)
    ))
    .next(
        cmd!("lnk agent chat --chat {}", Name::new("chat", &id)),
        "talk in it",
    ))
}

/// `lnk agent chat list`: each chat, the latest first, by its title or,
/// where it has none, its opening words.
pub(crate) fn list(out: &mut Out, settings: &Settings) -> Result<Done, Report> {
    let Some(listed) = listed(settings)? else {
        return Err(Report::error(sentence!(
            "{} can't list typed conversation history.",
            Name::new("harness", settings.harness())
        ))
        .exit(Exit::Usage));
    };
    if out.is_json() {
        out.reply(&listed);
        return Ok(Done::shown());
    }
    let mut table = Table::new(
        ["CHAT", "TITLE", "LAST"],
        sentence!("There are no chats yet."),
    );
    let now = std::time::SystemTime::now();
    for chat in &listed.chats {
        let called = chat
            .title
            .as_deref()
            .or(chat.opening.as_deref())
            .map(String::as_str);
        table.row([
            Value::from(Name::new("chat", chat.id.as_str())),
            Value::from(Foreign::new(called.unwrap_or_default())),
            Value::from(Foreign::new(&when(
                chat.last.as_deref().unwrap_or(&chat.made),
                now,
            ))),
        ]);
    }
    out.block(table);
    Ok(match listed.chats.is_empty() {
        true => Done::shown().next(cmd!("lnk agent chat"), "start one"),
        false => Done::shown(),
    })
}

/// The saved time `at` as a person reads it beside `now`; as it is where
/// it names no moment.
fn when(at: &str, now: std::time::SystemTime) -> String {
    link_format::time::parse_rfc3339(at)
        .map_or_else(|| at.to_string(), |then| link_format::time::ago(then, now))
}

/// The thread `named` names for `lnk agent chat show`: a chat, by its ID
/// or title, or a connection's conversation (`telegram:42`) as it is.
pub(crate) fn shown(settings: &Settings, named: &str) -> Result<String, Report> {
    let Some(listed) = listed(settings)? else {
        return Ok(named.to_string());
    };
    match named_in(settings, &listed, named) {
        Ok(chat) => Ok(chat),
        Err(_) if !is_chat(named) && link_connection_contract::connection_of(named).is_some() => {
            Ok(named.to_string())
        }
        Err(refused) => Err(refused),
    }
}

/// `lnk agent chat fork <chat> --before <message>`: a new chat holding
/// the chat `named` names before that owner's message.
pub(crate) fn fork(
    _out: &mut Out,
    settings: &Settings,
    named: &str,
    before: &str,
) -> Result<Done, Report> {
    let chat = match listed(settings)? {
        Some(listed) => named_in(settings, &listed, named)?,
        None => return Err(untitled(settings)),
    };
    let printed = crate::conversations::harness_conversations(
        settings,
        &["conversations", "fork", &chat, "--before", before],
        true,
    )?;
    let copied: RemoteConversation =
        serde_json::from_slice(&printed).within("reading the chat its harness forked")?;
    let copied = copied.id.to_string();
    Ok(Done::success(sentence!(
        "Copied chat {} into {}.",
        Name::new("chat", &chat),
        Name::new("chat", &copied)
    ))
    .next(
        cmd!("lnk agent chat --chat {}", Name::new("chat", &copied)),
        "talk in it",
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_list_waits_for_what_is_still_arriving() {
        let dir = link_test_kit::TempDir::new("chats-arriving");
        let mark = dir.join("arriving");
        let fresh = std::time::Duration::from_secs(60);
        super::arrived(&mark, fresh, || panic!("nothing is arriving")).unwrap();
        std::fs::write(&mark, "").unwrap();
        let mut waited = false;
        super::arrived(&mark, fresh, || {
            waited = true;
            std::fs::remove_file(&mark).unwrap();
        })
        .unwrap();
        assert!(waited && !mark.exists());
        // A mark no switch keeps touching holds nothing up.
        std::fs::write(&mark, "").unwrap();
        super::arrived(&mark, std::time::Duration::ZERO, || panic!("stale")).unwrap();
    }

    use super::*;

    /// The owner's word lets a webhook's waiting posts go on, so its
    /// conversation can be named; none of a webhook the agent hasn't.
    #[test]
    fn a_webhooks_conversation_is_named_by_its_webhook() {
        let mut settings = Settings::new("names-a-webhook");
        let hook =
            serde_json::from_value(serde_json::json!({"id": "0".repeat(32), "from": "link"}));
        settings.webhooks.insert("deploys".into(), hook.unwrap());
        let named = |chat| a_webhooks(&settings, chat);
        assert_eq!(named("webhook:deploys").unwrap(), "webhook:deploys");
        for other in ["webhook:repo", "deploys", "chat:mainmainmain"] {
            assert_eq!(named(other), None);
        }
    }
}

#[cfg(test)]
mod when_tests {
    use link_format::time::parse_rfc3339;

    #[test]
    fn a_chats_time_is_said_as_a_person_reads_it() {
        let now = parse_rfc3339("2026-12-25T14:05:00Z").unwrap();
        assert_eq!(super::when("2026-12-25T14:00:00Z", now), "5 min ago");
        assert_eq!(super::when("2026-12-01T09:00:00Z", now), "2026-12-01");
        assert_eq!(super::when("some day", now), "some day");
    }
}
