//! Bubblewrap's report of the sandbox it made (its `--info-fd`): JSON
//! naming the sandbox's first process, `{"child-pid": 123, ...}`, as
//! this machine's processes see it, written once its namespaces are
//! made. What the proxy joins for its DNS, and where the stage in front
//! of bubblewrap sends a stop.

use std::io::Read;

use crate::constants::MOST_INFO;

/// Bubblewrap's report on `info`, to the closing brace of its JSON or
/// its end, and at most [`MOST_INFO`]. It comes in several writes, each
/// read before `info` is closed: a write to a closed pipe would kill
/// bubblewrap (SIGPIPE) before its sandbox starts.
pub fn read_info(info: impl Read) -> std::io::Result<String> {
    let mut info = info.take(MOST_INFO);
    let mut text = String::new();
    let mut chunk = [0u8; 512];
    loop {
        let n = match info.read(&mut chunk) {
            Ok(n) => n,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        };
        if n == 0 {
            return Ok(text);
        }
        text.push_str(&String::from_utf8_lossy(&chunk[..n]));
        if text.trim_end().ends_with('}') {
            return Ok(text);
        }
    }
}

/// The `child-pid` bubblewrap's report names: the sandbox's first
/// process, as this machine's processes see it.
pub fn child_pid(text: &str) -> Option<u32> {
    let (_, rest) = text.split_once("\"child-pid\":")?;
    let digits: String = rest
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// What of a sandbox's a process outside it joins ([`join`]).
#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug)]
pub enum Part {
    Mounts,
    Network,
}

/// Joins `part` of the sandbox whose first process is `pid`, as its owner:
/// this user owns the user namespace bubblewrap made, so it may, and has no
/// right outside it after. Where root made one of the machine's own, it joins that alone.
/// This process must have one thread, as joining a user namespace needs.
#[cfg(target_os = "linux")]
pub fn join(pid: u32, part: Part) -> anyhow::Result<()> {
    use anyhow::Context;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::fs::MetadataExt;
    const NS_GET_USERNS: libc::c_ulong = 0xb701;
    let (it, kind, flag) = match part {
        Part::Mounts => ("the sandbox's mounts", "mnt", libc::CLONE_NEWNS),
        Part::Network => ("the sandbox's network", "net", libc::CLONE_NEWNET),
    };
    let joined = std::fs::File::open(format!("/proc/{pid}/ns/{kind}")).context(it)?;
    // SAFETY: an ioctl on our descriptor, returning a new one.
    let user = unsafe { libc::ioctl(joined.as_raw_fd(), NS_GET_USERNS as _) };
    if user < 0 {
        return Err(std::io::Error::last_os_error()).with_context(|| format!("the owner of {it}"));
    }
    // SAFETY: just returned, owned by nothing else.
    let user = std::fs::File::from(unsafe { OwnedFd::from_raw_fd(user) });
    // Linux refuses joining the user namespace already held.
    let current = std::fs::metadata("/proc/self/ns/user")?;
    let target = user.metadata()?;
    if (current.dev(), current.ino()) != (target.dev(), target.ino()) {
        // SAFETY: a call on a descriptor this holds.
        let user = unsafe { libc::setns(user.as_raw_fd(), libc::CLONE_NEWUSER) };
        if user != 0 {
            let why = std::io::Error::last_os_error();
            return Err(why).with_context(|| format!("joining the owner of {it}"));
        }
    }
    // SAFETY: as above.
    if unsafe { libc::setns(joined.as_raw_fd(), flag) } != 0 {
        return Err(std::io::Error::last_os_error()).with_context(|| format!("joining {it}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bubblewraps_info_is_read_whole() {
        // Its info comes in several writes; each is read before the pipe
        // closes, or bubblewrap dies writing the rest.
        struct Writes(Vec<&'static [u8]>, usize);
        impl std::io::Read for Writes {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                let Some(next) = self.0.get(self.1) else {
                    return Ok(0);
                };
                self.1 += 1;
                buf[..next.len()].copy_from_slice(next);
                Ok(next.len())
            }
        }
        let mut info = Writes(
            vec![
                b"{\n    \"child-pid\": 24448",
                b",\n    \"cgroup-namespace\": 4026531835",
                b",\n    \"ipc-namespace\": 4026532",
                b",\n    \"mnt-namespace\": 4026532",
                b",\n    \"net-namespace\": 4026532",
                b",\n    \"pid-namespace\": 4026532",
                b",\n    \"uts-namespace\": 4026532",
                b"\n}\n",
            ],
            0,
        );
        let text = read_info(&mut info).unwrap();
        assert_eq!(info.1, 8, "every write read");
        assert_eq!(child_pid(&text), Some(24448));
        assert_eq!(child_pid("{\"child-pid\": x}"), None);
    }
}
