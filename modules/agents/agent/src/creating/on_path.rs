//! A files folder whose programs you run.

use std::path::{Path, PathBuf};

use link_agent::settings::Settings;
use link_format::{Name, Note, Out, Question, Report, Sentence, sentence};

/// A files folder that what you run comes from, on your `PATH` or a tool's:
/// asked once, as it's `chosen`. One the agent already has starts, with one
/// line.
pub(super) fn asked(
    out: &mut Out,
    agent: &Settings,
    chosen: Option<PathBuf>,
    yes: bool,
) -> Result<(), Report> {
    let name = Name::new("agent", &agent.name);
    let chosen = chosen
        .map(|files| {
            anyhow::Ok(crate::absolute(link_agent::transfer::workspace_here(
                &files,
            ))?)
        })
        .transpose()?
        .filter(|files| Some(files) != agent.files.as_ref());
    let Some(files) = chosen else {
        if let Some(dir) = link_sandbox_contract::runs_from(&agent.files()) {
            out.block(Note(sentence!(
                "{}'s files folder meets {}, whose programs you run: --run.files picks another.",
                name,
                link_format::Path::new(&dir)
            )));
        }
        return Ok(());
    };
    let Some(why) = why(&files)? else {
        return Ok(());
    };
    let refused = Report::error(sentence!(
        "Only you choose {} as a files folder: what's written there runs as you.",
        link_format::Path::new(&files)
    ))
    .exit(link_format::Exit::Usage);
    if link_sandbox_contract::run_by_an_agents_tool() {
        return Err(refused);
    }
    let asked = Question::confirm(
        sentence!(
            "Let {} work in {}? What it writes there runs as you.",
            name,
            link_format::Path::new(&files)
        ),
        false,
    )
    .why(Sentence::adopt(&why))
    .yes(yes);
    match out.ask(asked)? {
        true => Ok(()),
        false => Err(refused),
    }
}

/// Why what's written in `files` would run as you, if it would.
fn why(files: &Path) -> anyhow::Result<Option<String>> {
    if let Some(dir) = link_sandbox_contract::runs_from(files) {
        return Ok(Some(format!(
            "It meets {}, whose programs you run.",
            dir.display()
        )));
    }
    // With no sandbox module there's no tool.
    if link_core::find_module("sandbox").is_none() {
        return Ok(None);
    }
    let refused = link_sandbox_client::writes_refused(&link_sandbox_client::FileWrites {
        write: vec![files.to_path_buf()],
        keep: Vec::new(),
    })?;
    let tool = refused.into_iter().find(|r| r.tool);
    Ok(tool.map(|r| format!("{}.", r.why)))
}
