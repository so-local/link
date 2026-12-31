//! Running a harness's own installer: fetched from where it's pinned,
//! checked, and only then run.

use super::{SYSTEM_CAS, run, trusting_machine_cas, verify};

/// A harness's official installer script, pinned: fetched from its
/// project's repository at a fixed commit, and run only if its SHA-256 is
/// this one.
pub struct Installer {
    /// The harness's name, for messages.
    pub name: &'static str,
    /// Where the script is, at a fixed commit (never a moving URL).
    pub url: &'static str,
    /// The script's SHA-256, hex.
    pub sha256: &'static str,
    /// Other pinned files the script sources from its own directory.
    pub companions: &'static [InstallerFile],
}

/// Another pinned file an [`Installer`] needs beside its main script.
pub struct InstallerFile {
    /// The single path component the installer opens.
    pub name: &'static str,
    /// Where the file is, at the same fixed commit as the installer.
    pub url: &'static str,
    /// The file's SHA-256, hex.
    pub sha256: &'static str,
}

/// Downloads `installer` and its companions into a private directory in
/// the harness's home, checks them, and runs the main script with `bash`
/// and `args`. Nothing runs if any download isn't the pinned file.
pub fn run_installer(installer: &Installer, args: &[&std::ffi::OsStr]) -> anyhow::Result<()> {
    run_installer_with(installer, args, &[])
}

/// [`run_installer`], the script also given the variables `env`, each a
/// name and its value: an adapter's settings for the tools its installer
/// runs, such as where they install what they download.
pub fn run_installer_with(
    installer: &Installer,
    args: &[&std::ffi::OsStr],
    env: &[(&str, &std::ffi::OsStr)],
) -> anyhow::Result<()> {
    run_installer_in(&link_files::home_dir(), installer, args, env)
}

/// [`run_installer_with`], its private directory made in `home`: for an
/// install outside Link, a folder of Link's own rather than the home
/// folder, which isn't Link's.
pub fn run_installer_in(
    home: &std::path::Path,
    installer: &Installer,
    args: &[&std::ffi::OsStr],
    env: &[(&str, &std::ffi::OsStr)],
) -> anyhow::Result<()> {
    std::fs::create_dir_all(home)?;
    let dir = home.join(format!("lnk-installer-{}", std::process::id()));
    let script = dir.join("install.sh");
    link_format::aside_unless_missing(&dir, std::fs::remove_dir_all(&dir));
    let result = (|| {
        std::fs::create_dir(&dir)?;
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
        let bytes = link_runtime::block_on(link_artifact::Cache::shared()?.bytes(
            installer.url,
            installer.sha256,
            5 * 1024 * 1024,
        ))?;
        link_files::write_private(&script, &bytes)?;
        verify(installer.name, installer.sha256, &std::fs::read(&script)?)?;
        for companion in installer.companions {
            let path = companion_path(&dir, companion.name)?;
            let bytes = link_runtime::block_on(link_artifact::Cache::shared()?.bytes(
                companion.url,
                companion.sha256,
                5 * 1024 * 1024,
            ))?;
            link_files::write_private(&path, &bytes)?;
            verify(companion.name, companion.sha256, &std::fs::read(path)?)?;
        }
        watching_memory(installer.name, || {
            run(trusting_machine_cas(
                link_secretive::process::command("bash")
                    .arg(&script)
                    .args(args)
                    .envs(env.iter().copied()),
                SYSTEM_CAS,
            ))
        })
    })();
    link_format::aside_unless_missing(&dir, std::fs::remove_dir_all(&dir));
    result
}

/// Runs `install`, a step of installing `name`. When it fails and the
/// kernel killed a program for memory meanwhile, the error says so: an
/// installer often ends with words of its own that name no memory.
pub fn watching_memory(
    name: &str,
    install: impl FnOnce() -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let before = oom_kills();
    let result = install();
    let Err(err) = result else {
        return Ok(());
    };
    match (before, oom_kills()) {
        (Some(before), Some(after)) if after > before => {
            let on_box = is_box(&link_files::layout::System::MachineKind.path());
            Err(err.context(out_of_memory(name, &proc_text("meminfo"), on_box)))
        }
        _ => Err(err),
    }
}

/// Whether root's machine-kind file at `path` says this is a box; a
/// machine without one is a person's computer.
fn is_box(path: &std::path::Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|kind| kind.lines().any(|l| l == "kind = \"box\""))
}

/// A file of `/proc`; empty where there is none (macOS), which only
/// leaves the installer's own error to stand.
fn proc_text(file: &str) -> String {
    std::fs::read_to_string(std::path::Path::new("/proc").join(file)).unwrap_or_default()
}

/// How many programs the kernel has killed for memory since it started.
fn oom_kills() -> Option<u64> {
    number_after(&proc_text("vmstat"), "oom_kill")
}

fn number_after(text: &str, key: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        (words.next() == Some(key))
            .then(|| words.next()?.parse().ok())
            .flatten()
    })
}

/// What to say of an install of `name` the kernel ran out of memory for,
/// on the machine `meminfo` describes.
fn out_of_memory(name: &str, meminfo: &str, on_box: bool) -> String {
    let has = number_after(meminfo, "MemTotal:").map_or(String::new(), |kb| {
        format!(", which has {:.1} GB", kb as f64 / 1_048_576.0)
    });
    let next = if on_box {
        "make a bigger box with lnk box create <cloud> --machine.memory 4GB, and move the agent \
         there"
    } else {
        "close other programs and try again"
    };
    format!("installing {name} ran out of memory on this machine{has}. Next: {next}")
}

/// A companion remains beside the installer: never an absolute path or
/// a path that can leave its private directory.
pub(super) fn companion_path(
    dir: &std::path::Path,
    name: &str,
) -> anyhow::Result<std::path::PathBuf> {
    let mut components = std::path::Path::new(name).components();
    anyhow::ensure!(
        matches!(components.next(), Some(std::path::Component::Normal(_)))
            && components.next().is_none(),
        "the pinned installer companion name {name:?} isn't a file name"
    );
    Ok(dir.join(name))
}

#[cfg(test)]
mod memory_tests {
    #[test]
    fn an_install_out_of_memory_says_so_and_what_to_do() {
        assert_eq!(
            super::number_after("oom 1\noom_kill 3\n", "oom_kill"),
            Some(3)
        );
        let meminfo = "MemTotal:        2014000 kB\n";
        let said = super::out_of_memory("Hermes", meminfo, true);
        assert!(said.contains("ran out of memory"), "{said}");
        assert!(said.contains("which has 1.9 GB"), "{said}");
        assert!(
            said.contains("lnk box create <cloud> --machine.memory 4GB"),
            "{said}"
        );
        let said = super::out_of_memory("Hermes", meminfo, false);
        assert!(
            said.contains("close other programs and try again"),
            "{said}"
        );
        assert!(!said.contains("lnk box"), "{said}");
    }
}
