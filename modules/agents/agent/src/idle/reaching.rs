//! The agent reached and looked at: its sandbox's socket, whether its
//! proxy runs, it answers, it's busy, or its port has a connection.

use std::collections::BTreeSet;

use link_harness_contract::harness::{STARTING_HEADER, TURNS_HEADER, TURNS_PATH};

use super::*;

/// Copies both ways between `client` and `harness` until each side ends.
pub(super) fn pipe_tcp(client: TcpStream, harness: TcpStream) {
    let (Ok(mut client_in), Ok(mut harness_in)) = (client.try_clone(), harness.try_clone()) else {
        return;
    };
    let (mut client_out, mut harness_out) = (client, harness);
    let up = std::thread::spawn(move || {
        link_format::Reported::reported(
            std::io::copy(&mut client_in, &mut harness_out),
            "pass the client's bytes to the harness",
        );
        link_format::Reported::reported(
            harness_out.shutdown(std::net::Shutdown::Write),
            "shut a stream down",
        );
    });
    link_format::Reported::reported(
        std::io::copy(&mut harness_in, &mut client_out),
        "pass the harness's bytes to the client",
    );
    link_format::Reported::reported(
        client_out.shutdown(std::net::Shutdown::Write),
        "shut a stream down",
    );
    if up.join().is_err() {
        link_format::aside_failed("wait for a thread in pipe tcp", &"it panicked");
    }
}

/// Marks the agent keyed `key` asleep, or not.
pub(super) fn set_mark(key: &str, asleep: bool) {
    let mark = mark_of(key);
    match asleep {
        // Only where the bridges' folder is ([`make_ready`]): never made
        // again once gone.
        true if crate::bridges::dir().is_dir() => {
            if let Some(dir) = mark.parent() {
                link_format::Reported::reported(
                    link_files::create_private_dir(dir),
                    "make the folder for the agent's reached mark",
                );
            }
            link_format::Reported::reported(
                std::fs::write(&mark, b""),
                "mark that the agent was reached",
            );
        }
        true => {}
        false => {
            link_format::aside_unless_missing(&mark, std::fs::remove_file(&mark));
        }
    }
}

/// Makes the folder an agent asleep is marked in, for a bridge about to
/// open a door.
pub fn make_ready() -> anyhow::Result<()> {
    link_files::create_private_dir(&crate::bridges::dir())?;
    Ok(())
}

/// Forgets that the agent keyed `key` is asleep: it's stopped, or started
/// anew.
pub fn forget(key: &str) {
    set_mark(key, false);
}

/// A connection to the socket at `path`, in a folder the sandbox writes,
/// as the proxy reaches one there: never through a link, and only to a
/// socket of this user's, so a harness can't point the bridge at another
/// socket of the user's.
fn connect_inside(path: &Path) -> std::io::Result<UnixStream> {
    link_files::nofollow::connect(path)
}

/// The sandbox's `in.sock`, of an agent awake. One whose proxy runs is
/// taken for awake (its door opened as it started), but the sandbox makes
/// `in.sock` after its proxy's `out.sock`: not there yet, or there and
/// refusing (a socket is bound before it listens), it's starting, and
/// it's waited for until it answers, as a woken one is.
#[expect(
    clippy::disallowed_methods,
    reason = "polls a starting agent until it answers"
)]
pub(super) fn reach_inside(sleep: &Sleep) -> anyhow::Result<UnixStream> {
    use std::io::ErrorKind::{ConnectionRefused, NotFound};
    let path = sleep.net.join("in.sock");
    let deadline = Instant::now() + WAKING;
    loop {
        match connect_inside(&path) {
            Err(err) if matches!(err.kind(), NotFound | ConnectionRefused) => {}
            reached => return Ok(reached?),
        }
        anyhow::ensure!(
            Instant::now() < deadline,
            "it didn't answer within {} s of starting",
            WAKING.as_secs()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Whether its proxy runs: its `out.sock` takes a connection.
pub(super) fn proxy_runs(net: &Path) -> bool {
    connect_inside(&net.join("out.sock")).is_ok()
}

/// What asking an agent's harness came to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Asked {
    Answers,
    /// It answers, and says that the gateway behind it hasn't opened
    /// ([`STARTING_HEADER`]).
    Starting,
    /// It listens, and said nothing in time.
    Silent,
    /// Nothing listens on its port, or its proxy doesn't run yet.
    Nobody,
}

/// What the agent says now: its proxy runs, and its harness answers on
/// its port inside, through `in.sock`; or, handed its port, on it.
pub(super) fn asked(sleep: &Sleep) -> Asked {
    if !sleep.handoff && !proxy_runs(&sleep.net) {
        return Asked::Nobody;
    }
    match told(sleep, "/") {
        Told::Head(head) if header(&head, STARTING_HEADER).is_some() => Asked::Starting,
        Told::Head(_) => Asked::Answers,
        Told::Nothing => Asked::Silent,
        Told::Unreached => Asked::Nobody,
    }
}

/// Whether the agent answers ([`asked`]).
pub(super) fn answers(sleep: &Sleep) -> bool {
    matches!(asked(sleep), Asked::Answers | Asked::Starting)
}

/// How many messages its harness says it works on, whoever waits for them
/// ([`TURNS_PATH`]): none for one that says nothing of it, as Link Harness,
/// whose `turn.json` does ([`busy`]), or that isn't there; None when it
/// takes the question and doesn't answer.
pub(super) fn turns(sleep: &Sleep) -> Option<usize> {
    turns_said(told(sleep, TURNS_PATH))
}

/// What a harness's answer to [`TURNS_PATH`] counts.
fn turns_said(told: Told) -> Option<usize> {
    let head = match told {
        Told::Head(head) => head,
        Told::Unreached => return Some(0),
        Told::Nothing => return None,
    };
    let said = header(&head, TURNS_HEADER).and_then(|said| said.parse().ok());
    Some(said.unwrap_or(0))
}

/// [`turns`] of a harness on `port`, its sandbox's sockets in `net`
/// where it has one.
pub fn open_turns(port: u16, net: &std::path::Path) -> Option<usize> {
    let handoff = !net.join("in.sock").exists();
    turns_said(told_at(handoff, port, net, TURNS_PATH))
}

/// The value of the header `name` in an answer's `head`.
fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    let named = |line: &'a str| {
        let (named, value) = line.split_once(':')?;
        named.eq_ignore_ascii_case(name).then(|| value.trim())
    };
    head.lines().find_map(named)
}

/// What a harness asked for a path's head said.
enum Told {
    /// Nothing listens, or what does ended the connection with no answer.
    Unreached,
    /// It didn't answer in time.
    Nothing,
    /// Its answer's head, as far as it came.
    Head(String),
}

/// How long a harness has to answer a look.
const ANSWERS: Duration = Duration::from_secs(2);

/// The most of an answer's head that's read.
const HEAD_MOST: usize = 16 * 1024;

/// Asks its harness for `path`'s head, on its port, or inside its sandbox.
fn told(sleep: &Sleep, path: &str) -> Told {
    told_at(sleep.handoff, sleep.port, &sleep.net, path)
}

/// [`told`], of a harness on `port`: itself where it listens there
/// (`handoff`), else inside its sandbox, through `net`.
fn told_at(handoff: bool, port: u16, net: &std::path::Path, path: &str) -> Told {
    if handoff {
        let Ok(harness) = TcpStream::connect(("127.0.0.1", port)) else {
            return Told::Unreached;
        };
        link_format::Reported::reported(
            harness.set_read_timeout(Some(ANSWERS)),
            "set a read timeout",
        );
        return head(harness, port, path);
    }
    let Ok(mut inside) = connect_inside(&net.join("in.sock")) else {
        return Told::Unreached;
    };
    link_format::Reported::reported(inside.set_read_timeout(Some(ANSWERS)), "set a read timeout");
    match inside.write_all(&port.to_be_bytes()) {
        Ok(()) => head(inside, port, path),
        Err(_) => Told::Unreached,
    }
}

/// The head `harness` answers for `path`: what came of it by its end, or
/// once [`ANSWERS`] is over.
fn head(mut harness: impl Read + Write, port: u16, path: &str) -> Told {
    let probe =
        format!("HEAD {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    if harness.write_all(probe.as_bytes()).is_err() {
        return Told::Unreached;
    }
    let by = Instant::now() + ANSWERS;
    let mut head = Vec::new();
    let mut piece = [0u8; 1024];
    while !head.windows(4).any(|end| end == b"\r\n\r\n")
        && head.len() < HEAD_MOST
        && Instant::now() < by
    {
        match harness.read(&mut piece) {
            Ok(0) if head.is_empty() => return Told::Unreached,
            Ok(0) => break,
            Ok(n) => head.extend_from_slice(&piece[..n]),
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(err) if head.is_empty() => {
                use std::io::ErrorKind::{TimedOut, WouldBlock};
                return match err.kind() {
                    TimedOut | WouldBlock => Told::Nothing,
                    _ => Told::Unreached,
                };
            }
            Err(_) => break,
        }
    }
    Told::Head(String::from_utf8_lossy(&head).into_owned())
}

/// Whether its files say it has something to do without a connection: a
/// turn running (`turn.json` in a conversation's folder) or a background
/// command (its record's lock held by its supervisor). A harness that
/// keeps no `turn.json` is asked ([`turns`]).
pub(super) fn busy(sleep: &Sleep) -> bool {
    let turn = std::fs::read_dir(&sleep.conversations)
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| entry.path().join("turn.json").exists());
    let running = std::fs::read_dir(&sleep.run)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|x| x == "lock"))
        .any(|entry| {
            std::fs::File::open(entry.path())
                .is_ok_and(|file| matches!(file.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
        });
    turn || running
}

/// Whether someone else's connection to `port` on this machine is open:
/// its harness is talking to someone. One whose other end is the harness's
/// own (process `root` and everything it started) isn't; `root` is asked
/// only once there's a connection to judge, and with none all count.
pub(super) fn connected(port: u16, root: impl FnOnce() -> Option<u32>) -> bool {
    let ends = far_ends(port);
    if ends.is_empty() {
        return false;
    }
    let Some(root) = root() else {
        return true;
    };
    let own = commands::tree(root).map(|tree| held(&tree));
    match own {
        Ok(own) => ends
            .iter()
            .any(|end| end.is_none_or(|end| !own.contains(&end))),
        Err(err) => {
            link_format::daemon::warn!("finding the harness's processes: {err:#}");
            true
        }
    }
}

/// For each connection open to `port`, who holds its other end, when
/// that's a socket of this machine's: its inode.
#[cfg(target_os = "linux")]
fn far_ends(port: u16) -> Vec<Option<u64>> {
    // Each established (`01`) socket's local port, far port and inode.
    let sockets: Vec<(u16, u16, u64)> = ["/proc/net/tcp", "/proc/net/tcp6"]
        .iter()
        .flat_map(|table| {
            std::fs::read_to_string(table)
                .unwrap_or_default()
                .lines()
                .skip(1)
                .filter_map(|line| {
                    let fields: Vec<&str> = line.split_whitespace().collect();
                    let at = |i: usize| {
                        let (_, port) = fields.get(i)?.rsplit_once(':')?;
                        u16::from_str_radix(port, 16).ok()
                    };
                    let inode = fields.get(9)?.parse().ok()?;
                    (fields.get(3) == Some(&"01")).then_some((at(1)?, at(2)?, inode))
                })
                .collect::<Vec<_>>()
        })
        .collect();
    sockets
        .iter()
        .filter(|(local, ..)| *local == port)
        .map(|(_, far, _)| {
            let end = sockets.iter().find(|(l, f, _)| l == far && *f == port);
            end.map(|(.., inode)| *inode)
        })
        .collect()
}

/// The sockets the processes `pids` hold, by inode.
#[cfg(target_os = "linux")]
fn held(pids: &BTreeSet<u32>) -> BTreeSet<u64> {
    pids.iter()
        // One that ended, or that's another user's, holds nothing seen.
        .filter_map(|pid| std::fs::read_dir(format!("/proc/{pid}/fd")).ok())
        .flat_map(|fds| fds.flatten())
        .filter_map(|fd| {
            let to = std::fs::read_link(fd.path()).ok()?;
            let inode = to.to_str()?.strip_prefix("socket:[")?.strip_suffix(']')?;
            inode.parse().ok()
        })
        .collect()
}

/// For each connection open to `port`, the process holding its other end,
/// when that's one of this user's on this machine.
#[cfg(not(target_os = "linux"))]
fn far_ends(port: u16) -> Vec<Option<u32>> {
    let listed = link_secretive::process::command("lsof")
        .args(["-nP", &format!("-iTCP:{port}"), "-sTCP:ESTABLISHED", "-Fpn"])
        .output();
    listed.map_or_else(
        |_| Vec::new(),
        |output| listed_ends(&String::from_utf8_lossy(&output.stdout), port),
    )
}

/// Who holds them: the pids themselves.
#[cfg(not(target_os = "linux"))]
fn held(pids: &BTreeSet<u32>) -> BTreeSet<u32> {
    pids.clone()
}

/// [`far_ends`], from `lsof -Fpn`'s lines: `p` and a process's ID, then
/// `n` and `local->far` for each of its sockets.
#[cfg(any(test, not(target_os = "linux")))]
fn listed_ends(listed: &str, port: u16) -> Vec<Option<u32>> {
    let port_of = |address: &str| {
        let (_, port) = address.rsplit_once(':')?;
        port.parse::<u16>().ok()
    };
    let mut pid = None;
    let mut sockets = Vec::new();
    for line in listed.lines() {
        if let Some(of) = line.strip_prefix('p') {
            pid = of.parse().ok();
        } else if let Some((local, far)) = line.strip_prefix('n').and_then(|n| n.split_once("->"))
            && let (Some(local), Some(far), Some(pid)) = (port_of(local), port_of(far), pid)
        {
            sockets.push((local, far, pid));
        }
    }
    sockets
        .iter()
        .filter(|(local, ..)| *local == port)
        .map(|(_, far, _)| {
            let end = sockets.iter().find(|(l, f, _)| l == far && *f == port);
            end.map(|(.., pid)| *pid)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `lsof`'s listing names each connection's other end, when it's a
    /// process of this machine.
    #[test]
    fn a_listing_names_each_connections_other_end() {
        let listed = "p10\nf3\nn127.0.0.1:80->127.0.0.1:5000\n\
                      f4\nn127.0.0.1:80->10.0.0.2:6000\n\
                      p20\nf5\nn127.0.0.1:5000->127.0.0.1:80\n";
        assert_eq!(listed_ends(listed, 80), [Some(20), None]);
        assert!(listed_ends("p10\nf3\nn*:80\n", 80).is_empty());
    }

    /// A connection the harness's own processes hold to its port is the
    /// harness's own affair; any other keeps the agent awake.
    #[test]
    fn the_harnesss_own_connections_are_not_someone_talking_to_it() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(!connected(port, || Some(std::process::id())));
        let _client = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let _served = listener.accept().unwrap();
        assert!(connected(port, || None));
        assert!(connected(port, || Some(u32::MAX)), "a process not its own");
        assert!(!connected(port, || Some(std::process::id())));
    }

    /// The bridge reaches the sandbox's own socket, never another of the
    /// user's that a link in the sandbox's folder points at.
    #[test]
    fn a_link_in_the_sandboxs_folder_is_never_followed() {
        let dir = link_test_kit::TempDir::short("idle-inside");
        let elsewhere = dir.join("elsewhere.sock");
        let _theirs = std::os::unix::net::UnixListener::bind(&elsewhere).unwrap();
        let net = dir.join("net");
        std::fs::create_dir_all(&net).unwrap();
        std::os::unix::fs::symlink(&elsewhere, net.join("in.sock")).unwrap();
        assert!(connect_inside(&net.join("in.sock")).is_err());
        assert!(!proxy_runs(&net), "out.sock isn't there");
        std::fs::remove_file(net.join("in.sock")).unwrap();
        let _ours = std::os::unix::net::UnixListener::bind(net.join("in.sock")).unwrap();
        assert!(connect_inside(&net.join("in.sock")).is_ok());
        // Not a socket: refused.
        std::fs::write(net.join("out.sock"), "").unwrap();
        assert!(!proxy_runs(&net));
    }

    /// A harness says how many messages it works on. One that says nothing
    /// of it, isn't there or ends the connection has none, and one that
    /// takes the question and doesn't answer isn't taken for idle.
    #[test]
    fn a_harness_says_how_many_messages_it_works_on() {
        let says = [
            (Some("HTTP/1.1 200 OK\r\nlink-turns: 2\r\n\r\n"), Some(2)),
            (Some("HTTP/1.1 200 OK\r\nLink-Turns: 0\r\n\r\n"), Some(0)),
            (Some("HTTP/1.1 404 Not Found\r\n\r\n"), Some(0)),
            (Some(""), Some(0)),
            (None, None),
        ];
        for (answer, expected) in says {
            let harness = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let dir = link_test_kit::TempDir::short("idle-turns");
            let sleep = Sleep {
                agent: String::new(),
                access: String::new(),
                port: harness.local_addr().unwrap().port(),
                net: dir.join("net"),
                after_ms: 0,
                run: dir.join("run"),
                conversations: dir.join("chats"),
                job: Job::Terminal(dir.join("control")),
                handoff: true,
                shared: None,
            };
            let (asked, done) = std::sync::mpsc::channel::<()>();
            let served = std::thread::spawn(move || {
                let (mut client, _) = harness.accept().unwrap();
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    client.read_exact(&mut byte).unwrap();
                    head.push(byte[0]);
                }
                match answer {
                    Some(answer) => client.write_all(answer.as_bytes()).unwrap(),
                    // Kept open, unanswered, until the look is over.
                    None => assert!(done.recv().is_err()),
                }
                String::from_utf8(head).unwrap()
            });
            assert_eq!(turns(&sleep), expected, "{answer:?}");
            drop(asked);
            let head = served.join().unwrap();
            assert!(head.starts_with("HEAD /_link/turns "), "{head}");
            // Nothing listens now.
            assert_eq!(turns(&sleep), Some(0));
        }
    }

    /// A connection to an agent whose proxy runs but whose sandbox hasn't
    /// made `in.sock` yet (it's starting), or has bound it and isn't
    /// listening yet, waits for it, never dropped.
    #[test]
    #[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
    fn an_agent_starting_is_waited_for() {
        let dir = link_test_kit::TempDir::short("idle-starting");
        let net = dir.join("net");
        std::fs::create_dir_all(&net).unwrap();
        let sleep = Sleep {
            agent: String::new(),
            access: String::new(),
            port: 1,
            net: net.clone(),
            after_ms: 0,
            run: dir.join("run"),
            conversations: dir.join("chats"),
            job: Job::Terminal(dir.join("control")),
            handoff: false,
            shared: None,
        };
        // Not there for 300 ms, then bound and refusing for 300 ms, then
        // listening.
        let made = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            let bound = bound(&net.join("in.sock"));
            std::thread::sleep(Duration::from_millis(300));
            listen(bound)
        });
        let started = Instant::now();
        assert!(reach_inside(&sleep).is_ok());
        assert!(started.elapsed() >= Duration::from_millis(600));
        let _listener = made.join().unwrap();
    }

    /// A socket bound at `path`, not yet listening: a connection to it is
    /// refused.
    fn bound(path: &Path) -> std::os::fd::OwnedFd {
        use std::os::fd::FromRawFd;
        use std::os::unix::ffi::OsStrExt;
        // SAFETY: socket has no preconditions; its descriptor is owned
        // here alone.
        let fd = unsafe {
            std::os::fd::OwnedFd::from_raw_fd(libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0))
        };
        // SAFETY: an all-zero sockaddr_un is a valid one.
        let mut addr: libc::sockaddr_un = unsafe { std::mem::zeroed() };
        addr.sun_family = libc::AF_UNIX as libc::sa_family_t;
        for (to, from) in addr.sun_path.iter_mut().zip(path.as_os_str().as_bytes()) {
            *to = *from as libc::c_char;
        }
        // SAFETY: a socket just made and an address of its size.
        let bound = unsafe {
            libc::bind(
                std::os::fd::AsRawFd::as_raw_fd(&fd),
                std::ptr::addr_of!(addr).cast(),
                std::mem::size_of::<libc::sockaddr_un>() as libc::socklen_t,
            )
        };
        assert_eq!(bound, 0, "{}", std::io::Error::last_os_error());
        let refused = UnixStream::connect(path).unwrap_err();
        assert_eq!(refused.kind(), std::io::ErrorKind::ConnectionRefused);
        fd
    }

    /// `bound`, listening.
    fn listen(bound: std::os::fd::OwnedFd) -> std::os::unix::net::UnixListener {
        // SAFETY: a bound socket of ours.
        let listening = unsafe { libc::listen(std::os::fd::AsRawFd::as_raw_fd(&bound), 8) };
        assert_eq!(listening, 0, "{}", std::io::Error::last_os_error());
        std::os::unix::net::UnixListener::from(bound)
    }
}
