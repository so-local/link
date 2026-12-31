//! What a home holds before a harness runs in it: the shims, the `PATH`
//! and the measures folder, and whether it is fresh.

use super::*;
use anyhow::anyhow;
use link_format::WithinExt;

/// The variable holding the agent's name, in every adapter command's
/// environment.
pub const AGENT_ENV: &str = "LNK_AGENT";

/// Where a harness whose home is `home` appends its own measures
/// (`LNK_MEASURES`): in its home, the one folder it writes.
pub fn measures_of(home: &Path) -> PathBuf {
    link_files::state::path(home, link_files::state::Area::Measures)
}

/// `mktemp`, first on a sandboxed harness's PATH on macOS. There, a call
/// without a template makes its file in the per-user temp folder
/// (`/var/folders/.../T`), whatever `TMPDIR` says, and the sandbox refuses
/// that folder, which every app shares: installers calling `mktemp -d`
/// (uv's, in one harness's) failed. This makes it in `TMPDIR`, the home's
/// `tmp`; a call with a template or `-p` goes to `/usr/bin/mktemp` as is.
const MKTEMP: &str = r#"#!/bin/sh
# Written by lnk: see MKTEMP in the agent module's src/adapter/home.rs.
real=/usr/bin/mktemp
case "$TMPDIR" in /*) ;; *) exec "$real" "$@" ;; esac
flags='' prefix=tmp next=''
for arg in "$@"; do
  if [ -n "$next" ]; then prefix=$arg; next=; continue; fi
  case "$arg" in
    -t) next=1 ;;
    -t?*) prefix=${arg#-t} ;;
    -[dqu] | -[dqu][dqu] | -[dqu][dqu][dqu]) flags="$flags $arg" ;;
    *) exec "$real" "$@" ;;
  esac
done
[ -z "$next" ] || exec "$real" "$@"
# shellcheck disable=SC2086
exec "$real" $flags "${TMPDIR%/}/$prefix.XXXXXXXXXX"
"#;

/// Whether harness home `dir` holds nothing but what Local Link puts
/// there, its `tmp` folder ([`Boxed::new`]): its harness was never
/// installed in it.
pub(super) fn fresh(dir: &Path) -> bool {
    std::fs::read_dir(dir).map_or(true, |entries| {
        entries.flatten().all(|e| e.file_name() == "tmp")
    })
}

/// Whether harness `name`'s download of `what` may go ahead: with `yes`,
/// unasked; in a `terminal`, as `ask` answers; else not, saying how.
pub(super) fn runtime_asked(
    name: &str,
    what: &str,
    yes: bool,
    terminal: bool,
    ask: impl FnOnce() -> anyhow::Result<bool>,
) -> anyhow::Result<()> {
    if yes {
        return Ok(());
    }
    ensure!(
        terminal,
        "{name} downloads {what} the first time: run this in a terminal to be asked, or add --yes"
    );
    if !ask()? {
        return Err(link_format::refused(anyhow!(
            "{name} isn't installed: lnk agent harness set {name} asks again"
        )));
    }
    Ok(())
}

/// Writes Local Link's shims into `dir/exec/agents/shims`, where `dir` is
/// Local Link's own folder (`~/.lnk`), unless they're there as they are,
/// and returns that folder. `lnk` runs outside any sandbox, so it follows
/// no link on the way, whoever may have put one there. Each folder is
/// opened from the one holding it, a link in its place refused, and a
/// shim is written as a new file then renamed over whatever is at its
/// name, a link included, never through it.
pub(super) fn write_shims(dir: &Path) -> anyhow::Result<PathBuf> {
    link_files::create_private_dir(dir)?;
    let shims = link_files::layout::Hidden::Shims.at(dir);
    let relative = Path::new(link_files::layout::Hidden::Shims.relative());
    let folder = crate::layout::step_down(dir, relative, Some(0o755))?;
    let name = std::path::Path::new(link_files::layout::Hidden::Mktemp.relative())
        .file_name()
        .expect("the shim has a name");
    let current = folder.open_entry(name).ok().and_then(|file| {
        let meta = file.metadata().ok()?;
        (meta.is_file() && meta.len() == MKTEMP.len() as u64).then_some(())?;
        let mut text = String::new();
        std::io::Read::read_to_string(&mut std::io::Read::take(file, meta.len()), &mut text)
            .ok()?;
        Some(text)
    });
    if current.as_deref() == Some(MKTEMP) {
        return Ok(shims);
    }
    let temp = std::ffi::OsString::from(format!(
        ".mktemp.{}.{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let written = (|| -> std::io::Result<()> {
        link_files::write_program(&shims.join(&temp), MKTEMP)?;
        folder.rename(&temp, name)
    })();
    if written.is_err() {
        link_format::aside_unless_missing(&shims.join(&temp), folder.remove_file(&temp));
    }
    written.within(format!("writing {}", shims.join(name).display()))?;
    Ok(shims)
}

/// The system's PATH, the one its `[commands]` names are found on
/// ([`crate::sandbox_file::PATH`]), so a name runs the program its grant
/// names; with (macOS, `developer_tools`) the real developer tools first
/// ([`crate::programs::developer_tools`]).
pub(super) fn path(developer_tools: bool) -> String {
    let mut folders = match developer_tools {
        true => crate::programs::developer_tools(),
        false => Vec::new(),
    };
    folders.push(crate::sandbox_file::PATH.into());
    folders.join(":")
}

/// What the connections of agent `settings` that harness `adapter` speaks
/// itself keep in its home ([`connection_state`]). An error where one's
/// module doesn't say: what it keeps would be taken for something else.
pub fn logins_of(adapter: &Adapter, settings: &settings::Settings) -> anyhow::Result<Vec<String>> {
    let speaks = adapter.connections();
    let mut kept = Vec::new();
    for (name, connection) in &settings.connections {
        if connection.about.cli && speaks.contains(name) {
            let said = connection_state(name);
            kept.extend(said.ok_or_else(|| unsaid(name, link_core::module_present(name)))?);
        }
    }
    Ok(kept)
}

/// Connection `name` didn't say what it keeps of its sign-in: its module isn't
/// here, or it's `here` and failed, which is said as it does.
fn unsaid(name: &str, here: bool) -> anyhow::Error {
    match here {
        false => link_format::refused(anyhow!(
            "{name}'s module isn't here to say what it keeps of its sign-in: lnk module add {name} \
             adds it, then run this again"
        )),
        true => link_format::refused(anyhow!(
            "{name}'s module is here and didn't say what it keeps of its sign-in, for the reason \
             above: lnk module show {name} shows which it is, and once it answers, run this again"
        )),
    }
}

/// What connection `connection`'s module keeps in a harness's home (`lnk-<connection>
/// cli state --json`): `~/`-relative paths, none that leaves the home.
fn connection_state(connection: &str) -> Option<Vec<String>> {
    #[derive(serde::Deserialize)]
    struct Said {
        state: Vec<String>,
    }
    let program = link_core::find_module(connection)?;
    crate::answered::json_of::<Said>(
        link_secretive::process::ours(program)
            .args(["cli", "state", "--json"])
            .stdin(std::process::Stdio::null()),
        &format!("{connection} cli state"),
    )
    .map(|said| {
        said.state
            .into_iter()
            .filter(|path| {
                path.strip_prefix("~/").is_some_and(|rest| {
                    !rest.is_empty()
                        && rest
                            .split('/')
                            .all(|part| !part.is_empty() && part != "." && part != "..")
                })
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A module that's here and failed isn't one to add.
    #[test]
    fn a_connection_that_doesnt_answer_is_told_from_one_that_isnt_here() {
        let gone = unsaid("signal", false).to_string();
        assert!(gone.contains("lnk module add signal"), "{gone}");
        let failed = unsaid("signal", true).to_string();
        assert!(!failed.contains("module add"), "{failed}");
        assert!(failed.contains("lnk module show signal"), "{failed}");
    }

    /// A harness runs on the PATH its `[commands]` names are found on, so
    /// a name it runs is the program the grant of it names.
    #[test]
    fn a_harness_runs_on_the_path_its_grants_are_found_on() {
        assert_eq!(path(false), crate::sandbox_file::PATH);
    }

    /// A harness's runtime download is asked first in a terminal, needs
    /// --yes without one, and a no installs nothing.
    #[test]
    fn a_runtime_is_asked_for_first() {
        let asked = std::cell::Cell::new(false);
        let ask = |answer: bool| {
            let asked = &asked;
            move || {
                asked.set(true);
                Ok(answer)
            }
        };
        runtime_asked("deepseek", "packages", false, true, ask(true)).unwrap();
        assert!(asked.replace(false));
        let no = runtime_asked("deepseek", "packages", false, true, ask(false)).unwrap_err();
        assert!(
            no.to_string()
                .contains("lnk agent harness set deepseek asks again"),
            "{no}"
        );
        assert!(asked.replace(false));
        let script = runtime_asked("deepseek", "packages", false, false, ask(true)).unwrap_err();
        assert!(script.to_string().contains("or add --yes"), "{script}");
        assert!(!asked.get());
        runtime_asked("deepseek", "packages", true, false, ask(false)).unwrap();
        assert!(!asked.get());
    }

    #[test]
    fn a_home_with_only_links_own_is_fresh() {
        let dir = link_test_kit::TempDir::new("fresh-home");
        assert!(fresh(&dir.join("none")));
        std::fs::create_dir_all(dir.join("tmp")).unwrap();
        assert!(fresh(&dir));
        std::fs::create_dir_all(dir.join(".deepseek")).unwrap();
        assert!(!fresh(&dir));
    }

    /// A link where a shim goes, or on the way there, is never written
    /// through, and what it points to is left as it was.
    #[test]
    fn a_shim_is_never_written_through_a_link() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let root = link_test_kit::TempDir::new("shim-links");
        let yours = root.join("yours");
        std::fs::create_dir_all(&yours).unwrap();
        let key = yours.join("authorized_keys");
        let untouched = |home: &Path| {
            assert_eq!(std::fs::read_to_string(&key).unwrap(), "ssh-ed25519 mine");
            assert_eq!(
                std::fs::metadata(&key).unwrap().permissions().mode() & 0o777,
                0o600
            );
            assert_eq!(
                std::fs::read_dir(&yours).unwrap().count(),
                1,
                "nothing made in the folder a link points to ({})",
                home.display()
            );
        };
        let fresh = |name: &str| {
            std::fs::write(&key, "ssh-ed25519 mine").unwrap();
            std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o600)).unwrap();
            let home = root.join(name);
            std::fs::create_dir_all(&home).unwrap();
            home
        };

        // The shim itself: the link is replaced, its target isn't.
        let home = fresh("file");
        std::fs::create_dir_all(home.join("exec/agents/shims")).unwrap();
        symlink(&key, home.join("exec/agents/shims/mktemp")).unwrap();
        let shims = write_shims(&home).unwrap();
        untouched(&home);
        let shim = shims.join("mktemp");
        assert!(std::fs::symlink_metadata(&shim).unwrap().is_file());
        assert_eq!(std::fs::read_to_string(&shim).unwrap(), MKTEMP);
        assert_eq!(
            std::fs::metadata(&shim).unwrap().permissions().mode() & 0o777,
            0o755
        );
        // Written once: a second start leaves it.
        write_shims(&home).unwrap();

        // A folder on the way: refused.
        for (name, link) in [
            ("exec", "exec"),
            ("owner", "exec/agents"),
            ("shims", "exec/agents/shims"),
        ] {
            let home = fresh(name);
            std::fs::create_dir_all(home.join(link).parent().unwrap()).unwrap();
            symlink(&yours, home.join(link)).unwrap();
            let refused = format!("{:#}", write_shims(&home).unwrap_err());
            let named = format!("{} is a link:", home.join(link).display());
            assert!(refused.starts_with(&named), "{refused}");
            untouched(&home);
        }
    }

    /// The macOS `mktemp` shim makes what's asked in `TMPDIR`, and leaves a
    /// call with a template as it is (run here with this system's mktemp).
    #[test]
    #[cfg(unix)]
    fn mktemp_makes_its_files_in_tmpdir() {
        let root = link_test_kit::TempDir::new("shim");
        let shims = write_shims(&root).unwrap();
        let tmp = root.join("tmp");
        std::fs::create_dir_all(&tmp).unwrap();
        let mktemp = |args: &[&str], tmpdir: Option<&Path>| {
            let mut command = link_test_kit::env::command(shims.join("mktemp"), &root);
            command.args(args).env_remove("TMPDIR");
            if let Some(dir) = tmpdir {
                command.env("TMPDIR", dir);
            }
            let out = command.output().unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            PathBuf::from(String::from_utf8_lossy(&out.stdout).trim())
        };
        let made = mktemp(&["-d"], Some(&tmp));
        assert!(made.starts_with(&tmp) && made.is_dir(), "{made:?}");
        let file = mktemp(&[], Some(&tmp));
        assert!(file.starts_with(&tmp) && file.is_file(), "{file:?}");
        let named = mktemp(&["-t", "x"], Some(&tmp));
        let name = named.file_name().unwrap().to_string_lossy().to_string();
        assert!(
            named.parent() == Some(&*tmp) && name.starts_with("x."),
            "{named:?}"
        );
        let template = root.join("keep.XXXXXX");
        let kept = mktemp(&["-d", template.to_str().unwrap()], Some(&tmp));
        let name = kept.file_name().unwrap().to_string_lossy().to_string();
        assert!(
            kept.parent() == Some(&*root) && name.starts_with("keep.") && kept.is_dir(),
            "{kept:?}"
        );
    }
}
