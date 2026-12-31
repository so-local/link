//! bubblewrap, which makes the sandbox on Linux: where it is, whether it
//! works here (and Ubuntu's rule that stops it, with the AppArmor profile
//! that lets it), and its arguments for a sandbox's [`Rules`].

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::{Deserialize, Serialize};

use crate::constants::MOUNTS_HERE;
use crate::dotfiles::Entry;
use crate::layers::{Gets, Layer, layers};
use crate::links::Found;
use crate::linux::{etc, kept};
use crate::reopened::{Is, Seen, look};
use crate::{Common, Linux};

mod apparmor;

pub use apparmor::{
    APPARMOR_PROFILE, allow_bwrap, allow_bwrap_unasked, apparmor_commands, apparmor_profile,
};

/// Whether bubblewrap at `bwrap` can refuse user namespaces inside
/// (`--disable-userns`, bubblewrap 0.8 and newer). Asked of bubblewrap
/// once per boot and copy of it, and kept in Link's settings
/// ([`kept`]): each wrap is a new process.
pub fn disables_userns(bwrap: &str) -> bool {
    static ANSWER: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ANSWER.get_or_init(|| {
        if let Some(answer) = kept::kept(bwrap, DISABLES_USERNS).and_then(|a| a.parse().ok()) {
            return answer;
        }
        let output = link_secretive::process::command(bwrap)
            .arg("--version")
            .output()
            .ok();
        match version_disables_userns(output.as_ref().map(|o| o.stdout.as_slice())) {
            // Kept only as bubblewrap said it: a version not read (a
            // spawn refused for want of processes or memory) is asked
            // again by the next sandbox, never kept as "can't".
            Some(answer) => {
                kept::keep(bwrap, DISABLES_USERNS, &answer.to_string());
                answer
            }
            None => false,
        }
    })
}

/// Whether bubblewrap's `--version` output says 0.8 or newer; None when
/// there is no version in it to read.
fn version_disables_userns(output: Option<&[u8]>) -> Option<bool> {
    let text = String::from_utf8_lossy(output?);
    let version = text
        .split_whitespace()
        .nth(1)?
        .parse::<link_version::Version>()
        .ok()?;
    Some(version >= link_version::Version::new(0, 8, 0))
}

/// The name [`disables_userns`] keeps its answer by.
const DISABLES_USERNS: &str = "disables-userns";

/// bubblewrap, which makes the sandbox on Linux, from the places
/// [`link_files::bubblewrap`] trusts; refused naming each place it looked.
pub fn bwrap() -> anyhow::Result<&'static str> {
    link_files::bubblewrap().map_err(|missing| {
        let install = super::setup::install_command_here().map_or_else(
            || "install your system's bubblewrap package".into(),
            |install| install.to_string(),
        );
        anyhow::anyhow!("the sandbox needs bubblewrap: {install}: {missing}")
    })
}

/// Why bubblewrap can't make a sandbox on this machine.
#[derive(Debug, PartialEq)]
pub enum Blocked {
    /// Ubuntu 23.10+ lets only programs with an AppArmor profile make the
    /// user namespaces a sandbox needs
    /// (`kernel.apparmor_restrict_unprivileged_userns`).
    AppArmor,
    /// Anything else, with bubblewrap's own words.
    Other(String),
}

/// [`works`], unless it worked before on this machine as it is now: the
/// same boot, kernel, user and bubblewrap ([`kept`]). Only its working
/// is kept, so a machine it fails on is asked every time.
pub fn worked(bwrap: &str) -> Result<(), Blocked> {
    kept::checked(bwrap, "works", || works(bwrap))
}

/// Whether bubblewrap at `bwrap` can make a sandbox here: it tries an
/// empty one.
pub fn works(bwrap: &str) -> Result<(), Blocked> {
    // SAFETY: geteuid can't fail.
    let root = unsafe { libc::geteuid() } == 0;
    let output = link_secretive::process::command(bwrap)
        .args(trial(root))
        .output()
        .map_err(|err| Blocked::Other(err.to_string()))?;
    if output.status.success() {
        return Ok(());
    }
    let restricted =
        std::fs::read_to_string("/proc/sys/kernel/apparmor_restrict_unprivileged_userns")
            .is_ok_and(|v| v.trim() == "1");
    Err(blocked(
        restricted,
        String::from_utf8_lossy(&output.stderr).trim(),
    ))
}

/// The empty sandbox [`works`] tries, with what a start asks of the
/// kernel: a `/proc` of its own, which a container can refuse, and, as
/// root, a user namespace of its own, without which root in a container
/// is refused what a start would get.
fn trial(root: bool) -> Vec<&'static str> {
    let mut args = vec!["--ro-bind", "/", "/", "--unshare-pid", "--proc", "/proc"];
    if root {
        args.push("--unshare-user");
    }
    args.extend(["--", "/bin/true"]);
    args
}

pub(crate) fn blocked(restricted: bool, stderr: &str) -> Blocked {
    // "setting up uid map: Permission denied", "No permissions to create
    // a new namespace": what the AppArmor rule looks like from inside.
    let namespace = stderr.contains("uid map") || stderr.contains("namespace");
    match restricted && namespace {
        true => Blocked::AppArmor,
        false => Blocked::Other(stderr.to_string()),
    }
}

/// Whether readying the machine must still add the profile though
/// bubblewrap worked: run as root, which Ubuntu's rule leaves its
/// capabilities, the try speaks for no user who runs a sandbox. A box
/// readied by its boot, as root, runs its agents as users of their own.
pub fn unproven_for_users() -> bool {
    // SAFETY: geteuid can't fail.
    let root = unsafe { libc::geteuid() } == 0;
    let restricted =
        std::fs::read_to_string("/proc/sys/kernel/apparmor_restrict_unprivileged_userns")
            .is_ok_and(|v| v.trim() == "1");
    needs_profile(root, restricted, Path::new(APPARMOR_PROFILE).is_file())
}

pub(crate) fn needs_profile(root: bool, restricted: bool, profiled: bool) -> bool {
    root && restricted && !profiled
}

/// What a run sees of the machine that its policy doesn't name: a saved
/// command keeps this of it, and each start looks at what's there.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Machine {
    /// A file in place of `/etc/hosts`.
    pub(crate) hosts: Option<PathBuf>,
    /// A file in place of `/etc/resolv.conf`.
    pub(crate) resolv: Option<PathBuf>,
    /// Its network is this machine's as it is.
    pub(crate) host: bool,
}

impl Machine {
    pub(crate) fn of(linux: &Linux) -> Self {
        Self {
            hosts: linux.etc_hosts.clone(),
            resolv: linux.resolv_conf.clone(),
            host: linux.host,
        }
    }
}

/// [`framed`] with its mounts in their place, by its rules alone: what a
/// start mounts depends on what's there too ([`super::mounts`]).
pub fn args(bwrap: &str, common: &Common, linux: &Linux, argv: &[String]) -> Vec<String> {
    let mut args = framed(bwrap, common, linux, argv);
    let mounts = shown(common, &linux.own);
    let all = mounted(&Machine::of(linux), common, &mounts);
    super::mounts::fill(&mut args, all, &mounts).expect("framed leaves their place");
    args
}

/// Every mount of a sandbox, as bubblewrap is given them: the system's
/// folders and the home, then the policy's `mounts`, then what covers other
/// programs' sockets.
pub(crate) fn mounted(machine: &Machine, common: &Common, mounts: &[Shown]) -> Vec<String> {
    let mut args = Vec::new();
    // The system's programs, libraries and settings, read only; nothing
    // else of the machine (other disks, /srv, /var, other homes).
    for dir in etc::SYSTEM {
        let path = Path::new(dir);
        match path.symlink_metadata() {
            // /bin -> usr/bin on merged-/usr systems: the same link.
            Ok(meta) if meta.file_type().is_symlink() => {
                if let Ok(target) = std::fs::read_link(path) {
                    args.extend([
                        "--symlink".into(),
                        target.display().to_string(),
                        dir.to_string(),
                    ]);
                }
            }
            Ok(meta) if meta.is_dir() => {
                args.extend(["--ro-bind".into(), dir.to_string(), dir.to_string()]);
            }
            _ => {}
        }
    }
    cover_sockets(&mut args, crate::system::LINUX_SYSTEM_SOCKETS);
    cover_sockets(&mut args, crate::system::LINUX_ROOT_ONLY);
    etc::args(Path::new(crate::system::LINUX_ETC), &mut args);
    if let Some(hosts) = &machine.hosts {
        args.extend([
            "--ro-bind".into(),
            hosts.display().to_string(),
            "/etc/hosts".into(),
        ]);
    }
    // Its own /dev and /proc, and the fresh, empty, writable folders it
    // gets, each made the way the shared baseline names
    // ([`crate::system::LINUX_EPHEMERAL`], where the why of each lives).
    for dir in crate::system::LINUX_EPHEMERAL {
        args.extend([dir.flag.into(), dir.at.into()]);
    }
    if let Some(resolv) = &machine.resolv {
        // Where /etc/resolv.conf is a link (into /run, systemd-resolved's),
        // over what it links to, after /run is the sandbox's own.
        let at = std::fs::canonicalize("/etc/resolv.conf")
            .unwrap_or_else(|_| PathBuf::from("/etc/resolv.conf"));
        args.extend([
            "--ro-bind".into(),
            resolv.display().to_string(),
            at.display().to_string(),
        ]);
    }
    if machine.host
        && let Ok(resolv) = std::fs::canonicalize("/etc/resolv.conf")
        && resolv.starts_with("/run")
    {
        // DNS, when resolv.conf points into /run (systemd-resolved).
        let resolv = resolv.display().to_string();
        args.extend(["--ro-bind-try".into(), resolv.clone(), resolv]);
    }
    let home = common.home.display().to_string();
    if common.read_home {
        args.extend(["--ro-bind-try".into(), home.clone(), home]);
    } else {
        // An empty home folder, then only the allowed folders in it.
        args.extend(["--tmpfs".into(), home]);
    }
    args.extend(mounts.iter().flat_map(Shown::words));
    // Other programs' sockets in the home folder it reads: a read-only
    // mount doesn't stop a connection.
    // One in a folder that's hidden is hidden with it.
    #[cfg(target_os = "linux")]
    {
        let hidden = |path: &Path| {
            let over = mounts.iter().filter(|mount| path.starts_with(&mount.at));
            let nearest = over.max_by_key(|mount| crate::layers::depth(&mount.at));
            nearest.is_some_and(|mount| mount.gets == Gets::Hidden)
        };
        let (home, read) = (&common.home, &common.read);
        args.extend(super::home_sockets::args(
            home,
            common.read_home,
            read,
            hidden,
        ));
    }
    args
}

/// bubblewrap arguments running `argv` under the program grants every
/// backend shares (`common`) and the parts only Linux enforces (`linux`):
/// never anything a Seatbelt profile would. Where the mounts go is one
/// word ([`MOUNTS_HERE`]), for each start to put them in.
pub fn framed(bwrap: &str, common: &Common, linux: &Linux, argv: &[String]) -> Vec<String> {
    let mut args: Vec<String> = [bwrap, "--die-with-parent"].map(String::from).to_vec();
    if !linux.terminal {
        // A session of its own: it can't type into the caller's terminal
        // (TIOCSTI), which the caller's shell reads once it's done.
        args.push("--new-session".into());
    }
    args.extend(
        [
            // Its own process list (no reading other processes' /proc), IPC
            // and hostname.
            "--unshare-pid",
            "--unshare-ipc",
            "--unshare-uts",
            "--unshare-cgroup-try",
        ]
        .map(String::from),
    );
    if !linux.host {
        args.push("--unshare-net".into());
    }
    args.push(MOUNTS_HERE.into());
    // SAFETY: geteuid can't fail.
    let root = unsafe { libc::geteuid() } == 0;
    // Run by root, a program inside is root of a user namespace mapping
    // only root, which can't give a file to anyone else: tar, keeping an
    // archive's owners as root does (a harness installer's Node), fails.
    if root {
        args.extend(["--setenv", "TAR_OPTIONS", "--no-same-owner"].map(String::from));
        // Run by root, bubblewrap keeps root's capabilities inside, which
        // open any process's descriptors and memory (the exec watch's
        // among them), read and write any file it's given, and more: none.
        // Not dumpable, the watch is then closed to it, as to anyone's.
        args.extend(["--cap-drop", "ALL"].map(String::from));
    }
    if linux.caps.no_userns {
        // No new user namespaces inside, which open much of the kernel to
        // an unprivileged program (the seccomp filter refuses them too).
        args.extend(["--unshare-user".into(), "--disable-userns".into()]);
    } else if root {
        // A user namespace of its own, which root's bubblewrap makes only
        // when asked: the proxy's DNS helper joins the sandbox's network
        // as its owner.
        args.push("--unshare-user".into());
    }
    // Every mount in /etc made: none is added there, or written, from
    // inside, root's `ld.so.preload` among them.
    args.extend(["--remount-ro".into(), "/etc".into()]);
    args.push("--".into());
    if let Some(exe) = &linux.confine {
        // First inside: this program installs the seccomp filter, then
        // becomes `argv` (`sandbox confine`). Only the file, never its
        // folder, which holds whatever else the user keeps there.
        let file = exe.display().to_string();
        let at = args.len() - 1;
        args.splice(at..at, ["--ro-bind-try".into(), file.clone(), file]);
        args.extend([exe.display().to_string(), "confine".into()]);
        // The only programs it may run, by Landlock, the loader
        // every program needs among them.
        if let Some(programs) = &common.commands {
            args.push("--only".into());
            for program in programs
                .iter()
                .cloned()
                .chain(crate::linux::landlock::loaders())
            {
                args.extend(["--exec".into(), program.display().to_string()]);
            }
        }
        // Then, where the kernel has Landlock, the file grants again, for a
        // second wall inside the mounts: read its read grants (the home
        // whole where it reads it, this program), read and write its write
        // grants (the home where it is its own empty scratch, its sockets'
        // folder). The system's read-only folders are added inside, beside
        // these. Absent Landlock, nothing is passed and the mounts stand
        // alone; so on Landlock's first ABI too, whose every layer refuses
        // a rename into another folder (no `REFER`), which git does.
        if file_wall_here(linux.caps.landlock) {
            args.push("--file-wall".into());
            let mut read = common.read.clone();
            read.push(exe.clone());
            if common.read_home {
                read.push(common.home.clone());
            }
            let mut write = common.write.clone();
            write.extend(linux.own.iter().cloned());
            if !common.read_home {
                write.push(common.home.clone());
            }
            for path in read {
                args.extend(["--read".into(), path.display().to_string()]);
            }
            for path in write {
                args.extend(["--write".into(), path.display().to_string()]);
            }
        }
        args.push("--".into());
    }
    args.extend(argv.iter().cloned());
    args
}

/// One mount of the policy's.
#[derive(Debug, PartialEq)]
pub(crate) struct Shown {
    pub(crate) at: PathBuf,
    pub(crate) gets: Gets,
    flag: &'static str,
    /// What's mounted there, where it isn't the machine's own.
    from: Option<Cow<'static, str>>,
    /// What a hidden path is on the machine, where it's there.
    pub(crate) which: Option<Is>,
    /// Hidden once it's there, and it isn't yet: nothing is mounted
    /// ([`crate::linux::covers`]).
    pub(crate) later: bool,
}

impl Shown {
    /// `from`, another place's, written at `at`.
    pub(crate) fn from_elsewhere(from: &Path, at: PathBuf) -> Self {
        Self {
            at,
            gets: Gets::Written,
            flag: "--bind",
            from: Some(from.display().to_string().into()),
            which: None,
            later: false,
        }
    }

    /// `at`, a folder that's `is`, hidden.
    pub(crate) fn hidden(at: PathBuf, is: Is) -> Self {
        Self {
            at,
            gets: Gets::Hidden,
            flag: "--tmpfs",
            from: None,
            which: Some(is),
            later: false,
        }
    }

    /// Has it hide what isn't a folder: no device opens in a sandbox but
    /// those of its own `/dev`.
    pub(crate) fn over_a_file(&mut self) {
        (self.flag, self.from) = ("--ro-bind", Some(NOTHING.into()));
    }

    pub(crate) fn hides_a_file(&self) -> bool {
        self.from.as_deref() == Some(NOTHING)
    }

    /// The mount, as bubblewrap is given it.
    pub(crate) fn words(&self) -> Vec<String> {
        if self.later {
            return Vec::new();
        }
        let at = self.at.display().to_string();
        let from = match &self.from {
            Some(from) => Some(from.to_string()),
            None => (self.gets != Gets::Hidden).then(|| at.clone()),
        };
        [Some(self.flag.to_string()), from, Some(at)]
            .into_iter()
            .flatten()
            .collect()
    }

    /// What the first program inside is told of it.
    pub(crate) fn told(&self) -> Vec<String> {
        let at = self.at.display();
        match (self.gets, self.which) {
            (Gets::Hidden, Some(is)) => {
                vec!["--closed".into(), format!("{}:{}:{at}", is.dev, is.ino)]
            }
            // No file has that number.
            (Gets::Hidden, None) if self.later => vec!["--closed".into(), format!("0:0:{at}")],
            (Gets::Kept, _) => vec!["--kept".into(), at.to_string()],
            _ => Vec::new(),
        }
    }
}

/// Bound over a file that's hidden.
pub(super) const NOTHING: &str = "/dev/null";

/// A mount for each of the policy's layers, in their order
/// ([`crate::layers`]), so none ever covers one inside it. A hidden path has
/// one though it isn't there: whether it is shows as each run starts
/// ([`super::mounts`]).
pub(crate) fn shown(common: &Common, own: &[PathBuf]) -> Vec<Shown> {
    let mount = |layer: Layer<'_>| {
        // Another run's sweep may remove one at any moment
        // ([`Entry::sweeps`]): one gone by launch has nothing left to keep.
        let swept = layer.entry.is_none_or(|entry| entry.swept);
        let flag = match layer.gets {
            Gets::Hidden => "--tmpfs",
            _ if layer.linked || !layer.entry.is_none_or(Entry::stands) => return None,
            // -try: a folder the program creates later isn't there yet.
            Gets::Read => "--ro-bind-try",
            Gets::Written => "--bind-try",
            // Bound over itself, writable: a mount can't be renamed.
            Gets::Pinned if swept => "--bind-try",
            Gets::Pinned => "--bind",
            Gets::Kept if swept => "--ro-bind-try",
            Gets::Kept => "--ro-bind",
        };
        Some(Shown {
            at: layer.at,
            gets: layer.gets,
            flag,
            from: None,
            which: None,
            later: false,
        })
    };
    layers(common, own, &[])
        .into_iter()
        .filter_map(mount)
        .collect()
}

/// Makes each of `closed` in one of Link's own `roots` (the Link folder and the
/// installation folder) that isn't there yet, empty and the user's alone, as
/// the Safes are made ([`link_files::layout::prepare`]). Only a closed folder
/// that exists is covered, so one made after a sandbox reading the home folder
/// started (`~/Link/Archive`) would be seen. A root that isn't there is left
/// so, as its owner may have moved it, and nothing outside the roots is made.
pub(crate) fn make_closed(closed: &mut [Found], roots: &[PathBuf]) -> anyhow::Result<()> {
    for one in closed.iter_mut().filter(|one| one.seen == Seen::Missing) {
        let path = &one.at;
        let in_root = roots
            .iter()
            .any(|root| path.starts_with(root) && path != root && root.is_dir());
        if in_root {
            let making = || format!("making {}, which every sandbox hides", path.display());
            link_files::create_private_dir(path).with_context(making)?;
            one.seen = look(path).with_context(making)?;
        }
    }
    Ok(())
}

/// Whether the file wall goes inside a sandbox on a kernel of Landlock
/// ABI `abi`: from ABI 2, which knows `REFER`, so renames across folders
/// inside a grant keep working.
fn file_wall_here(abi: Option<std::num::NonZeroU32>) -> bool {
    abi.is_some_and(|abi| abi.get() >= 2)
}

/// Covers each of `folders` that is a folder, not a link, with an empty
/// one: other programs' sockets in the system's folders
/// ([`crate::system::LINUX_SYSTEM_SOCKETS`]).
fn cover_sockets(args: &mut Vec<String>, folders: &[&str]) {
    for folder in folders {
        if std::fs::symlink_metadata(folder).is_ok_and(|meta| meta.is_dir()) {
            args.extend(["--tmpfs".into(), (*folder).into()]);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{cover_sockets, make_closed, version_disables_userns};

    /// A closed folder in Link's own roots that isn't there yet is made,
    /// only the user's, and then covered; one outside them, or in a root
    /// that isn't there, is never made.
    #[test]
    fn closed_folders_in_links_roots_exist_before_wrapping() {
        use std::os::unix::fs::PermissionsExt;
        let root = link_test_kit::TempDir::new("closed-made");
        let (link, machine) = (root.join("Link"), root.join("machine"));
        std::fs::create_dir(&link).unwrap();
        std::fs::create_dir(&machine).unwrap();
        let archive = link.join("Archive");
        let data = machine.join("data/closed");
        let outside = root.join("elsewhere/hidden");
        let moved = root.join("moved/Closed");
        let closed = vec![archive.clone(), data.clone(), outside, moved];
        let looked = |at: &PathBuf| crate::links::Found {
            at: at.clone(),
            seen: crate::reopened::look(at).unwrap(),
        };
        let mut found: Vec<_> = closed.iter().map(looked).collect();
        let roots = [link.clone(), machine.clone(), root.join("moved")];
        make_closed(&mut found, &roots).unwrap();
        assert_eq!(found, closed.iter().map(looked).collect::<Vec<_>>());
        for made in [&archive, &data] {
            let mode = std::fs::metadata(made).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700, "{}", made.display());
        }
        assert!(!root.join("elsewhere").exists() && !root.join("moved").exists());
        // Made again, nothing changes: what's there is left as it is.
        make_closed(&mut found, &roots).unwrap();

        let common = crate::Common {
            home: root.to_path_buf(),
            read_home: true,
            closed,
            ..Default::default()
        };
        let args = super::args("bwrap", &common, &Default::default(), &[]);
        for covered in [&archive, &data] {
            let covered = covered.display().to_string();
            assert!(
                args.windows(2)
                    .any(|w| w[0] == "--tmpfs" && w[1] == covered),
                "{covered} in {args:?}"
            );
        }
    }

    /// A system folder of sockets is covered where it's a folder, and
    /// passed over where it's missing or a link.
    #[test]
    fn system_socket_folders_are_covered_where_they_are() {
        let root = link_test_kit::TempDir::new("system-sockets");
        let sockets = root.join("daemon-socket");
        std::fs::create_dir(&sockets).unwrap();
        let linked = root.join("linked");
        std::os::unix::fs::symlink(&sockets, &linked).unwrap();
        let (sockets, linked, missing) = (
            sockets.display().to_string(),
            linked.display().to_string(),
            root.join("missing").display().to_string(),
        );
        let mut args = Vec::new();
        cover_sockets(&mut args, &[&sockets, &linked, &missing]);
        assert_eq!(args, ["--tmpfs".to_string(), sockets]);
    }

    /// Landlock's first ABI, whose layers refuse renames across folders,
    /// gets no file wall: git would fail inside.
    #[test]
    fn no_file_wall_where_landlock_cant_rename() {
        use std::num::NonZeroU32;
        assert!(!super::file_wall_here(None));
        assert!(!super::file_wall_here(NonZeroU32::new(1)));
        assert!(super::file_wall_here(NonZeroU32::new(2)));
        assert!(super::file_wall_here(NonZeroU32::new(6)));
    }

    /// A root-run sandbox reads no root-only file: `/sys`'s kernel,
    /// firmware and zram control are covered, and a key's file in `/etc`
    /// is never shown, wherever it is.
    #[test]
    fn a_root_run_sandbox_reads_no_root_only_file() {
        for covered in ["/sys/kernel", "/sys/firmware", "/sys/class/zram-control"] {
            assert!(
                crate::system::LINUX_ROOT_ONLY.contains(&covered),
                "{covered}"
            );
        }
        assert!(crate::system::etc_hidden("server-key.pem"));
        assert!(crate::system::etc_hidden("private"));
        assert!(!crate::system::etc_hidden("server-cert.pem"));
        assert!(!crate::system::etc_hidden("privateer"));
        let etc = link_test_kit::TempDir::new("etc-keys");
        std::fs::create_dir_all(etc.join("ssl/certs")).unwrap();
        std::fs::write(etc.join("ssl/certs/ca.pem"), "").unwrap();
        std::fs::write(etc.join("ssl/certs/host-key.pem"), "").unwrap();
        let mut args = Vec::new();
        crate::linux::etc::args(&etc, &mut args);
        let joined = args.join(" ");
        assert!(joined.contains("ssl/certs/ca.pem"), "{joined}");
        assert!(!joined.contains("host-key.pem"), "{joined}");
    }

    /// Only a version bubblewrap gave decides: no output, or none in it,
    /// is no answer, so nothing is kept for it.
    #[test]
    fn only_a_version_read_answers() {
        assert_eq!(
            version_disables_userns(Some(b"bubblewrap 0.9.0\n")),
            Some(true)
        );
        assert_eq!(
            version_disables_userns(Some(b"bubblewrap 0.6.1\n")),
            Some(false)
        );
        assert_eq!(version_disables_userns(Some(b"")), None);
        assert_eq!(version_disables_userns(Some(b"bubblewrap\n")), None);
        assert_eq!(version_disables_userns(None), None);
    }

    /// Whatever order the grants come in, none is mounted over one inside it,
    /// or over what's kept or hidden there.
    #[test]
    fn mounts_go_from_the_outermost_in() {
        let root = link_test_kit::TempDir::new("mount-order");
        let app = crate::resolve(&root).join("app");
        for folder in [".git", "sub/.git", "sub/hooks", "sub/secret/given/more"] {
            std::fs::create_dir_all(app.join(folder)).unwrap();
        }
        let text = "[core]\n\thooksPath = sub/hooks\n";
        std::fs::write(app.join(".git/config"), text).unwrap();
        let (sub, secret) = (app.join("sub"), app.join("sub/secret"));
        let given = secret.join("given");
        let mut write = vec![given.clone(), sub.clone(), app.clone()];
        for _ in 0..2 {
            write.reverse();
            let hide = vec![given.join("more"), secret.clone()];
            let read = vec![app.join("sub/hooks"), given.join("more")];
            let rules = crate::Rules::of(&crate::tests::confinement(
                write.clone(),
                read,
                hide,
                Vec::new(),
            ))
            .unwrap();
            let args = super::args("/usr/bin/bwrap", &rules.common, &rules.linux, &[]);
            let options = &args[..args.iter().position(|a| a == "--").unwrap()];
            let mounts: Vec<(&str, &Path)> = options
                .windows(2)
                .filter(|w| w[0].starts_with("--") && Path::new(&w[1]).starts_with(&app))
                .map(|w| (w[0].as_str(), Path::new(&w[1])))
                .collect();
            for (nth, (_, at)) in mounts.iter().enumerate() {
                let over = mounts[nth + 1..]
                    .iter()
                    .find(|(_, later)| at.starts_with(later));
                assert_eq!(over, None, "{} is covered: {mounts:?}", at.display());
            }
            let flag = |at: &Path| {
                mounts
                    .iter()
                    .find(|(_, to)| *to == at)
                    .map(|(flag, _)| *flag)
            };
            // The first program inside looks at each kept and hidden itself.
            let mut linux = rules.linux.clone();
            linux.confine = Some("/usr/bin/true".into());
            let told = super::args("/usr/bin/bwrap", &rules.common, &linux, &[]);
            let told = |flag: &str, at: &Path| {
                let at = at.display().to_string();
                told.windows(2).any(|pair| pair[0] == flag && pair[1] == at)
            };
            for kept in [app.join(".git"), sub.join(".git"), sub.join("hooks")] {
                assert!(told("--kept", &kept), "{}", kept.display());
            }
            // Both read and written is written, and kept; hidden is hidden.
            assert_eq!(flag(&app.join("sub/hooks")), Some("--ro-bind"));
            assert_eq!(flag(&sub.join(".git")), Some("--ro-bind"));
            assert_eq!(flag(&secret), Some("--tmpfs"));
            assert_eq!(flag(&given), Some("--bind-try"));
            assert_eq!(flag(&given.join("more")), Some("--tmpfs"));
        }
    }
}

#[cfg(test)]
mod trial_tests {
    #[test]
    fn the_trial_asks_what_a_start_does() {
        assert!(
            super::trial(false)
                .windows(2)
                .any(|w| w == ["--proc", "/proc"])
        );
        assert!(!super::trial(false).contains(&"--unshare-user"));
        assert!(super::trial(true).contains(&"--unshare-user"));
    }
}
