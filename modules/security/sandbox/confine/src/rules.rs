//! [`Rules`]: a [`Confinement`] resolved on this machine, every path
//! through its links, with what no confinement chooses (Link's settings
//! hidden, this program as the first inside), for a [`crate::Backend`].

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use link_sandbox_client::{Confinement, Net};
use link_secretive::Duplicate;
use serde::{Deserialize, Serialize};

use crate::git_settings::Named;
use crate::links::{Found, Given, GrantRefused, hidden, resolve_grant};

pub use crate::linux::Capabilities;

/// What a sandboxed program may touch: a [`Confinement`] resolved on this
/// machine, in the parts each [`crate::Backend`] enforces. A [`Net`] is
/// read once into the fields each backend uses, not flattened into one
/// shared set of booleans: Linux sees whether its own network is the
/// host's and which ports a relay carries in; macOS sees the localhost
/// rules its profile needs. The shared [`Common`] is what both walls
/// enforce alike.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rules {
    /// What every backend enforces alike.
    pub common: Common,
    /// What only the Linux backend enforces ([`crate::linux`]).
    pub linux: Linux,
    /// What only the macOS backend enforces ([`crate::macos`]).
    pub macos: Macos,
}

/// The file and program grants every backend enforces alike. Its paths are
/// what a saved command keeps of it: what's in them is looked at as each run
/// starts ([`crate::linux::mounts`]).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Common {
    /// Read and write.
    pub write: Vec<PathBuf>,
    /// Of those, the folders whose dot files it writes too.
    pub open: Vec<PathBuf>,
    /// In those, the folders it only reads ([`crate::keeping`]).
    pub keep: Vec<PathBuf>,
    /// Read only.
    pub read: Vec<PathBuf>,
    /// The user's home folder, for `read_home`.
    pub home: PathBuf,
    /// The whole home folder, read only.
    pub read_home: bool,
    /// Folders hidden whatever else is allowed: Link's settings.
    pub hide: Vec<PathBuf>,
    /// Installed programs are hidden unless explicitly read, and never writable.
    pub programs: Vec<PathBuf>,
    /// Folders the policy hides, whatever else is allowed but for what it
    /// names in them (`write`, `read`): other agents' folders.
    pub closed: Vec<PathBuf>,
    /// Those as they were named, which is what's saved: a link among them is
    /// followed again as each run starts.
    #[serde(skip)]
    pub named: Vec<PathBuf>,
    /// `closed`, as it was found.
    #[serde(skip)]
    pub(crate) found: Vec<Found>,
    /// What runs outside the sandbox at the top of the folders it writes
    /// but for its policy's `write_dot_files` ([`crate::dotfiles`]): read
    /// only.
    #[serde(skip)]
    pub outside: Vec<crate::dotfiles::Entry>,
    /// Each folder it writes that git finds its hooks or settings in for
    /// one of its folders: said as it starts.
    #[serde(skip)]
    pub given: Vec<PathBuf>,
    /// The only programs it may run (files, or folders of them), this
    /// program among them; None: any.
    #[serde(skip)]
    pub commands: Option<Vec<PathBuf>>,
}

/// What only the Linux backend enforces (bubblewrap, Landlock, seccomp).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Linux {
    /// Keeps the caller's terminal as its controlling terminal.
    pub terminal: bool,
    /// Its own network is this machine's as it is ([`Net::Host`]): no
    /// `--unshare-net`, the internet and DNS reachable.
    pub host: bool,
    /// This machine's ports its network reaches, relayed in: its proxy's
    /// and models' ([`Net::Proxied`]), or the loopback's ([`Net::Loopback`]).
    pub ports: BTreeSet<u16>,
    /// Runtime folders the sandbox itself writes: its sockets' folder.
    /// Never a policy's, and never inside a Safe or installed programs.
    pub own: Vec<PathBuf>,
    /// `lnk-sandbox`, which starts every program in the sandbox under the
    /// seccomp filter (`sandbox confine`); None: no filter.
    pub confine: Option<PathBuf>,
    /// A file in place of `/etc/hosts`, naming the endpoints its proxy
    /// reaches.
    pub etc_hosts: Option<PathBuf>,
    /// A file in place of `/etc/resolv.conf`, naming its proxy's resolver
    /// in its own network (the proxy's DNS).
    pub resolv_conf: Option<PathBuf>,
    /// What this kernel and bubblewrap can enforce: which walls engage
    /// ([`Capabilities`]).
    pub caps: Capabilities,
}

/// What only the macOS backend enforces (a Seatbelt profile).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Macos {
    /// `/tmp/<prefix>*` and `/tmp/.<prefix>*`, read and write.
    pub tmp_prefix: Option<String>,
    /// This machine's network as it is ([`Net::Host`]): the internet and
    /// DNS, listening on every address.
    pub network: bool,
    /// Every localhost port ([`Net::Host`]'s `localhost`).
    pub localhost: bool,
    /// The localhost ports it may connect to without `localhost`.
    pub ports: BTreeSet<u16>,
    /// The localhost ports it may listen on without `network`: those it
    /// serves, never one it only reaches.
    pub serves: BTreeSet<u16>,
    /// Certificate checks without `network`: behind a proxy that reaches
    /// the internet, TLS still goes end to end, and the Security framework
    /// asks trustd.
    pub certificates: bool,
    /// Xcode's and the Command Line Tools' programs, read only and run.
    pub developer_tools: bool,
    /// With any program open: each one run is reported in the system log,
    /// for `lnk sandbox learn` ([`crate::macos::reports`]).
    pub report_execs: bool,
    /// The regular files it inherits as its stdin, stdout and stderr, by
    /// their real paths ([`inherited`]): their metadata only, which Node
    /// reads of each at its start (`fstat`), never what's in them or any
    /// other file's.
    pub inherited: Vec<PathBuf>,
}

impl Rules {
    /// The rules for `confinement` here, each grant resolved to where it
    /// really is (Seatbelt matches real paths: `/private/tmp/...`, not
    /// `/tmp/...`). A folder that doesn't exist yet resolves through its
    /// nearest existing parent: the program creates it, with its own
    /// permissions.
    ///
    /// A grant reached through a symbolic link a non-root user controls
    /// is refused, naming the real path ([`resolve_grant`]): following it
    /// would let a sandboxed program, another agent with a writable
    /// shared folder, or another local user redirect the grant to what it
    /// never named. This is the one place a raw grant is resolved for a
    /// backend, so no wall follows a planted link.
    pub fn of(policy: &Confinement) -> anyhow::Result<Self> {
        Self::with_files(policy, false, None)
    }

    /// A policy whose file grants have already been resolved and checked
    /// ([`resolve_files`]). Never follow their names again after that
    /// authorization point: what's refused here is what can't be kept.
    pub fn from_resolved(policy: &Confinement) -> anyhow::Result<Self> {
        Self::with_files(policy, true, None)
    }

    /// [`Rules::of`], or with `resolved` [`Rules::from_resolved`], once
    /// [`crate::reopen`] read what git's settings name (`named`).
    pub fn opened(policy: &Confinement, resolved: bool, named: Named) -> anyhow::Result<Self> {
        Self::with_files(policy, resolved, Some(named))
    }

    fn with_files(
        policy: &Confinement,
        resolved: bool,
        named: Option<Named>,
    ) -> anyhow::Result<Self> {
        let real = |paths: &[PathBuf]| -> anyhow::Result<Vec<PathBuf>> {
            if resolved {
                Ok(paths.to_vec())
            } else {
                Ok(grants(paths)?)
            }
        };
        let write = real(&policy.write)?;
        let commands = match policy.commands.clone().listed() {
            None => None,
            Some(programs) => {
                // This program, which sets the sandbox up from inside and
                // is its $BROWSER and git's SSH.
                let me = link_secretive::process::program().and_then(|e| e.canonicalize());
                let mut listed = Vec::new();
                for program in &programs {
                    listed.push(if resolved {
                        program.clone()
                    } else {
                        resolve_grant(program)?
                    });
                }
                listed.extend(me);
                Some(listed)
            }
        };
        let host = matches!(policy.net, Net::Host { .. });
        let open: Vec<PathBuf> = policy
            .write_dot_files
            .iter()
            .map(|p| if resolved { p.clone() } else { resolve(p) })
            .collect();
        let home = resolve(&link_files::home_dir());
        let (mut outside, given) = outside(&write, &open, &home, named)?;
        let keep = match resolved {
            true => policy.keep.clone(),
            false => crate::keeping::resolved(&policy.keep, &write)?,
        };
        crate::keeping::add(&mut outside, &write, &keep, &link_folders())?;
        let read = real(&policy.read)?;
        let mut named = policy.hide.clone();
        named.extend([
            // All Link keeps, an archive being unpacked among it; then what
            // stays closed in a grant of that.
            resolve(
                &link_files::try_installation_dir()?
                    .join(&link_files::layout::LAYOUT.boundaries.data),
            ),
            resolve(&link_files::layout::Root::Runtime.path()),
            resolve(&link_files::layout::Hidden::AgentData.path()),
            resolve(&link_files::layout::Hidden::SharedMemory.path()),
            resolve(&link_files::layout::Hidden::SharedHarnesses.path()),
            resolve(&link_files::layout::Hidden::TeamMemory.path()),
        ]);
        let given_it = Given {
            write: &write,
            seen: &[&read, own_home(policy, &home)],
        };
        let found = hidden(&named, &given_it)?;
        Ok(Self {
            common: Common {
                outside,
                given,
                read: read
                    .into_iter()
                    .chain(ca_file(
                        std::env::var_os(crate::constants::CA_FILE).as_deref(),
                    ))
                    .collect(),
                write,
                open,
                keep,
                home,
                read_home: policy.read_home,
                hide: settings(),
                programs: vec![
                    resolve(
                        &link_files::try_installation_dir()?
                            .join(&link_files::layout::LAYOUT.boundaries.exec),
                    ),
                    resolve(&link_files::layout::SystemRoot::Exec.path()),
                ],
                closed: found.iter().map(|one| one.at.clone()).collect(),
                named,
                found,
                commands,
            },
            linux: Linux {
                terminal: policy.terminal,
                host,
                ports: ports(&policy.net),
                own: Vec::new(),
                confine: confiner(),
                etc_hosts: None,
                resolv_conf: None,
                caps: Capabilities::here(),
            },
            macos: Macos {
                tmp_prefix: policy.tmp_prefix.clone(),
                network: host,
                localhost: matches!(
                    policy.net,
                    Net::Host {
                        localhost: true,
                        ..
                    }
                ),
                ports: ports(&policy.net),
                serves: serves(&policy.net),
                certificates: false,
                developer_tools: policy.developer_tools,
                report_execs: false,
                inherited: inherited(&STDIO),
            },
        })
    }
}

/// The standard streams a program inherits from the one that sandboxes it:
/// stdin, stdout and stderr.
const STDIO: [i32; 3] = [0, 1, 2];

/// Of this process's open files `fds`, the regular files, each by its
/// real path: what a program it runs inherits as them. A pipe, a terminal
/// or a socket has no path of its own to allow, and none is given.
pub(crate) fn inherited(fds: &[i32]) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for fd in fds.iter().copied().filter(|fd| regular(*fd)) {
        match path_of(fd) {
            Ok(path) => files.push(path),
            // Its program goes on: Node's fstat of it is refused, and
            // this says why.
            Err(err) => link_format::aside(link_format::Note(link_format::sentence!(
                "The file open as stream {} has no path to give the sandbox, so its program can't read what it is ({}).",
                link_format::Foreign::new(&fd.to_string()),
                link_format::Foreign::new(&err.to_string())
            ))),
        }
    }
    files
}

/// Whether open file `fd` is a regular file.
fn regular(fd: i32) -> bool {
    // SAFETY: stat is plain numbers, for which zero is a value.
    let mut stat: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: fstat writes one stat; a closed fd answers an error, which
    // means there's nothing it inherits there.
    let read = unsafe { libc::fstat(fd, &raw mut stat) } == 0;
    read && stat.st_mode & libc::S_IFMT == libc::S_IFREG
}

/// Open file `fd`'s real path, as the kernel names it.
#[cfg(target_os = "macos")]
fn path_of(fd: i32) -> std::io::Result<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let mut buf = [0u8; libc::PATH_MAX as usize];
    // SAFETY: F_GETPATH writes at most PATH_MAX bytes, ending in a NUL.
    if unsafe { libc::fcntl(fd, libc::F_GETPATH, buf.as_mut_ptr()) } == -1 {
        return Err(std::io::Error::last_os_error());
    }
    let len = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
    Ok(PathBuf::from(std::ffi::OsStr::from_bytes(&buf[..len])))
}

/// Open file `fd`'s real path, as the kernel names it.
#[cfg(not(target_os = "macos"))]
fn path_of(fd: i32) -> std::io::Result<PathBuf> {
    std::fs::read_link(format!("/proc/self/fd/{fd}"))
}

/// The file of certificate authorities the program inside trusts, as the
/// environment it inherits names it (`SSL_CERT_FILE`), to read: that one
/// file, never its folder, and never to write, so a machine behind a
/// proxy that re-signs TLS (a company's) keeps its certificate wherever
/// it likes. None when `named` isn't an absolute path to a regular file,
/// or reaches one through a link another user owns ([`resolve_grant`]).
/// A folder of them (`SSL_CERT_DIR`) is never opened this way: a folder a
/// variable names may hold more than certificates, a key beside its
/// certificate or a whole home.
fn ca_file(named: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    let named = Path::new(named?);
    if !named.is_absolute() {
        return None;
    }
    let real = resolve_grant(named).ok()?;
    std::fs::metadata(&real)
        .ok()
        .filter(|meta| meta.is_file())?;
    Some(real)
}

/// Freeze the filesystem part of a policy before checking or showing
/// its permissions, refusing a grant reached through a non-root link
/// ([`resolve_grant`]). Wrapping that result uses
/// [`Rules::from_resolved`], which never resolves the names again. What's
/// hidden keeps its name, since each run hides it where it leads by then, but
/// is refused here where it can't be.
pub fn resolve_files(policy: &Confinement) -> anyhow::Result<Confinement> {
    let mut frozen = policy.duplicate();
    frozen.write = grants(&policy.write)?;
    frozen.read = grants(&policy.read)?;
    frozen.keep = crate::keeping::resolved(&policy.keep, &frozen.write)?;
    frozen.write_dot_files = grants(&policy.write_dot_files)?;
    // What it runs of what it writes, where the folder written really is.
    let moved = |path: &PathBuf| {
        let mut written = policy.write.iter().zip(&frozen.write);
        written
            .find_map(|(named, real)| Some(real.join(path.strip_prefix(named).ok()?))) // in another
            .unwrap_or_else(|| path.clone())
    };
    frozen.builds = policy.builds.iter().map(moved).collect();
    for folder in frozen.variables.values_mut() {
        *folder = moved(folder);
    }
    if let link_sandbox_client::Programs::Only(programs) = &mut frozen.commands {
        for program in programs.iter_mut().filter(|p| policy.builds.contains(p)) {
            *program = moved(program);
        }
    }
    let home = resolve(&link_files::home_dir());
    let seen = [frozen.read.as_slice(), own_home(policy, &home)];
    let given = Given {
        write: &frozen.write,
        seen: &seen,
    };
    hidden(&policy.hide, &given)?;
    Ok(frozen)
}

/// `home`, where `policy` shows the whole of it.
fn own_home<'a>(policy: &Confinement, home: &'a PathBuf) -> &'a [PathBuf] {
    match policy.read_home {
        true => std::slice::from_ref(home),
        false => &[],
    }
}

fn grants(paths: &[PathBuf]) -> Result<Vec<PathBuf>, GrantRefused> {
    paths.iter().map(|p| resolve_grant(p)).collect()
}

/// This machine's ports a sandbox on `net` reaches: behind its proxy,
/// its models' too, which Linux relays in, filtered.
pub fn ports(net: &Net) -> BTreeSet<u16> {
    match net {
        Net::Closed => BTreeSet::new(),
        Net::Loopback { ports, .. } | Net::Reaching { ports, .. } | Net::Host { ports, .. } => {
            ports.clone()
        }
        Net::Proxied { proxy, ports, .. } => ports
            .iter()
            .chain(proxy.routes.iter().flat_map(|r| &r.ports))
            .copied()
            .collect(),
    }
}

/// The ports of this machine's loopback a sandbox on `net` serves: its
/// proxy's `serve`, only behind its proxy.
pub fn serves(net: &Net) -> BTreeSet<u16> {
    match net {
        Net::Proxied { proxy, .. } => proxy.serve.clone(),
        Net::Closed | Net::Loopback { .. } | Net::Reaching { .. } | Net::Host { .. } => {
            BTreeSet::new()
        }
    }
}

/// What runs outside the sandbox from the folders in `write`, but at the top
/// of those in `open`, whose dot files it writes too. Then the folders it's
/// given that git finds its hooks or settings in. `named`: what git's
/// settings name, where it's read.
fn outside(
    write: &[PathBuf],
    open: &[PathBuf],
    home: &Path,
    named: Option<Named>,
) -> anyhow::Result<(Vec<crate::dotfiles::Entry>, Vec<PathBuf>)> {
    let named = match named {
        Some(named) => named,
        None => crate::git_settings::named(&crate::dotfiles::kept(write, open), home)?,
    };
    Ok((
        crate::dotfiles::of(write, open, &named, &link_folders()),
        crate::dotfiles::given(write, &named),
    ))
}

/// Link's data folders, where no person's project lives, resolved as what a
/// sandbox is given is.
pub(crate) fn link_folders() -> Vec<PathBuf> {
    link_sandbox_contract::dot_files::swept_folders()
        .iter()
        .map(|p| resolve(p))
        .collect()
}

/// `path` with its nearest existing ancestor resolved through symlinks.
pub fn resolve(path: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut existing = path;
    loop {
        if let Ok(real) = existing.canonicalize() {
            return rest.iter().rev().fold(real, |p, part| p.join(part));
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_owned());
                existing = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

/// Personal and system control stay closed to every run. Personal Safes
/// exist before launch so a later child cannot create either first.
pub(crate) fn settings() -> Vec<PathBuf> {
    let machine = link_files::installation_dir();
    let mut safes = vec![
        resolve(&machine.join(&link_files::layout::LAYOUT.boundaries.hidden_safe)),
        resolve(&link_files::layout::Home::Safe.path()),
    ];
    safes.extend(
        link_files::layout::system_safes()
            .iter()
            .map(|path| resolve(path)),
    );
    safes
}

/// This program, as a sandbox's first program on Linux (`sandbox
/// confine`): it closes every descriptor it was handed past stderr, and
/// where it's [`crate::linux::FILTERED`], installs the seccomp filter, then becomes the
/// program.
fn confiner() -> Option<PathBuf> {
    cfg!(target_os = "linux")
        .then(|| {
            link_secretive::process::program()
                .and_then(|exe| exe.canonicalize())
                .ok()
        })
        .flatten()
}

/// `path` (absolute) without `.` and with each `..` taking off the part
/// before it, as a shell's `cd` does, without reading the disk.
pub fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::links::tests::non_root_link;

    /// The CA file the environment names is read where it's a regular
    /// file at an absolute path, and never a folder, a missing file, a
    /// relative name or a file through another user's link.
    #[test]
    fn only_a_named_ca_file_is_read() {
        let temp = link_test_kit::TempDir::new("ca-file");
        let root = temp.canonicalize().unwrap();
        let file = root.join("corporate.pem");
        std::fs::write(&file, "-----BEGIN CERTIFICATE-----\n").unwrap();
        assert_eq!(ca_file(Some(file.as_os_str())), Some(file.clone()));
        assert_eq!(ca_file(Some(root.as_os_str())), None);
        assert_eq!(ca_file(Some(root.join("missing.pem").as_os_str())), None);
        assert_eq!(ca_file(Some("corporate.pem".as_ref())), None);
        assert_eq!(ca_file(None), None);
        let link = root.join("link.pem");
        if non_root_link(&link, &file) {
            assert_eq!(ca_file(Some(link.as_os_str())), None);
        }
    }

    #[test]
    fn a_named_program_resolves_installed_links_before_grant_validation() {
        use link_sandbox_client::{At, Programs, Way};

        let temp = link_test_kit::TempDir::new("homebrew-command");
        let root = temp.canonicalize().unwrap();
        let bin = root.join("bin");
        let package = root.join("Cellar/python");
        let executable = package.join("Frameworks/Python.framework/bin/python3.14");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(package.join("bin")).unwrap();
        std::fs::create_dir_all(executable.parent().unwrap()).unwrap();
        link_test_kit::write_program(&executable, "#!/bin/sh\nexit 0\n").unwrap();
        let alias = bin.join("python3");
        if !non_root_link(&alias, Path::new("../Cellar/python/bin/python3")) {
            link_test_kit::gate::lacks(
                "a link another user owns",
                "root here can't hand a link to nobody (lchown is refused)",
                None,
            );
            return;
        }
        assert!(non_root_link(
            &package.join("bin/python3"),
            Path::new("../Frameworks/Python.framework/bin/python3.14"),
        ));
        let mut spec: link_sandbox_contract::spec::Spec =
            link_spec::parse("[commands]\nallow = [\"python3\"]").unwrap();
        let confine = |spec: &_| {
            Confinement::of(
                spec,
                At {
                    name: "homebrew",
                    dir: &root,
                    home: &root,
                    account: None,
                    path: Some(bin.as_os_str()),
                    way: Way::Reaching(Vec::new()),
                },
            )
            .unwrap()
        };
        let confinement = confine(&spec);
        assert_eq!(
            confinement.commands,
            Programs::Only(vec![executable.clone()])
        );

        // Changing Homebrew's alias after discovery cannot redirect the
        // executable grant handed to the sandbox at startup.
        let other = root.join("other");
        link_test_kit::write_program(&other, "#!/bin/sh\nexit 1\n").unwrap();
        std::fs::remove_file(&alias).unwrap();
        assert!(non_root_link(&alias, &other));
        let rules = Rules::of(&confinement).unwrap();
        let commands = rules.common.commands.unwrap();
        assert!(commands.contains(&executable));
        assert!(!commands.contains(&other));

        // An explicit path is still a raw grant: discovery must not
        // weaken the refusal of user-controlled links at the wall.
        spec.commands.as_mut().unwrap().allow = Some(vec![alias.display().to_string()]);
        let explicit = confine(&spec);
        assert_eq!(explicit.commands, Programs::Only(vec![alias]));
        assert!(Rules::of(&explicit).is_err());
    }
}
