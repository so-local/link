//! The AppArmor profile the sandbox adds for bubblewrap, with sudo, on Ubuntu
//! 23.10 and newer, which `lnk uninstall` removes the same way.

use link_format::{Note, Question};

use super::*;

/// Removes the profile at `at`, where there is one: asked first in a terminal,
/// and run without asking with `yes`, but where others use this machine: it
/// serves every user's Link. Where it stays, the command that removes
/// it is returned, for the uninstall to name as a next step.
pub(super) fn leave(out: &mut Out, at: &Path, yes: bool) -> Result<Option<Command>, Report> {
    // Where that can't be told, it's left for a person to remove.
    let shared = std::fs::read_to_string("/etc/passwd").map_or(true, |users| several(&users));
    leave_with(out, at, yes, shared, Path::new("sudo"))
}

/// Whether it stays with nothing asked: a yes given ahead is no yes for the
/// machine's other users, and never turns into a question.
fn left_unasked(yes: bool, shared: bool, can_ask: bool) -> bool {
    match yes {
        true => shared,
        false => !can_ask,
    }
}

/// Whether `users`, as `/etc/passwd` lists them, are several people, each of
/// whom may run Link's sandbox with the one profile.
fn several(users: &str) -> bool {
    let people = users.lines().filter(|line| {
        let uid = line.split(':').nth(2).map(str::parse::<u32>);
        matches!(uid, Some(Ok(1000..60000)))
    });
    people.count() > 1
}

/// [`leave`], on a machine others use too where `shared`, by the sudo at `sudo`.
fn leave_with(
    out: &mut Out,
    at: &Path,
    yes: bool,
    shared: bool,
    sudo: &Path,
) -> Result<Option<Command>, Report> {
    if at.symlink_metadata().is_err() {
        return Ok(None);
    }
    // Unloaded, then deleted, even where it wasn't loaded.
    let script = format!("apparmor_parser -R {0}; rm -f {0}", at.display());
    let by_hand = Command::typed(["sudo", "sh", "-c", &script].map(String::from));
    if left_unasked(yes, shared, out.can_ask()) {
        return Ok(Some(by_hand));
    }
    let agreed = out.ask(
        Question::confirm(
            sentence!("Remove {} too?", link_format::Path::new(at)),
            !shared,
        )
        .why(prose!(
            "It's the AppArmor profile Link added so bubblewrap can make sandboxes, for \
             every user of this machine. It goes with sudo."
        ))
        .yes(yes),
    )?;
    if !agreed {
        return Ok(Some(by_hand));
    }
    // sudo asks for a password on the terminal, and its lines are its own.
    drop(out.hand_over());
    let ran = link_secretive::process::command(sudo)
        .args(["sh", "-c", &script])
        .status();
    if let Err(why) = &ran {
        link_format::aside_failed("run sudo", why);
    }
    if at.symlink_metadata().is_ok() {
        return Ok(Some(by_hand));
    }
    out.block(Note(sentence!(
        "The AppArmor profile {} is removed.",
        link_format::Path::new(at)
    )));
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The profile goes with an uninstall, by sudo, and where sudo is refused
    /// the uninstall names the command that removes it.
    #[test]
    fn the_profile_goes_or_its_removal_is_named() {
        let dir = link_test_kit::TempDir::new("uninstall-profile");
        let (at, sudo) = (dir.join("lnk-bwrap"), dir.join("sudo"));
        let leave_on = |yes, shared| {
            let (mut out, _said) = Out::capture(false, &["lnk", "uninstall"]);
            leave_with(&mut out, &at, yes, shared, &sudo).unwrap()
        };
        let leave = |yes| leave_on(yes, false);
        assert!(leave(true).is_none(), "there was none");
        std::fs::write(&at, "profile").unwrap();
        // Off a terminal and with no yes, nothing runs.
        let named = leave(false).unwrap().text();
        assert!(
            named.contains("apparmor_parser -R") && named.contains(&*at.to_string_lossy()),
            "{named}"
        );
        link_test_kit::write_program(&sudo, "#!/bin/sh\nexit 1\n").unwrap();
        assert!(leave(true).is_some());
        assert!(at.exists());
        link_test_kit::write_program(&sudo, "#!/bin/sh\nexec \"$@\" 2>/dev/null\n").unwrap();
        // Another user's Link may need it.
        assert!(leave_on(true, true).is_some());
        assert!(at.exists());
        assert!(leave(true).is_none());
        assert!(!at.exists());
    }

    #[test]
    fn a_yes_given_ahead_is_never_asked_again() {
        assert!(
            left_unasked(true, true, true),
            "a shared machine's terminal"
        );
        assert!(!left_unasked(true, false, false));
        assert!(
            !left_unasked(false, true, true),
            "asked, saying who needs it"
        );
        assert!(left_unasked(false, false, false));
    }

    #[test]
    fn a_machine_is_shared_by_its_people_not_its_services() {
        let one = "root:x:0:0::/root:/bin/sh\nnobody:x:65534:65534::/:/bin/false\n\
                   ana:x:1000:1000::/home/ana:/bin/bash\n";
        assert!(!several(one));
        assert!(several(&format!(
            "{one}ben:x:1001:1001::/home/ben:/bin/bash\n"
        )));
    }
}
