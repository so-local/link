//! A message's files: downloaded from Discord's CDN, and posted to a chat.

use anyhow::Context as _;
use link_connection_contract::Download;
use serde_json::Value;

use crate::{api, moving};

/// Posts the file at `path` in channel `chat`, as the bot `token`: the
/// message's ID.
pub(crate) async fn upload(
    token: &link_secretive::Secret,
    chat: &str,
    path: &std::path::Path,
) -> anyhow::Result<String> {
    let (file, name, bytes) =
        link_connection_contract::outgoing(path).context("opening the file")?;
    let authorization = token.expose_map(|token| format!("Bot {token}"));
    let client = moving();
    let said = client
        .post(&format!("{}/channels/{chat}/messages", api()))
        .secret_header("Authorization", &authorization)
        .file_form(
            &[("payload_json", r#"{"allowed_mentions":{"parse":[]}}"#)],
            "files[0]",
            &name,
            file,
            bytes,
        )
        .answer::<Value>()
        .await;
    let said = said.map_err(|err| match err.refusal().map(|refusal| refusal.status) {
        Some(413) => anyhow::anyhow!("Discord takes no file as large as {name} from this bot"),
        _ => anyhow::Error::from(err).context("sending a file to Discord"),
    })?;
    let id = said["id"].as_str().context("Discord gave no message")?;
    Ok(id.into())
}

/// The bytes of a message's file at `url`, on Discord's CDN, which needs
/// no token.
pub(crate) async fn download(url: &str, mut into: Download) -> anyhow::Result<Download> {
    let client = moving();
    let request = client.get(url);
    let mut body = request
        .limit(u64::MAX)
        .stream()
        .await
        .context("downloading a Discord file")?;
    while let Some(chunk) = body.chunk().await.context("downloading a Discord file")? {
        into.write(&chunk)?;
    }
    Ok(into)
}
