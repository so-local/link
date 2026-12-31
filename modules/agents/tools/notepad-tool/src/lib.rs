//! Link Notepad: the agent's notes, one markdown file in its own folder
//! ([`notes`]), which `remember` changes, served over MCP ([`mcp`]).

pub mod cli;
pub mod limits;
pub mod mcp;
pub mod notes;

#[cfg(test)]
link_test_kit::program!(system);
