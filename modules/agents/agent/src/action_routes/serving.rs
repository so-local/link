//! The namespace server one action's call starts, told whose call it is,
//! and asked to end once nobody waits for it.

use std::path::Path;

use link_agent_contract::action_registry::Caller;
use link_format::WithinExt;

use crate::reach::Calling;

/// The variable naming the sandbox a namespace serves, the sandbox
/// module's: a namespace called by a model serves only a sandbox it names.
const SANDBOX_CALLER: &str = "LNK_SANDBOX_CALLER";
/// The variables naming whose that sandbox's calls are, by ID, which of its
/// starts made them, and the tool they're granted as, the sandbox module's: a
/// namespace told them holds each call to its turn, and checks what the
/// caller may reach again once you've answered a question.
const SANDBOX_CALLER_ID: &str = "LNK_SANDBOX_CALLER_ID";
const SANDBOX_CALLER_START: &str = "LNK_SANDBOX_CALLER_START";
const SANDBOX_TOOL: &str = "LNK_SANDBOX_TOOL";

/// The sandbox module `program` serving the namespace `file` for one
/// call by `caller`, `calling`'s when a sandbox makes it.
pub(super) fn command(
    program: &Path,
    file: &Path,
    caller: Caller,
    calling: Option<&Calling>,
) -> std::process::Command {
    let by = match caller {
        Caller::Owner => "owner",
        Caller::Agent | Caller::Program | Caller::Trigger => "model",
    };
    let mut command = link_secretive::process::command(program);
    if let Some(calling) = calling {
        command
            .env(SANDBOX_CALLER, &calling.sandbox)
            .env(SANDBOX_CALLER_ID, &calling.id)
            .env(SANDBOX_CALLER_START, &calling.start)
            .env(SANDBOX_TOOL, &calling.granted);
    }
    command.arg("mcp-namespace").arg(file).args(["--by", by]);
    // The agent's own tool passes on a call its sandbox's bridge held to
    // its turn. Any other the namespace holds itself.
    if caller == Caller::Agent {
        command.arg("--held");
    }
    if calling.is_some_and(|calling| calling.vouches) {
        command.arg("--vouches");
    }
    command
}

/// A namespace's program serving one call: left before its answer (the
/// caller gone, or its time run out), it's asked to end, which closes the
/// question it waits on, and killed only if it doesn't.
pub(super) struct Serving(Option<tokio::process::Child>);

impl Serving {
    pub(super) fn of(child: tokio::process::Child) -> Self {
        Self(Some(child))
    }

    /// Its program ended by itself, and was reaped.
    pub(super) fn ended(&mut self) {
        self.0 = None;
    }

    pub(super) fn child(&mut self) -> anyhow::Result<&mut tokio::process::Child> {
        self.0.as_mut().within("namespace program")
    }
}

impl Drop for Serving {
    fn drop(&mut self) {
        let Some(mut child) = self.0.take() else {
            return;
        };
        let Some(pid) = child.id().and_then(|pid| libc::pid_t::try_from(pid).ok()) else {
            return;
        };
        // SAFETY: this process's own child, not reaped yet.
        unsafe { libc::kill(pid, libc::SIGTERM) };
        tokio::spawn(async move {
            if tokio::time::timeout(link_agent::constants::NAMESPACE_END, child.wait())
                .await
                .is_err()
            {
                link_format::daemon::warn!("a namespace didn't end when asked, so it's killed");
            }
            // Dropped, it's killed if it still runs.
            drop(child);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A route's call names its sandbox to the namespace, which serves a
    /// model's call only for a sandbox it's told; the owner's names none.
    #[test]
    fn a_routes_namespace_is_told_its_calling_sandbox() {
        let told = |caller, calling: Option<&Calling>| {
            let command = command(
                Path::new("lnk-sandbox"),
                Path::new("namespace-task.json"),
                caller,
                calling,
            );
            let args: Vec<String> = command
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect();
            let variables = [
                SANDBOX_CALLER,
                SANDBOX_CALLER_ID,
                SANDBOX_CALLER_START,
                SANDBOX_TOOL,
            ];
            let named = variables.map(|variable| {
                command
                    .get_envs()
                    .find(|(name, _)| *name == variable)
                    .and_then(|(_, value)| value.map(|v| v.to_string_lossy().into_owned()))
            });
            (args, named)
        };
        let calling = Calling {
            sandbox: "main-link".into(),
            id: "a1b2c3d4e5f6".into(),
            start: "0a1b".into(),
            granted: "namespace-task-a1b2c3d4e5f6".into(),
            vouches: false,
        };
        let (args, named) = told(Caller::Program, Some(&calling));
        assert_eq!(
            args,
            ["mcp-namespace", "namespace-task.json", "--by", "model"]
        );
        assert_eq!(
            named,
            [
                "main-link",
                "a1b2c3d4e5f6",
                "0a1b",
                "namespace-task-a1b2c3d4e5f6"
            ]
            .map(|value| Some(value.to_string()))
        );
        let vouched = Calling {
            vouches: true,
            ..calling
        };
        let (args, _) = told(Caller::Program, Some(&vouched));
        assert_eq!(args.last().unwrap(), "--vouches");
        let (args, named) = told(Caller::Owner, None);
        assert_eq!(
            args,
            ["mcp-namespace", "namespace-task.json", "--by", "owner"]
        );
        assert_eq!(named, [None, None, None, None]);
        // Only a tool's own call was held to its turn before.
        let (args, _) = told(Caller::Agent, None);
        assert_eq!(args.last().unwrap(), "--held");
    }
}
