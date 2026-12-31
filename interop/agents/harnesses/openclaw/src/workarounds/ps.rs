//! A `ps` of the adapter's own, for Codex's runtime. That runtime comes
//! with OpenClaw's Codex plugin (`openclaw/codex`), which runs Codex's
//! app-server for an OpenAI model. The server reads a process's state
//! and start time by running `ps -p <pid> -o stat= -o lstart=`, found on
//! PATH (codex-rs/app-server-daemon/src/backend/pid.rs,
//! `read_process_details`). The system's `ps` is setuid on a Mac, and
//! macOS never runs a setuid program in the sandbox, so the server fails.
//!
//! This program is `lnk-openclaw` run by the name `ps`, through a link
//! in a folder of its own among the adapter's programs ([`place`]). It
//! answers that one question, for a process it can see, in macOS `ps`'s
//! own format, and refuses any other. It reads the process from libproc
//! on a Mac and from `/proc` on Linux, where its tests run.
//!
//! It sits first on the PATH of OpenClaw's programs only on a Mac, with
//! an OpenAI model, where the system's `ps` can't run ([`first_on_path`]).
//! Without the plugin, OpenClaw runs OpenAI's models through its own
//! embedded runtime, which never runs `ps`. The stand-in goes once Codex
//! reads the process itself (the upstream report is prepared, not yet
//! filed).

use serde::Deserialize;
use std::{
    ffi::OsString,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    sync::OnceLock,
};

/// What `ps.toml` says: the stand-in's name, its folder, the system's
/// own `ps`, and how it prints.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Constants {
    name: String,
    folder: String,
    system: PathBuf,
    lstart_format: String,
    widths: Widths,
}

/// Each field's column width, as macOS's `ps` pads it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Widths {
    stat: usize,
    lstart: usize,
}

fn constants() -> &'static Constants {
    static CONSTANTS: OnceLock<Constants> = OnceLock::new();
    CONSTANTS
        .get_or_init(|| toml::from_str(include_str!("ps.toml")).expect("the ps stand-in's ps.toml"))
}

/// Whether this program was run by the stand-in's name, `argv0` its
/// first argument.
pub(crate) fn called(argv0: Option<&OsString>) -> bool {
    argv0
        .map(Path::new)
        .and_then(Path::file_name)
        .is_some_and(|name| name == constants().name.as_str())
}

/// A field `-o` names.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Field {
    /// `stat=`: its state, as letters.
    Stat,
    /// `lstart=`: when it started, in full.
    Lstart,
}

/// What it was asked: one process, and its fields in order.
#[derive(Debug, PartialEq)]
struct Asked {
    pid: u32,
    fields: Vec<Field>,
}

/// `args` (after the program's name) as the one question it answers:
/// `-p <pid>` and one or more of `-o stat=` and `-o lstart=`, in any
/// order, each once. `None` for anything else.
fn asked(args: &[String]) -> Option<Asked> {
    let (mut pid, mut fields) = (None, Vec::new());
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        let value = args.next()?;
        match flag.as_str() {
            "-p" if pid.is_none() => {
                pid = Some(value.parse::<u32>().ok().filter(|p| *p > 0)?);
            }
            "-o" => {
                let field = match value.as_str() {
                    "stat=" => Field::Stat,
                    "lstart=" => Field::Lstart,
                    _ => return None,
                };
                if fields.contains(&field) {
                    return None;
                }
                fields.push(field);
            }
            _ => return None,
        }
    }
    (!fields.is_empty()).then_some(Asked { pid: pid?, fields })
}

/// What it reads of a process.
#[derive(Debug)]
struct Process {
    /// Its state's letter: `R`, `S`, `T`, `Z`, and on Linux its own
    /// others (`D`, `I`, ...).
    state: char,
    nice: i32,
    /// Whether it leads its session.
    leader: bool,
    /// Whether it's in its terminal's foreground process group.
    foreground: bool,
    /// When it started, in seconds since 1970.
    started: i64,
}

impl Process {
    /// Its `stat` letters, as macOS's `ps` writes them: its state, `<`
    /// or `N` for a raised or lowered priority, `s` for a session
    /// leader and `+` in the foreground.
    fn stat(&self) -> String {
        let mut stat = String::from(self.state);
        match self.nice {
            n if n < 0 => stat.push('<'),
            n if n > 0 => stat.push('N'),
            _ => {}
        }
        if self.leader {
            stat.push('s');
        }
        if self.foreground {
            stat.push('+');
        }
        stat
    }

    /// Its `lstart`, in this machine's time zone.
    fn lstart(&self) -> Result<String, String> {
        let at = jiff::Timestamp::from_second(self.started)
            .map_err(|err| format!("its start, {}, isn't a time: {err}", self.started))?;
        Ok(at
            .to_zoned(jiff::tz::TimeZone::system())
            .strftime(&constants().lstart_format)
            .to_string())
    }

    /// Its line, `fields` in order, each padded to its width and one
    /// space between two.
    fn line(&self, fields: &[Field]) -> Result<String, String> {
        let widths = &constants().widths;
        let mut columns = Vec::new();
        for field in fields {
            let (value, width) = match field {
                Field::Stat => (self.stat(), widths.stat),
                Field::Lstart => (self.lstart()?, widths.lstart),
            };
            columns.push(format!("{value:<width$}"));
        }
        Ok(columns.join(" ") + "\n")
    }
}

/// Process `pid` from `/proc`: `None` when there's none to see.
#[cfg(target_os = "linux")]
fn read(pid: u32) -> Result<Option<Process>, String> {
    let path = format!("/proc/{pid}/stat");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("reading {path}: {err}")),
    };
    let bad = || format!("{path} isn't as Linux writes it: {text:?}");
    // Its name, in parentheses, may hold anything: the fields are after
    // its last `)`, the state first.
    let fields: Vec<&str> = text
        .rsplit_once(')')
        .ok_or_else(bad)?
        .1
        .split_whitespace()
        .collect();
    let field = |n: usize| fields.get(n).copied().ok_or_else(bad);
    let number = |n: usize| field(n)?.parse::<i64>().map_err(|_| bad());
    let (pgrp, session, tpgid) = (number(2)?, number(3)?, number(5)?);
    let nice = i32::try_from(number(16)?).map_err(|_| bad())?;
    let ticks = number(19)?;
    let stat = std::fs::read_to_string("/proc/stat")
        .map_err(|err| format!("reading /proc/stat: {err}"))?;
    let boot = stat
        .lines()
        .find_map(|line| line.strip_prefix("btime "))
        .ok_or("/proc/stat names no btime")?
        .trim()
        .parse::<i64>()
        .map_err(|err| format!("/proc/stat's btime isn't a time: {err}"))?;
    // SAFETY: sysconf reads a constant of the system's.
    let hertz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if hertz <= 0 {
        return Err("the system's clock ticks (_SC_CLK_TCK) are unknown".into());
    }
    Ok(Some(Process {
        state: field(0)?.chars().next().ok_or_else(bad)?,
        nice,
        leader: session == i64::from(pid),
        foreground: tpgid > 0 && pgrp == tpgid,
        started: boot + ticks / hertz,
    }))
}

/// Process `pid` from libproc, as macOS's `ps` reads it: `None` when
/// there's none to see.
#[cfg(target_os = "macos")]
fn read(pid: u32) -> Result<Option<Process>, String> {
    let id = libc::pid_t::try_from(pid).map_err(|_| format!("{pid} isn't a process's number"))?;
    // SAFETY: proc_bsdinfo is plain numbers, for which zero is a value.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    // SAFETY: the buffer is a proc_bsdinfo of `size` bytes.
    let got =
        unsafe { libc::proc_pidinfo(id, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    if got != size {
        let err = std::io::Error::last_os_error();
        return match err.raw_os_error() {
            Some(libc::ESRCH) => Ok(None),
            _ => Err(format!("reading process {pid}: {err}")),
        };
    }
    let state = match info.pbi_status {
        libc::SIDL | libc::SRUN => 'R',
        libc::SSLEEP => 'S',
        libc::SSTOP => 'T',
        libc::SZOMB => 'Z',
        _ => '?',
    };
    // SAFETY: getsid reads a process's session.
    let session = unsafe { libc::getsid(id) };
    Ok(Some(Process {
        state,
        nice: info.pbi_nice,
        leader: session == id,
        foreground: info.e_tpgid != 0 && info.pbi_pgid == info.e_tpgid,
        started: i64::try_from(info.pbi_start_tvsec)
            .map_err(|_| format!("process {pid}'s start isn't a time"))?,
    }))
}

/// The stand-in, run as `ps` with `args` (its name first): the line it
/// was asked for and success, or a failure, as macOS's `ps` ends with
/// none to show.
pub(crate) fn run(args: Vec<OsString>) -> ExitCode {
    let given: Vec<String> = args
        .iter()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let utf8 = args.iter().all(|arg| arg.to_str().is_some());
    let Some(asked) = asked(&given).filter(|_| utf8) else {
        return refused(&format!(
            "this is Local Link's stand-in for ps, which answers only \
             -p <pid> -o stat= -o lstart=, not: {}",
            given.join(" ")
        ));
    };
    let line = match read(asked.pid) {
        Ok(Some(process)) => process.line(&asked.fields),
        Ok(None) => return ExitCode::FAILURE,
        Err(err) => Err(err),
    };
    let written = line.and_then(|line| {
        link_format::streams::protocol()
            .write_all(line.as_bytes())
            .map_err(|err| format!("writing its answer: {err}"))
    });
    match written {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => refused(&err),
    }
}

/// A failure, `why` on stderr as `ps` writes its own for the program
/// that ran it, which reads it.
fn refused(why: &str) -> ExitCode {
    let line = format!("ps: {why}\n");
    if let Err(err) = link_format::streams::protocol_on(link_format::streams::Stream::Err)
        .write_all(line.as_bytes())
    {
        link_format::aside(link_format::Note(link_format::sentence!(
            "The ps stand-in couldn't say why it failed ({}).",
            link_format::Foreign::new(&err.to_string())
        )));
    }
    ExitCode::FAILURE
}

/// The stand-in's link among the adapter's programs `programs`, to
/// `installed`, this adapter: made, or made again if it names another.
pub(crate) fn place(programs: &Path, installed: &Path) -> std::io::Result<()> {
    let folder = programs.join(&constants().folder);
    let link = folder.join(&constants().name);
    if std::fs::read_link(&link).is_ok_and(|to| to == installed) {
        return Ok(());
    }
    std::fs::create_dir_all(&folder)?;
    let aside = folder.join(format!("{}.new", constants().name));
    match std::fs::remove_file(&aside) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => return Err(err),
        _ => {}
    }
    std::os::unix::fs::symlink(installed, &aside)?;
    std::fs::rename(&aside, &link)
}

/// `command`, one of OpenClaw's programs, with the stand-in's folder
/// among `programs` first on its PATH: only on a Mac, with an OpenAI
/// model (`openai`), where the system's `ps` can't run.
pub(crate) fn first_on_path(command: &mut Command, programs: &Path, openai: bool) {
    if !cfg!(target_os = "macos") || !openai || system_runs() {
        return;
    }
    let path = match command.get_envs().find(|(name, _)| *name == "PATH") {
        Some((_, value)) => value.map(OsString::from),
        None => std::env::var_os("PATH"),
    };
    let mut first = programs.join(&constants().folder).into_os_string();
    if let Some(path) = path.filter(|p| !p.is_empty()) {
        first.push(":");
        first.push(path);
    }
    command.env("PATH", first);
}

/// Whether the system's `ps` runs here, asked once: it doesn't in the
/// sandbox on a Mac. Why it doesn't is said once, beside OpenClaw's
/// own lines.
fn system_runs() -> bool {
    static RUNS: OnceLock<bool> = OnceLock::new();
    *RUNS.get_or_init(|| {
        let ran = link_secretive::process::command(&constants().system)
            .args(["-p", &std::process::id().to_string(), "-o", "stat="])
            .stdin(std::process::Stdio::null())
            .output();
        let why = match ran {
            Ok(out) if out.status.success() => return true,
            Ok(out) => format!(
                "{}: {}",
                out.status,
                String::from_utf8_lossy(&out.stderr[..out.stderr.len().min(500)]).trim()
            ),
            Err(err) => err.to_string(),
        };
        link_format::aside(link_format::Note(link_format::sentence!(
            "The system's ps can't run here ({}), so OpenClaw's programs run Local Link's stand-in for it.",
            link_format::Foreign::new(&why)
        )));
        false
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<String> {
        line.split_whitespace().map(String::from).collect()
    }

    /// Only Codex's question, its fields in any order, each once.
    #[test]
    fn it_takes_only_codex_s_question() {
        assert_eq!(
            asked(&args("-p 42 -o stat= -o lstart=")),
            Some(Asked {
                pid: 42,
                fields: vec![Field::Stat, Field::Lstart]
            })
        );
        assert_eq!(
            asked(&args("-o lstart= -p 7 -o stat=")),
            Some(Asked {
                pid: 7,
                fields: vec![Field::Lstart, Field::Stat]
            })
        );
        assert_eq!(asked(&args("-p 7 -o stat=")).unwrap().fields, [Field::Stat]);
        for refused in [
            "",
            "aux",
            "-p 7",
            "-p 0 -o stat=",
            "-p x -o stat=",
            "-p 7 -p 8 -o stat=",
            "-p 7 -o stat= -o stat=",
            "-p 7 -o pid=",
            "-p 7 -o stat",
            "-p 7 -o stat= -A",
            "-p 7 -o",
        ] {
            assert_eq!(asked(&args(refused)), None, "{refused}");
        }
    }

    /// Its line as macOS's `ps` prints it: each column padded to its
    /// width, one space between two, the last padded too.
    #[test]
    fn it_prints_as_macos_ps_does() {
        let process = Process {
            state: 'S',
            nice: 0,
            leader: true,
            foreground: false,
            started: 0,
        };
        let line = process.line(&[Field::Stat, Field::Lstart]).unwrap();
        assert_eq!(&line[..5], "Ss   ");
        assert_eq!(line.len(), 4 + 1 + 28 + 1, "{line:?}");
        assert!(line.ends_with('\n'));
        let lstart = process.lstart().unwrap();
        // `Thu Jan  1 00:00:00 1970`, in this machine's zone.
        assert_eq!(lstart.len(), 24, "{lstart:?}");
        assert!(
            lstart.ends_with("1970") || lstart.ends_with("1969"),
            "{lstart:?}"
        );
        assert_eq!(process.line(&[Field::Stat]).unwrap(), "Ss  \n");
        for (nice, foreground, stat) in [(-5, true, "R<+"), (5, false, "RN")] {
            let process = Process {
                state: 'R',
                nice,
                leader: false,
                foreground,
                started: 0,
            };
            assert_eq!(process.stat(), stat);
        }
    }

    /// Run by the name `ps`, wherever its link is.
    #[test]
    fn it_is_called_by_its_name() {
        assert!(called(Some(&OsString::from("ps"))));
        assert!(called(Some(&OsString::from("/x/ps-stand-in/ps"))));
        assert!(!called(Some(&OsString::from("lnk-openclaw"))));
        assert!(!called(None));
    }

    /// Its link is made, kept, and made again when it names another.
    #[test]
    fn its_link_names_this_adapter() {
        let dir = link_test_kit::TempDir::new("ps-link");
        let installed = dir.join("bin/lnk-openclaw");
        place(&dir, &installed).unwrap();
        let link = dir.join("ps-stand-in/ps");
        assert_eq!(std::fs::read_link(&link).unwrap(), installed);
        place(&dir, &installed).unwrap();
        let other = dir.join("elsewhere");
        place(&dir, &other).unwrap();
        assert_eq!(std::fs::read_link(&link).unwrap(), other);
    }

    /// Off a Mac, OpenClaw's PATH is as it was.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn off_a_mac_its_path_is_unchanged() {
        let mut command = link_secretive::process::command("openclaw");
        command.env("PATH", "/usr/bin");
        first_on_path(&mut command, Path::new("/programs"), true);
        let path = command
            .get_envs()
            .find(|(name, _)| *name == "PATH")
            .and_then(|(_, value)| value);
        assert_eq!(path, Some(std::ffi::OsStr::new("/usr/bin")));
    }
}
