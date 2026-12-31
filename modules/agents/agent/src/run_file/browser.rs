//! The browser a `run` command may start on the agent's desktop, taken
//! from no folder the agent writes.
use super::*;

/// The folders the agent writes on this machine, whichever of its programs
/// writes them, laid out as `folder`: those `sandbox` names, of what it
/// sees and of yours, and its `teams`'.
pub fn written(
    sandbox: &Sandbox,
    folder: &link_agent_contract::folder::Folder,
    teams: &settings::TeamReach,
) -> Vec<PathBuf> {
    let home = link_files::home_dir();
    let (whole, names) = write_names(sandbox);
    let yours = sandbox.your_written().into_iter().map(|path| {
        // As the sandbox reads it: `~` is your home.
        match path.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None if path == "~" => home.clone(),
            None => path.into(),
        }
    });
    whole
        .then(|| folder.home.clone())
        .into_iter()
        .chain(names.iter().map(|name| folder.seen(name)))
        .chain(yours)
        .chain(teams.write.iter().cloned())
        .collect()
}

/// The sandbox's flags, the programs passed over, and the program
/// `$BROWSER` names.
pub(super) type DesktopBrowser = (Vec<String>, Vec<PathBuf>, Option<PathBuf>);

/// The sandbox's flags that let a program `run` starts open a browser on
/// the agent's desktop, inside the sandbox and drawing on its display
/// alone: the program the agent's spec names for its browser
/// (`[tool.browser] program`), and the Chromium found on `path`, the
/// agent's programs' PATH, with the launcher scripts that start it, so
/// `google-chrome <page>` works as typed. Each engine's folder, where its
/// helpers are, is allowed and read too, never a folder of the system's
/// programs, which would allow every program there. None is taken from a
/// folder of `written`, which the agent writes: a launcher there would
/// open the folder of any program it names. None when there's no browser
/// here. And the programs passed over in one of those folders, to be said
/// ([`say_passed`]).
pub(super) fn desktop_browser(
    named: Option<&str>,
    path: &str,
    written: &[PathBuf],
) -> anyhow::Result<DesktopBrowser> {
    use link_browser_tool_contract::{constants, find, written::Written};
    let written = Written::new(written)?;
    let mut passed: Vec<PathBuf> = Vec::new();
    let found = match find::find_launch_on(Some(std::ffi::OsStr::new(path)), &written) {
        Ok(launch) => {
            passed.extend(launch.passed.iter().cloned());
            Some(launch)
        }
        // A desktop with no browser here is fine: opening one says so.
        // What the search passed over is said, as it is with one.
        Err(err) => {
            if let Some(none) = err.downcast_ref::<find::NoLaunch>() {
                passed.extend(none.passed.iter().cloned());
            }
            None
        }
    };
    let engines: Vec<PathBuf> = named
        .map(std::path::PathBuf::from)
        .filter(|named| {
            let held = written.holds(named);
            if held && !passed.contains(named) {
                passed.push(named.clone());
            }
            !held
        })
        .into_iter()
        .chain(found.iter().map(|launch| launch.engine.clone()))
        .map(|engine| std::fs::canonicalize(&engine).unwrap_or(engine))
        .collect();
    let mut flags = Vec::new();
    for script in found.iter().flat_map(|launch| &launch.scripts) {
        flags.extend(["--commands.allow".into(), script.display().to_string()]);
    }
    let started = engines.first().cloned();
    for engine in engines {
        flags.extend(["--commands.allow".into(), engine.display().to_string()]);
        let Some(folder) = engine.parent() else {
            continue;
        };
        let system = constants::SYSTEM_ROOTS
            .iter()
            .any(|root| folder.starts_with(root));
        if !system {
            flags.extend(["--files.read".into(), folder.display().to_string()]);
        }
        if !constants::PROGRAM_FOLDERS
            .iter()
            .any(|f| folder == std::path::Path::new(f))
        {
            flags.extend(["--commands.allow".into(), format!("{}/", folder.display())]);
        }
    }
    Ok((flags, passed, started))
}

/// Says which programs [`desktop_browser`] passed over, if any.
pub(crate) fn say_passed(passed: &[PathBuf]) {
    if let Some(said) = link_browser_tool_contract::find::passed_over(passed) {
        link_format::aside(
            link_format::Report::warning(link_format::sentence!(
                "A browser your agent could change isn't used."
            ))
            .why(link_format::Prose::from(link_format::Sentence::adopt(
                &format!("The search for your agent's browser {said}."),
            ))),
        );
    }
}
