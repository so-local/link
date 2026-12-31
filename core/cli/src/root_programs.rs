//! Root's copies of module programs (`root_programs.toml`), which `lnk
//! upgrade` brings to the new build, since a new client calling an old
//! keeper breaks every call it makes, as a module's install does, and
//! `lnk uninstall` removes, or keeps for installing again.

use std::io::Read;
use std::time::{Duration, SystemTime};

use link_core::release::newer_than;
use link_files::layout::System;
use link_format::{Note, Question};
use serde::Deserialize;

use super::*;

/// A program a module copies into root's exec folder, and the command
/// that copies it again.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RootProgram {
    location: System,
    /// The system service that always runs it, restarted by `command`.
    service: Option<String>,
    command: Vec<String>,
    /// The command that removes it, its service and what it made.
    remove: Vec<String>,
    /// Which uninstalls offer to remove it.
    offered: Offered,
}

/// Which uninstalls offer to remove a root program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Offered {
    /// Every uninstall.
    Always,
    /// Only one that takes every part: one keeping your data keeps it, so
    /// installing again finds it (the worker launcher a box's agents need).
    WithEverything,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RootPrograms {
    program: Vec<RootProgram>,
}

fn root_programs() -> Vec<RootProgram> {
    toml::from_str::<RootPrograms>(include_str!("root_programs.toml"))
        .expect("the built-in root programs are valid")
        .program
}

impl RootProgram {
    /// The program's name, the same in root's folder and in yours.
    fn name(&self) -> String {
        self.location
            .path()
            .file_name()
            .expect("a root program's location names a file")
            .to_string_lossy()
            .into_owned()
    }

    /// The command that copies it again, as typed.
    fn typed(&self) -> Command {
        lnk_command(&self.command)
    }

    /// The command that removes it, run by root's copy itself, which
    /// stays once lnk is gone: its module's own words, without the
    /// group's (`/usr/local/lib/lnk/lnk-secret keeper delete`).
    fn removed_by_its_copy(&self) -> Command {
        Command::typed(
            std::iter::once(self.location.path().display().to_string())
                .chain(self.remove.iter().skip(1).cloned()),
        )
    }
}

/// Root's copies at `there`, split into those an uninstall offers to
/// remove and those it keeps: `everything` is an uninstall taking every
/// part.
fn split(
    programs: Vec<RootProgram>,
    everything: bool,
    there: impl Fn(&Path) -> bool,
) -> (Vec<RootProgram>, Vec<RootProgram>) {
    programs
        .into_iter()
        .filter(|p| there(&p.location.path()))
        .partition(|p| everything || p.offered == Offered::Always)
}

/// What an uninstall keeps of root's copies, for it to say before it asks:
/// a note naming each, or none when it keeps none.
pub(super) fn kept(everything: bool) -> Option<Note> {
    let (_, kept) = split(root_programs(), everything, Path::exists);
    if kept.is_empty() {
        return None;
    }
    Some(Note(sentence!(
        "Root's copies of {} stay in {}, so installing again finds them; {} keeping no part removes them.",
        Value::List(kept.iter().map(|p| Product::new(p.name()).into()).collect()),
        Shown::new(link_files::layout::SystemRoot::Exec.path()),
        cmd!("lnk uninstall")
    )))
}

/// Removes what root keeps of Link's as `lnk uninstall` goes: its copies of
/// module programs ([`copies_go`]) and the profile added for bubblewrap. What's
/// left is returned as the commands that remove it, for the uninstall to name.
pub(super) fn leave(
    out: &mut Out,
    exe: &Path,
    yes: bool,
    everything: bool,
) -> Result<Vec<Command>, Report> {
    let mut left = copies_go(out, exe, yes, everything)?;
    let profile = Path::new(link_files::bubblewrap::APPARMOR_PROFILE);
    left.extend(crate::profile::leave(out, profile, yes)?);
    Ok(left)
}

/// Removes root's copies there are that this uninstall offers to
/// ([`split`]), by each one's `remove` run with `lnk` at `exe`, as `lnk
/// uninstall` goes and while its modules are still here: asked first in
/// a terminal, and run without asking with `yes`. What's left is returned
/// as commands root's own copies run, which stay once lnk is gone, for the
/// uninstall to name as its next steps.
fn copies_go(
    out: &mut Out,
    exe: &Path,
    yes: bool,
    everything: bool,
) -> Result<Vec<Command>, Report> {
    let (there, _) = split(root_programs(), everything, Path::exists);
    if there.is_empty() {
        return Ok(Vec::new());
    }
    let names = Value::List(
        there
            .iter()
            .map(|p| Product::new(p.name()).into())
            .collect(),
    );
    out.block(Note(sentence!(
        "Root's copies of {} in {} stay unless they're removed with sudo.",
        names,
        Shown::new(link_files::layout::SystemRoot::Exec.path())
    )));
    if !yes && !out.can_ask() {
        return Ok(there.iter().map(RootProgram::removed_by_its_copy).collect());
    }
    let agreed = out.ask(
        Question::confirm(sentence!("Remove them too?"), true)
            .why(prose!(
                "Each goes with its service, by {}.",
                Value::List(
                    there
                        .iter()
                        .map(|p| lnk_command(&p.remove).into())
                        .collect()
                )
            ))
            .yes(yes),
    )?;
    if !agreed {
        return Ok(there.iter().map(RootProgram::removed_by_its_copy).collect());
    }
    let mut left = Vec::new();
    for program in there {
        // sudo asks for a password on the terminal, and its lines are its own.
        let _ = out.hand_over();
        let ran = link_secretive::process::command(exe)
            .args(&program.remove)
            .status()
            .within(format!("running lnk {}", program.remove.join(" ")));
        match ran {
            Ok(status) if status.success() && !program.location.path().exists() => {
                out.block(Note(sentence!(
                    "Root's {} is removed.",
                    Product::new(program.name())
                )));
            }
            _ => {
                out.block(Note(sentence!(
                    "Root's {} stays.",
                    Product::new(program.name())
                )));
                left.push(program.removed_by_its_copy());
            }
        }
    }
    Ok(left)
}

/// Whether root's copy at `root` is another build than yours at `yours`:
/// both there, and their bytes differ. A missing copy is nothing to bring
/// along.
fn behind(root: &Path, yours: &Path) -> anyhow::Result<bool> {
    let (Ok(mut root), Ok(mut yours)) = (std::fs::File::open(root), std::fs::File::open(yours))
    else {
        return Ok(false);
    };
    if root.metadata()?.len() != yours.metadata()?.len() {
        return Ok(true);
    }
    let (mut a, mut b) = (vec![0; 1 << 16], vec![0; 1 << 16]);
    loop {
        let read = root.read(&mut a)?;
        if read == 0 {
            return Ok(false);
        }
        yours.read_exact(&mut b[..read])?;
        if a[..read] != b[..read] {
            return Ok(true);
        }
    }
}

/// When `service`'s process started, none where it doesn't run or nobody
/// can say.
fn running_since(service: &str) -> Option<SystemTime> {
    let shown = link_secretive::process::command("systemctl")
        .args(["show", "--property=MainPID", "--value", service])
        .stdin(std::process::Stdio::null())
        .output();
    let shown = link_format::answered(&format!("ask systemd about {service}"), shown)?;
    let pid: u32 = String::from_utf8_lossy(&shown.stdout).trim().parse().ok()?; // none runs
    (pid > 0).then(|| started(pid)).flatten()
}

/// When process `pid` started, up to a second late: its age in whole
/// seconds, as `ps` says.
fn started(pid: u32) -> Option<SystemTime> {
    let aged = link_secretive::process::command("ps")
        .args(["-o", "etimes=", "-p", &pid.to_string()])
        .stdin(std::process::Stdio::null())
        .output();
    let aged = link_format::answered(&format!("ask how long process {pid} has run"), aged)?;
    let seconds = String::from_utf8_lossy(&aged.stdout).trim().parse().ok()?; // ended meanwhile
    SystemTime::now().checked_sub(Duration::from_secs(seconds))
}

/// Whether what has run since `since` started before the file at `root`
/// was put there, so it runs the one before it.
fn outrun(root: &Path, since: SystemTime) -> anyhow::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let copy = root.metadata()?;
    // When it was put there, whatever its own times say.
    let put = Duration::new(copy.ctime().try_into()?, copy.ctime_nsec().try_into()?);
    Ok(since < SystemTime::UNIX_EPOCH + put)
}

/// The release the program at `path` is of, for a released `lnk`; none for
/// one that can't say, said aside.
fn released(path: &Path) -> Option<link_version::Version> {
    if !link_core::RELEASED {
        return None;
    }
    version_of(path)
        .map_err(|err| {
            link_format::aside_failed(
                &format!("ask {} which release it is", path.display()),
                &format!("{err:#}"),
            );
        })
        .ok()
}

/// Root's copies, at `root`'s place for each, that are another build than
/// `dir`'s program of the same name, or whose service, running since
/// `since` says, still runs the one before. One of a newer release than
/// yours, as `released` says of each, is another user's of this machine to
/// bring along, and stays; `released` answers none for a build from
/// source, which has no release to compare.
fn stale(
    programs: Vec<RootProgram>,
    dir: &Path,
    root: impl Fn(&RootProgram) -> PathBuf,
    since: impl Fn(&str) -> Option<SystemTime>,
    released: impl Fn(&Path) -> Option<link_version::Version>,
) -> Vec<RootProgram> {
    programs
        .into_iter()
        .filter(|p| {
            let (root, yours) = (root(p), dir.join(p.name()));
            // Only one with both copies there is brought along.
            if !root.exists() || !yours.exists() {
                return false;
            }
            if released(&yours).is_some_and(|yours| newer_than(&root, &yours)) {
                return false;
            }
            let old = || {
                if behind(&root, &yours)? {
                    return anyhow::Ok(true);
                }
                match p.service.as_deref().and_then(&since) {
                    Some(since) => outrun(&root, since),
                    None => Ok(false),
                }
            };
            // A copy that can't be compared is copied again: the same build
            // copied once more harms nothing.
            old().unwrap_or(true)
        })
        .collect()
}

/// Brings root's copies in `dir`'s programs' places to the new build, by
/// each one's command run with the new `lnk` at `exe`: asked first in a
/// terminal, and run without asking with `yes`. What's left to run is
/// returned, for the upgrade to name as its next steps.
pub(super) fn follow(
    out: &mut Out,
    exe: &Path,
    dir: &Path,
    yes: bool,
) -> Result<Vec<Command>, Report> {
    let stale = stale(
        root_programs(),
        dir,
        |p| p.location.path(),
        running_since,
        released,
    );
    if stale.is_empty() {
        return Ok(Vec::new());
    }
    let names = Value::List(
        stale
            .iter()
            .map(|p| Product::new(p.name()).into())
            .collect(),
    );
    out.block(Note(sentence!(
        "Root's copies of {} in {} still run the old build.",
        names,
        Shown::new(link_files::layout::SystemRoot::Exec.path())
    )));
    if !yes && !out.can_ask() {
        return Ok(stale.iter().map(RootProgram::typed).collect());
    }
    let agreed = out.ask(
        Question::confirm(sentence!("Bring them to the new build?"), true)
            .why(prose!(
                "Each is copied again with sudo, by {}.",
                Value::List(stale.iter().map(|p| p.typed().into()).collect())
            ))
            .yes(yes),
    )?;
    if !agreed {
        return Ok(stale.iter().map(RootProgram::typed).collect());
    }
    let mut left = Vec::new();
    for program in stale {
        // sudo asks for a password on the terminal, and its lines are its own.
        let _ = out.hand_over();
        let ran = link_secretive::process::command(exe)
            .args(&program.command)
            .status()
            .within(format!("running lnk {}", program.command.join(" ")));
        match ran {
            Ok(status) if status.success() => out.block(Note(sentence!(
                "Root's {} is the new build.",
                Product::new(program.name())
            ))),
            _ => {
                out.block(Note(sentence!(
                    "Root's {} still runs the old build.",
                    Product::new(program.name())
                )));
                left.push(program.typed());
            }
        }
    }
    Ok(left)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_programs_are_root_exec_files_of_modules() {
        let programs = root_programs();
        assert!(!programs.is_empty());
        let services: Vec<_> = programs.iter().filter_map(|p| p.service.clone()).collect();
        let keeper = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../modules/security/secret/src/keeper.rs");
        let keeper = std::fs::read_to_string(keeper).unwrap();
        assert_eq!(services.len(), 1);
        assert!(
            keeper.contains(&format!("SERVICE: &str = {:?};", services[0])),
            "the keeper's service has another name than {services:?}"
        );
        for program in programs {
            let path = program.location.path();
            assert_eq!(
                path.parent(),
                Some(link_files::layout::SystemRoot::Exec.path().as_path()),
                "{path:?} is in root's exec folder"
            );
            let name = program.name();
            assert!(
                registry::REGISTRY
                    .values()
                    .any(|module| module.component.program == name),
                "{name} is a module's program"
            );
            assert!(!program.command.is_empty());
            // Removed by its own module, the one that copied it.
            assert_eq!(program.remove.first(), program.command.first());
            assert!(program.remove.len() > 1);
        }
    }

    /// Once lnk is gone, root's own copy removes itself: its path, and its
    /// module's words without the group's.
    #[test]
    fn a_copy_is_removed_by_itself_once_lnk_is_gone() {
        let typed: Vec<String> = root_programs()
            .iter()
            .map(|p| p.removed_by_its_copy().text())
            .collect();
        assert!(
            typed.contains(&"/usr/local/lib/lnk/lnk-secret keeper delete".to_string()),
            "{typed:?}"
        );
        assert!(
            typed.contains(&"/usr/local/lib/lnk/lnk-sandbox workers --uninstall".to_string()),
            "{typed:?}"
        );
    }

    fn names(programs: &[RootProgram]) -> Vec<String> {
        programs.iter().map(RootProgram::name).collect()
    }

    /// An uninstall keeping your data keeps root's worker launcher, so a
    /// box's agents start again once Link is installed again; one taking
    /// everything offers to remove it with the keeper.
    #[test]
    fn an_uninstall_keeping_data_keeps_the_worker_launcher() {
        let (offered, kept) = split(root_programs(), false, |_| true);
        assert_eq!(names(&offered), ["lnk-secret"]);
        assert_eq!(names(&kept), ["lnk-sandbox"]);
        let (offered, kept) = split(root_programs(), true, |_| true);
        assert_eq!(names(&offered), ["lnk-secret", "lnk-sandbox"]);
        assert!(kept.is_empty());
        // A copy that isn't there is neither offered nor said to stay.
        let (offered, kept) = split(root_programs(), false, |_| false);
        assert!(offered.is_empty() && kept.is_empty());
    }

    /// Installed again, the sandbox module finds the launcher it kept: the
    /// same build is left as it is, another is brought along by the command
    /// that installed it.
    #[test]
    fn a_kept_launcher_follows_the_module_installed_again() {
        let dir = link_test_kit::TempDir::new("root-programs-follow");
        let (yours, root) = (dir.join("bin"), dir.join("root"));
        std::fs::create_dir_all(&yours).unwrap();
        std::fs::create_dir_all(&root).unwrap();
        let at = |p: &RootProgram| root.join(p.name());
        std::fs::write(root.join("lnk-sandbox"), b"the build kept").unwrap();
        assert!(
            stale(root_programs(), &yours, at, |_| None, |_| None).is_empty(),
            "no module installed yet"
        );
        std::fs::write(yours.join("lnk-sandbox"), b"the build kept").unwrap();
        assert!(
            stale(root_programs(), &yours, at, |_| None, |_| None).is_empty(),
            "the same build"
        );
        std::fs::write(yours.join("lnk-sandbox"), b"a newer build").unwrap();
        let stale = stale(root_programs(), &yours, at, |_| None, |_| None);
        assert_eq!(names(&stale), ["lnk-sandbox"]);
        assert_eq!(stale[0].typed().text(), "lnk sandbox workers --install");
    }

    /// A copy put in place while its service went on running the one before
    /// is brought along again, though the files are the same: the command
    /// that copies it is what restarts the service.
    #[test]
    fn a_service_still_running_the_copy_before_is_brought_along() {
        let dir = link_test_kit::TempDir::new("root-programs-running");
        let (yours, root) = (dir.join("bin"), dir.join("root"));
        for folder in [&yours, &root] {
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(folder.join("lnk-secret"), b"the new build").unwrap();
        }
        let put = root
            .join("lnk-secret")
            .metadata()
            .unwrap()
            .modified()
            .unwrap();
        let second = Duration::from_secs(1);
        let at = |p: &RootProgram| root.join(p.name());
        let found = |since| names(&stale(root_programs(), &yours, at, |_| since, |_| None));
        assert_eq!(found(Some(put - second)), ["lnk-secret"]);
        assert!(found(Some(put + second)).is_empty(), "restarted since");
        assert!(found(None).is_empty());
    }

    /// Two users of one machine, each following a release of their own: the
    /// one on the older is never offered to put root's newer copy back,
    /// even where its service still runs the one before.
    #[test]
    fn a_newer_copy_is_never_brought_back_to_an_older_build() {
        let dir = link_test_kit::TempDir::new("root-programs-newer");
        let (yours, root) = (dir.join("bin"), dir.join("root"));
        for (folder, version) in [(&yours, "0.0.9"), (&root, "0.0.10")] {
            std::fs::create_dir_all(folder).unwrap();
            for program in ["lnk-secret", "lnk-sandbox"] {
                link_test_kit::write_program(
                    &folder.join(program),
                    format!("#!/bin/sh\necho '{program} {version}'\n"),
                )
                .unwrap();
            }
        }
        let long_ago = |_: &str| Some(SystemTime::UNIX_EPOCH);
        let released = |path: &Path| version_of(path).ok();
        let offered = |yours: &Path, root: &Path| {
            names(&stale(
                root_programs(),
                yours,
                |p| root.join(p.name()),
                long_ago,
                released,
            ))
        };
        assert!(offered(&yours, &root).is_empty());
        // The other way round, both are brought along.
        assert_eq!(offered(&root, &yours), ["lnk-secret", "lnk-sandbox"]);
    }

    /// `ps` counts whole seconds, so a start is told up to one late.
    #[test]
    fn a_process_started_when_ps_says() {
        if !link_test_kit::gate::program("ps", &["-o", "etimes=", "-p", "1"]) {
            return;
        }
        let dir = link_test_kit::TempDir::new("root-programs-started");
        let before = SystemTime::now();
        let mut command = link_test_kit::env::command("sleep", &dir);
        let child = link_test_kit::ChildGroup::spawn(command.arg("60")).unwrap();
        let since = started(child.id()).unwrap();
        let second = Duration::from_secs(1);
        assert!(since + second > before && since <= SystemTime::now());
    }

    #[test]
    fn a_copy_is_behind_only_when_both_are_there_and_differ() {
        let dir = link_test_kit::TempDir::new("root-programs");
        let (root, yours) = (dir.join("root"), dir.join("yours"));
        assert!(!behind(&root, &yours).unwrap(), "neither is there");
        std::fs::write(&yours, b"new build").unwrap();
        assert!(!behind(&root, &yours).unwrap(), "root has no copy");
        std::fs::write(&root, b"old build").unwrap();
        assert!(behind(&root, &yours).unwrap(), "same length, other bytes");
        std::fs::write(&root, b"older build").unwrap();
        assert!(behind(&root, &yours).unwrap(), "another length");
        std::fs::write(&root, b"new build").unwrap();
        assert!(!behind(&root, &yours).unwrap(), "the same build");
    }
}
