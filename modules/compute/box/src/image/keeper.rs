//! The keeper of secrets on a box that `lnk box image create` saves:
//! asked to go when it keeps nothing, and made again after.

use link_box::said::words;
use link_box::ssh;
use link_format::{Exit, Name, Report, WithinExt, clean, cmd, sentence};

/// The shell lines running `lnk secret keeper <verb>` on the box and
/// printing `had <code>`, its exit code, then all it said, its errors
/// among it, for [`answered`] to read.
fn keeper_run(verb: &str) -> String {
    format!(
        "said=$(\"$HOME/.lnk/exec/bin/lnk\" secret keeper {verb} </dev/null 2>&1)\n\
         printf 'had %s\\n%s\\n' \"$?\" \"$said\"\n"
    )
}

/// A script asking the box's keeper of secrets to go, as `lnk secret
/// keeper delete` does once it keeps no one's secrets: `none` when the box
/// has no keeper, else what [`keeper_run`] prints. The keeper's own
/// answer, never a look into its store, which isn't the box's user's to
/// read.
fn keeper_delete_script() -> String {
    format!(
        "if getent passwd {user} >/dev/null; then\n{run}else echo none; fi\n",
        user = link_secret_contract::keeper::KEEPER_USER,
        run = keeper_run("delete"),
    )
}

/// The script making the box's keeper of secrets again, as its setup
/// made it.
fn keeper_create_script() -> String {
    keeper_run("create --yes")
}

/// What `lnk secret keeper` said on the box, as [`keeper_run`] prints it:
/// its exit code, and its words, bounded and on one line.
fn answered(said: &str) -> anyhow::Result<(u8, String)> {
    let (first, words) = said.split_once('\n').unwrap_or((said, ""));
    let code: u8 = first
        .trim()
        .strip_prefix("had ")
        .and_then(|c| c.parse().ok())
        .within(format!(
            "the box didn't say what its keeper answered: {}",
            clean(said.trim())
        ))?;
    Ok((code, link_format::said(words.trim().as_bytes())))
}

/// What the box's keeper of secrets answered when asked to go.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Keeper {
    /// The box has none.
    None,
    /// It kept nothing, and is gone.
    Removed,
    /// It keeps secrets, so it stays.
    Keeps,
}

/// The keeper of secrets on the box at `ip`, asked to go: removed when it
/// keeps nothing, so its store, which an image would carry and no scan
/// here can read, isn't on the disk saved.
pub(super) fn remove_keeper(ip: &str) -> anyhow::Result<Keeper> {
    let said = ssh::script_output(ip, &keeper_delete_script())?;
    if said.trim() == "none" {
        return Ok(Keeper::None);
    }
    match answered(&said)? {
        (0, _) => Ok(Keeper::Removed),
        (c, _) if c == Exit::Refused.code() => Ok(Keeper::Keeps),
        (c, words) => anyhow::bail!("the box's keeper of secrets failed to go (exit {c}): {words}"),
    }
}

/// The keeper of secrets on the box at `ip`, made again.
pub(super) fn keeper_back(ip: &str) -> anyhow::Result<()> {
    let said = ssh::script_output(ip, &keeper_create_script())
        .within("making the box's keeper of secrets again")?;
    match answered(&said)? {
        (0, _) => Ok(()),
        (c, words) => {
            anyhow::bail!("the box's keeper of secrets couldn't be made again (exit {c}): {words}")
        }
    }
}

/// A warning that box `shown` has no keeper of secrets, since making it
/// again failed with `err`.
pub(super) fn keeper_missing(shown: &Name, err: &anyhow::Error) -> Report {
    Report::warning(sentence!(
        "{} has no keeper of secrets now, since it couldn't be made again.",
        shown
    ))
    .why(words(err))
    .next(
        cmd!("lnk box run {} -- secret keeper create", shown),
        "make it again",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The create script on a box whose `lnk` fails: its exit code, and
    /// what it said on its stderr, both kept.
    #[test]
    fn a_failing_keeper_keeps_its_words() {
        let home = link_test_kit::TempDir::new("keeper");
        std::fs::create_dir_all(home.join(".lnk/exec/bin")).unwrap();
        link_test_kit::write_program(
            &home.join(".lnk/exec/bin/lnk"),
            "#!/bin/sh\necho shown\necho 'the keeper broke' >&2\nexit 3\n",
        )
        .unwrap();
        let output = link_test_kit::env::command("/bin/sh", &home)
            .arg("-c")
            .arg(keeper_create_script())
            .output()
            .unwrap();
        assert!(output.status.success());
        let said = String::from_utf8(output.stdout).unwrap();
        let (code, words) = answered(&said).unwrap();
        assert_eq!(code, 3);
        assert!(words.contains("the keeper broke"), "{words}");
        assert!(words.contains("shown"), "{words}");
    }

    /// A keeper that went says so, and an answer with no code is none.
    #[test]
    fn a_keepers_answer_is_its_code_first() {
        assert_eq!(answered("had 0\n\n").unwrap(), (0, String::new()));
        assert!(answered("hello\n").is_err());
    }
}
