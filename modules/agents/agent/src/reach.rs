//! What an agent may reach from its sandbox at this moment: the one place
//! that says so. The sandbox's bridge asks it at each call of a tool
//! ([`link_sandbox_client::grants`]), and the agent's action bridge at
//! each action. It reads the agent's spec and its sandbox file as they
//! are, never as its last start had them, so a tool turned off is refused
//! at the next call, and one turned on again answers.

use anyhow::ensure;
use link_agent::grants::Grants;
use link_agent::sandbox_file;
use link_agent::settings::Settings;
use link_agent_contract::agent_sandbox::Route;
use link_files::fs::Look;
use link_files::layout::{Hidden, Root};
use link_sandbox_client::grants::{Authority, Current};

use crate::{confine, mcp_tool, namespaces, notepad, screens, tools};
use link_agent::constants::READS;

/// Who makes an action's call, as its namespace is told it, so it asks as
/// that sandbox and checks the call again once you've answered.
pub(crate) struct Calling {
    /// The sandbox it comes from.
    pub(crate) sandbox: String,
    /// The agent's ID.
    pub(crate) id: String,
    /// Which of its starts proved the call
    /// ([`link_interactions::turns::name_of_start`]).
    pub(crate) start: String,
    /// The tool the agent is granted it as.
    pub(crate) granted: String,
    /// Whether only a harness that vouches for its calls could make it, as
    /// its route says.
    pub(crate) vouches: bool,
}

/// What `of` makes of the settings of agent `name`, whose ID is `id`, all
/// from one state of the files that say what it may reach: where Link's
/// are, who the agent is, its settings, its grants, the harnesses' and the
/// teams'. Read again when one changed meanwhile, and refused when they
/// keep changing ([`READS`]) or one can't be read. Nothing is written.
pub(crate) fn settled<T>(
    name: &str,
    id: &str,
    of: impl Fn(&Settings) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let look = || -> anyhow::Result<Vec<Look>> {
        let map = Hidden::Map.at_default(&Root::Hidden.try_path()?);
        let mut looks = vec![Look::at(&map)];
        // A map that can't be read is never taken for the defaults:
        // another folder's agents would answer.
        link_files::try_link_dir()?;
        let mut files = link_agent::settings::team_paths()?;
        files.extend(link_agent::grants::paths()?);
        files.extend([
            link_agent::settings::records::identity_path(name),
            Settings::path_of(name),
            sandbox_file::path(name),
        ]);
        looks.extend(files.iter().map(|file| Look::at(file)));
        Ok(looks)
    };
    let read = || {
        let settings = Settings::load_to_answer(name)?;
        ensure!(settings.key() == id, "caller is another agent");
        of(&settings)
    };
    unchanged(look, read)?.ok_or_else(|| {
        let name = link_format::clean(name);
        Refused(format!(
            "{name}'s settings kept changing as they were read: try again"
        ))
        .into()
    })
}

/// What `read` gives, or its error, once `look` says the same before and
/// after it: none when it never did, in [`READS`] times.
fn unchanged<S: PartialEq, T>(
    look: impl Fn() -> anyhow::Result<S>,
    read: impl Fn() -> anyhow::Result<T>,
) -> anyhow::Result<Option<T>> {
    for _ in 0..READS {
        let before = look()?;
        let made = read();
        if look()? == before {
            return made.map(Some);
        }
    }
    Ok(None)
}

/// What agent `settings` may reach now from `sandbox`.
pub(crate) fn now(settings: &Settings, sandbox: &str) -> anyhow::Result<Current> {
    let harness = harness_in(settings, sandbox);
    let spec = settings.spec()?;
    // Each read once, so the answer is of one state of them, and one that
    // can't be read refuses the call.
    let sandbox = sandbox_file::load(&settings.name)?;
    let granted = settings.spec_with(&sandbox, &Grants::load(&harness)?, Route::Direct);
    let own = granted.tools.and_then(|t| t.names).unwrap_or_default();
    let mut tools = own.clone();
    let mut without = Vec::new();
    let mut may = |tool: String| {
        if !tools.contains(&tool) {
            tools.push(tool);
        }
    };
    settings.memory_tool().into_iter().for_each(&mut may);
    for (name, tool) in screens::handed(settings)
        .into_iter()
        .chain(notepad::handed(settings))
        .chain(mcp_tool::handed(settings, &spec))
    {
        if tools::switched_on(settings, &spec, &sandbox, &name) {
            may(tool);
        }
    }
    for (_, tool) in confine::team_tools(settings, &sandbox) {
        may(tool);
    }
    for (namespace, tool) in namespaces::handed(settings) {
        let calls = namespaces::calls(settings, &spec, &sandbox, &own, &namespace)?;
        // None left: the namespace itself is taken.
        if calls.iter().any(|call| call.on) {
            without.extend(
                calls
                    .into_iter()
                    .filter(|call| !call.on)
                    .map(|call| format!("{tool}.{}", call.name)),
            );
            may(tool);
        }
    }
    let browser = granted.browser.and_then(|browser| browser.hosts);
    Ok(Current {
        tools,
        browser,
        without,
    })
}

/// Refuses action `path` (`web fetch`), called from `sandbox` with `key`,
/// unless agent `name`, whose ID is `id`, may take it now ([`settled`]). Who
/// calls, for the namespace serving it:
/// none for a read of the agent's own context, which no namespace does.
pub(crate) fn action(
    name: &str,
    id: &str,
    sandbox: &str,
    key: &link_secretive::Secret,
    path: &str,
) -> anyhow::Result<Option<Calling>> {
    settled(name, id, |settings| permitted(settings, sandbox, key, path))
}

/// [`action`], by agent `settings`.
fn permitted(
    settings: &Settings,
    sandbox: &str,
    key: &link_secretive::Secret,
    path: &str,
) -> anyhow::Result<Option<Calling>> {
    let refused = || {
        Refused(format!(
            "{path} isn't an action this sandbox is granted now"
        ))
    };
    match path {
        "agent show" | "tool list" => return Ok(None),
        "notepad show" => {
            ensure!(
                tools::switched_on(
                    settings,
                    &settings.spec()?,
                    &sandbox_file::load(&settings.name)?,
                    notepad::NAME
                ),
                refused()
            );
            return Ok(None);
        }
        _ => {}
    }
    let (namespace, name) = path.split_once(' ').ok_or_else(refused)?;
    let granted = namespaces::granted_as(settings, namespace, name)?.ok_or_else(refused)?;
    let authority = Authority::Agent(now(settings, sandbox)?);
    ensure!(
        authority.tool(&granted, std::slice::from_ref(&granted)) && authority.call(&granted, name),
        refused()
    );
    Ok(Some(Calling {
        sandbox: sandbox.to_string(),
        id: settings.key(),
        start: link_interactions::turns::name_of_start(key),
        granted,
        vouches: false,
    }))
}

/// Why an action isn't taken now, in words its caller is told.
#[derive(Debug)]
pub(crate) struct Refused(String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refused {}

/// The harness `sandbox` is of, for agent `settings`. A sandbox is
/// `<agent>-<harness>`, a step's profile adding `-<step>`: its harness is
/// the longest of those that is the agent's own or one with grants here,
/// else the agent's own.
fn harness_in(settings: &Settings, sandbox: &str) -> String {
    let own = settings.harness();
    sandbox
        .strip_prefix(&format!("{}-", settings.name))
        .and_then(|rest| harness_of(rest, own))
        .unwrap_or_else(|| own.to_string())
}

/// Of a sandbox's name past its agent's (`claude`, `claude-run`), the
/// harness it's of: the longest leading part that is `own` or a harness
/// with grants here.
fn harness_of(rest: &str, own: &str) -> Option<String> {
    let mut candidate = rest;
    loop {
        if candidate == own || link_agent::grants::exists(candidate) {
            return Some(candidate.to_string());
        }
        candidate = candidate.rsplit_once('-')?.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Files that change as they're read are read again: what's answered,
    /// or refused, is of one state of them, and none that never rests.
    #[test]
    fn an_answer_is_of_one_state_of_the_files() {
        let answered = |changes: usize| {
            let (state, reads) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
            let read = || {
                let seen = state.get();
                reads.set(reads.get() + 1);
                if reads.get() <= changes {
                    state.set(seen + 1);
                }
                ensure!(seen == changes, "read half of a change");
                Ok(seen)
            };
            (unchanged(|| Ok(state.get()), read).unwrap(), reads.get())
        };
        assert_eq!(answered(0), (Some(0), 1));
        assert_eq!(answered(READS - 1), (Some(READS - 1), READS));
        assert_eq!(answered(READS), (None, READS));
        let refused = unchanged(|| Ok(0), || -> anyhow::Result<()> { anyhow::bail!("no") });
        assert_eq!(refused.unwrap_err().to_string(), "no");
    }

    /// Each file that says what an agent may reach, changed as it's read,
    /// has the answer read again, and a caller of another ID gets none.
    #[test]
    fn every_file_an_answer_is_of_is_watched_as_its_read() {
        let _config = crate::tests::own_config();
        use link_agent::settings::{records, teams_dir};
        const NAME: &str = "watched-as-read";
        const ID: &str = "a1b2c3d4e5f6";
        let hidden = Root::Hidden.try_path().unwrap();
        link_files::layout::map::pin(&link_files::try_home_dir().unwrap(), &hidden).unwrap();
        let write = |file: &std::path::Path, text: &str| {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            // Whole at once: the map is every test's here, and one beside
            // this never finds it half written.
            link_files::write_private(file, text.as_bytes()).unwrap();
        };
        let identity = records::identity_path(NAME);
        link_agent_contract::testing::write_agent(
            &link_files::try_home_dir().unwrap(),
            NAME,
            &format!("id = 'agent:{ID}'\nharness = 'link'\n"),
        );
        write(&sandbox_file::path(NAME), "");
        let reads = |during: &dyn Fn()| {
            let reads = std::cell::Cell::new(0);
            settled(NAME, ID, |_| {
                reads.set(reads.get() + 1);
                if reads.get() == 1 {
                    during();
                }
                Ok(())
            })
            .unwrap();
            reads.get()
        };
        assert_eq!(reads(&|| ()), 1);
        for file in [
            Hidden::Map.at_default(&hidden),
            identity,
            Settings::path_of(NAME),
            sandbox_file::path(NAME),
            link_agent::grants::path("watched").unwrap(),
            teams_dir().join("watched-as-read.toml"),
        ] {
            let was = std::fs::read_to_string(&file).unwrap_or_default();
            // What's written to the map reads as one.
            let now = match was.is_empty() && file.ends_with(Hidden::Map.relative()) {
                true => "schema = 1\n".to_string(),
                false => format!("{was}\n"),
            };
            assert_eq!(reads(&|| write(&file, &now)), 2, "{}", file.display());
            if was.is_empty() && !file.starts_with(Settings::path_of(NAME).parent().unwrap()) {
                std::fs::remove_file(&file).unwrap();
            }
        }
        let other = settled(NAME, "b1b2c3d4e5f6", |_| Ok(())).unwrap_err();
        assert_eq!(other.to_string(), "caller is another agent");
    }

    /// A step's sandbox (`claude-run`) is of its agent's own harness.
    #[test]
    fn a_steps_sandbox_is_of_its_harness() {
        assert_eq!(harness_of("claude", "claude").as_deref(), Some("claude"));
        assert_eq!(
            harness_of("claude-run", "claude").as_deref(),
            Some("claude")
        );
        assert_eq!(
            harness_of("my-harness-setup", "my-harness").as_deref(),
            Some("my-harness")
        );
    }
}
