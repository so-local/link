//! What every command prints, as typed blocks ([`link_format`]), with
//! this machine's `[output]` settings and its folder of records.

use link_format::*;

use std::process::ExitCode;

/// Runs a command, as [`link_format::run`] does, on this machine:
/// `[output]` from its settings under the variables, and a failure's
/// record in `~/.lnk/data/logs`. Settings that can't be read leave the
/// defaults: output never fails on them.
pub fn run(command: impl FnOnce(&mut Out) -> Result<Done, Report>) -> ExitCode {
    link_format::run_with(machine(), command)
}

/// A `main`'s exit, for one that doesn't print blocks: an error made a
/// report, as `?` makes one in a block command, at the `main` that called
/// this, rendered with its record, and its exit code (4 for a module not
/// installed).
#[track_caller]
pub fn exit(result: anyhow::Result<()>) -> ExitCode {
    let at = std::panic::Location::caller();
    run(|_| match result {
        Ok(()) => Ok(Done::shown()),
        Err(err) => {
            let mut report = Report::from(err);
            if let Some(step) = report.trace.steps.first_mut() {
                step.at = Some(format!("{}:{}", at.file(), at.line()));
            }
            Err(report)
        }
    })
}

/// This machine, as a run reads it.
pub fn machine() -> Machine {
    let output = crate::folders::Settings::load()
        .map(|s| s.output)
        .unwrap_or_default();
    let mut machine = Machine::new(output, records());
    machine.prepare_records = Some(prepare_records);
    machine
}

/// This machine's folder of records, `~/.lnk/data/logs`, without
/// creating it: Local Link's own, never in the Link folder, which holds
/// only what a person reads. None where it can't be told, as when the map
/// can't be read: every command starts here, and the one that needs the
/// map says why itself.
pub fn records() -> Option<std::path::PathBuf> {
    link_files::layout::Hidden::Logs.try_path().ok() // said by the command that needs the map
}

/// Makes the folder of records, only the user's, as the first record is
/// written. One that is a link is refused, and what it leads to unchanged.
fn prepare_records(dir: &std::path::Path) -> anyhow::Result<()> {
    if let Err(err) = link_files::nofollow::Dir::open_unlinked(dir)
        && err.kind() != std::io::ErrorKind::NotFound
    {
        return Err(err.into());
    }
    link_files::create_private_dir(dir)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_files::layout::{Hidden, Home};

    /// A linked folder of records is refused before its permissions are
    /// set, so what the link leads to keeps its own.
    #[test]
    fn a_linked_folder_of_records_is_left_as_it_is() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let user = link_test_kit::TempDir::new("linked-records");
        let elsewhere = user.join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        let theirs = std::fs::Permissions::from_mode(0o750);
        std::fs::set_permissions(&elsewhere, theirs).unwrap();
        let logs = user.join("logs");
        symlink(&elsewhere, &logs).unwrap();
        assert!(prepare_records(&logs).is_err());
        let mode = std::fs::metadata(&elsewhere).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o750);
    }

    /// The first failure's record is written in this machine's folder of
    /// records, made then, and nothing is made in the Link folder.
    #[test]
    fn a_record_is_written_in_the_machines_folder_never_the_link_folder() {
        let user = link_test_kit::TempDir::new("first-failure");
        let machine = user.join(".lnk");
        let logs = Hidden::Logs.at(&machine);
        prepare_records(&logs).unwrap();
        let report = Report::bug(sentence!("An unexpected failure."));
        let record = link_format::Record::new(&report, cmd!("lnk module remove"))
            .write(&logs)
            .unwrap();
        assert!(record.starts_with(&logs) && record.is_file());
        assert!(!Home::Marker.at(&user.join("Link")).exists());
    }
}
