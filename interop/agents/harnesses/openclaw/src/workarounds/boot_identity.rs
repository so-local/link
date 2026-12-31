//! OpenClaw's boot identity on a Mac. OpenClaw 2026.12.18 tells which
//! boot a state lock's holder is from by running `/usr/sbin/sysctl -n
//! kern.bootsessionuuid` with `spawnSync`, by absolute path and with no
//! variable to override it, in its gateway's lock, its managed handoff,
//! its state database's workers and its cron
//! (`src/infra/update-managed-service-handoff-boot.ts`). Link's sandbox
//! on a Mac withholds `kern.bootsessionuuid`, which tells which boot this
//! is, so the call fails, the holder is an "unknown host", `openclaw
//! doctor --fix` stops and `configure` fails.
//!
//! A Node preload of the adapter's own ([`place`]), loaded into each of
//! OpenClaw's processes with `NODE_OPTIONS=--require` ([`prepare`]),
//! answers exactly that call, and passes every other call through.
//! OpenClaw starts its service relay with its preloads taken from
//! `NODE_OPTIONS`, and the workers that read its state with neither that
//! nor the boot's identity, so the preload also hands both on to each
//! OpenClaw Node started without them. Its
//! answer isn't macOS's boot session ID: it's a value derived from
//! `kern.boottime`, which the sandbox lets a program read, so it tells
//! OpenClaw no more than the sandbox already does. It's the same for
//! every process all boot long, and new at each boot, which is all
//! OpenClaw's lock needs ([`identity_of`]).
//!
//! Only on a Mac: on Linux OpenClaw reads `/proc`'s boot ID, which the
//! sandbox allows. It goes once OpenClaw reads its boot identity in a way
//! the sandbox allows or lets a variable name it (the upstream report is
//! prepared, not yet filed).

use link_format::{Foreign, Report, cmd, sentence};
use serde::Deserialize;
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};

/// What `boot_identity.toml` says.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Constants {
    /// The program OpenClaw runs, and its arguments: the one call the
    /// preload answers.
    pub(crate) file: String,
    pub(crate) args: Vec<String>,
    /// The variable the preload reads the value from.
    pub(crate) variable: String,
    folder: String,
    preload: String,
    placeholder: String,
    derived_from: String,
    salt: String,
    unknown: String,
}

pub(crate) fn constants() -> &'static Constants {
    static CONSTANTS: OnceLock<Constants> = OnceLock::new();
    CONSTANTS.get_or_init(|| {
        toml::from_str(include_str!("boot_identity.toml")).expect("the boot identity's TOML")
    })
}

/// The preload's text, with the call it answers written in.
fn preload_text() -> String {
    let c = constants();
    let pin = serde_json::json!({"file": c.file, "args": c.args, "variable": c.variable});
    include_str!("boot-identity.cjs").replace(&c.placeholder, &pin.to_string())
}

/// Where the preload is among the adapter's programs `programs`.
fn preload_in(programs: &Path) -> PathBuf {
    programs
        .join(&constants().folder)
        .join(&constants().preload)
}

/// The preload, written among the adapter's programs `programs`, unless
/// it's there as it is: by `install`, as the programs are read only to
/// every run after it.
pub(crate) fn place(programs: &Path) -> std::io::Result<()> {
    let path = preload_in(programs);
    let text = preload_text();
    if std::fs::read(&path).ok().as_deref() == Some(text.as_bytes()) {
        return Ok(());
    }
    link_files::write_private(&path, text.as_bytes())
}

/// The boot's identity for OpenClaw, from when it started (`seconds` and
/// `micros` of `kern.boottime`): shaped as the UUID OpenClaw's schema
/// takes, lowercase, as a version 8 UUID of the salted start's SHA-256.
pub(crate) fn identity_of(seconds: i64, micros: i64) -> String {
    let c = constants();
    let seed = format!("{}:{}:{seconds}.{micros:06}", c.salt, c.derived_from);
    let mut bytes = link_digest::sha256_bytes(seed.as_bytes());
    bytes[6] = (bytes[6] & 0x0f) | 0x80;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = link_digest::hex(&bytes[..16]);
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// When this boot started, from `kern.boottime`, which the sandbox lets
/// a program read.
#[cfg(target_os = "macos")]
fn boottime() -> Result<(i64, i64), String> {
    let name = std::ffi::CString::new(constants().derived_from.as_str())
        .map_err(|err| format!("{}: {err}", constants().derived_from))?;
    let mut time = libc::timeval {
        tv_sec: 0,
        tv_usec: 0,
    };
    let mut size = std::mem::size_of::<libc::timeval>();
    // SAFETY: a sysctl into a value of its size.
    let got = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            (&raw mut time).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    match got {
        0 => Ok((time.tv_sec, i64::from(time.tv_usec))),
        _ => Err(std::io::Error::last_os_error().to_string()),
    }
}

#[cfg(not(target_os = "macos"))]
fn boottime() -> Result<(i64, i64), String> {
    Err(format!(
        "{} is read only on a Mac",
        constants().derived_from
    ))
}

/// `command`, one of OpenClaw's programs, with the preload among the
/// adapter's programs `programs` added to its `NODE_OPTIONS` and the
/// boot's identity in its variable: only on a Mac.
pub(crate) fn prepare(command: &mut Command, programs: &Path) {
    prepare_on(command, programs, cfg!(target_os = "macos"), boottime);
}

/// [`prepare`], on a Mac (`macos`) or not, the boot's start read by
/// `boottime`. Where it can't be read, the command is as it was, and why
/// is said beside OpenClaw's own lines: OpenClaw then names an unknown
/// host, which [`unknown_host`] blames on this workaround.
fn prepare_on(
    command: &mut Command,
    programs: &Path,
    macos: bool,
    boottime: impl FnOnce() -> Result<(i64, i64), String>,
) {
    if !macos {
        return;
    }
    let c = constants();
    let preload = preload_in(programs);
    let shown = preload.display().to_string();
    let started = boottime();
    let (seconds, micros) = match started {
        Ok(started) if !shown.contains(['"', '\\']) => started,
        failed => {
            let why = match failed {
                Err(err) => format!("{}: {err}", c.derived_from),
                Ok(_) => format!("its path has a quote or backslash: {shown}"),
            };
            link_format::aside(
                Report::warning(sentence!(
                    "OpenClaw's processes run without Local Link's answer to their boot question."
                ))
                .why(sentence!("{}.", Foreign::new(&why))),
            );
            return;
        }
    };
    let options = match command.get_envs().find(|(name, _)| *name == "NODE_OPTIONS") {
        Some((_, value)) => value.map(OsString::from),
        None => std::env::var_os("NODE_OPTIONS"),
    };
    let required = format!("--require \"{shown}\"");
    let mut options = options.unwrap_or_default();
    if !options.to_string_lossy().contains(&required) {
        if !options.is_empty() {
            options.push(" ");
        }
        options.push(&required);
    }
    command
        .env("NODE_OPTIONS", options)
        .env(&c.variable, identity_of(seconds, micros));
}

/// Whether what OpenClaw said (`text`), on a Mac (`macos`) or not, names
/// a lock's holder at an unknown host: on a Mac, the sign that its boot
/// question went unanswered.
pub(crate) fn unknown_host(text: &str, macos: bool) -> bool {
    macos && text.contains(&constants().unknown)
}

/// The failure an unknown host is on a Mac: Local Link's answer to
/// OpenClaw's boot question didn't reach it, never the person's doing.
pub(crate) fn unanswered() -> Report {
    let c = constants();
    Report::error(sentence!(
        "OpenClaw couldn't tell which boot its state lock is from, so it named an unknown host."
    ))
    .why(sentence!(
        "Local Link answers OpenClaw's {} {} through a Node preload on a Mac, as the sandbox withholds that value, and the answer didn't reach OpenClaw. That is a fault in Local Link's OpenClaw adapter, not in your setup.",
        Foreign::new(&c.file),
        Foreign::new(&c.args.join(" "))
    ))
    .next(cmd!("lnk agent log show"), "see what OpenClaw said")
}

/// Why one of OpenClaw's commands failed ([`run_quiet`]).
#[derive(Debug)]
pub(crate) enum Failed {
    /// It named an unknown host on a Mac ([`unanswered`]).
    Unanswered,
    /// Anything else: what failed, as
    /// [`link_harness_contract::harness::run_quiet`] says it.
    Ran(anyhow::Error),
}

impl From<Failed> for Report {
    fn from(failed: Failed) -> Self {
        match failed {
            Failed::Unanswered => unanswered(),
            Failed::Ran(err) => Report::from(err),
        }
    }
}

/// [`link_harness_contract::harness::run_quiet`], which also tells when
/// a failure on a Mac is [`Failed::Unanswered`]: `command` run, its
/// output shown only if it fails.
pub(crate) fn run_quiet(command: &mut Command) -> Result<(), Failed> {
    use std::io::Write;
    let args: Vec<String> = std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let named = args.join(" ");
    let output = command
        .output()
        .map_err(|err| Failed::Ran(anyhow::anyhow!("running {named}: {err}")))?;
    if output.status.success() {
        return Ok(());
    }
    let mut passed = link_format::streams::passed(link_format::streams::Stream::Err);
    if let Err(err) = passed
        .write_all(&output.stdout)
        .and_then(|()| passed.write_all(&output.stderr))
    {
        link_format::aside(link_format::Note(sentence!(
            "OpenClaw's own lines couldn't be shown ({}).",
            Foreign::new(&err.to_string())
        )));
    }
    let said = [&output.stdout, &output.stderr].map(|bytes| String::from_utf8_lossy(bytes));
    if said
        .iter()
        .any(|said| unknown_host(said, cfg!(target_os = "macos")))
    {
        return Err(Failed::Unanswered);
    }
    Err(Failed::Ran(anyhow::anyhow!(
        "{named} failed ({})",
        output.status
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(command: &Command, name: &str) -> Option<String> {
        command
            .get_envs()
            .find(|(n, _)| *n == name)
            .and_then(|(_, v)| v)
            .map(|v| v.to_string_lossy().into_owned())
    }

    /// The preload's text names the one call it answers, and its
    /// variable, from the TOML; nothing's left to write in.
    #[test]
    fn its_preload_names_the_pinned_call() {
        let text = preload_text();
        assert!(!text.contains(&constants().placeholder));
        let pin = text
            .lines()
            .find_map(|line| line.strip_prefix("const PIN = "))
            .and_then(|pin| pin.strip_suffix(';'))
            .unwrap_or_else(|| panic!("no PIN in {text}"));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(pin).unwrap(),
            serde_json::json!({
                "file": "/usr/sbin/sysctl",
                "args": ["-n", "kern.bootsessionuuid"],
                "variable": "LNK_OPENCLAW_BOOT_IDENTITY",
            })
        );
    }

    /// The identity is a lowercase UUID, as OpenClaw's schema takes it:
    /// the same for one boot, another for the next.
    #[test]
    fn its_identity_is_one_per_boot() {
        let one = identity_of(1_766_000_000, 123);
        assert_eq!(one, identity_of(1_766_000_000, 123));
        assert_ne!(one, identity_of(1_766_000_000, 124));
        assert_ne!(one, identity_of(1_766_000_001, 123));
        let parts: Vec<&str> = one.split('-').collect();
        assert_eq!(
            parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
            [8, 4, 4, 4, 12]
        );
        assert!(
            one.bytes()
                .all(|b| b == b'-' || b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
        assert!(parts[2].starts_with('8'), "{one}");
    }

    /// On a Mac, the preload joins what NODE_OPTIONS held, once, and the
    /// boot's identity is handed in; off a Mac, nothing changes.
    #[test]
    fn on_a_mac_the_preload_is_added_to_node_s_options() {
        let home = link_test_kit::TempDir::new("openclaw-boot-identity");
        let programs = Path::new("/programs");
        let mut command = link_test_kit::env::command("node", &home);
        command.env("NODE_OPTIONS", "--disable-warning=ExperimentalWarning");
        prepare_on(&mut command, programs, true, || Ok((1_766_000_000, 7)));
        let added = "--require \"/programs/boot-identity/preload.cjs\"";
        assert_eq!(
            env(&command, "NODE_OPTIONS").as_deref(),
            Some(format!("--disable-warning=ExperimentalWarning {added}").as_str())
        );
        assert_eq!(
            env(&command, "LNK_OPENCLAW_BOOT_IDENTITY"),
            Some(identity_of(1_766_000_000, 7))
        );
        prepare_on(&mut command, programs, true, || Ok((1_766_000_000, 7)));
        assert_eq!(
            env(&command, "NODE_OPTIONS")
                .unwrap()
                .matches(added)
                .count(),
            1
        );

        let mut alone = link_test_kit::env::command("node", &home);
        alone.env("NODE_OPTIONS", "");
        prepare_on(&mut alone, programs, true, || Ok((1, 2)));
        assert_eq!(env(&alone, "NODE_OPTIONS").as_deref(), Some(added));

        let mut off = link_test_kit::env::command("node", &home);
        off.env("NODE_OPTIONS", "--max-old-space-size=1024");
        prepare_on(&mut off, programs, false, || Ok((1, 2)));
        assert_eq!(
            env(&off, "NODE_OPTIONS").as_deref(),
            Some("--max-old-space-size=1024")
        );
        assert_eq!(env(&off, "LNK_OPENCLAW_BOOT_IDENTITY"), None);
    }

    /// A boot whose start can't be read leaves the command as it was.
    #[test]
    fn an_unread_boot_leaves_the_command_as_it_was() {
        let home = link_test_kit::TempDir::new("openclaw-boot-unread");
        let mut command = link_test_kit::env::command("node", &home);
        command.env("NODE_OPTIONS", "--max-old-space-size=1024");
        prepare_on(&mut command, Path::new("/programs"), true, || {
            Err("refused".into())
        });
        assert_eq!(
            env(&command, "NODE_OPTIONS").as_deref(),
            Some("--max-old-space-size=1024")
        );
        assert_eq!(env(&command, "LNK_OPENCLAW_BOOT_IDENTITY"), None);
    }

    /// An unknown host is this workaround's to answer for, on a Mac only.
    #[test]
    fn an_unknown_host_on_a_mac_names_the_workaround() {
        let said =
            "SQLite read-only worker cannot verify Gateway ownership: holder pid 7 at unknown host";
        assert!(unknown_host(said, true));
        assert!(!unknown_host(said, false));
        assert!(!unknown_host("holder pid 7 at mac.local", true));
        let report = format!("{:?}", unanswered());
        assert!(report.contains("preload"), "{report}");
        assert!(report.contains("kern.bootsessionuuid"), "{report}");
    }

    /// The preload is written among the programs, and kept as it is.
    #[test]
    fn its_preload_is_placed_among_the_programs() {
        let dir = link_test_kit::TempDir::new("openclaw-boot-preload");
        place(&dir).unwrap();
        let path = dir.join("boot-identity/preload.cjs");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), preload_text());
        place(&dir).unwrap();
        std::fs::write(&path, "old").unwrap();
        place(&dir).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), preload_text());
    }
}
