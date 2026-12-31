//! What a service is handed of its starter's variables; what it was given by
//! the job it was started with, read back from where its manager keeps it;
//! and the services kept here.

use std::collections::BTreeMap;

use super::*;

/// `systemd-run`'s `--setenv` for each variable of this process a unit of
/// Link's started with it is handed: `PATH`, `LANG`, where Link's folders
/// are ([`places`]) and Link's own (`LNK_*`), but for one naming a
/// secret (a token, key, password). By name only, so systemd-run takes
/// each value from its own environment and none is on its command line
/// for `ps` to show.
pub fn setenv_args() -> Vec<String> {
    std::env::vars_os()
        .filter_map(|(key, _)| key.into_string().ok())
        .filter(|key| handed_on(key))
        .map(|key| format!("--setenv={key}"))
        .collect()
}

/// Whether `key` says who called this run, which the service's later ones
/// weren't.
fn of_this_call(key: &str) -> bool {
    key.starts_with("LNK_SANDBOX_CALLER") || key == "LNK_SANDBOX_TOOL"
}

/// Whether variable `key` says where this user's folders of Link's are:
/// one a service of Link's needs to look where the command that starts it
/// does, since a service manager gives its own, or on a Mac none.
pub fn places(key: &str) -> bool {
    matches!(key, "HOME" | "XDG_CONFIG_HOME" | "XDG_RUNTIME_DIR")
}

/// Whether variable `key` is handed to a unit ([`setenv_args`]).
pub(crate) fn handed_on(key: &str) -> bool {
    let secret = ["TOKEN", "SECRET", "KEY", "PASS"]
        .iter()
        .any(|word| key.contains(word));
    matches!(key, "PATH" | "LANG")
        || places(key)
        || (key.starts_with("LNK_") && !secret && !of_this_call(key))
}

/// What the service this process is in was given as `variable` by the job
/// it was started with: `parents` are the processes this one came from.
/// None where it's in none, or that was given none.
#[cfg_attr(
    not(target_os = "linux"),
    expect(
        unused_variables,
        reason = "only a detached service is told by its processes"
    )
)]
pub(crate) fn given_around(parents: &[u32], variable: &str) -> anyhow::Result<Option<String>> {
    if cfg!(target_os = "macos") {
        // launchd names a job to all it runs.
        let Some(label) = std::env::var("XPC_SERVICE_NAME")
            .ok()
            .filter(|label| label.starts_with("link."))
        else {
            return Ok(None);
        };
        let read = link_secretive::process::command("/usr/bin/plutil")
            .args(["-extract", &format!("EnvironmentVariables.{variable}")])
            .args(["raw", "-o", "-"])
            .arg(plist_path_of(&label))
            .output()
            .context("running plutil")?;
        let said = String::from_utf8_lossy(&read.stdout);
        return Ok(read
            .status
            .success()
            .then(|| said.trim_end_matches('\n').to_string()));
    }
    #[cfg(target_os = "linux")]
    if let Some(given) = detached::given_to(parents, variable)? {
        return Ok(Some(given));
    }
    let Some(unit) = crate::apart::service_of(std::process::id())? else {
        return Ok(None);
    };
    let path = unit_path_of(&unit);
    match std::fs::read_to_string(&path) {
        Ok(text) => Ok(given(&text, variable)),
        Err(why) if why.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(why) => Err(why).with_context(|| format!("reading {}", path.display())),
    }
}

/// What the unit `text` gives its program as `variable`, as [`unit`]
/// wrote it.
fn given(text: &str, variable: &str) -> Option<String> {
    let start = format!("Environment=\"{variable}=");
    let line = text.lines().find_map(|line| line.strip_prefix(&start))?;
    let mut value = String::new();
    let mut quoted = line.strip_suffix('"')?.chars();
    while let Some(next) = quoted.next() {
        // Each of these was doubled, or put behind a backslash.
        value.push(match next {
            '\\' | '%' => quoted.next()?,
            next => next,
        });
    }
    Some(value)
}

/// The log the unit or launchd job `text` says, as either was written.
fn log_of(text: &str) -> Option<PathBuf> {
    if let Some(log) = text
        .lines()
        .find_map(|line| line.strip_prefix("StandardOutput=append:"))
    {
        return Some(log.replace("%%", "%").into());
    }
    let (_, after) = text.split_once("<key>StandardOutPath</key>")?;
    let (_, log) = after.split_once("<string>")?;
    let (log, _) = log.split_once("</string>")?;
    let log = log.replace("&lt;", "<").replace("&gt;", ">");
    Some(log.replace("&quot;", "\"").replace("&amp;", "&").into())
}

/// Each service of this user's kept here whose name starts with `start`, a
/// launchd label on a Mac and a unit elsewhere, and where its log is, if
/// what's kept of it says: what tells whose it is where nothing else does.
pub fn kept(start: &str) -> anyhow::Result<BTreeMap<String, Option<PathBuf>>> {
    let mut kept = BTreeMap::new();
    let (folder, ending) = match cfg!(target_os = "macos") {
        true => (plist_path_of(start), ".plist"),
        false => (unit_path_of(start), ""),
    };
    let folder = folder.parent().context("a service's file has a folder")?;
    for name in names(folder)? {
        let Some(service) = name.strip_suffix(ending).filter(|s| s.starts_with(start)) else {
            continue;
        };
        let path = folder.join(&name);
        match std::fs::read_to_string(&path) {
            Ok(text) => drop(kept.insert(service.to_string(), log_of(&text))),
            // Stopped since the folder was listed.
            Err(why) if why.kind() == std::io::ErrorKind::NotFound => {}
            Err(why) => return Err(why).with_context(|| format!("reading {}", path.display())),
        }
    }
    #[cfg(target_os = "linux")]
    for (unit, log) in detached::kept(start)? {
        kept.entry(unit).or_insert(log);
    }
    Ok(kept)
}

/// The names in `folder`; none where there's no such folder.
pub(super) fn names(folder: &Path) -> anyhow::Result<Vec<String>> {
    let listing = || format!("listing {}", folder.display());
    let entries = match std::fs::read_dir(folder) {
        Err(why) if why.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries.with_context(listing)?,
    };
    let mut names = Vec::new();
    for entry in entries {
        // One that isn't text is none of Link's.
        names.extend(entry.with_context(listing)?.file_name().into_string());
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a unit was given reads back from it as it was.
    #[test]
    fn a_variable_reads_back_from_its_unit() {
        let odd = r#"{"HTTPS_PROXY":"http://a%40b:c\\\\d$e@proxy"}"#;
        let job = Job {
            argv: vec!["/bin/true".into()],
            env: BTreeMap::from([("NET".into(), odd.into()), ("NETWORK".into(), "x".into())]),
            workdir: "/".into(),
            log: "/log".into(),
        };
        assert_eq!(given(&unit(&job), "NET").as_deref(), Some(odd));
        assert_eq!(given(&unit(&job), "OTHER"), None);
        let job = Job {
            log: "/odd <&> \"100%\"/agent.log".into(),
            ..job
        };
        for text in [unit(&job), unit_once(&job), plist("link.odd", &job)] {
            assert_eq!(log_of(&text), Some(job.log.clone()), "{text}");
        }
    }
}
