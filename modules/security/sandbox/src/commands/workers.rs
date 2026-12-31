//! Install and maintain the ordinary box's privileged launch boundary.

use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Stdio;

use anyhow::ensure;
use link_format::{Note, Out, Report, WithinExt, cmd, sentence};
use link_sandbox::cli::SandboxWorkersArgs as Workers;
use link_sandbox_contract::box_workers::{self, Settings};

pub(crate) fn workers(out: &mut Out, given: Workers) -> anyhow::Result<()> {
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
    if let Some(slots) = given.packed {
        // A packed box's sandboxes run as its slots' own users, which a
        // service on the box makes: no controller, and no launcher of its own.
        // SAFETY: geteuid has no failure.
        ensure!(
            unsafe { libc::geteuid() } == 0,
            "marking a box packed requires root"
        );
        box_workers::check_slots(&slots).map_err(link_format::refused)?;
        return write_settings(
            box_workers::settings_path(),
            &link_files::saved::print_json(&Settings::Packed { slots })?,
        );
    }
    if given.install {
        // Root's launcher of a newer release stays, and installs itself.
        if let Some(copy) = link_core::release::newer_copy(box_workers::program()) {
            let status = link_secretive::process::command(&copy)
                .args(["workers", "--install"])
                .status()
                .within(format!("running {}", copy.display()))?;
            ensure!(
                status.success(),
                "{} workers --install failed ({status})",
                copy.display()
            );
            return Ok(());
        }
        let installing = box_workers::to_install()?;
        if let Some(why) = &installing.unread {
            out.block(Report::warning(sentence!(
                "The record of who launches work couldn't be read, so it's written anew: {}.",
                link_format::clean(why)
            )));
        }
        if installing.another_keeps {
            let uid = installing.controller.uid;
            let name = link_machine::machine::user_name_of(uid).unwrap_or(uid.to_string());
            out.block(Note(sentence!(
                "The box stays {}'s, who alone launches work. To change that: {}, then {}.",
                link_format::clean(&name),
                cmd!("lnk sandbox workers --uninstall"),
                cmd!("lnk sandbox workers --install")
            )));
        }
        let settings = Settings::Ordinary {
            controller: installing.controller,
        };
        let exe = link_secretive::process::program()?;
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
                group: None,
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
        &mut std::fs::File::open(link_secretive::process::program()?)?,
        &mut installed,
    )?;
    installed.set_permissions(std::fs::Permissions::from_mode(0o755))?;
    installed.sync_all()?;
    drop(installed);
    std::fs::rename(&temporary, program)?;
    std::fs::File::open(program.parent().within("worker program folder")?)?.sync_all()?;
    write_settings(
        box_workers::settings_path(),
        &link_files::saved::print_json(&settings)?,
    )?;
    // The program just installed keeps what each box user's sessions reach
    // in a folder of theirs, which a user added by an older one lacks.
    let places = link_sandbox_contract::box_users::Places::here();
    for name in link_sandbox_contract::box_users::names(&places)? {
        if let Err(err) = link_sandbox_contract::box_users::make_wire(&places, &name) {
            link_format::aside_failed(&format!("make {name}'s log folder"), &err);
        }
    }
    // This changes descriptor and environment handling only. It grants
    // no additional sudo access.
    let sudoers = Path::new(SUDOERS);
    link_files::write_private(sudoers, sudoers_rule(box_workers::program()).as_bytes())?;
    std::fs::set_permissions(sudoers, std::fs::Permissions::from_mode(0o440))?;
    let unit = reap_unit(box_workers::program());
    link_files::write_private(Path::new(REAP_UNIT), unit.as_bytes())?;
    let status = link_secretive::process::command("/usr/bin/systemctl")
        .args(["enable", REAP_SERVICE])
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .status()?;
    ensure!(status.success(), "enabling interrupted-worker cleanup");
    Ok(())
}

/// Writes the worker settings at `path`, where every worker reads them:
/// its folder 0755 and the file 0644 whatever umask this was started
/// with. The file is staged beside it with its mode set before its
/// contents, then renamed into place, so it never shows at `path` with
/// another mode or half written.
fn write_settings(path: &Path, contents: &[u8]) -> anyhow::Result<()> {
    let folder = path.parent().within("worker settings folder")?;
    std::fs::create_dir_all(folder)?;
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o755))?;
    let staged = path.with_extension(format!("install-{}", link_files::random_token()?));
    let written = (|| -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&staged)?;
        file.set_permissions(std::fs::Permissions::from_mode(0o644))?;
        file.write_all(contents)?;
        file.sync_all()?;
        std::fs::rename(&staged, path)?;
        std::fs::File::open(folder)?.sync_all()
    })();
    match written {
        Ok(()) => Ok(()),
        Err(err) => match std::fs::remove_file(&staged) {
            Err(also) if also.kind() != std::io::ErrorKind::NotFound => Err(anyhow::anyhow!(
                "writing the worker settings {}: {err}; and removing its staged file {} \
                 failed: {also}",
                path.display(),
                staged.display()
            )),
            _ => Err(anyhow::Error::new(err)
                .context(format!("writing the worker settings {}", path.display()))),
        },
    }
}

/// The words after the worker program that reap interrupted workers at
/// boot: the program takes its own commands, with no `sandbox` before them.
pub(crate) const REAP: [&str; 2] = ["workers", "--reap"];

/// The boot service that reaps interrupted workers with `program`.
pub(crate) fn reap_unit(program: &Path) -> String {
    format!(
        "[Unit]\nDescription=Remove interrupted Link worker identities\nAfter=local-fs.target\nBefore=multi-user.target\n\n[Service]\nType=oneshot\nExecStart={} {}\n\n[Install]\nWantedBy=multi-user.target\n",
        program.display(),
        REAP.join(" ")
    )
}

/// The boot service that reaps interrupted workers.
const REAP_SERVICE: &str = "lnk-workers-reap.service";

/// Its unit.
const REAP_UNIT: &str = "/etc/systemd/system/lnk-workers-reap.service";

/// The sudoers rule the launcher's descriptors need.
const SUDOERS: &str = "/etc/sudoers.d/lnk-worker-descriptors";

/// The sudoers rule for the launcher at `program`: the descriptors it's
/// handed kept open, its own `PATH` kept, and Java's startup options
/// ([`link_sandbox_proxy::client::JVM_OPTIONS`]) kept with the rest of
/// the environment it's given, which sudo otherwise deletes even with
/// `-E`: they point a worker's Java at its sandbox's proxy, and the
/// launcher, which runs no Java, ends as the worker before anything runs.
fn sudoers_rule(program: &Path) -> String {
    format!(
        "Defaults!{} closefrom_override,!secure_path,env_delete-={}\n",
        program.display(),
        link_sandbox_proxy::client::JVM_OPTIONS
    )
}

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
    let exe = link_secretive::process::program()?;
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

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    /// The worker settings are every worker's to read: the folder 0755 and
    /// the file 0644, written whole with no staged file left beside it.
    #[test]
    fn worker_settings_are_readable_by_every_worker_from_creation() {
        let root = link_test_kit::TempDir::new("worker-settings");
        let path = root.join("lnk/workers.json");
        super::write_settings(&path, b"{}").unwrap();
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o644);
        assert_eq!(mode(path.parent().unwrap()), 0o755);
        assert_eq!(std::fs::read(&path).unwrap(), b"{}");
        let names: Vec<_> = std::fs::read_dir(path.parent().unwrap()).unwrap().collect();
        assert_eq!(names.len(), 1);
    }

    /// sudo deletes `JAVA_TOOL_OPTIONS` even with `-E`, so a box's worker
    /// would run Gradle with no proxy and no network: the launcher's rule
    /// keeps it, beside the descriptors and `PATH` it keeps.
    #[test]
    fn the_launchers_sudo_rule_keeps_javas_proxy_options() {
        let rule = super::sudoers_rule(std::path::Path::new("/usr/local/lib/lnk/lnk-sandbox"));
        assert_eq!(
            rule,
            "Defaults!/usr/local/lib/lnk/lnk-sandbox closefrom_override,!secure_path,\
             env_delete-=JAVA_TOOL_OPTIONS\n"
        );
    }
}
