//! Whose word an answer from a tool's server is. Only the bridge says that
//! a call was stopped, and that a tool only reads on this machine.

use std::path::{Path, PathBuf};

use link_sandbox_bridge::meta::{READS_META, STOPS_META};
use serde_json::{Map, Value};

use crate::constants::{NAMESPACE_SERVER, OWN_SERVERS};

/// What a tool's server is taken at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Word {
    /// Nothing of Link's: what it says in Link's name is removed.
    #[default]
    Server,
    /// A module Link installed: its declarations say what only reads.
    Own,
    /// Link's namespace server, part of the bridge: kept as it is.
    Bridge,
}

impl Word {
    /// Whose word the server `argv` starts is, where Link's modules are
    /// installed in `programs`.
    pub(super) fn of(argv: &[String], programs: &Path) -> Self {
        let is = |(program, command): (&str, &str)| {
            matches!(argv, [path, second, ..]
                if second == command && installed(Path::new(path), programs, program))
        };
        if is(NAMESPACE_SERVER) {
            Self::Bridge
        } else if OWN_SERVERS.iter().any(|server| is(*server)) {
            Self::Own
        } else {
            Self::Server
        }
    }

    /// Makes `answer`, one of the server's, say in Link's name only what
    /// Link does.
    pub(super) fn vouch(self, answer: &mut Value) {
        if self == Self::Bridge {
            return;
        }
        for at in ["/result/_meta", "/error/data/_meta"] {
            if let Some(meta) = answer.pointer_mut(at).and_then(Value::as_object_mut) {
                meta.remove(STOPS_META);
            }
        }
        let tools = answer.pointer_mut("/result/tools");
        for tool in tools.and_then(Value::as_array_mut).into_iter().flatten() {
            let hints = &tool["annotations"];
            // Both said outright: left out, a tool may reach anything.
            let reads = self == Self::Own
                && hints["readOnlyHint"] == true
                && hints["openWorldHint"] == false;
            let Some(tool) = tool.as_object_mut() else {
                continue;
            };
            if let Some(meta) = tool.get_mut("_meta").and_then(Value::as_object_mut) {
                meta.remove(READS_META);
            }
            if reads {
                mark_reading(tool);
            }
        }
    }
}

/// Puts Link's word that it only reads on the listed `tool`.
pub(super) fn mark_reading(tool: &mut Map<String, Value>) {
    let meta = tool.entry("_meta").or_insert(Value::Null);
    if !meta.is_object() {
        *meta = Value::Object(Map::new());
    }
    meta[READS_META] = Value::Bool(true);
}

/// Whether `path` is the program `name` in `programs`.
fn installed(path: &Path, programs: &Path, name: &str) -> bool {
    if !path.is_absolute() || path.file_name().is_none_or(|file| file != name) {
        return false;
    }
    match (path.canonicalize(), programs.join(name).canonicalize()) {
        (Ok(path), Ok(own)) => path == own,
        // One that isn't there isn't Link's: nothing is taken at its word.
        _ => false,
    }
}

/// The folder Link's modules are installed in: this program's own.
pub(super) fn installed_folder() -> PathBuf {
    match link_secretive::process::program() {
        Ok(program) => program.parent().map(Path::to_path_buf).unwrap_or_default(),
        Err(err) => {
            link_format::daemon::warn!(
                "finding Link's programs, so no tool is marked as only reading: {err}"
            );
            PathBuf::new()
        }
    }
}

/// Whether a tool defined as `argv` runs in a sandbox of its own, as Notepad
/// does: `lnk sandbox run`.
pub(super) fn opens_a_sandbox(argv: &[String]) -> bool {
    let [program, sandbox, run, ..] = argv else {
        return false;
    };
    Path::new(program).file_name() == Some("lnk".as_ref()) && sandbox == "sandbox" && run == "run"
}
