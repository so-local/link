//! The storage bridge of one command of a harness's, which has no network
//! and may run while the agent is stopped ([`Offline`]).

use super::*;
use link_harness_contract::harness::HandedStorage;
use link_sandbox_binding::{Identity, Keys};
use link_secretive::Secret;

/// What a harness's command that reads its conversations is given: the
/// programs of the drivers it runs itself, and the plan of the storage
/// bridge that reaches the rest, when any is kept off this machine.
#[derive(Default)]
pub struct Reach {
    pub programs: Vec<PathBuf>,
    pub storage: Option<(StoragePlan, Identity)>,
}

/// A storage bridge up for as long as it's held, with a key of its own.
pub struct Offline {
    socket: PathBuf,
    stop: Arc<AtomicBool>,
    serving: Option<std::thread::JoinHandle<()>>,
    pub handed: HandedStorage,
}

/// A command's socket's name: a random one of so many characters between
/// these.
const NAME: usize = 8;
const BEFORE: &str = "link-";
const AFTER: &str = ".sock";

/// How long a socket has to take a connection: a command that's suspended
/// may never.
const ANSWERS: std::time::Duration = std::time::Duration::from_millis(500);

/// Whether nobody listens at `path`. One that takes no connection in time
/// is somebody's: its asking ends with this process.
fn refuses(path: &std::path::Path) -> bool {
    let (tell, told) = std::sync::mpsc::channel();
    let path = path.to_path_buf();
    std::thread::spawn(move || {
        let reached = link_files::nofollow::connect(&path);
        let refused = reached.is_err_and(|err| err.kind() == std::io::ErrorKind::ConnectionRefused);
        if tell.send(refused).is_err() {
            link_format::daemon::debug!("{} was asked past its time", path.display());
        }
    });
    told.recv_timeout(ANSWERS).unwrap_or(false)
}

/// Removes each command's socket beside `socket` that nobody answers at: a
/// command ended by a signal leaves its own. One is in place only once it's
/// listened at, so none that's starting is taken for one.
fn sweep(socket: &std::path::Path) {
    let Some(folder) = socket.parent() else {
        return;
    };
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        // Made with the socket.
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return,
        Err(err) => return link_format::aside_failed("look for sockets left behind", &err),
    };
    for entry in entries {
        let path = match entry {
            Ok(entry) => entry.path(),
            Err(err) => {
                link_format::aside_failed("look for sockets left behind", &err);
                continue;
            }
        };
        let ours = path
            .file_name()
            .and_then(|name| name.to_str()?.strip_prefix(BEFORE)?.strip_suffix(AFTER))
            .is_some_and(|name| {
                name.len() == NAME && name.bytes().all(|byte| byte.is_ascii_hexdigit())
            });
        if ours && refuses(&path) {
            link_format::aside_unless_missing(&path, std::fs::remove_file(&path));
        }
    }
}

/// The one key an [`Offline`] takes.
struct Only(Identity, Secret);

impl Keys for Only {
    fn key_of(&self, identity: &Identity) -> Option<Secret> {
        (identity.agent == self.0.agent && identity.owner == self.0.owner)
            .then(|| self.1.duplicate())
    }
}

impl Offline {
    /// Serves `plan` to agent `me`'s command alone, at a socket of the
    /// command's own beside the running agent's.
    pub fn serve(plan: &StoragePlan, me: &Identity) -> anyhow::Result<Self> {
        let random = || link_harness_contract::harness::random_token().within("making its key");
        let key = Secret::new(random()?);
        let mut plan = plan.clone();
        let name: String = random()?.chars().take(NAME).collect();
        plan.socket.set_file_name(format!("{BEFORE}{name}{AFTER}"));
        sweep(&plan.socket);
        let listener = link_sandbox_bridge::socket::listen_private(&plan.socket)?;
        let stop = Arc::new(AtomicBool::new(false));
        let keys = Arc::new(Only(me.clone(), key.duplicate()));
        let driver_for = plan.driver_for(me.clone());
        let serving = {
            let stop = stop.clone();
            std::thread::spawn(move || {
                link_store_contract::store::serve_storage(listener, keys, driver_for, stop)
            })
        };
        Ok(Self {
            stop,
            serving: Some(serving),
            handed: HandedStorage {
                storage: plan.at(),
                key,
            },
            socket: plan.socket,
        })
    }
}

impl Drop for Offline {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // It looks whether to stop as each connection comes. Not reached,
        // it's never joined, and ends with this process.
        match std::os::unix::net::UnixStream::connect(&self.socket) {
            Err(err) => link_format::aside_failed("end the command's storage bridge", &err),
            Ok(_) => {
                if self
                    .serving
                    .take()
                    .is_some_and(|serving| serving.join().is_err())
                {
                    let early = "it stopped early";
                    link_format::aside_failed("end the command's storage bridge", &early);
                }
            }
        }
        link_format::aside_unless_missing(&self.socket, std::fs::remove_file(&self.socket));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::fd::AsRawFd as _;

    /// A socket a killed command left goes with the next command; one still
    /// answered at, and any other file, stays.
    #[test]
    fn sockets_nobody_answers_at_are_swept() {
        let dir = link_test_kit::TempDir::short("sweep");
        let listen = |name: &str| std::os::unix::net::UnixListener::bind(dir.join(name)).unwrap();
        drop(listen("link-0123abcd.sock"));
        drop(listen("link-store.sock"));
        // Suspended, its queue full: it takes no connection.
        let suspended = listen("link-76543210.sock");
        // SAFETY: listens again at a socket held open, with a queue of one.
        assert_eq!(unsafe { libc::listen(suspended.as_raw_fd(), 0) }, 0);
        let _queued =
            std::os::unix::net::UnixStream::connect(dir.join("link-76543210.sock")).unwrap();
        let _answered = listen("link-89ab4567.sock");
        std::fs::write(dir.join("notes.txt"), "").unwrap();
        sweep(&dir.join("link-00000000.sock"));
        let mut left: Vec<_> = std::fs::read_dir(&*dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                "link-76543210.sock",
                "link-89ab4567.sock",
                "link-store.sock",
                "notes.txt"
            ]
        );
    }
}
