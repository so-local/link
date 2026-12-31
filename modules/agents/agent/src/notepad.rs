//! The agent's Notepad (Link Notepad, `lnk-notepad-tool`): notes it
//! keeps for itself, the file its harness puts in its instructions at
//! every message (`memory/notes.md` of its own folder).
//!
//! Off unless its spec turns it on (`[tool.notepad] enabled`, which `lnk
//! agent tool add notepad` writes). On, a start defines it as a tool of
//! its own (`notepad-<agent>`, `lnk sandbox tool add`), handed to its
//! harness as `notepad`, so the model calls `notepad__remember`. It runs
//! in a sandbox that writes only the notes' folder, and only while the
//! agent may write its notes: an owner who locks `instructions` in its
//! sandbox file (under `[files] read`) locks its notes too.

use link_agent::sandbox_file;
use link_agent::settings::Settings;
use link_format::{Done, Fields, Note, Out, Report, WithinExt, cmd, sentence};
use link_harness_contract::harness::layout;

use crate::run_file;

/// Link Notepad's module.
pub const MODULE: &str = "notepad-tool";

/// What the tool is called in `run_file`'s records, and what its
/// harness is handed it as.
pub const NAME: &str = "notepad";

/// Defines the agent's Notepad as its spec says, for a harness sent
/// messages from others (`from`) too: forgotten when it's off or the
/// agent may not write its notes. The tool, when it's defined.
pub fn define(agent: &Settings, from: bool) -> anyhow::Result<Option<String>> {
    let spec = agent.spec()?;
    let notepad = spec.tool(NAME);
    let folders = sandbox_file::of(&agent.name).folders();
    if notepad.enabled != Some(true) || !folders.writes_notes() {
        run_file::forget(agent, NAME);
        return Ok(None);
    }
    let most = notepad
        .notes
        .as_deref()
        .map(|notes| link_agent_spec::size(notes).within("[tool.notepad] notes"))
        .transpose()?;
    let program = run_file::program(MODULE)?;
    let folder = agent.folder();
    let notes = folder.agent.join(layout::NOTES);
    // The folder its notes are in, written: a file alone couldn't be
    // replaced whole, in one step.
    let written = notes.parent().within("the notes are in a folder")?;
    std::fs::create_dir_all(written).within(format!("creating {}", written.display()))?;
    let serve = link_notepad_tool_contract::cli::NotepadToolServeArgs {
        folder: folder.agent.clone(),
        notes: layout::NOTES.into(),
        most,
        from_others: from,
    };
    let served: Vec<String> = std::iter::once(program.display().to_string())
        .chain(serve.argv())
        .collect();
    // In a sandbox of its own, as the agent's memory is: running only
    // its program, reading only it and writing only the notes' folder,
    // with no network.
    let argv = match agent.sandbox {
        true => {
            let lnk = link_core::lnk()
                .get_program()
                .to_string_lossy()
                .into_owned();
            std::iter::once(lnk)
                .chain(crate::memory::confined(
                    &program,
                    written,
                    &[],
                    &[],
                    &served,
                ))
                .collect()
        }
        false => served,
    };
    let none = sandbox_file::Sandbox::none();
    run_file::add(agent, NAME, &program, &folder, &none, argv).map(Some)
}

/// `lnk agent notepad show`: the notes the agent keeps, each with where
/// it came from.
pub fn show(out: &mut Out, agent: &Settings) -> Result<Done, Report> {
    let notes: Vec<_> = link_agent::identity::remembered(&agent.folder().agent)?
        .into_iter()
        .filter(|note| !note.deleted)
        .collect();
    if notes.is_empty() {
        out.block(Note(sentence!("There are no notes.")));
        return Ok(Done::shown().next(
            cmd!("lnk agent tool add notepad"),
            "let your agent keep notes",
        ));
    }
    for note in notes {
        out.block(
            Fields::new()
                .row("From", note.source.unwrap_or_else(|| "link".into()))
                .row("Note", note.text),
        );
    }
    Ok(Done::shown())
}

/// The agent's Notepad by the name its harness is handed it as, and the
/// tool's own (`notepad`, `notepad-<key>`), while it's defined.
pub fn handed(agent: &Settings) -> Vec<(String, String)> {
    run_file::tool(agent, NAME)
        .map(|tool| (NAME.to_string(), tool))
        .into_iter()
        .collect()
}
