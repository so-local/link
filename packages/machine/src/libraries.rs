//! The shared libraries of this machine: whether it has one a program Link
//! installs needs ([`found`]), and the package manager that installs it
//! ([`installing`], by `libraries.toml`), as root.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::Context;
use serde::Deserialize;

/// Where a system keeps `ldconfig`, which lists the libraries its loader
/// finds: often on root's `PATH` alone.
const LDCONFIG: [&str; 2] = ["/sbin/ldconfig", "/usr/sbin/ldconfig"];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Managers {
    manager: Vec<Manager>,
}

/// A package manager, as `libraries.toml` declares it.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manager {
    name: String,
    program: PathBuf,
    install: Vec<String>,
    #[serde(default)]
    refresh: Vec<String>,
}

fn managers() -> anyhow::Result<Vec<Manager>> {
    let read: Managers =
        toml::from_str(include_str!("libraries.toml")).context("libraries.toml")?;
    Ok(read.manager)
}

/// Whether this machine's loader finds shared library `name`
/// (`libatomic.so.1`) for a program of this processor. None where it
/// can't be told: a system whose loader keeps no list, or not Linux.
pub fn found(name: &str) -> anyhow::Result<Option<bool>> {
    if !cfg!(target_os = "linux") {
        return Ok(None);
    }
    let Some(ldconfig) = LDCONFIG.iter().find(|p| Path::new(p).is_file()) else {
        return Ok(None);
    };
    let listed = link_secretive::process::command(ldconfig)
        .arg("-p")
        .output()
        .with_context(|| format!("running {ldconfig} -p"))?;
    // musl's takes no `-p`: its loader keeps no list.
    if !listed.status.success() {
        return Ok(None);
    }
    Ok(Some(lists(&String::from_utf8_lossy(&listed.stdout), name)))
}

/// Whether `listed`, what `ldconfig -p` prints, has `name` for this
/// processor: a line each, `libz.so.1 (libc6,x86-64) => /lib/libz.so.1`.
fn lists(listed: &str, name: &str) -> bool {
    let processor = match cfg!(target_arch = "aarch64") {
        true => "AArch64",
        false => "x86-64",
    };
    listed.lines().any(|line| {
        let mut words = line.trim().splitn(2, ' ');
        words.next() == Some(name)
            && words
                .next()
                .and_then(|rest| rest.split(')').next())
                .is_some_and(|kinds| kinds.contains(processor))
    })
}

/// How this machine installs a package that holds a library.
#[derive(Debug, Clone)]
pub struct Installing {
    manager: Manager,
    package: String,
    by: By,
}

/// How a program runs as root here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    /// By `sudo`, which the machine has.
    Sudo,
    /// As it is: this user is root, on a machine without `sudo`.
    Root,
    /// This user can't: the machine's root installs it.
    Nobody,
}

impl By {
    fn here() -> By {
        let sudo = std::env::var_os("PATH")
            .is_some_and(|path| link_files::find_program("sudo", &path).is_some());
        match (sudo, crate::machine::user_id()) {
            (true, _) => By::Sudo,
            (false, 0) => By::Root,
            (false, _) => By::Nobody,
        }
    }
}

/// How to install one of `packages`, each by its manager's name (`apt`):
/// the first of `libraries.toml`'s managers this machine has. None where
/// it has none of them.
pub fn installing(packages: &BTreeMap<String, String>) -> anyhow::Result<Option<Installing>> {
    Ok(choose(managers()?, packages, By::here(), Path::is_file))
}

fn choose(
    managers: Vec<Manager>,
    packages: &BTreeMap<String, String>,
    by: By,
    has: impl Fn(&Path) -> bool,
) -> Option<Installing> {
    managers.into_iter().find_map(|manager| {
        let package = packages.get(&manager.name)?.clone();
        has(&manager.program).then_some(Installing {
            manager,
            package,
            by,
        })
    })
}

impl Installing {
    /// The package it installs.
    pub fn package(&self) -> &str {
        &self.package
    }

    /// Whether Link can run it here, whoever says yes: as root, or by
    /// `sudo`.
    pub fn can_run(&self) -> bool {
        self.by != By::Nobody
    }

    /// The command a person runs for the same, as they type it: as root,
    /// where the machine has no `sudo`.
    pub fn typed(&self) -> Vec<String> {
        let program = self.manager.program.file_name().unwrap_or_default();
        let sudo = (self.by == By::Sudo).then(|| "sudo".to_string());
        sudo.into_iter()
            .chain([program.to_string_lossy().into_owned()])
            .chain(self.manager.install.iter().cloned())
            .chain([self.package.clone()])
            .collect()
    }

    /// The commands that install it, in order, each run only while the
    /// library is still missing: the install, then, with a manager whose
    /// lists may be empty or old, the lists read again and the install
    /// again. As root, by `sudo` where the machine has it, which asks for no
    /// password where `unasked`; a root user of one without it runs them as
    /// they are.
    pub fn commands(&self, unasked: bool) -> anyhow::Result<Vec<Vec<Command>>> {
        let root = self.by == By::Root;
        let run = |words: &[String]| self.command(words, root, unasked);
        let install: Vec<String> = self
            .manager
            .install
            .iter()
            .chain([&self.package])
            .cloned()
            .collect();
        let mut tries = vec![vec![run(&install)?]];
        if !self.manager.refresh.is_empty() {
            tries.push(vec![run(&self.manager.refresh)?, run(&install)?]);
        }
        Ok(tries)
    }

    fn command(&self, words: &[String], root: bool, unasked: bool) -> anyhow::Result<Command> {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let mut line = match self.manager.name.as_str() {
            // With apt's own retries, as every apt of Link's runs.
            "apt" => crate::apt::apt_get(&words)?.split_off(1),
            _ => words.iter().map(|word| word.to_string()).collect(),
        };
        if !root {
            line.insert(0, self.manager.program.to_string_lossy().into_owned());
        }
        let mut command = match root {
            true => link_secretive::process::command(&self.manager.program),
            false => link_secretive::process::command("sudo"),
        };
        if !root && unasked {
            command.arg("-n");
        }
        // sudo drops the environment: the variable goes on its own line.
        if !root {
            command.arg("DEBIAN_FRONTEND=noninteractive");
        }
        command.args(&line).env("DEBIAN_FRONTEND", "noninteractive");
        Ok(command)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packages() -> BTreeMap<String, String> {
        [("apt", "libatomic1"), ("dnf", "libatomic")]
            .map(|(manager, package)| (manager.to_owned(), package.to_owned()))
            .into()
    }

    /// Only this processor's library counts: a 32-bit one beside it, or
    /// another whose name starts the same, is no library a program here loads.
    #[test]
    fn a_library_is_found_only_for_this_processor() {
        let ours = match cfg!(target_arch = "aarch64") {
            true => "libc6,AArch64",
            false => "libc6,x86-64",
        };
        let line = |name: &str, kinds: &str| {
            format!("2 libs found in cache `/etc/ld.so.cache'\n\t{name} ({kinds}) => /lib/{name}\n")
        };
        let name = "libatomic.so.1";
        assert!(lists(&line(name, ours), name));
        assert!(!lists(&line(name, "libc6"), name));
        assert!(!lists(&line("libatomic.so.10", ours), name));
        assert!(!lists("", name));
    }

    /// The first manager the machine has installs it, by that manager's own
    /// name for the package, and a machine with none of them has no way.
    #[test]
    fn a_machine_installs_with_the_manager_it_has() {
        let with = |program: &str| {
            choose(managers().unwrap(), &packages(), By::Sudo, |path| {
                path == Path::new(program)
            })
        };
        assert_eq!(
            with("/usr/bin/apt-get").unwrap().typed().join(" "),
            "sudo apt-get install -y -q libatomic1"
        );
        assert_eq!(
            with("/usr/bin/dnf").unwrap().typed().join(" "),
            "sudo dnf install -y libatomic"
        );
        // It has zypper, and no package was named for it.
        assert!(with("/usr/bin/zypper").is_none());
        assert!(with("/usr/bin/pacman").is_none());
        // With no sudo, and not root, only a person can: as root.
        let nobody = choose(managers().unwrap(), &packages(), By::Nobody, |_| true).unwrap();
        assert!(!nobody.can_run());
        assert_eq!(nobody.typed().join(" "), "apt-get install -y -q libatomic1");
    }

    /// Unasked, sudo never waits for a password; as root there's no sudo;
    /// and apt's lists are read again only after an install that failed.
    #[test]
    fn it_installs_as_root_and_never_waits_unasked() {
        let apt = choose(managers().unwrap(), &packages(), By::Sudo, |_| true).unwrap();
        let line = |root, unasked| {
            let command = apt
                .command(&["install".into(), "libatomic1".into()], root, unasked)
                .unwrap();
            std::iter::once(command.get_program())
                .chain(command.get_args())
                .map(|word| word.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert!(line(false, true).starts_with("sudo -n DEBIAN_FRONTEND"));
        assert!(line(false, false).starts_with("sudo DEBIAN_FRONTEND"));
        assert!(line(true, true).starts_with("/usr/bin/apt-get -o"));
        assert!(line(true, true).ends_with("install libatomic1"));
        let tries = apt.commands(true).unwrap();
        assert_eq!(tries.iter().map(Vec::len).collect::<Vec<_>>(), [1, 2]);
    }
}
