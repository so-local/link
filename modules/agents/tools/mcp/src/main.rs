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
    )
    .await
}

#[cfg(test)]
link_test_kit::program!(unit);
