//! What an agent's access is made from, so one asleep is woken only with
//! the access it has now.

use link_format::WithinExt;

use crate::settings::Settings;

/// What agent `agent`'s start makes its access from, as a digest: its
/// settings (its harness, its connections, its behavior), the spec they
/// and its teams' resolve to, its sandbox's file, the answers given for
/// its harness, and this machine's policy. Kept as it starts, and read
/// again while it's asleep: another, and it's started anew. One that
/// can't be read is told apart by why, so it never passes for the same.
/// It still answers while Link's folders can't be told.
pub fn access(agent: &str) -> String {
    let made = made_from(agent).unwrap_or_else(|err| format!("{err:#}").into_bytes());
    link_digest::sha256(&made)
}

fn made_from(agent: &str) -> anyhow::Result<Vec<u8>> {
    let settings = Settings::load_without_keys(agent)?;
    let mut made = serde_json::to_vec(&settings.spec()?.spec)?;
    for path in [
        Settings::try_path_of(agent)?,
        crate::sandbox_file::path(agent),
        crate::grants::path(settings.harness())?,
        crate::machine_settings::path()?,
    ] {
        // Each file's length first, so what one lost never reads as what
        // the next gained.
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(err) => return Err(err).within(format!("reading {}", path.display())),
        };
        made.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
        made.extend_from_slice(&bytes);
    }
    Ok(made)
}
