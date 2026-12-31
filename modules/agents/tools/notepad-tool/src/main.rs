//! `lnk-notepad-tool`: Link Notepad, an agent's notes. An MCP server over
//! stdio that offers `remember`, which writes the agent's notes, a
//! markdown file its harness puts in its instructions at every message
//! (`link_notepad_tool`):
//!
//! ```sh
//! lnk-notepad-tool serve <agent folder> --notes <path> [--most <bytes>] [--from-others]
//! ```

use link_format::{Done, Out, Product, Prose, Report, Sentence, Usage, cmd, phrase, sentence};
use link_notepad_tool::cli::{self, Command};
use link_notepad_tool::{limits::limits, mcp, notes::Notes};

fn main() -> std::process::ExitCode {
    link_secretive::process::guard();
    link_core::describe_component!();
    link_settings::output::run(|out| try_main(out).map_err(failed))
}

/// A failure as a report: a usage error says where to read the usage,
/// anything else keeps its words.
fn failed(err: anyhow::Error) -> Report {
    if err.is::<Usage>() {
        return Report::usage("lnk-notepad-tool");
    }
    let program = Product::new("lnk-notepad-tool");
    Report::error(sentence!("{} stopped.", program))
        .why(Prose::from(Sentence::adopt(&format!("{err:#}"))))
        .next(cmd!("lnk agent list"), phrase!("see which agents run"))
        .cause(err)
}

fn try_main(_out: &mut Out) -> anyhow::Result<Done> {
    // Its warnings are log lines: it runs with no one to read them.
    link_format::daemon::logs();
    match cli::parse().command.command {
        Command::NotepadToolServe(serve) => {
            let notes = Notes::new(
                &serve.folder,
                &serve.notes,
                serve.most.unwrap_or(limits().most),
            )?;
            let options = mcp::Options {
                notes,
                from: serve.from_others,
            };
            mcp::session(
                &options,
                std::io::stdin().lock(),
                link_format::streams::protocol(),
            )?;
        }
        // A model's call, made over MCP through serve: no command line
        // reads it.
        Command::NotepadToolRemember(_) => {
            anyhow::bail!("Notepad's call is a model's, made through serve")
        }
    }
    Ok(Done::shown())
}

#[cfg(test)]
link_test_kit::program!(unit);
