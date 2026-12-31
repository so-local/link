//! A message to an agent or a team that a cloud account hosts.

use super::*;

/// The action a message to an agent is.
const CHAT_SEND: &str = "agent.chat.send";

/// Sends `text` to hosted agent `agent`'s `thread` as a typed call of
/// `agent.chat.send` through `account`'s adapter (`agent-call`), each
/// piece of the answer to `progress` as it comes; the answer. Its adapter
/// ends with this: Ctrl-C, dropping it, kills it.
pub(super) async fn hosted_ask(
    account: &link_agent_place::Account,
    agent: &link_agent_place::HostedAgent,
    thread: &str,
    text: &str,
    progress: &tokio::sync::watch::Sender<link_connection_contract::Progress>,
) -> anyhow::Result<String> {
    let id = crate::settings::ids::written(&agent.id);
    let args = serde_json::json!({"agent": id, "chat": thread, "message": text});
    asked_hosted(account, args, Some(id), progress).await
}

/// `agent.chat.send` with `args`, a message to a hosted agent or team,
/// as a typed call through `account`'s adapter (`agent-call`), acting on
/// `resource`, each piece of the answer to `progress` as it comes; the
/// answer. Its adapter ends with this: Ctrl-C, dropping it, kills it.
pub(super) async fn asked_hosted(
    account: &link_agent_place::Account,
    args: serde_json::Value,
    resource: Option<String>,
    progress: &tokio::sync::watch::Sender<link_connection_contract::Progress>,
) -> anyhow::Result<String> {
    use link_agent_spec::declared::ChatEvent;
    let call = crate::hosted::call_of(account, CHAT_SEND, args, resource)?;
    let answered = std::sync::Arc::new(std::sync::Mutex::new(None::<String>));
    let (into, pieces) = (answered.clone(), progress.clone());
    let sent = link_agent_place::send(account, &call, move |event| {
        match serde_json::from_value::<ChatEvent>(event)
            .within("an event of the answer isn't one chat send streams")?
        {
            ChatEvent::Text(line) => pieces.send_modify(|so_far| so_far.text.push_str(&line.text)),
            ChatEvent::Answered(end) => {
                *into.lock().unwrap_or_else(|e| e.into_inner()) = Some(end.answer);
            }
        }
        Ok(())
    })
    .await?;
    crate::hosted::output(&account.name, sent)?;
    let answer = answered.lock().unwrap_or_else(|e| e.into_inner()).take();
    answer.within("the agent's answer stopped before its end (the connection broke?)")
}
