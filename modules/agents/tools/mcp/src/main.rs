//! A standalone stdio MCP server whose one tool, `lnk`, runs any Local
//! Link command.

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    link_secretive::process::guard();
    link_core::describe_component!();
    match link_mcp::cli::parse() {
        link_mcp::cli::Command::McpServe(_) => {}
        // A model's call, made over MCP through serve: no command line
        // reads it.
        link_mcp::cli::Command::McpRun(_) => {
            anyhow::bail!("lnk is a model's call, made through serve")
        }
    }
    link_mcp::transport::serve(
        tokio::io::BufReader::new(tokio::io::stdin()),
        tokio::fs::File::from_std(link_format::streams::Protocol::file()?),
        gone()?,
    )
    .await?;
    // Not returned: a client that's gone may have left the input open, and
    // the runtime would wait for it.
    std::process::exit(0)
}

/// Ends once the client is gone: it asked this server to end, or reads what
/// it writes no more.
fn gone() -> anyhow::Result<impl Future<Output = ()>> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut asked = signal(SignalKind::terminate())?;
    let mut interrupted = signal(SignalKind::interrupt())?;
    let mut hung_up = signal(SignalKind::hangup())?;
    let (unread, heard) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        // Its replies alone: a client may close what it logs and stay.
        if link_secretive::process::unread(false) {
            match unread.send(()) {
                Ok(()) | Err(()) => {} // Unheard: the server is ending already.
            }
        }
    });
    Ok(async move {
        tokio::select! {
            _ = asked.recv() => {}
            _ = interrupted.recv() => {}
            _ = hung_up.recv() => {}
            Ok(()) = heard => {}
        }
    })
}

#[cfg(test)]
link_test_kit::program!(unit);
