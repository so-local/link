//! Finding the Chromium program on this machine: by its names on PATH,
//! then where a Mac keeps it. A program found is the one the browser
//! starts inside its sandbox, so it's never a launcher script: a script
//! runs there and is refused the programs it calls (`id`, the engine it
//! starts). A distribution launcher is swapped for its engine, and any
//! other script for the program its `exec` line starts, while that is a
//! program; a script starting none is passed over, and the search goes on.
//! What a person or an agent types to start it, a launcher on PATH, and
//! each script it runs on the way, is kept beside the engine
//! ([`Launch`]), for a sandbox that lets them start it.

use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::{constants, program};
use anyhow::{Result, bail};

/// The spec's setting naming the browser's program, as a refusal names it.
const SETTING: &str = "[tool.browser] program";

/// Chromium as this machine starts it: the program itself ([`find_chromium`]),
/// and the launcher scripts that start it, in the order they run, from
/// the one found on PATH: none when that is the program itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Launch {
    pub engine: PathBuf,
    pub scripts: Vec<PathBuf>,
}

/// Chromium on this machine: on PATH, or where a Mac keeps it, never a
/// launcher script. None here, or only scripts starting none, is refused
/// naming `[tool.browser] program`.
pub fn find_chromium() -> Result<PathBuf> {
    find_launch().map(|launch| launch.engine)
}

/// [`find_chromium`], with the launcher scripts that start it.
pub fn find_launch() -> Result<Launch> {
    find_launch_on(std::env::var_os("PATH").as_deref())
}

/// [`find_launch`] on `path`, a PATH such as the one an agent's programs
/// run with.
pub fn find_launch_on(path: Option<&OsStr>) -> Result<Launch> {
    find_on(path, constants::CHROMIUMS, constants::MAC_CHROMIUMS)
}

/// [`find_launch`] on `path`, by `names`, then in `places`.
pub(crate) fn find_on(path: Option<&OsStr>, names: &[&str], places: &[&str]) -> Result<Launch> {
    let mut scripts = Vec::new();
    let found = path.into_iter().flat_map(|path| {
        names.iter().flat_map(move |name| {
            std::env::split_paths(path)
                .map(move |dir| dir.join(name))
                .collect::<Vec<_>>()
        })
    });
    let places = places.iter().map(PathBuf::from);
    for candidate in found.chain(places).filter(|p| p.is_file()) {
        let passed = scripts.len();
        if let Some(engine) = engine(candidate, &mut scripts) {
            return Ok(Launch {
                engine,
                scripts: scripts.split_off(passed),
            });
        }
    }
    if !scripts.is_empty() {
        let shown: Vec<_> = scripts.iter().map(|s| s.display().to_string()).collect();
        bail!(
            "only launcher scripts here ({}): a script runs inside the browser's sandbox and is \
             refused the programs it calls. Name the Chromium program it starts in the agent's \
             spec ({SETTING})",
            shown.join(", ")
        );
    }
    bail!(
        "no Chromium here: {}, or name its program in the agent's spec ({SETTING}) or with \
         lnk-browser-tool serve --chromium",
        install()
    )
}

/// How to install a browser the search finds, on this system. On Linux
/// that's Google Chrome's Debian package, as root: Ubuntu's Chromium, a
/// box's among them, is a snap, which can't start in the browser's
/// sandbox.
fn install() -> String {
    if cfg!(target_os = "linux") {
        format!(
            "install Google Chrome's Debian package as root (curl -fsSLo chrome.deb {}, then sudo \
             apt-get install -y ./chrome.deb), never Ubuntu's Chromium, a snap, which can't start \
             in the browser's sandbox",
            constants::CHROME_DEB_URL
        )
    } else {
        "install Google Chrome or Chromium".to_owned()
    }
}

/// `candidate`'s engine: itself when it's a program, a distribution
/// launcher's engine, or the program a launcher script starts, followed
/// through at most [`constants::LAUNCHER_DEPTH`] scripts. None for a
/// script starting no program; each script passed is kept in `scripts`.
fn engine(candidate: PathBuf, scripts: &mut Vec<PathBuf>) -> Option<PathBuf> {
    let mut program = chromium_program(candidate);
    for _ in 0..=constants::LAUNCHER_DEPTH {
        if program::check(&program, SETTING).is_ok() {
            return Some(program);
        }
        if !program::script(&program).unwrap_or(false) {
            return None;
        }
        scripts.push(program.clone());
        program = chromium_program(started(&program)?);
    }
    None
}

/// The program the script `script` starts: the last `exec` line naming
/// one by its absolute path, as a launcher ends
/// (`exec /opt/chromium/chrome "$@"`). None where it names none so.
pub(crate) fn started(script: &Path) -> Option<PathBuf> {
    let mut text = String::new();
    std::fs::File::open(script)
        .ok()?
        .take(constants::LAUNCHER_BYTES)
        .read_to_string(&mut text)
        .ok()?;
    text.lines().rev().find_map(exec_target)
}

/// The program a shell's `exec` line starts, when it's named by an
/// absolute path with nothing left to expand.
fn exec_target(line: &str) -> Option<PathBuf> {
    let mut words = line.split_whitespace();
    // `exec` may follow a `;`, `&&` or `||`: its own word, wherever it is.
    words.by_ref().find(|word| *word == "exec")?;
    let mut target = None;
    while let Some(word) = words.next() {
        match word {
            // `exec -a <name>`: the name the program is given.
            "-a" => {
                words.next();
            }
            option if option.starts_with('-') => {}
            word => {
                target = Some(word.trim_matches(['"', '\'']));
                break;
            }
        }
    }
    let target = target?;
    (target.starts_with('/') && !target.contains('$')).then(|| PathBuf::from(target))
}

/// Resolve a distribution launcher to its engine, preserving other programs.
pub fn chromium_program(program: PathBuf) -> PathBuf {
    let real = std::fs::canonicalize(&program).unwrap_or_else(|_| program.clone());
    for (launcher, engine) in constants::PACKAGED_CHROMIUMS {
        if std::fs::canonicalize(launcher).is_ok_and(|path| path == real)
            && Path::new(engine).is_file()
        {
            return PathBuf::from(engine);
        }
    }
    program
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_test_kit::TempDir;

    /// `bytes` written to `name` in `dir`, executable.
    fn program(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.join(name);
        link_test_kit::write_program_with_mode(&path, bytes, 0o755).unwrap();
        path
    }

    /// The search on `dir` alone, by the one name `google-chrome`.
    fn search(dir: &Path) -> Result<PathBuf> {
        find_on(Some(dir.as_os_str()), &["google-chrome"], &[]).map(|launch| launch.engine)
    }

    /// A container's launcher, as games met it: a script named
    /// `google-chrome` first on PATH that adds a flag for root and execs
    /// the engine. The search finds the engine it starts, never the script.
    #[test]
    fn a_launcher_script_is_followed_to_the_program_it_starts() {
        let dir = TempDir::new("browser-find-launcher");
        let engine = program(&dir, "chrome", b"\x7fELF\x02\x01\x01");
        let launcher = format!(
            "#!/bin/sh\n[ \"$(id -u)\" -ne 0 ] || set -- --no-sandbox \"$@\"\nexec {} \"$@\"\n",
            engine.display()
        );
        let bin = dir.join("bin");
        std::fs::create_dir(&bin).unwrap();
        let script = program(&bin, "google-chrome", launcher.as_bytes());
        assert_eq!(search(&bin).unwrap(), engine);
        // The launcher is kept beside it, what an agent types to start it.
        let launch = find_on(Some(bin.as_os_str()), &["google-chrome"], &[]).unwrap();
        assert_eq!(launch.scripts, vec![script]);
    }

    /// A script starting no program it names by its path is passed over,
    /// and the search goes on to the next place on PATH; with none left,
    /// the refusal names the scripts and `[tool.browser] program`.
    #[test]
    fn a_script_starting_no_program_is_passed_over() {
        let dir = TempDir::new("browser-find-scripts");
        let first = dir.join("first");
        let second = dir.join("second");
        std::fs::create_dir(&first).unwrap();
        std::fs::create_dir(&second).unwrap();
        let script = program(
            &first,
            "google-chrome",
            b"#!/bin/sh\nexec \"$HERE/chrome\" \"$@\"\n",
        );
        let refused = format!("{:#}", search(&first).unwrap_err());
        assert!(
            refused.contains("only launcher scripts")
                && refused.contains(&script.display().to_string())
                && refused.contains(SETTING),
            "{refused}"
        );
        let engine = program(&second, "google-chrome", b"\x7fELF\x02\x01\x01");
        let path = std::env::join_paths([&first, &second]).unwrap();
        let found = find_on(Some(&path), &["google-chrome"], &[]).unwrap();
        assert_eq!(found.engine, engine);
        // A script passed over on the way isn't one that starts it.
        assert!(found.scripts.is_empty(), "{found:?}");
    }

    /// No Chromium at all names the setting too.
    #[test]
    fn none_here_names_the_setting() {
        let dir = TempDir::new("browser-find-none");
        let refused = format!("{:#}", search(&dir).unwrap_err());
        assert!(
            refused.contains("no Chromium here") && refused.contains(SETTING),
            "{refused}"
        );
    }

    /// On Linux, no Chromium names the one install that works on Ubuntu,
    /// a box among them: Google Chrome's Debian package, as root. Ubuntu's
    /// Chromium is a snap, which can't start in the browser's sandbox, so
    /// "install Chromium" alone sends a person to an install that fails
    /// (dogfood, Vibe Coder's Eyes on a Bare Machine).
    #[cfg(target_os = "linux")]
    #[test]
    fn none_here_on_linux_names_chromes_debian_package() {
        let dir = TempDir::new("browser-find-none-linux");
        let refused = format!("{:#}", search(&dir).unwrap_err());
        for said in [
            constants::CHROME_DEB_URL,
            "sudo apt-get install -y ./chrome.deb",
            "snap",
        ] {
            assert!(refused.contains(said), "no {said:?} in: {refused}");
        }
        assert!(!refused.contains("install Chromium or"), "{refused}");
    }

    /// The program an `exec` line starts: an absolute path, after its
    /// options; a path left to the shell to expand starts none here.
    #[test]
    fn an_exec_line_names_its_program() {
        let cases = [
            ("exec /opt/pw/chromium \"$@\"", Some("/opt/pw/chromium")),
            (
                "  exec -a \"$0\" '/opt/c/chrome' \"$@\"",
                Some("/opt/c/chrome"),
            ),
            ("cd /x && exec /usr/lib/c/chrome", Some("/usr/lib/c/chrome")),
            ("exec \"$HERE/chrome\" \"$@\"", None),
            ("exec chrome", None),
            ("echo /opt/c/chrome", None),
        ];
        for (line, want) in cases {
            assert_eq!(exec_target(line), want.map(PathBuf::from), "{line}");
        }
    }
}
