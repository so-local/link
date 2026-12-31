//! What Link browser, `lnk-browser-tool`, takes: its command line ([`cli`]),
//! which the agent module builds from these types and the tool reads
//! back through them, the check of the program an agent's spec names
//! for it ([`program`]), where Chromium is found on this machine
//! ([`find`]), the folders it's never taken from ([`written`]), and the wall that keeps its pages in on each OS
//! ([`wall`]).

/// The calls a model makes of the tool, as its declarations render them:
/// the template its program fills ([`link_actions::tools::offer`]).
pub const TOOLS: &str = include_str!(concat!(env!("OUT_DIR"), "/tools.json"));

/// Every call the tool declares, by the name a model calls it.
pub fn calls() -> anyhow::Result<Vec<String>> {
    Ok(link_actions::tools::Template::parse(TOOLS)?.calls())
}

pub mod cli;
pub mod constants;
pub mod find;
pub mod program;
pub mod wall;
pub mod written;

#[cfg(test)]
link_test_kit::program!(unit);
