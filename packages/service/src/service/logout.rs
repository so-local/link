//! What a person is told a logout does to a service of theirs.

use link_format::{Note, Report, cmd, sentence};

/// The folder systemd makes when it's the system's own init, as
/// `sd_booted` reads it.
pub(super) const SYSTEMD_RUNS: &str = "/run/systemd/system";

/// What came of asking for lingering, which keeps a user's services past
/// their logout.
pub(super) enum Lingering {
    AlreadyOn,
    TurnedOn,
    /// Only root turns it on for `user`.
    Refused {
        user: String,
    },
    /// Nothing answers for it.
    Unknown,
    /// No systemd runs, so there's none to turn on.
    NoSystemd,
}

/// What a user's logout does to a service of theirs.
#[derive(Debug, PartialEq)]
pub(super) enum Logout {
    /// Lingering is on: it keeps running.
    Kept,
    /// systemd stops it, and only root turns lingering on for `user`.
    Stops { user: String },
    /// No systemd: it runs detached, which a logout doesn't end and a
    /// restart of the machine does, and nothing starts it again.
    NoSystemd,
    /// Windows' Linux (WSL), which Windows shuts down soon after its last
    /// terminal closes, whatever runs there, systemd's services too.
    Wsl,
}

/// Where the kernel names its build.
const KERNEL: &str = "/proc/sys/kernel/osrelease";

/// The release of the kernel here, empty where it can't be read.
pub(super) fn kernel() -> String {
    std::fs::read_to_string(KERNEL).unwrap_or_else(|why| {
        link_format::daemon::debug!("couldn't read {KERNEL}: {why}");
        String::new()
    })
}

/// What a logout does on the kernel of this release, `lingering` asked
/// for. None where there's nothing to say: it was on already, or nobody
/// knows. Microsoft names its own kernel in WSL's, where lingering keeps
/// nothing past Windows' shutdown.
pub(super) fn of(release: &str, lingering: Lingering) -> Option<Logout> {
    if release.to_lowercase().contains("microsoft") {
        return Some(Logout::Wsl);
    }
    match lingering {
        Lingering::AlreadyOn | Lingering::Unknown => None,
        Lingering::TurnedOn => Some(Logout::Kept),
        Lingering::Refused { user } => Some(Logout::Stops { user }),
        Lingering::NoSystemd => Some(Logout::NoSystemd),
    }
}

/// What a person is told of `what` once they log out, in one block.
pub(super) fn said(what: &str, logout: Logout) -> link_format::Block {
    match logout {
        Logout::Kept => Note(sentence!("{} keeps running when you log out.", what)).into(),
        Logout::Stops { user } => Report::warning(sentence!(
            "{} stops when you log out of this machine.",
            what
        ))
        .next(
            cmd!("sudo loginctl enable-linger {}", user),
            "keep it running after you log out",
        )
        .into(),
        Logout::NoSystemd => Note(sentence!(
            "{} keeps running when you log out, but won't start by itself after this machine \
             restarts.",
            what
        ))
        .into(),
        Logout::Wsl => Report::warning(sentence!(
            "{} stops soon after your last terminal here closes, when Windows shuts WSL down.",
            what
        ))
        .into(),
    }
}

#[cfg(test)]
mod tests {
    /// Without systemd, a service runs detached and outlives the logout, so
    /// nothing says it stops, or names a command that can't work there.
    /// With it, one warning says what stops it and its Next, and none
    /// carries systemd's own words.
    #[test]
    fn a_logout_is_said_once_with_a_command_only_where_it_works() {
        let said = |logout| {
            link_format::render::block(
                &super::said("Your agent", logout),
                &link_format::render::Ctx::plain(),
            )
        };
        let none = said(super::Logout::NoSystemd);
        assert!(none.contains("keeps running when you log out"), "{none}");
        assert!(
            none.contains("won't start by itself after this machine restarts"),
            "{none}"
        );
        assert!(!none.contains("loginctl"), "{none}");
        let stops = said(super::Logout::Stops {
            user: "sam".to_string(),
        });
        assert!(
            stops.contains("Your agent stops when you log out of this machine."),
            "{stops}"
        );
        assert!(stops.contains("Next\n"), "{stops}");
        assert!(stops.contains("sudo loginctl enable-linger sam"), "{stops}");
        let wsl = said(super::Logout::Wsl);
        assert!(wsl.contains("stops soon after your last terminal"), "{wsl}");
        assert!(!wsl.contains("keeps running"), "{wsl}");
        for said in [none, stops, wsl, said(super::Logout::Kept)] {
            assert!(!said.contains("lingering"), "{said}");
        }
    }

    /// Windows ends WSL whatever systemd and lingering say there, so
    /// nothing says a service is kept. Elsewhere, what lingering answered
    /// decides.
    #[test]
    fn wsl_ends_a_service_whatever_lingering_says() {
        use super::{Lingering, Logout, of};
        let sam = || "sam".to_string();
        for lingering in [
            Lingering::AlreadyOn,
            Lingering::TurnedOn,
            Lingering::Refused { user: sam() },
            Lingering::Unknown,
            Lingering::NoSystemd,
        ] {
            let there = of("5.15.167.4-microsoft-standard-WSL2\n", lingering);
            assert_eq!(there, Some(Logout::Wsl));
        }
        let here = |lingering| of("6.8.0-51-generic\n", lingering);
        assert_eq!(here(Lingering::AlreadyOn), None);
        assert_eq!(here(Lingering::Unknown), None);
        assert_eq!(here(Lingering::TurnedOn), Some(Logout::Kept));
        assert_eq!(here(Lingering::NoSystemd), Some(Logout::NoSystemd));
        let refused = here(Lingering::Refused { user: sam() });
        assert_eq!(refused, Some(Logout::Stops { user: sam() }));
    }
}
