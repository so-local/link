//! Whether a module is of the release of the `lnk` that runs it, checked
//! by the module itself as it starts. `lnk` hands it its version for that
//! process alone, so a command starts its module once, never once more
//! only to ask its version.

use std::path::Path;

use link_format::{Command, Exit, Name, Report, Version, phrase, prose, sentence};

/// The variable `lnk` hands the module it becomes its version in, as
/// `<process> <version>`. A program the module starts inherits it, and
/// takes no notice: it's for another process.
pub const CORE: &str = "LNK_CORE_VERSION";

/// What [`CORE`] holds for the module this process becomes.
pub fn handed() -> String {
    format!("{} {}", std::process::id(), link_version::version())
}

/// Refuses to go on when the `lnk` that ran this program is of another
/// release: asked before the program does anything of its own.
pub(crate) fn check() -> Result<(), Report> {
    checked(
        std::env::var_os(CORE)
            .map(|handed| handed.to_string_lossy().into_owned())
            .as_deref(),
        std::process::id(),
        &link_secretive::process::program().unwrap_or_default(),
        &link_version::version().to_string(),
    )
}

/// [`check`] for the program at `path`, of version `ours`, running as
/// `this`: a version handed to it that can't be read is another's.
fn checked(handed: Option<&str>, this: u32, path: &Path, ours: &str) -> Result<(), Report> {
    let core = handed.and_then(|handed| handed.split_once(' '));
    match core {
        Some((to, core)) if to == this.to_string() && core != ours => {
            Err(other(&crate::source::module_at(path), ours, core))
        }
        _ => Ok(()),
    }
}

/// `module` is of version `found`, and the `lnk` that runs it of `core`.
fn other(module: &str, found: &str, core: &str) -> Report {
    Report::error(sentence!(
        "The {} module is lnk {}, and this lnk is {}.",
        Name::new("module", module),
        Version::new(found.to_string()),
        Version::new(core.to_string())
    ))
    .why(prose!("Core and its modules must be from the same build."))
    .next(
        Command::typed(["lnk", "module", "add", module].map(String::from)),
        phrase!("install this build's matching module"),
    )
    .exit(Exit::NotInstalled)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(handed: Option<&str>, ours: &str) -> bool {
        checked(handed, 7, Path::new("/opt/link/lnk-agent"), ours).is_err()
    }

    /// A module of any other build is refused, a prod or another staging
    /// build's among them, whichever of the two is newer.
    #[test]
    fn a_module_of_another_build_refuses_to_run() {
        let staging = "0.0.1-staging.202612190900.g0123456789ab";
        for other in [
            "0.0.1",
            "0.0.1-dev.202612190900.g0123456789ab",
            "0.0.1-staging.202612190900.gabcdef012345",
        ] {
            assert!(refused(Some(&format!("7 {other}")), staging), "{other}");
            assert!(refused(Some(&format!("7 {staging}")), other), "{other}");
        }
        assert!(!refused(Some(&format!("7 {staging}")), staging));
        assert!(refused(Some("7 "), staging), "a version that can't be read");
    }

    /// One a module starts inherits the variable, and one a person runs
    /// has none: neither was run by `lnk`.
    #[test]
    fn only_the_process_it_was_handed_to_is_checked() {
        assert!(!refused(Some("8 0.0.2"), "0.0.1"));
        assert!(!refused(None, "0.0.1"));
    }

    /// The refusal names the module, both versions and what installs the
    /// right one.
    #[test]
    fn a_refusal_names_the_module_and_its_fix() {
        let path = Path::new("/opt/link/lnk-agent");
        let report = checked(Some("7 0.0.2"), 7, path, "0.0.1").unwrap_err();
        let said = serde_json::to_string(&*report).unwrap();
        for part in ["agent", "0.0.1", "0.0.2"] {
            assert!(said.contains(part), "{said}");
        }
        assert_eq!(report.next.0[0].command.text(), "lnk module add agent");
        assert_eq!(report.exit, Exit::NotInstalled);
    }
}
