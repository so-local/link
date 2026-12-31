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
//!
//! None is taken from a folder the agent writes ([`Written`]), a script's
//! program and the script alike: each is passed over and said.

use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::written::Written;
use crate::{constants, program};
use anyhow::Result;

/// The spec's setting naming the browser's program, as a refusal names it.
const SETTING: &str = "[tool.browser] program";

/// Chromium as this machine starts it: the program itself ([`find_chromium`]),
/// and the launcher scripts that start it, in the order they run, from
/// the one found on PATH: none when that is the program itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Launch {
    pub engine: PathBuf,
    pub scripts: Vec<PathBuf>,
    /// What was passed over before it, being in a folder the agent writes.
    pub passed: Vec<PathBuf>,
}

/// No browser found: why, and what was passed over looking, being in a
/// folder the agent writes.
#[derive(Debug)]
pub struct NoLaunch {
    said: String,
    pub passed: Vec<PathBuf>,
}

impl std::fmt::Display for NoLaunch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.said)
    }
}

impl std::error::Error for NoLaunch {}

/// `passed`, programs a search passed over, said with why and what to do.
/// None for none.
pub fn passed_over(passed: &[PathBuf]) -> Option<String> {
    if passed.is_empty() {
        return None;
    }
    let shown: Vec<_> = passed.iter().map(|p| p.display().to_string()).collect();
    Some(format!(
        "passed over in a folder the agent writes, where it could change what starts: {}",
        shown.join(", ")
    ))
}

/// Chromium on this machine: on PATH, where a Mac keeps it, or in
/// Playwright's folder, never a launcher script. None here, or only scripts starting none, is refused
/// naming `[tool.browser] program`.
pub fn find_chromium() -> Result<PathBuf> {
    find_launch(&Written::default()).map(|launch| launch.engine)
}

/// [`find_chromium`], with the launcher scripts that start it, none of
/// them in a folder of `written`, the agent's.
pub fn find_launch(written: &Written) -> Result<Launch> {
    let playwright = std::env::var_os("PLAYWRIGHT_BROWSERS_PATH")
        .map(|folder| playwrights(Path::new(&folder)))
        .unwrap_or_default();
    let places: Vec<&str> = constants::MAC_CHROMIUMS
        .iter()
        .copied()
        .chain(playwright.iter().map(String::as_str))
        .collect();
    find_on(
        std::env::var_os("PATH").as_deref(),
        constants::CHROMIUMS,
        &places,
        written,
    )
}

/// The Chromiums Playwright keeps in `folder`, its newest build first.
fn playwrights(folder: &Path) -> Vec<String> {
    let mut builds: Vec<(u64, PathBuf)> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let build = name.strip_prefix(constants::PLAYWRIGHT_BUILD)?;
            Some((build.parse().ok()?, entry.path()))
        })
        .collect();
    builds.sort();
    let programs = builds.iter().rev().flat_map(|(_, build)| {
        let programs = constants::PLAYWRIGHT_PROGRAMS.iter();
        programs.map(|program| build.join(program))
    });
    programs
        .filter_map(|program| program.to_str().map(str::to_string))
        .collect()
}

/// [`find_launch`] on `path`, a PATH such as the one an agent's programs
/// run with. An error is a [`NoLaunch`].
pub fn find_launch_on(path: Option<&OsStr>, written: &Written) -> Result<Launch> {
    find_on(
        path,
        constants::CHROMIUMS,
        constants::MAC_CHROMIUMS,
        written,
    )
}

/// [`find_launch`] on `path`, by `names`, then in `places`.
pub(crate) fn find_on(
    path: Option<&OsStr>,
    names: &[&str],
    places: &[&str],
    written: &Written,
) -> Result<Launch> {
    let mut scripts = Vec::new();
    let mut passed_by = Vec::new();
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
        if let Some(engine) = engine(candidate, &mut scripts, written, &mut passed_by) {
            return Ok(Launch {
                engine,
                scripts: scripts.split_off(passed),
                passed: passed_by,
            });
        }
    }
    let after = passed_over(&passed_by)
        .map(|said| format!("; {said}"))
        .unwrap_or_default();
    let shown: Vec<_> = scripts.iter().map(|s| s.display().to_string()).collect();
    let said = match shown.is_empty() {
        false => format!(
            "only launcher scripts here ({}): a script runs inside the browser's sandbox and is \
             refused the programs it calls. Name the Chromium program it starts ({SETTING}) with \
             lnk agent start --tool.browser.program <path>{after}",
            shown.join(", ")
        ),
        true => format!(
            "no Chromium here: {}, or name its program ({SETTING}) with lnk agent start \
             --tool.browser.program <path>{after}",
            install()
        ),
    };
    Err(NoLaunch {
        said,
        passed: passed_by,
    }
    .into())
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
/// None too once one of them, or the engine, is in a folder of `written`:
/// it's kept in `passed`.
fn engine(
    candidate: PathBuf,
    scripts: &mut Vec<PathBuf>,
    written: &Written,
    passed: &mut Vec<PathBuf>,
) -> Option<PathBuf> {
    if written.holds(&candidate) {
        passed.push(candidate);
        return None;
    }
    let mut program = chromium_program(candidate);
    // What the last launcher's `exec` line hands the program it starts.
    let mut handed = Vec::new().into_iter();
    for _ in 0..=constants::LAUNCHER_DEPTH {
        if written.holds(&program) {
            passed.push(program);
            return None;
        }
        if program::check(&program, SETTING).is_ok() {
            return Some(program);
        }
        if !program::script(&program).unwrap_or(false) {
            return None;
        }
        scripts.push(program.clone());
        // A wrapper that names no program starts the one it was handed.
        let next = match started(&program) {
            Some(line) => {
                handed = line.into_iter();
                handed.next()?
            }
            None => handed.next()?,
        };
        program = chromium_program(next);
    }
    None
}

/// The program the script `script` starts, and each it hands that one
/// first: the last `exec` line naming one by its absolute path, as a
/// launcher ends (`exec /opt/chromium/chrome "$@"`, or through a wrapper,
/// `exec /opt/keep-on /opt/chromium/chrome "$@"`). None where it names
/// none so.
pub(crate) fn started(script: &Path) -> Option<Vec<PathBuf>> {
    let mut text = String::new();
    std::fs::File::open(script)
        .ok()?
        .take(constants::LAUNCHER_BYTES)
        .read_to_string(&mut text)
        .ok()?;
    text.lines().rev().find_map(exec_targets)
}

/// The programs a shell's `exec` line names by an absolute path with
/// nothing left to expand: the one it starts, then each handed to it.
fn exec_targets(line: &str) -> Option<Vec<PathBuf>> {
    let mut words = line.split_whitespace();
    // `exec` may follow a `;`, `&&` or `||`: its own word, wherever it is.
    words.by_ref().find(|word| *word == "exec")?;
    let mut targets = Vec::new();
    while let Some(word) = words.next() {
        match word {
            // `exec -a <name>`: the name the program is given.
            "-a" if targets.is_empty() => {
                words.next();
            }
            option if option.starts_with('-') && targets.is_empty() => {}
            word => {
                let word = word.trim_matches(['"', '\'']);
                if !word.starts_with('/') || word.contains('$') {
                    break;
                }
                targets.push(PathBuf::from(word));
            }
        }
    }
    (!targets.is_empty()).then_some(targets)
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
        find_on(
            Some(dir.as_os_str()),
            &["google-chrome"],
            &[],
            &Written::default(),
        )
        .map(|launch| launch.engine)
    }

    /// A launcher that starts a wrapper and hands it the program, as
    /// games met it: `exec <wrapper> <chrome> "$@"`, the wrapper a script
    /// naming no program itself. The search takes the program handed on,
    /// and keeps the wrapper with the launchers.
    #[test]
    fn a_wrapper_handed_the_program_is_followed_to_it() {
        let dir = TempDir::new("browser-find-wrapper");
        let engine = program(&dir, "chrome", b"\x7fELF\x02\x01\x01");
        let wrapper = program(
            &dir,
            "keep-on",
            b"#!/usr/bin/perl\nmy ($program, @given) = @ARGV;\nexec {$program} $program, @given;\n",
        );
        let bin = dir.join("bin");
        std::fs::create_dir(&bin).unwrap();
        let launcher = format!(
            "#!/bin/sh\nexec \"{}\" \"{}\" \"$@\"\n",
            wrapper.display(),
            engine.display()
        );
        let script = program(&bin, "google-chrome", launcher.as_bytes());
        let launch = find_on(
            Some(bin.as_os_str()),
            &["google-chrome"],
            &[],
            &Written::default(),
        )
        .unwrap();
        assert_eq!(launch.engine, engine);
        assert_eq!(launch.scripts, vec![script, wrapper]);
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
        let launch = find_on(
            Some(bin.as_os_str()),
            &["google-chrome"],
            &[],
            &Written::default(),
        )
        .unwrap();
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
        let found = find_on(Some(&path), &["google-chrome"], &[], &Written::default()).unwrap();
        assert_eq!(found.engine, engine);
        // A script passed over on the way isn't one that starts it.
        assert!(found.scripts.is_empty(), "{found:?}");
    }

    /// A `chromium` in a folder the agent writes is passed over for the
    /// browser in a folder it doesn't, and said; so is one a link there
    /// leads to, one a link elsewhere leads there to, a script there, and
    /// a program there that a script elsewhere starts.
    #[test]
    fn nothing_in_a_folder_the_agent_writes_is_taken() {
        let dir = TempDir::new("browser-find-written");
        let [safe, theirs, linked] = ["safe", "theirs", "linked"].map(|name| {
            let folder = dir.join(name);
            std::fs::create_dir(&folder).unwrap();
            folder
        });
        const ELF: &[u8] = b"\x7fELF\x02\x01\x01";
        let real = program(&safe, "google-chrome", ELF);
        let planted = program(&theirs, "chromium", ELF);
        // Reached as another folder by a link, it's still that folder.
        std::os::unix::fs::symlink(&theirs, dir.join("other-name")).unwrap();
        let written = Written::new(&[dir.join("other-name"), dir.join("missing")]).unwrap();
        let names = ["chromium", "google-chrome"];
        let on = |folders: &[&PathBuf]| {
            let path = std::env::join_paths(folders).unwrap();
            find_on(Some(&path), &names, &[], &written)
        };
        let found = on(&[&safe, &theirs]).unwrap();
        assert_eq!((found.engine, found.passed), (real.clone(), vec![planted]));

        let at = linked.join("chromium");
        let passed = |what: &str| {
            let found = on(&[&linked, &safe]).unwrap();
            assert_eq!(found.engine, real, "{what}");
            assert_eq!(found.passed.len(), 1, "{what}: {found:?}");
            assert!(found.scripts.is_empty(), "{what}: {found:?}");
            std::fs::remove_file(&at).unwrap();
        };
        std::os::unix::fs::symlink(theirs.join("chromium"), &at).unwrap();
        passed("a link into it");
        // Out again: the link in between is still the agent's to change.
        std::os::unix::fs::symlink(&real, theirs.join("out")).unwrap();
        std::os::unix::fs::symlink("../theirs/out", &at).unwrap();
        passed("a link through it");
        let script = format!("#!/bin/sh\nexec {}\n", theirs.join("chromium").display());
        program(&linked, "chromium", script.as_bytes());
        let found = on(&[&linked, &safe]).unwrap();
        assert_eq!(found.engine, real);
        assert_eq!(found.passed, vec![theirs.join("chromium")]);

        let script = format!("#!/bin/sh\nexec {}\n", real.display());
        let planted = program(&theirs, "chromium", script.as_bytes());
        let refused = format!("{:#}", on(&[&theirs]).unwrap_err());
        assert!(
            refused.contains("no Chromium here")
                && refused.contains("a folder the agent writes")
                && refused.contains(&planted.display().to_string()),
            "{refused}"
        );
    }

    /// Playwright's newest build is found in its folder, by its number and
    /// not its name's order.
    #[test]
    fn playwrights_newest_build_is_found() {
        let dir = TempDir::new("browser-find-playwright");
        for at in ["chromium-999/chrome-linux", "chromium-1243/chrome-linux64"] {
            std::fs::create_dir_all(dir.join(at)).unwrap();
            program(&dir.join(at), "chrome", b"\x7fELF\x02\x01\x01");
        }
        std::fs::create_dir(dir.join("ffmpeg-1011")).unwrap();
        let places = playwrights(dir.path());
        let places: Vec<&str> = places.iter().map(String::as_str).collect();
        let found = find_on(None, &[], &places, &Written::default()).unwrap();
        assert_eq!(
            found.engine,
            dir.join("chromium-1243/chrome-linux64/chrome")
        );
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
            let started = exec_targets(line).map(|targets| targets[0].clone());
            assert_eq!(started, want.map(PathBuf::from), "{line}");
        }
    }
}
