//! `lnk agent acp`: the agent's harness, as ACP on this program's standard
//! input and output, for an app that starts an agent as a program of its
//! own (an editor, or an agent development environment). It reaches the
//! harness as `lnk agent chat` does, as the owner, with the agent's key
//! and the harness's proof, and carries ACP between the two unchanged
//! ([`link_connection_contract::relay_acp`]), so the app sees the agent's
//! conversations and what its harness says it does.

use link_agent::settings::Settings;
use link_format::{Done, Report, WithinExt};

/// Carries ACP between the app on this program's input and output and
/// agent `settings`'s harness here, until either ends. An agent on a box
/// never reaches it: its command runs on the box, its input and output
/// passed through (`lnk box run`). Its refusals and failures
/// are reported on standard error, which an app shows as the agent's
/// log: standard output is the app's ACP alone.
pub(crate) async fn serve(settings: &Settings) -> Result<Done, Report> {
    let plan = crate::conversations::reachable(settings)?;
    let endpoint = link_connection_contract::Bridge {
        agent: settings.name.clone(),
        identity: settings.identity(),
        endpoint: plan.endpoint,
        key: plan.key,
        proof: plan.proof,
        // Where a file the app embeds is saved.
        files: settings.safe_files(),
        ..Default::default()
    };
    let answers = link_format::streams::Protocol::file()
        .within("opening standard output for the app's ACP")?;
    link_connection_contract::relay_acp(
        &endpoint,
        tokio::io::stdin(),
        tokio::fs::File::from_std(answers),
    )
    .await
    .within("carrying the app's ACP to the agent")?;
    Ok(Done::shown())
}
