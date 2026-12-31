//! Background-service process management.

#[cfg(unix)]
pub mod apart;
pub mod cli;
mod service;
pub use service::*;
pub mod peer;
pub mod protocol;
pub mod system;

#[cfg(target_os = "linux")]
mod guest;
#[cfg(target_os = "linux")]
pub use guest::{guest_service_entry, saved as saved_guest_state};
#[cfg(not(target_os = "linux"))]
pub fn guest_service_entry(_given: cli::GuestEntry) -> anyhow::Result<()> {
    anyhow::bail!("guest services require Linux")
}

/// When process `pid` started, in clock ticks since boot on Linux or
/// microseconds since the epoch on macOS: with its number, it names one
/// process, though numbers come back. None where it can't be read.
pub fn started(pid: u32) -> Option<u64> {
    #[cfg(not(target_os = "macos"))]
    {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        // After its name, which may hold anything but ends at the last `)`:
        // its state, then the 19th field on, its start.
        let (_, rest) = stat.rsplit_once(')')?;
        rest.split_whitespace().nth(19)?.parse().ok()
    }
    #[cfg(target_os = "macos")]
    {
        match mac_process(pid) {
            Ok(info) => info.map(|(start, _)| start),
            Err(error) => {
                link_format::daemon::debug!("couldn't read process {pid}'s start: {error:#}");
                None
            }
        }
    }
}

/// Whether the process whose start stamp was captured as `start` can
/// still run. An exited process, including a zombie, or another process
/// given its number is false. Observation failures remain errors.
pub fn live(pid: u32, start: u64) -> anyhow::Result<bool> {
    #[cfg(target_os = "linux")]
    {
        guest::Identity {
            pid,
            ticks: start,
            boot: std::fs::read_to_string("/proc/sys/kernel/random/boot_id")?,
        }
        .live()
    }
    #[cfg(target_os = "macos")]
    {
        Ok(mac_process(pid)?.is_some_and(|(stamp, state)| stamp == start && state != libc::SZOMB))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let (_pid, _start) = (pid, start);
        anyhow::bail!("process identity observation requires Linux or macOS")
    }
}

/// Whether every process in `group` has ended, reaped or not. A Mac
/// refuses to signal a group of only such with `EPERM`, where Linux
/// succeeds, so this tells that from a refusal to stop one still running.
#[cfg(target_os = "macos")]
pub fn group_ended(group: libc::pid_t) -> anyhow::Result<bool> {
    use anyhow::Context;

    let width = std::mem::size_of::<libc::pid_t>();
    let mut pids: Vec<libc::pid_t> = vec![0; 64];
    let found = loop {
        let size = libc::c_int::try_from(pids.len() * width).context("a list of processes")?;
        // It answers 0 for a failure too, which only errno tells apart.
        // SAFETY: this thread's own errno.
        unsafe { *libc::__error() = 0 };
        // SAFETY: proc_listpgrppids writes at most the supplied buffer's size.
        let found = unsafe { libc::proc_listpgrppids(group, pids.as_mut_ptr().cast(), size) };
        let error = std::io::Error::last_os_error();
        if found <= 0 && error.raw_os_error() != Some(0) {
            return Err(error).with_context(|| format!("listing process group {group}"));
        }
        let found = usize::try_from(found).context("a count of processes")?;
        // A full list may have left some out.
        if found < pids.len() {
            break found;
        }
        pids.resize(pids.len() * 2, 0);
    };
    for pid in &pids[..found] {
        let process = mac_process(u32::try_from(*pid).context("a process number")?)?;
        if process.is_some_and(|(_, state)| state != libc::SZOMB) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// macOS's start stamp and process state, with absence distinguished
/// from a failed observation, as the Linux identity reader does.
#[cfg(target_os = "macos")]
fn mac_process(pid: u32) -> anyhow::Result<Option<(u64, u32)>> {
    use anyhow::Context;

    let pid = libc::pid_t::try_from(pid).context("a process number")?;
    // SAFETY: proc_bsdinfo is a C record initialized for its full size.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of_val(&info) as libc::c_int;
    // SAFETY: proc_pidinfo writes at most the supplied buffer's size.
    let got =
        unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    if got != size {
        let error = std::io::Error::last_os_error();
        if got <= 0 && error.raw_os_error() == Some(libc::ESRCH) {
            return Ok(None);
        }
        anyhow::ensure!(got <= 0, "incomplete process identity");
        return Err(error).context("reading process identity");
    }
    let start = info
        .pbi_start_tvsec
        .checked_mul(1_000_000)
        .and_then(|sec| sec.checked_add(info.pbi_start_tvusec))
        .context("process start identity overflow")?;
    Ok(Some((start, info.pbi_status)))
}

#[cfg(test)]
link_test_kit::program!(system);

#[cfg(all(test, target_os = "macos"))]
mod group_tests {
    /// A program still running is never taken for one that has ended.
    #[test]
    fn a_group_has_ended_only_once_nothing_in_it_runs() {
        let home = link_test_kit::TempDir::new("group-ended");
        let running = link_test_kit::ChildGroup::spawn(
            link_test_kit::env::command("sleep", &home).arg("300"),
        )
        .unwrap();
        let group = running.id() as libc::pid_t;
        assert!(!super::group_ended(group).unwrap());
        drop(running);
        assert!(super::group_ended(group).unwrap());
    }
}
