//! What a person does where bubblewrap is missing or can't work: their
//! system's own install command (`installing.toml`), and what on this
//! machine stops it.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Installing {
    system: Vec<System>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct System {
    ids: Vec<String>,
    command: String,
    first: Option<String>,
}

/// How a system installs bubblewrap: what to do first, where running a
/// command isn't enough, and the command.
#[derive(Debug, PartialEq)]
pub struct Install {
    pub command: String,
    pub first: Option<String>,
}

impl std::fmt::Display for Install {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(first) = &self.first {
            write!(f, "{first} Then run: ")?;
        }
        f.write_str(&self.command)
    }
}

/// How to install bubblewrap on a system whose
/// `/etc/os-release` reads `os_release`: its `ID` first, then each
/// `ID_LIKE` word, the systems it's made from. None for one Link doesn't
/// know.
pub fn install_command(os_release: &str) -> Option<Install> {
    let installing: Installing =
        toml::from_str(include_str!("installing.toml")).expect("installing.toml reads");
    let field = |name: &str| {
        os_release
            .lines()
            .filter_map(|line| line.split_once('='))
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.trim().trim_matches(['"', '\'']))
            .unwrap_or_default()
    };
    std::iter::once(field("ID"))
        .chain(field("ID_LIKE").split_whitespace())
        .find_map(|id| {
            let system = installing
                .system
                .iter()
                .find(|system| system.ids.iter().any(|known| known == id))?;
            Some(Install {
                command: system.command.clone(),
                first: system.first.clone(),
            })
        })
}

/// [`install_command`] for this machine.
pub fn install_command_here() -> Option<Install> {
    // No os-release: a system Link doesn't know.
    let os_release = std::fs::read_to_string("/etc/os-release").ok()?;
    install_command(&os_release)
}

/// What on this machine stops bubblewrap making a sandbox.
#[derive(Debug, PartialEq)]
pub enum Stops {
    /// The kernel makes no user namespaces; this command lets it, until
    /// the machine restarts.
    Kernel(&'static str),
    /// Link is in a container, which keeps bubblewrap from what it needs.
    Container,
    /// Nothing Link knows.
    Unknown,
}

/// [`Stops`] from what the machine says: the kernel's two settings, where
/// it has them, and whether this is a container. The kernel's come first,
/// since no container option gets past them.
pub fn stops(
    max_user_namespaces: Option<&str>,
    unprivileged_userns_clone: Option<&str>,
    container: bool,
) -> Stops {
    let off = |setting: Option<&str>| setting.is_some_and(|value| value.trim() == "0");
    if off(max_user_namespaces) {
        return Stops::Kernel("sudo sysctl -w user.max_user_namespaces=15000");
    }
    if off(unprivileged_userns_clone) {
        return Stops::Kernel("sudo sysctl -w kernel.unprivileged_userns_clone=1");
    }
    match container {
        true => Stops::Container,
        false => Stops::Unknown,
    }
}

/// [`stops`] for this machine.
pub fn stops_here() -> Stops {
    // A kernel without the setting stops nothing by it.
    let setting = |path: &str| std::fs::read_to_string(path).ok();
    stops(
        setting("/proc/sys/user/max_user_namespaces").as_deref(),
        setting("/proc/sys/kernel/unprivileged_userns_clone").as_deref(),
        in_container(),
    )
}

/// Whether this is a container: Docker and Podman each leave a file.
pub fn in_container() -> bool {
    ["/.dockerenv", "/run/.containerenv"]
        .iter()
        .any(|file| std::path::Path::new(file).exists())
}

#[cfg(test)]
mod tests {
    use super::{Stops, install_command, stops};

    #[test]
    fn each_system_installs_with_its_own_command() {
        for (release, command) in [
            (
                "ID=ubuntu\nID_LIKE=debian\n",
                Some("sudo apt install bubblewrap"),
            ),
            ("ID=fedora\n", Some("sudo dnf install bubblewrap")),
            (
                "ID=\"rocky\"\nID_LIKE=\"rhel centos fedora\"\n",
                Some("sudo dnf install bubblewrap"),
            ),
            ("ID=arch\n", Some("sudo pacman -S bubblewrap")),
            (
                "ID=manjaro\nID_LIKE=arch\n",
                Some("sudo pacman -S bubblewrap"),
            ),
            (
                "ID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n",
                Some("sudo zypper install bubblewrap"),
            ),
            ("ID=alpine\n", Some("sudo apk add bubblewrap")),
            ("ID=plan9\n", None),
        ] {
            let got = install_command(release).map(|install| install.command);
            assert_eq!(got.as_deref(), command, "{release}");
        }
    }

    /// NixOS installs into the system's own packages, where Link looks,
    /// never a person's profile.
    #[test]
    fn nixos_installs_where_link_looks() {
        let nixos = install_command("ID=nixos\n").unwrap();
        assert_eq!(nixos.command, "sudo nixos-rebuild switch");
        assert!(
            nixos.to_string().contains("environment.systemPackages"),
            "{nixos}"
        );
    }

    #[test]
    fn what_stops_bubblewrap_is_told_apart() {
        assert_eq!(
            stops(Some("0\n"), None, true),
            Stops::Kernel("sudo sysctl -w user.max_user_namespaces=15000")
        );
        assert_eq!(
            stops(Some("63000"), Some("0\n"), false),
            Stops::Kernel("sudo sysctl -w kernel.unprivileged_userns_clone=1")
        );
        assert_eq!(stops(Some("63000"), Some("1"), true), Stops::Container);
        assert_eq!(stops(None, None, false), Stops::Unknown);
    }
}
