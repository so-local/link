//! What `run`'s command says of the agent's own: where its files are and
//! the sealed secrets it reaches.

use link_harness_contract::harness::SealedSecret;

use crate::Run;

/// Where the owner's copy of a file is, since chat carries only text:
/// nothing where the file tool says it.
pub(crate) fn files(run: &Run) -> String {
    if run.no_path {
        return String::new();
    }
    format!(
        " Chat carries only text; that folder's full path is {}.",
        run.files.display()
    )
}

/// How a command calls each sealed secret: at its address on the proxy
/// with its header, never at the host straight, which gets nothing.
pub(crate) fn sealed(secrets: &[SealedSecret]) -> String {
    if secrets.is_empty() {
        return String::new();
    }
    let mut text = String::from(
        "\nSecrets you never see: Link adds one to a request made at its URL below, in place of \
         https://<host>, with the header shown. Straight to the host, it goes without:",
    );
    for secret in secrets {
        text.push_str(&format!(
            "\n- {name} for {}: {tick}$LNK_SEALED_{name}_URL/<path>{tick} with \
             {tick}{}: {}{tick}",
            secret.host,
            secret.header,
            secret.value,
            name = secret.name,
            tick = '`',
        ));
    }
    // Git has it by its host's own address, and what's written in a
    // checkout outlives the run.
    if secrets.iter().any(|secret| secret.value.contains("Basic ")) {
        text.push_str(
            "\nGit sends it by itself at https://<host>/. The URL and header last one command, \
             so a checkout that keeps either stops working.",
        );
    }
    text
}
