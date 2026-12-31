//! What Link Notepad, `lnk-notepad-tool`, takes: its command line
//! ([`cli`]), which its callers build from these types and the tool
//! reads back through them, and the calls a model makes of it.

/// The calls a model makes of the tool, as its declarations render them:
/// the template its program fills ([`link_actions::tools::offer`]).
pub const TOOLS: &str = include_str!(concat!(env!("OUT_DIR"), "/tools.json"));

/// Every call the tool declares, by the name a model calls it.
pub fn calls() -> anyhow::Result<Vec<String>> {
    Ok(link_actions::tools::Template::parse(TOOLS)?.calls())
}

pub mod cli;

#[cfg(test)]
mod tests {
    use super::cli::NotepadToolServeArgs;

    /// The one call it declares is `remember`, and a `serve` line names
    /// the agent's folder first and each flag after it.
    #[test]
    fn its_call_and_its_serve_line() {
        assert_eq!(super::calls().unwrap(), ["remember"]);
        let serve = NotepadToolServeArgs {
            folder: "/h/agent".into(),
            notes: "memory/notes.md".into(),
            most: Some(4096),
            from_others: true,
        };
        assert_eq!(
            serve.argv(),
            [
                "serve",
                "/h/agent",
                "--from-others",
                "--most",
                "4096",
                "--notes",
                "memory/notes.md"
            ]
        );
    }
}

#[cfg(test)]
link_test_kit::program!(unit);
