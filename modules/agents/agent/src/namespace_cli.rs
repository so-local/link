//! CLI request parsing for the agent’s action namespaces.
use anyhow::ensure;
use link_agent::cli::Command;
use link_format::WithinExt;
use link_sandbox_client::routes::TOOL_MESSAGE_MAX;

pub(crate) fn read(request: &Option<String>) -> anyhow::Result<serde_json::Value> {
    use std::io::Read;
    let mut bytes = Vec::new();
    match request {
        Some(path) => {
            // Named by its path, on the machine that reads it: the one the
            // command runs on.
            std::fs::File::open(path)
                .and_then(|file| {
                    file.take(TOOL_MESSAGE_MAX as u64 + 1)
                        .read_to_end(&mut bytes)
                })
                .within(format!("reading --request {path} on this machine"))?;
        }
        None => {
            if !std::io::IsTerminal::is_terminal(&std::io::stdin()) {
                std::io::stdin()
                    .take(TOOL_MESSAGE_MAX as u64 + 1)
                    .read_to_end(&mut bytes)?;
            }
        }
    }
    ensure!(bytes.len() <= TOOL_MESSAGE_MAX, "request too large");
    if bytes.is_empty() {
        Ok(serde_json::json!({}))
    } else {
        Ok(serde_json::from_slice(&bytes)?)
    }
}

/// What `command` asks its route `path` with: its `--request`, else what's
/// piped to it. Its stdin is left alone where the route takes nothing, so a
/// pipe nothing is ever written to holds it up no more than a terminal.
pub(crate) fn asked(
    command: &Command,
    path: &str,
    request: &Option<String>,
) -> anyhow::Result<serde_json::Value> {
    match request.is_none() && takes_nothing(command, path) {
        true => Ok(serde_json::json!({})),
        false => read(request),
    }
}

/// Whether `command`, whose route is `path`, has nothing to be asked with.
/// `model status` names no model, though the `model show` it reads may.
fn takes_nothing(command: &Command, path: &str) -> bool {
    matches!(command, Command::ModelStatus(_)) || matches!(path, "model list" | "model usage")
}

/// The route a command that forwards a request calls, by its path
/// (`task run`), and the request's file.
pub(crate) fn command(command: &Command) -> Option<(String, &Option<String>)> {
    macro_rules! routes {
        ($($variant:ident => $path:literal),+ $(,)?) => {
            match command {
                // A person's `notepad show` is read here: only its answer
                // for a program, `--json` or `--request`, is the route's.
                Command::NotepadShow(args) if !args.json && args.request.is_none() => None,
                $(Command::$variant(args) => Some(($path.to_string(), &args.request)),)+
                _ => None,
            }
        };
    }
    routes!(
        TaskRun => "task run",
        TaskList => "task list",
        TaskRead => "task read",
        TaskStop => "task stop",
        TaskAgent => "task agent",
        CronCreate => "cron create",
        CronDelete => "cron delete",
        CronList => "cron list",
        FileRead => "file read",
        FileWrite => "file write",
        FileEdit => "file edit",
        FileGlob => "file glob",
        FileGrep => "file grep",
        FileDefinition => "file definition",
        FileReferences => "file references",
        FileDiagnostics => "file diagnostics",
        WebFetch => "web fetch",
        WebSearch => "web search",
        BrowserOpen => "browser open",
        BrowserRead => "browser read",
        BrowserClick => "browser click",
        BrowserType => "browser type",
        BrowserSelect => "browser select",
        BrowserScroll => "browser scroll",
        BrowserScreenshot => "browser screenshot",
        BrowserClose => "browser close",
        DesktopScreenshot => "desktop screenshot",
        DesktopClick => "desktop click",
        DesktopType => "desktop type",
        DesktopKey => "desktop key",
        DesktopScroll => "desktop scroll",
        DesktopDrag => "desktop drag",
        ModelShow => "model show",
        ModelList => "model list",
        // Whether the model is ready: what its show says of its endpoint.
        ModelStatus => "model show",
        ModelChat => "model chat",
        ModelEmbed => "model embed",
        ModelTranscribe => "model transcribe",
        ModelCount => "model count",
        ModelUsage => "model usage",
        ModelContext => "model context",
        NotepadShow => "notepad show",
    )
}

/// The agent `named` and where it went, for a namespace's `command`
/// (`cron list`, `task list`), or the list of its questions, about an agent
/// that moved to a box: run there, where its tools and what it asks are, as
/// `chat send` is. None for any other.
pub(crate) fn on_a_box<'a>(
    command: &Command,
    named: Option<&'a str>,
) -> anyhow::Result<Option<(&'a str, link_agent::moved::Note)>> {
    let asks = matches!(command, Command::QuestionList(_));
    let Some(name) = named.filter(|_| asks || self::command(command).is_some()) else {
        return Ok(None);
    };
    if link_agent::settings::Settings::path_of(name).exists() {
        return Ok(None);
    }
    let note = link_agent::moved::of_name(name)?.filter(|note| !note.to.cloud);
    Ok(note.map(|note| (name, note)))
}

#[cfg(test)]
mod tests {
    /// A request file that isn't there is refused by its path, so a
    /// person sees which file it read, never a bare "No such file".
    #[test]
    fn a_missing_request_file_is_named() {
        let dir = link_test_kit::TempDir::new("missing-request");
        let path = dir.join("list.json");
        let err = super::read(&Some(path.display().to_string())).unwrap_err();
        let said = format!("{err:#}");
        assert!(said.contains(&path.display().to_string()), "{said}");
    }
}
