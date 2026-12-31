//! `~/Link/Safe/Agents/<agent>/sandbox.toml`: what you grant an agent,
//! whichever harness runs it (`lnk agent permission add`, `deny`, or `lnk agent
//! start --sandbox`), a sandbox's spec in the agent's own terms
//! ([`link_agent_contract::agent_sandbox`]).
//!
//! It's one of two layers. This one is yours and follows the agent from
//! harness to harness, so a switch never asks for it again. The other is
//! each harness's ([`crate::grants`]): only what that harness said it
//! needs, held while it runs, never given to another.

use crate::constants::{REPOS_DEEP, REPOS_LOOKED};
use link_format::{Report, WithinExt};
use std::path::{Path, PathBuf};

use link_sandbox_contract::spec::Os;

pub use link_agent_contract::agent_sandbox::AgentSandbox as Sandbox;
pub use link_agent_contract::agent_sandbox::LINKS_OWN_TOOLS;

use crate::settings::configuration_of;

/// A tool's name you may grant an agent, or why not: as every sandbox
/// file is checked, and never one of an agent's own by an ID this
/// machine knows, whatever letters it has.
pub fn check_tool(tool: &str) -> anyhow::Result<()> {
    use link_agent_contract::agent_sandbox;
    agent_sandbox::check_tool(tool)?;
    match agent_sandbox::owner_named(tool) {
        Some(id) if crate::settings::ids::AGENTS.knows(id)? => Err(agent_sandbox::owned(tool)),
        _ => Ok(()),
    }
}

/// The PATH a `[commands]` name is found on, by `run` and the harness
/// alike, and its programs are looked for on at a start: the system's,
/// and on a Mac Homebrew's.
pub const PATH: &str = match cfg!(target_os = "macos") {
    true => "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin",
    false => "/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin",
};

/// Agent `agent`'s file.
pub fn path(agent: &str) -> PathBuf {
    configuration_of(agent).join("sandbox.toml")
}

/// Agent `agent`'s, closed without a file; an error for a file it can't
/// read.
pub fn load(agent: &str) -> anyhow::Result<Sandbox> {
    load_at(&path(agent))
}

fn load_at(path: &Path) -> anyhow::Result<Sandbox> {
    let Some(read) =
        link_files::fs::read_control_optional(path, link_spec::MAX_BYTES, "an agent's grants'")?
    else {
        return Ok(Sandbox::none());
    };
    let text = read.text;
    Sandbox::parse(&text).within(format!("in {}", path.display()))
}

/// [`load`], or for a file it can't read, none at all (no network,
/// nothing more): a start reads it with [`load`] first, and fails there.
pub fn of(agent: &str) -> Sandbox {
    load(agent).unwrap_or_else(|_| Sandbox::none())
}

/// Agent `agent`'s file as [`load`] `read` it, or for one it couldn't,
/// said on stderr and taken as none at all, so `deny` and `allow` still
/// work and write it anew, never wider than it was.
pub fn or_warn(agent: &str, read: anyhow::Result<Sandbox>) -> Sandbox {
    match read {
        Ok(sandbox) => sandbox,
        Err(err) => {
            link_format::aside(
                link_format::Report::warning(link_format::sentence!(
                    "{}'s grants can't be read.",
                    link_format::Name::new("agent", agent)
                ))
                .why(link_format::Sentence::adopt(&format!(
                    "{err:#}. They are taken as nothing beyond its harness's home, and allow \
                     and deny write them anew."
                ))),
            );
            Sandbox::none()
        }
    }
}

/// Where a write of agent `agent`'s file is locked: this machine's
/// records of it, never its settings' folder, which holds only its state.
fn lock(agent: &str) -> PathBuf {
    crate::settings::config_of(agent).join("sandbox")
}

/// Changes agent `agent`'s file as `change` says, given it as it is now:
/// read, changed and saved under its lock. `saving` is told what it was,
/// where it could be read, and what it will be, and may still refuse.
/// Where the agent may lose by it, [`crate::settings::Settings::regrant`]
/// calls this.
pub fn change<T, E: From<anyhow::Error>>(
    agent: &str,
    change: impl FnOnce(anyhow::Result<Sandbox>) -> Result<(Option<Sandbox>, T), E>,
    saving: impl FnOnce(Option<&Sandbox>, &Sandbox) -> anyhow::Result<()>,
) -> Result<T, E> {
    let _lock = link_files::lock_of(&lock(agent))?;
    let read = load(agent);
    let before = read.as_ref().ok().cloned();
    let (after, said) = change(read)?;
    if let Some(after) = after {
        saving(before.as_ref(), &after)?;
        save_unlocked(agent, &after)?;
    }
    Ok(said)
}

/// Writes `sandbox`, a whole file from elsewhere, as agent `agent`'s, only
/// the user's: a change to the one it has is [`change`]'s.
pub fn replace(agent: &str, sandbox: &Sandbox) -> anyhow::Result<()> {
    let _lock = link_files::lock_of(&lock(agent))?;
    save_unlocked(agent, sandbox)
}

/// A reviewed change commits only against the same current grants, under the writer's lock.
pub fn save_if(
    agent: &str,
    expected: &Sandbox,
    replacement: &Sandbox,
    before: impl FnOnce() -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let _lock = link_files::lock_of(&lock(agent))?;
    anyhow::ensure!(
        load(agent)? == *expected,
        "the sandbox permissions changed while asking; review the new proposal"
    );
    before()?;
    save_unlocked(agent, replacement)
}

fn save_unlocked(agent: &str, sandbox: &Sandbox) -> anyhow::Result<()> {
    let path = path(agent);
    link_files::create_private_dir(&configuration_of(agent))
        .within(format!("creating {}", configuration_of(agent).display()))?;
    link_files::write_private(&path, sandbox.text(agent)?.as_bytes())
        .within(format!("writing {}", path.display()))
}

/// A new agent gets Link's defaults written out, an explicit file: only
/// a deleted one is taken, and recreated, closed.
pub fn initialize(agent: &str) -> anyhow::Result<bool> {
    write_missing(agent, &Sandbox::link())
}

/// `grants`, or Link's defaults, written out for an agent with no settings
/// here yet, in place of any file there. That one is what a delete or a
/// move cut short left, another agent's, or one a person put there, and
/// nothing tells which: it's never taken, and kept in this machine's
/// records of the agent, saying how to give it.
pub fn begin(agent: &str, grants: Option<Sandbox>) -> anyhow::Result<()> {
    let wanted = grants.unwrap_or_else(Sandbox::link);
    if write_missing(agent, &wanted)? || load(agent).is_ok_and(|there| there == wanted) {
        return Ok(());
    }
    let there = path(agent);
    let records = crate::settings::config_of(agent);
    link_files::create_private_dir(&records).within(format!("creating {}", records.display()))?;
    let kept = (1..)
        .map(|number| match number {
            1 => records.join("sandbox-before.toml"),
            _ => records.join(format!("sandbox-before-{number}.toml")),
        })
        .find(|kept| kept.symlink_metadata().is_err())
        .unwrap_or_default();
    // Moved, so nothing of it is lost and a link stays one; a start cut
    // short here finds none, and writes its own.
    std::fs::rename(&there, &kept).within(format!(
        "moving {} to {}",
        there.display(),
        kept.display()
    ))?;
    replace(agent, &wanted)?;
    let name = link_format::Name::new("agent", agent);
    link_format::aside(
        link_format::Report::warning(link_format::sentence!(
            "Grants were here for {} before it was: it starts without them.",
            &name
        ))
        .why(link_format::prose!(
            "An earlier agent of its name left them, or you put them there. They're kept in {}.",
            link_format::Path::new(&kept)
        ))
        .next(
            link_format::cmd!(
                "lnk agent start --agent {} --sandbox {}",
                &name,
                link_format::Path::new(&kept)
            ),
            "give it those, if they're yours",
        ),
    );
    Ok(())
}

/// Repair a deleted file with closed permissions, without replacing any file.
pub fn recreate(agent: &str) -> anyhow::Result<bool> {
    write_missing(agent, &Sandbox::none())
}

fn write_missing(agent: &str, sandbox: &Sandbox) -> anyhow::Result<bool> {
    write_missing_at(&path(agent), sandbox, agent)
}

fn write_missing_at(path: &Path, sandbox: &Sandbox, agent: &str) -> anyhow::Result<bool> {
    use std::io::Write;
    match std::fs::symlink_metadata(path) {
        Ok(_) => return Ok(false),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(err).within(format!("checking {}", path.display())),
    }
    link_files::create_private_dir(
        path.parent()
            .within("a sandbox file needs a parent folder")?,
    )?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = match options.open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
        Err(err) => {
            return Err(err).within(format!(
                "creating {} with closed permissions",
                path.display()
            ));
        }
    };
    file.write_all(sandbox.text(agent)?.as_bytes())
        .within(format!("writing {}", path.display()))?;
    Ok(true)
}

/// The file at `from`, read strictly, to keep as agent `agent`'s.
/// A file may be anyone's, so one that writes what runs outside the
/// sandbox is refused, but for a folder you gave the agent already.
pub fn read_from(agent: &str, from: &Path) -> Result<Sandbox, Report> {
    let read = link_spec::read::<toml::Table>(from)?;
    let sandbox = Sandbox::parse(&read.text).within(format!("in {}", from.display()))?;
    let home = link_files::try_home_dir()?;
    let at = |folder: &str| match folder.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => PathBuf::from(folder),
    };
    // Not made yet, it was given nothing: a file there isn't its own.
    let new = !crate::settings::Settings::path_of(agent).exists();
    let given: Vec<PathBuf> = match new {
        true => Vec::new(),
        false => {
            // One it had with a folder kept read only, it was given with that.
            let had = of(agent);
            let gone = |kept: &String| !sandbox.your_kept().contains(kept);
            let gone: Vec<PathBuf> = had
                .your_kept()
                .iter()
                .filter(|k| gone(k))
                .map(|k| at(k))
                .collect();
            let written = had.your_written().into_iter().map(|f| at(&f));
            written
                .filter(|f| !gone.iter().any(|k| k.starts_with(f)))
                .collect()
        }
    };
    let asked: Vec<(String, PathBuf)> = sandbox
        .your_written()
        .into_iter()
        .map(|folder| {
            let place = at(&folder);
            (folder, place)
        })
        .filter(|(_, place)| !given.contains(place))
        .collect();
    let refused = link_sandbox_client::writes_refused(&link_sandbox_client::FileWrites {
        write: asked.iter().map(|(_, place)| place.clone()).collect(),
        keep: sandbox.your_kept().iter().map(|f| at(f)).collect(),
    })?;
    if let Some(first) = refused.first() {
        let folder = asked
            .iter()
            .find(|(_, place)| *place == first.folder)
            .map_or_else(
                || first.folder.display().to_string(),
                |(name, _)| name.clone(),
            );
        let name = link_format::Name::new("agent", agent);
        let refused = Report::from(link_format::refused(anyhow::anyhow!(
            "{} asks for more than a file may give",
            from.display()
        )))
        .why(link_format::Sentence::adopt(&first.why));
        // One that isn't made can be given nothing yet.
        let refused = match new {
            true => refused.next(
                link_format::cmd!("lnk agent create {}", &name),
                "make it without the file, then give it what you mean to",
            ),
            false => refused,
        };
        return Err(refused.next(
            link_format::cmd!(
                "lnk agent permission add --agent {} --files.write {}",
                link_format::Name::new("agent", agent),
                folder.as_str()
            ),
            "give it yourself, if you mean to, then start again",
        ));
    }
    Ok(sandbox)
}

/// The folders `after` writes that `before` didn't, each as named and
/// where it is.
pub fn newly_written(before: &Sandbox, after: &Sandbox) -> anyhow::Result<Vec<(String, PathBuf)>> {
    let home = link_files::try_home_dir()?;
    let had = before.your_written();
    Ok(after
        .your_written()
        .into_iter()
        .filter(|folder| !had.contains(folder))
        .map(|folder| {
            let place = match folder.strip_prefix('~') {
                Some(rest) => home.join(rest.trim_start_matches('/')),
                None => PathBuf::from(&folder),
            };
            (folder, place)
        })
        .collect())
}

/// Why writing one of `new`, with `after`'s folders kept read only, would
/// run outside the sandbox, as you: a folder on your PATH, a dot folder.
pub fn runs_as_you(
    after: &Sandbox,
    new: &[(String, PathBuf)],
) -> anyhow::Result<Option<(String, String)>> {
    let home = link_files::try_home_dir()?;
    let at = |folder: &String| match folder.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => PathBuf::from(folder),
    };
    let refused = link_sandbox_client::writes_refused(&link_sandbox_client::FileWrites {
        write: new.iter().map(|(_, place)| place.clone()).collect(),
        keep: after.your_kept().iter().map(at).collect(),
    })?;
    Ok(refused.into_iter().next().map(|first| {
        let folder = new
            .iter()
            .find(|(_, place)| *place == first.folder)
            .map_or_else(
                || first.folder.display().to_string(),
                |(name, _)| name.clone(),
            );
        (folder, first.why)
    }))
}

/// The first repository below the top of `folder`, at most [`REPOS_DEEP`]
/// folders down and [`REPOS_LOOKED`] looked in: only the top's `.git` is
/// read only to what writes `folder`.
pub fn repository_below(folder: &Path) -> Option<PathBuf> {
    let mut next = vec![(folder.to_path_buf(), 0)];
    let mut looked = 0;
    while let Some((dir, deep)) = next.pop() {
        looked += 1;
        if looked > REPOS_LOOKED {
            break;
        }
        if deep > 0 && dir.join(".git").exists() {
            return Some(dir);
        }
        if deep == REPOS_DEEP {
            continue;
        }
        // lint: allow(swallowed-error) - a line of advice: what can't be listed isn't named.
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        next.extend(
            entries
                .flatten()
                .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
                .map(|entry| (entry.path(), deep + 1)),
        );
    }
    None
}

/// Each thing `sandbox` opens here beyond Link's file, as `lnk agent permission remove`
/// takes it back (`--internet.tcp github.com:22`). A narrower list of hosts, or a
/// limit of calls, narrows, and isn't here.
pub fn beyond_defaults(sandbox: &Sandbox) -> Vec<String> {
    let link = Sandbox::link().spec;
    sandbox
        .spec
        .on(Os::here())
        .unwrap_or_default()
        .items()
        .into_iter()
        .filter(|item| {
            item.internet
                .as_ref()
                .is_none_or(|i| i.per_minute.is_none())
        })
        .filter(|item| !link.covers(item, Os::here()).unwrap_or(false))
        .map(|item| link_sandbox_client::flags::shown(&item))
        .collect()
}

/// Each thing it opens on this machine, as its flag (`--internet.hosts
/// '*'`), Link's defaults among them.
pub fn opens(sandbox: &Sandbox) -> Vec<String> {
    opens_on(sandbox, Os::here())
}

/// What its tables for the other OS open there, beyond Link's file, and it
/// doesn't open here, with that OS's name: it opens them once the agent is
/// on such a machine.
pub fn opens_elsewhere(sandbox: &Sandbox) -> Option<(&'static str, Vec<String>)> {
    let (os, name) = match Os::here() {
        Os::Linux => (Os::MacOs, "macOS"),
        Os::MacOs => (Os::Linux, "Linux"),
    };
    let mut known = opens(sandbox);
    known.extend(opens_on(&Sandbox::link(), os));
    let there: Vec<String> = opens_on(sandbox, os)
        .into_iter()
        .filter(|item| !known.contains(item))
        .collect();
    (!there.is_empty()).then_some((name, there))
}

fn opens_on(sandbox: &Sandbox, os: Os) -> Vec<String> {
    sandbox
        .spec
        .on(os)
        .unwrap_or_default()
        .items()
        .iter()
        .map(link_sandbox_client::flags::shown)
        .collect()
}

/// What it has, in a line: each thing it opens as its flag
/// (`--internet.hosts '*'`), then each team's folders it reaches.
pub fn summary(sandbox: &Sandbox) -> String {
    let mut parts = opens(sandbox);
    if parts.is_empty() {
        parts.push("nothing beyond its harness's home".into());
    }
    for (team, folders) in &sandbox.spec.teams {
        let names = |names: &[String]| {
            names
                .iter()
                .map(|n| match n.as_str() {
                    link_harness_contract::harness::WHOLE => "all".to_string(),
                    n => format!("{n}/"),
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut reach = Vec::new();
        if !folders.written().is_empty() {
            reach.push(format!("writes {}", names(folders.written())));
        }
        if !folders.only_read().is_empty() {
            reach.push(format!("reads {}", names(folders.only_read())));
        }
        if reach.is_empty() {
            reach.push("reaches none".into());
        }
        parts.push(format!("team {team}'s folder: {}", reach.join(", ")));
    }
    parts.join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything a sandbox file can say is said of one that arrives: each
    /// field here by its name, so one added to it doesn't build until
    /// this says how it's shown.
    #[test]
    fn everything_a_sandbox_file_opens_is_said() {
        use link_sandbox_contract::spec::*;
        let one = |text: &str| Some(vec![text.to_string()]);
        let commands = Commands {
            allow: one("cargo"),
            developer_tools: Some(true),
            toolchains: Some(vec![Toolchain::Rust]),
            linux: None,
            macos: None,
        };
        let spec = Spec {
            // Neither opens anything.
            name: None,
            version: None,
            files: Some(Files {
                write: one("w"),
                read: one("r"),
                write_dot_files: one("d"),
                keep: one("k"),
                hide: one("h"),
                linux: None,
                macos: None,
            }),
            network: Some(Network {
                mode: Some(NetworkMode::Host),
                linux: None,
                macos: None,
            }),
            internet: Some(Internet {
                hosts: one("example.com"),
                tcp: one("example.com:22"),
                per_minute: Some(6),
                linux: None,
                macos: None,
            }),
            lan: Some(Lan {
                hosts: one("nas.example"),
                linux: None,
                macos: None,
            }),
            localhost: Some(Localhost {
                ports: Some(vec![Port::Number(5432)]),
                models: Some(vec![11434]),
                linux: None,
                macos: None,
            }),
            tools: Some(Tools {
                names: one("gh"),
                linux: None,
                macos: None,
            }),
            browser: Some(Browser {
                hosts: one("mail.example"),
                linux: None,
                macos: None,
            }),
            commands: Some(commands),
            teams: Default::default(),
        };
        let sandbox = super::Sandbox { spec };
        let said = opens(&sandbox).join("\n");
        for part in [
            "--files.write w",
            "--files.read r",
            "--files.write_dot_files d",
            "--files.keep k",
            "--files.hide h",
            "--network.mode host",
            "--internet.hosts example.com",
            "--internet.tcp example.com:22",
            "--internet.per_minute 6",
            "--lan.hosts nas.example",
            "--localhost.ports 5432",
            "--localhost.models 11434",
            "--tools.names gh",
            "--browser.hosts mail.example",
            "--commands.allow cargo",
            "--commands.developer_tools",
            "--commands.toolchains rust",
        ] {
            assert!(said.contains(part), "{part}: {said}");
        }
        assert_eq!(opens_elsewhere(&sandbox), None);
    }

    /// What a file opens only on the other OS is said by that OS's name.
    #[test]
    fn what_opens_only_on_the_other_os_is_said() {
        let other = match Os::here() {
            Os::Linux => "macos",
            Os::MacOs => "linux",
        };
        let sandbox = Sandbox::parse(&format!(
            "schema = 1\n[lan.{other}]\nhosts = [\"nas.example\"]\n"
        ))
        .unwrap();
        let (_, opens) = opens_elsewhere(&sandbox).unwrap();
        assert_eq!(opens, ["--lan.hosts nas.example"]);
        assert_eq!(opens_elsewhere(&Sandbox::link()), None);
    }

    /// A write's lock is this machine's record, never a file beside the
    /// agent's state, which an archive carries.
    #[test]
    fn a_saved_files_lock_is_kept_out_of_its_settings_folder() {
        let agent = "lockcheck";
        replace(agent, &Sandbox::link()).unwrap();
        let folder = path(agent).parent().unwrap().to_path_buf();
        let names: Vec<_> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["sandbox.toml"], "{}", folder.display());
        assert!(!lock(agent).starts_with(&folder));
    }

    #[test]
    fn saved_grants_refuse_data_aliases_even_for_missing_files() {
        let home = link_test_kit::TempDir::new("grants-links");
        let safe = home.join("Safe");
        let data = home.join("data");
        link_files::create_private_dir(&safe).unwrap();
        link_files::create_private_dir(&data).unwrap();
        if !link_test_kit::gate::settings(&safe.join("sandbox.toml")) {
            return;
        }
        let target = data.join("sandbox.toml");
        link_files::write_private(&target, b"[files]\nwrite = [\"work\"]\n").unwrap();
        std::os::unix::fs::symlink(&target, safe.join("sandbox.toml")).unwrap();
        assert!(load_at(&safe.join("sandbox.toml")).is_err());
        std::os::unix::fs::symlink(&data, safe.join("agent")).unwrap();
        assert!(load_at(&safe.join("agent/sandbox.toml")).is_err());
        assert!(load_at(&safe.join("agent/missing.toml")).is_err());
    }

    #[test]
    fn a_missing_sandbox_file_is_closed_without_repair() {
        let home = link_test_kit::TempDir::new("sandbox-missing-closed");
        let path = home.join("missing/sandbox.toml");
        let sandbox = load_at(&path).unwrap();
        assert_eq!(sandbox, Sandbox::none());
        assert!(sandbox.folders().write.is_empty());
        assert!(sandbox.commands().is_none());
        assert!(sandbox.spec.internet.is_none());
        assert!(
            !path.exists(),
            "reading must not depend on repair succeeding"
        );
    }

    #[test]
    fn a_deleted_sandbox_file_is_recreated_closed_without_overwriting_an_owner_file() {
        let home = link_test_kit::TempDir::new("sandbox-recreate-closed");
        let path = home.join("Config/sandbox.toml");
        assert!(write_missing_at(&path, &Sandbox::none(), "main").unwrap());
        assert_eq!(load_at(&path).unwrap(), Sandbox::none());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let own = "# Owner's restricted grant\n[files]\nwrite = [\"work\"]\n";
        std::fs::write(&path, own).unwrap();
        assert!(!write_missing_at(&path, &Sandbox::none(), "main").unwrap());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), own);
        std::fs::remove_file(&path).unwrap();
        assert!(write_missing_at(&path, &Sandbox::none(), "main").unwrap());
        assert_eq!(load_at(&path).unwrap(), Sandbox::none());
    }

    fn parse(text: &str) -> Sandbox {
        Sandbox::parse(&format!("schema = 1\n{text}")).unwrap()
    }

    /// Link's sandbox file: the internet through its proxy, its work,
    /// instructions and skills written, so it changes how it works when
    /// asked, and its conversations only read.
    #[test]
    fn links_sandbox_file_is_the_default() {
        let links = Sandbox::link();
        assert_eq!(
            links.folders(),
            link_harness_contract::harness::Folders::default()
        );
        for folder in ["work", "instructions", "skills"] {
            assert!(links.folders().writes(folder), "{folder}");
        }
        assert!(!links.folders().writes("chats"));
        assert!(beyond_defaults(&links).is_empty());
        assert!(links.spec.behind_proxy());
        let commands = links.commands().unwrap();
        assert!(
            commands
                .toolchains
                .contains(&link_sandbox_contract::toolchains::Toolchain::Python)
        );
    }

    #[test]
    fn what_it_opens_beyond_links_is_said_as_flags() {
        let sandbox = parse(
            "[internet]\nhosts = [\"*\"]\ntcp = [\"github.com:22\"]\nper_minute = 600\n\
             [files]\nwrite = [\"work\"]\nread = [\"~\"]\n",
        );
        assert_eq!(
            beyond_defaults(&sandbox),
            ["--files.read '~'", "--internet.tcp github.com:22"]
        );
        let host = parse("[network]\nmode = \"host\"\n");
        assert!(!sandbox.spec.join(&host.spec).behind_proxy());
        assert!(summary(&Sandbox::none()).starts_with("nothing"));
    }

    /// `[commands]`: none without the section, a toolchain's programs by
    /// name, only those this machine has offered, and never `"*"`.
    #[test]
    fn its_commands_are_checked() {
        assert!(Sandbox::none().commands().is_none());
        let shell = parse("[commands]\ntoolchains = [\"shell\"]\n");
        assert!(shell.commands().unwrap().present("/nowhere").is_empty());
        let present = shell.commands().unwrap().present("/usr/bin:/bin");
        assert!(present.contains(&"sh".to_string()), "{present:?}");
        let some = parse("[commands]\nallow = [\"sh\", \"/bin/sh\", \"no-such-program-here\"]\n");
        assert_eq!(
            some.commands().unwrap().present("/usr/bin:/bin"),
            ["sh", "/bin/sh"]
        );
        // Any program, until a sandbox for toolchains replaces it.
        let any = parse("[commands]\nallow = [\"*\"]\ntoolchains = [\"rust\"]\n");
        assert_eq!(any.commands().unwrap().present("/nowhere"), ["*"]);
        for bad in [
            "[commands]\nallow = [\"../bin/sh\"]\n",
            "[commands]\nallow = [\"*\", \"sh\"]\n",
            "[commands]\ntoolchains = [\"cobol\"]\n",
            "[commands]\nrun = [\"sh\"]\n",
        ] {
            assert!(Sandbox::parse(bad).is_err(), "{bad:?}");
        }
    }
}
