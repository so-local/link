//! Install and maintain the ordinary box's privileged launch boundary.

use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Stdio;

use anyhow::ensure;
use link_format::WithinExt;
use link_sandbox::cli::SandboxWorkersArgs as Workers;
use link_sandbox_contract::box_workers::{self, Settings};

pub(crate) fn workers(given: Workers) -> anyhow::Result<()> {
    if given.reap {
        return link_sandbox_confine::linux::workers::reap();
    }
    if given.uninstall {
        return uninstall();
    }
    if given.deconfigure {
        return deconfigure();
    }
    ensure!(
        link_machine::machine::kind()?.is_box(),
        "only a made box installs worker identities"
    );
    if given.install {
        let settings = Settings::Ordinary {
            controller: box_workers::current()?,
        };
        let exe = std::env::current_exe()?;
        // This first install precedes the closefrom rule. Its only input is stdin.
        let mut command = if unsafe { libc::geteuid() } == 0 {
            link_secretive::process::command(exe)
        } else {
            let mut command = link_secretive::process::command("/usr/bin/sudo");
            command.args(["-n", "-E", "--"]).arg(exe);
            command
        };
        let mut child = command
            .args(["workers", "--configure"])
            .stdin(Stdio::piped())
            .spawn()?;
        child
            .stdin
            .take()
            .within("worker settings input")?
            .write_all(&link_files::saved::print_json(&settings)?)?;
        ensure!(
            child.wait()?.success(),
            "installing the worker launcher failed"
        );
        return Ok(());
    }
    if !given.configure {
        return Err(link_format::refused(anyhow::anyhow!(
            "use lnk sandbox workers --install"
        )));
    }
    // SAFETY: geteuid has no failure.
    ensure!(
        unsafe { libc::geteuid() } == 0,
        "configuring the worker launcher requires root"
    );
    let mut bytes = Vec::new();
    std::io::stdin().take(4097).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 4096, "worker settings is too large");
    let settings: Settings = link_files::saved::parse_json(&bytes)?;
    let Settings::Ordinary { controller } = &settings else {
        anyhow::bail!("only the box controller installs this launcher")
    };
    link_sandbox_confine::linux::workers::provision()?;
    ensure!(
        controller.groups.first() == Some(&controller.gid),
        "the primary controller group comes first"
    );
    // The launcher's folder is every worker's way to it, so it's open to
    // all whatever umask this was started with (a closed one refused every
    // agent's start on a box, Dec 5 2026).
    let programs = link_files::layout::SystemRoot::Exec.path();
    std::fs::create_dir_all(&programs)?;
    std::fs::set_permissions(&programs, std::fs::Permissions::from_mode(0o755))?;
    for dir in [
        programs,
        link_files::layout::SystemRoot::Settings.path(),
        PathBuf::from("/etc/sudoers.d"),
    ] {
        std::fs::create_dir_all(&dir)?;
        link_files::fs::check_folders(
            &dir.join("entry"),
            link_files::fs::Trust {
                owners: &[0],
                deny_mode: 0o022,
                ancestors: true,
                no_link: true,
            },
        )?;
    }
    let program = box_workers::program();
    let temporary =
        program.with_extension(format!("worker-install-{}", link_files::random_token()?));
    let mut installed = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o700)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(&temporary)?;
    std::io::copy(
        &mut std::fs::File::open(std::env::current_exe()?)?,
        &mut installed,
    )?;
    installed.set_permissions(std::fs::Permissions::from_mode(0o755))?;
    installed.sync_all()?;
    drop(installed);
    std::fs::rename(&temporary, program)?;
    std::fs::File::open(program.parent().within("worker program folder")?)?.sync_all()?;
    link_files::write_private(
        box_workers::settings_path(),
        &link_files::saved::print_json(&settings)?,
    )?;
    std::fs::set_permissions(
        box_workers::settings_path(),
        std::fs::Permissions::from_mode(0o644),
    )?;
    // This changes descriptor handling only. It grants no additional sudo access.
    let sudoers = Path::new(SUDOERS);
    link_files::write_private(
        sudoers,
        format!(
            "Defaults!{} closefrom_override,!secure_path\n",
            box_workers::program().display()
        )
        .as_bytes(),
    )?;
    std::fs::set_permissions(sudoers, std::fs::Permissions::from_mode(0o440))?;
    let unit = format!(
        "[Unit]\nDescription=Remove interrupted Link worker identities\nAfter=local-fs.target\nBefore=multi-user.target\n\n[Service]\nType=oneshot\nExecStart={} sandbox workers --reap\n\n[Install]\nWantedBy=multi-user.target\n",
        box_workers::program().display()
    );
    link_files::write_private(Path::new(REAP_UNIT), unit.as_bytes())?;
    let status = link_secretive::process::command("/usr/bin/systemctl")
        .args(["enable", REAP_SERVICE])
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .status()?;
    ensure!(status.success(), "enabling interrupted-worker cleanup");
    Ok(())
}

/// The boot service that reaps interrupted workers.
const REAP_SERVICE: &str = "lnk-workers-reap.service";

/// Its unit.
const REAP_UNIT: &str = "/etc/systemd/system/lnk-workers-reap.service";

/// The sudoers rule the launcher's descriptors need.
const SUDOERS: &str = "/etc/sudoers.d/lnk-worker-descriptors";

/// `--uninstall`: root removes the launcher (`--deconfigure`), with sudo
/// as `--install` asks it. Nothing installed is nothing to do.
fn uninstall() -> anyhow::Result<()> {
    let installed = [box_workers::program(), box_workers::settings_path()]
        .iter()
        .any(|p| p.exists())
        || Path::new(REAP_UNIT).exists()
        || Path::new(SUDOERS).exists();
    if !installed {
        return Ok(());
    }
    let exe = std::env::current_exe()?;
    let mut command = if unsafe { libc::geteuid() } == 0 {
        link_secretive::process::command(exe)
    } else {
        let mut command = link_secretive::process::command("/usr/bin/sudo");
        command.args(["-E", "--"]).arg(exe);
        command
    };
    ensure!(
        command
            .args(["workers", "--deconfigure"])
            .status()?
            .success(),
        "removing the worker launcher failed"
    );
    Ok(())
}

/// `--deconfigure`, as root: interrupted workers reaped first, then the
/// boot service, the sudoers rule, the settings and the program. The
/// worker ID counter stays, so an ID is never given twice, even after a
/// new install.
fn deconfigure() -> anyhow::Result<()> {
    // SAFETY: geteuid has no failure.
    ensure!(
        unsafe { libc::geteuid() } == 0,
        "removing the worker launcher requires root"
    );
    if box_workers::settings_path().exists() {
        link_sandbox_confine::linux::workers::reap()?;
    }
    if Path::new(REAP_UNIT).exists() {
        let systemctl = |args: &[&str]| {
            link_secretive::process::command("/usr/bin/systemctl")
                .args(args)
                .env_clear()
                .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
                .status()
        };
        ensure!(
            systemctl(&["disable", REAP_SERVICE])?.success(),
            "disabling interrupted-worker cleanup"
        );
        remove(Path::new(REAP_UNIT))?;
        ensure!(
            systemctl(&["daemon-reload"])?.success(),
            "reloading systemd after removing interrupted-worker cleanup"
        );
    }
    for path in [
        Path::new(SUDOERS),
        box_workers::settings_path(),
        box_workers::program(),
    ] {
        remove(path)?;
    }
    Ok(())
}

/// `path` removed; one already gone is no error.
fn remove(path: &Path) -> anyhow::Result<()> {
    match std::fs::remove_file(path) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
            Err(err).within(format!("removing {}", path.display()))
        }
        _ => Ok(()),
    }
}
