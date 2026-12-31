//! A caller's own tokens for a host, made outside the sandbox by the
//! trusted bridge: signed by its machine, as the module that keeps the
//! caller answers `secret.token`, kept in this process until a minute
//! before it ends. Making one starts a module's program and asks its
//! issuer, so a grant taken back there isn't asked about at each call: it
//! stops the caller once the token it has ends, its open calls too.

use link_secret_contract::route::{TOKEN, Token, TokenAsk};
use link_secretive::{Duplicate, Secret};

/// How long before its end a kept machine-signed token is made again: a
/// call made with one never meets its end on the way.
const MARGIN: u64 = 60;

/// Each workload's machine-signed tokens, by workload, host and grants,
/// with when each ends.
type Tokens = std::collections::HashMap<(String, String, String), (Secret, u64)>;

static TOKENS: std::sync::Mutex<Option<Tokens>> = std::sync::Mutex::new(None);

/// Now, in seconds since the epoch, as a token's end is said.
pub(crate) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The own access token of the workload whose ID its binding names, for
/// one host, granted `grants`.
#[derive(Clone)]
pub(crate) struct Own {
    workload: String,
    host: String,
    grants: String,
}

impl Own {
    pub(crate) fn new(workload: &str, host: &str, grants: &str) -> Self {
        Self {
            workload: workload.into(),
            host: host.into(),
            grants: grants.into(),
        }
    }

    /// The token, with when it ends if it says, as the module that keeps
    /// its workload answers [`TOKEN`]: kept in this process, never in a file
    /// and never handed into the sandbox, until a minute before it ends.
    pub(crate) fn made(&self) -> anyhow::Result<(Secret, Option<u64>)> {
        let key = (
            self.workload.clone(),
            self.host.clone(),
            self.grants.clone(),
        );
        let now = now();
        {
            let mut tokens = TOKENS.lock().unwrap_or_else(|e| e.into_inner());
            let tokens = tokens.get_or_insert_with(Tokens::new);
            tokens.retain(|_, (_, ends)| *ends > now + MARGIN);
            if let Some((token, ends)) = tokens.get(&key) {
                return Ok((token.duplicate(), Some(*ends)));
            }
        }
        // Made with the lock let go, so one workload's wait holds up no
        // other's; two calls of one at once may each make one, the later kept.
        let made = made(
            &TOKEN.ask(&TokenAsk {
                workload: self.workload.clone(),
                host: self.host.clone(),
                grants: self.grants.clone(),
            }),
            &self.host,
        )?;
        let token = made.token.duplicate();
        // One that doesn't say when it ends isn't kept.
        if let Some(ends) = made.expires_at {
            let mut tokens = TOKENS.lock().unwrap_or_else(|e| e.into_inner());
            let tokens = tokens.get_or_insert_with(Tokens::new);
            tokens.insert(key, (made.token, ends));
        }
        Ok((token, made.expires_at))
    }
}

/// The token of the first of `answers` that made one, else an error with
/// each one's why.
fn made(
    answers: &[link_core::answers::Answer<Option<Token>>],
    host: &str,
) -> anyhow::Result<Token> {
    let mut why = Vec::new();
    for answer in answers {
        match &answer.reply {
            Ok(Some(token)) => return Ok(token.duplicate()),
            Ok(None) => {}
            Err(err) => why.push(format!("{}: {err:#}", answer.module)),
        }
    }
    anyhow::bail!(
        "no module here made its caller a token for {}{}",
        link_format::clean(host),
        match why.is_empty() {
            true => String::new(),
            false => format!(": {}", link_format::clean(&why.join("; "))),
        }
    )
}
