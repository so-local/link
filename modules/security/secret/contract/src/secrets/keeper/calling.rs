//! A call to the keeper: its socket, connected to and checked, one JSON
//! line each way.

use super::*;

/// What a keeper says of a request it can't read: to a caller newer than
/// it, that the call came after its release.
pub(super) const NOT_A_CALL: &str = "not a call your secrets' keeper takes";

/// The keeper's socket, where there's a keeper here. An error where the
/// system can't say whether [`KEEPER_USER`] is a user here: taking that
/// for no keeper would put the next secret in a file of yours.
pub(super) fn socket() -> anyhow::Result<Option<PathBuf>> {
    if let Some(socket) = link_secretive::test_var(TEST_KEEPER) {
        return Ok(Some(socket.into()));
    }
    if !cfg!(target_os = "linux") {
        return Ok(None);
    }
    socket_of(look_up)
}

/// [`SOCKET`], where `look_up` finds [`KEEPER_USER`] here.
fn socket_of(
    look_up: impl Fn(&std::ffi::CStr) -> std::io::Result<bool>,
) -> anyhow::Result<Option<PathBuf>> {
    let user = std::ffi::CString::new(KEEPER_USER)?;
    let found = look_up(&user).with_context(|| {
        format!(
            "this machine couldn't say whether it has the user {KEEPER_USER}, who would keep \
             your secrets: getent passwd {KEEPER_USER} asks it again"
        )
    })?;
    Ok(found.then(|| PathBuf::from(SOCKET)))
}

/// Whether this machine has a user named `name`: an error when its user
/// database can't be read, never taken for no user.
fn look_up(name: &std::ffi::CStr) -> std::io::Result<bool> {
    let mut size = 1024;
    loop {
        let mut buffer = vec![0 as libc::c_char; size];
        // SAFETY: zeroed is a valid passwd, read only for whether it's found.
        let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
        let mut found: *mut libc::passwd = std::ptr::null_mut();
        // SAFETY: a NUL-ended name, and pointers to the locals above, with
        // `buffer` of `size` bytes.
        let done = unsafe {
            libc::getpwnam_r(
                name.as_ptr(),
                &mut entry,
                buffer.as_mut_ptr(),
                size,
                &mut found,
            )
        };
        match done {
            libc::ERANGE if size < 1 << 20 => size *= 4,
            // Some databases say no such user as an error of their own.
            0 | libc::ENOENT | libc::ESRCH => return Ok(done == 0 && !found.is_null()),
            err => return Err(std::io::Error::from_raw_os_error(err)),
        }
    }
}

/// `request`, sent to the keeper at `socket`, and its reply: only from a
/// keeper running as the user whose folder the socket is in, a folder
/// no one else writes.
pub(super) fn call(socket: &Path, request: &Request) -> anyhow::Result<Reply> {
    let not_answering = || {
        format!(
            "your secrets' keeper isn't answering at {}: sudo systemctl start {KEEPER_USER} \
             starts it",
            socket.display()
        )
    };
    // A keeper that accepted the call and closed it unasked is running,
    // and busy with this user's other calls.
    let closed = |err: std::io::Error| match err.kind() {
        std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::BrokenPipe => {
            anyhow::Error::new(err).context(format!(
                "your secrets' keeper at {} closed the call unanswered: it's busy with your \
                 other calls",
                socket.display()
            ))
        }
        _ => anyhow::Error::new(err).context(not_answering()),
    };
    let mut stream = connect(socket).with_context(not_answering)?;
    stream.set_read_timeout(Some(WAIT))?;
    stream.set_write_timeout(Some(WAIT))?;
    let asked = Asked {
        protocol: PROTOCOL.current,
        request,
    };
    let mut line = Secret::new(serde_json::to_vec(&asked)?);
    line.expose_mut().push(b'\n');
    stream.write_all(line.expose()).map_err(closed)?;
    let reply = read_line(&mut stream, REPLY_MAX).map_err(|err| {
        match err.downcast::<std::io::Error>() {
            Ok(io) => closed(io),
            Err(err) => err.context(not_answering()),
        }
    })?;
    let answered: Answered<Reply> = serde_json::from_slice(reply.expose())
        .context("your secrets' keeper answered what isn't a reply")?;
    PROTOCOL.accept("your secrets' keeper", answered.protocol)?;
    if answered.protocol < PROTOCOL.current
        && matches!(&answered.reply, Reply::Refused { error } if error == NOT_A_CALL)
    {
        return Err(link_format::refused(anyhow::anyhow!(
            "your secrets' keeper is an earlier release's, which doesn't know this call: \
             lnk secret keeper create puts this one in its place"
        )));
    }
    Ok(answered.reply)
}

/// A connection to the socket at `path`, answered by its folder's owner.
pub(super) fn connect(path: &Path) -> anyhow::Result<UnixStream> {
    use std::os::unix::fs::MetadataExt;
    let folder = path.parent().context("a socket in no folder")?;
    let meta = std::fs::metadata(folder)?;
    if meta.mode() & 0o022 != 0 {
        bail!("{} is written by others than its owner", folder.display());
    }
    let stream = UnixStream::connect(path)?;
    let peer = peer_uid(&stream)?;
    if peer != meta.uid() {
        bail!(
            "what answers at {} isn't {}'s owner's",
            path.display(),
            folder.display()
        );
    }
    Ok(stream)
}

/// The user at `stream`'s other end.
pub(super) fn peer_uid(stream: &UnixStream) -> std::io::Result<u32> {
    use std::os::fd::AsRawFd;
    #[cfg(target_os = "linux")]
    {
        let mut cred = libc::ucred {
            pid: 0,
            uid: 0,
            gid: 0,
        };
        let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        // SAFETY: `cred` and `len` are this call's to write, of their sizes.
        let done = unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&mut cred as *mut libc::ucred).cast(),
                &mut len,
            )
        };
        if done != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(cred.uid)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let (mut uid, mut gid) = (0, 0);
        // SAFETY: `uid` and `gid` are this call's to write.
        if unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(uid)
    }
}

/// One line of `stream`, at most `max` bytes, its ending taken off: an
/// error past that, or at its end with no line.
pub(super) fn read_line(stream: &mut impl Read, max: u64) -> anyhow::Result<Secret<Vec<u8>>> {
    let mut line = Secret::new(Vec::new());
    BufReader::new(stream.take(max + 1)).read_until(b'\n', line.expose_mut())?;
    if line.expose().last() != Some(&b'\n') {
        bail!("no whole line within {max} bytes");
    }
    line.expose_mut().pop();
    Ok(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A lookup of the keeper's user that fails is an error to whoever
    /// asks who holds your secrets, never no keeper: that would write the
    /// next secret in a file of yours.
    #[test]
    fn a_failed_lookup_is_never_no_keeper() {
        let failed = |_: &std::ffi::CStr| Err(std::io::Error::from_raw_os_error(libc::EMFILE));
        let refused = format!("{:#}", socket_of(failed).unwrap_err());
        assert!(refused.contains(KEEPER_USER), "{refused}");
        assert_eq!(socket_of(|_| Ok(false)).unwrap(), None);
        let here = socket_of(|_| Ok(true)).unwrap();
        assert_eq!(here.as_deref(), Some(Path::new(SOCKET)));
    }

    #[test]
    fn the_user_database_says_who_is_here() {
        assert!(look_up(c"root").unwrap());
        assert!(!look_up(c"no-such-user-here").unwrap());
    }
}
