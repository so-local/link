//! Link Web's definition, as `lnk sandbox tool add` takes it.

use std::process::Stdio;

use link_format::{Exit, Note, Out, Prose, Report, Sentence, WithinExt, cmd, prose, sentence};
use link_secretive::Secret;

/// The variable a search service of the person's own is named in, given
/// beside its key.
pub(super) const SEARCH_URL: &str = "LNK_WEB_SEARCH_URL";

/// The variable naming which service Web searches with, where it has the
/// keys of two.
const SEARCH: &str = "LNK_WEB_SEARCH";

/// The variables Link Web reads a search key from, Brave Search's first,
/// each with its service's name in [`SEARCH`].
pub(super) const SEARCH_KEYS: [(&str, &str); 2] =
    [("BRAVE_API_KEY", "brave"), ("TAVILY_API_KEY", "tavily")];

/// Defines Web as `program` run with `argv`, with a search key and its
/// variable if one is given (`key`), and the address in [`SEARCH_URL`] when
/// that's set here. It searches with that key's service, whichever it did
/// before. Where no address is given, the sandbox keeps the address it had for
/// a key of the same service, and asks for another's.
pub(super) fn define(
    out: &mut Out,
    program: &std::path::Path,
    key: Option<&(&'static str, Secret)>,
    argv: Vec<String>,
) -> Result<(), Report> {
    let address = match key {
        Some(_) => address()?,
        None => None,
    };
    let key = key.map(|(variable, key)| (*variable, key));
    let address = address.as_ref().map(|address| (SEARCH_URL, address));
    let given: Vec<_> = key.into_iter().chain(address).collect();
    // On a pipe to `lnk sandbox tool add`, which keeps them as the tool's:
    // never in a command's arguments on the way.
    let mut add = link_core::lnk_with(given.iter().copied());
    add.args(crate::defined::adding("web"));
    // Each call the tool offers, search only with its key.
    for call in link_web_tool_contract::calls_with(key.is_some())? {
        add.args(["--add", &call]);
    }
    for (variable, _) in &given {
        add.args(["--env", variable]);
    }
    let service = SEARCH_KEYS
        .iter()
        .find(|(variable, _)| given.iter().any(|(name, _)| name == variable));
    if let Some((_, service)) = service {
        add.args(["--env", &format!("{SEARCH}={service}")]);
    }
    add.arg("--").arg(program).args(argv);
    // What it asks and keeps is said in this terminal.
    if out.can_ask() {
        add.stdin(Stdio::inherit()).stderr(Stdio::inherit());
    }
    let output = add.output().within("running lnk sandbox tool add web")?;
    let said = String::from_utf8_lossy(&output.stderr);
    let adopted = |said: &str| {
        let said = link_format::clean(said.trim());
        (!said.is_empty()).then(|| Sentence::adopt(&said))
    };
    if output.status.success() {
        if let Some(said) = adopted(&said) {
            out.now(Note(said));
        }
        return Ok(());
    }
    let failed = Report::error(sentence!("Adding the tool web failed."));
    let because = |report: Report, said: Option<Sentence>| match said {
        Some(said) => report.why(Prose::from(said)),
        None => report, // said in this terminal
    };
    if output.status.code() != Some(i32::from(Exit::Usage.code())) {
        return Err(because(failed, adopted(&said)));
    }
    // It had a question, and no one to answer it: which, in its first
    // line, and here's how from this command.
    let asked = said.trim().lines().next().unwrap_or_default();
    let asked = asked.trim_start_matches(|c: char| !c.is_alphanumeric());
    let failed = because(failed, adopted(asked))
        .exit(Exit::Usage)
        .next(
            cmd!("lnk agent tool add web"),
            "with LNK_WEB_SEARCH_URL set to where the key goes",
        )
        .next(
            cmd!("lnk sandbox tool remove web"),
            "first, for the provider's own address",
        );
    Err(failed)
}

/// The address [`SEARCH_URL`] gives, if it's set. Empty or unreadable, it
/// was lost on the way, and the key would go to the provider instead.
fn address() -> Result<Option<Secret>, Report> {
    let Some(address) = std::env::var_os(SEARCH_URL) else {
        return Ok(None);
    };
    match address.into_string() {
        Ok(address) if !address.trim().is_empty() => Ok(Some(Secret::from(address))),
        _ => Err(
            Report::error(sentence!("LNK_WEB_SEARCH_URL is empty, or isn't text."))
                .why(prose!(
                    "Set it to your search service's address, or unset it."
                ))
                .exit(Exit::Usage)
                .next(cmd!("lnk agent tool add web"), "then add Web again"),
        ),
    }
}
