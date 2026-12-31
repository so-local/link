//! The program a proxy runs: its sandbox, with the limits it had.

use anyhow::Context;
#[cfg(target_os = "linux")]
use anyhow::ensure;
use link_sandbox_contract::constants::RUN_ENDS;
use link_sandbox_contract::owner_network::OwnerNetwork;
#[cfg(target_os = "linux")]
use tokio::net::TcpListener;

#[cfg(target_os = "linux")]
use crate::filter::Filter;

/// What starts the name of a variable a run gives its program and not the
/// programs of Link's in front of it, which read a variable of that name
/// themselves: this proxy gives it to the program as its own.
pub const GIVEN: &str = "LNK_SANDBOX_GIVEN_";

/// Raises this process's limit of open files as far as it goes, since each
/// proxied connection holds two or three: a Mac's default of 256 is a few
/// dozen downloads at once. The program it runs gets back what it had.
pub fn raise_open_files() {
    link_format::Reported::reported(
        link_secretive::process::raise_open_files(libc::RLIM_INFINITY),
        "raise the proxy's limit of open files",
    );
}

/// Runs `argv`, the program this proxy is in front of, and returns its
/// exit code. A stop sent here (SIGTERM, SIGHUP) is passed on to it, the
/// terminal's own reach it directly, and it's killed once
/// [`RUN_ENDS`] has passed since a
/// SIGTERM. It's killed with its group should this process end first:
/// with no sandbox around it, nothing else would stop it with its proxy.
pub async fn run(argv: &[String]) -> anyhow::Result<i32> {
    run_at(argv, &Default::default()).await
}

/// A loopback proxy's program, with its bound port filled in the
/// environment its caller supplied for it and its generated variables.
pub async fn run_at(
    argv: &[String],
    env: &std::collections::BTreeMap<String, String>,
) -> anyhow::Result<i32> {
    run_within(argv, env, RUN_ENDS).await
}

/// [`run_at`], its program given `ends` to end once this is asked to stop.
async fn run_within(
    argv: &[String],
    env: &std::collections::BTreeMap<String, String>,
    ends: std::time::Duration,
) -> anyhow::Result<i32> {
    let mut command = command(argv)?;
    command.envs(env);
    link_secretive::process::watched_by_parent(command.as_std_mut(), libc::SIGKILL)
        .context("watching for this proxy's own end")?;
    let mut child = command
        .spawn()
        .with_context(|| format!("running {}", argv[0]))?;
    let mut group = Group::of(child.id().context("the program has no process ID")?, ends);
    let status = child
        .wait()
        .await
        .with_context(|| format!("running {}", argv[0]))?;
    group.finish()?;
    Ok(status.code().unwrap_or(1))
}

/// Every run has a group of its own. Its remaining children are killed
/// before the proxy releases its port, even on an error or cancellation.
/// While it runs, what its program's descendants leave to this process,
/// their subreaper, is reaped as it ends, never left a zombie.
/// A terminal run is put in the foreground and the terminal restored
/// afterwards; a child that reached the terminal first is continued.
struct Group {
    id: libc::pid_t,
    terminal: Option<libc::pid_t>,
    reaper: Option<link_secretive::process::Reaper>,
}

impl Group {
    fn of(id: u32, ends: std::time::Duration) -> Self {
        link_secretive::process::kill_once_asked(ends);
        link_secretive::process::stand_in_front_group(
            id,
            link_secretive::process::Terminal::Passed,
        );
        let id = id as libc::pid_t;
        // SAFETY: these calls only inspect process/terminal identity.
        let ours = unsafe { libc::getpgrp() };
        let foreground = unsafe { libc::tcgetpgrp(libc::STDIN_FILENO) };
        let terminal = (foreground == ours && foreground > 1).then_some(ours);
        if terminal.is_some() {
            foreground_group(id);
            // SAFETY: id is a group created for this child, never 0 or 1.
            unsafe { libc::kill(-id, libc::SIGCONT) };
        }
        let reaper = match link_secretive::process::reap_adopted(
            id as u32,
            link_sandbox_contract::constants::REAP_INTERVAL,
            |error| link_format::aside_failed("reap abandoned child processes", &error),
        ) {
            Ok(reaper) => Some(reaper),
            Err(why) => {
                link_format::aside_failed("start reaping abandoned child processes", &why);
                None
            }
        };
        Self {
            id,
            terminal,
            reaper,
        }
    }
}

impl Group {
    /// Complete cleanup once. Ordinary exits return errors; Drop invokes
    /// the same path and logs errors during cancellation or unwinding.
    fn finish(&mut self) -> anyhow::Result<()> {
        if self.id == 0 {
            return Ok(());
        }
        let mut errors = Vec::new();
        if let Some(reaper) = self.reaper.take()
            && let Err(error) = reaper.finish()
        {
            errors.push(anyhow::Error::new(error).context("reaping abandoned child processes"));
        }
        let id = std::mem::replace(&mut self.id, 0);
        if id > 1 {
            let can_wait = match stop_group(id) {
                Ok(()) => true,
                Err(error) => {
                    errors.push(error.context(format!("stopping the run's process group {id}")));
                    false
                }
            };
            if can_wait {
                loop {
                    // SAFETY: this run's own child; one already reaped
                    // answers ECHILD, as on an ordinary exit.
                    if unsafe { libc::waitpid(id, std::ptr::null_mut(), 0) } >= 0 {
                        break;
                    }
                    let error = std::io::Error::last_os_error();
                    match error.raw_os_error() {
                        Some(libc::EINTR) => continue,
                        Some(libc::ECHILD) => break,
                        _ => {
                            errors.push(
                                anyhow::Error::new(error)
                                    .context(format!("reaping the run's process {id}")),
                            );
                            break;
                        }
                    }
                }
            }
        }
        // The group's number is free from here, and may name another's.
        link_secretive::process::stand_aside();
        // Its program may have left a sandbox outside the run's group, and,
        // where this run was asked to stop or is a service's own, nothing
        // of it goes on: once a service's run has ended, no stop finds what
        // it left.
        let whole = link_secretive::process::asked_to_stop()
            || link_service::apart::Apart::here()
                .map(|apart| apart.is_this())
                .unwrap_or_else(|error| {
                    errors.push(error.context("telling whether this run is a service's"));
                    false
                });
        let left = match whole {
            // But for what Link started to outlive it, another agent's.
            true => link_service::apart::end_all_left(|_| Ok(false)),
            false => {
                link_secretive::process::end_left(link_sandbox_contract::constants::BUBBLEWRAP)
                    .map_err(anyhow::Error::from)
            }
        };
        if let Err(error) = left {
            errors.push(error.context("ending what the run left running"));
        }
        if let Some(ours) = self.terminal.take() {
            foreground_group(ours);
        }
        let mut errors = errors.into_iter();
        let Some(mut error) = errors.next() else {
            return Ok(());
        };
        for more in errors {
            error = error.context(format!("another cleanup step failed: {more:#}"));
        }
        Err(error)
    }
}

/// Kills what's left of the run's group `id`. One with nothing left isn't
/// an error.
fn stop_group(id: libc::pid_t) -> anyhow::Result<()> {
    // SAFETY: only this run's group, never group -1.
    if unsafe { libc::kill(-id, libc::SIGKILL) } == 0 {
        return Ok(());
    }
    let error = std::io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::ESRCH) {
        return Ok(());
    }
    // A Mac refuses to signal a group whose programs have all ended and
    // aren't reaped yet.
    #[cfg(target_os = "macos")]
    if error.raw_os_error() == Some(libc::EPERM) && link_service::group_ended(id)? {
        return Ok(());
    }
    Err(error.into())
}

impl Drop for Group {
    fn drop(&mut self) {
        if let Err(error) = self.finish() {
            // An error or cancellation already has its caller's result;
            // report cleanup separately without replacing that failure.
            link_format::aside_failed(
                "finish the sandbox's process cleanup",
                &format!("{error:#}"),
            );
        }
    }
}

fn foreground_group(group: libc::pid_t) {
    // Block SIGTTOU on this thread while changing the terminal's owner:
    // restoring it is otherwise a background terminal operation.
    // SAFETY: every signal set is initialized before use and restored.
    unsafe {
        let mut blocked: libc::sigset_t = std::mem::zeroed();
        let mut before: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut blocked);
        libc::sigaddset(&mut blocked, libc::SIGTTOU);
        if libc::pthread_sigmask(libc::SIG_BLOCK, &blocked, &mut before) == 0 {
            libc::tcsetpgrp(libc::STDIN_FILENO, group);
            libc::pthread_sigmask(libc::SIG_SETMASK, &before, std::ptr::null_mut());
        }
    }
}

/// `argv`, bubblewrap's command at `bwrap`, run with a resolver in the sandbox's
/// network: bubblewrap waits (`--block-fd`) until this proxy listens on
/// its `127.0.0.1:53` ([`crate::dns`]), answering by `filter`. Without it
/// (a kernel or a machine that won't), the sandbox runs with no DNS, as
/// it would without `tcp`, and this says why.
#[cfg(target_os = "linux")]
pub async fn run_with_dns(argv: &[String], bwrap: usize, filter: Filter) -> anyhow::Result<i32> {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    let pipe = || -> anyhow::Result<(OwnedFd, OwnedFd)> {
        let mut fds = [0; 2];
        // SAFETY: pipe2 fills two descriptors, which we own from here.
        ensure!(
            unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } == 0,
            "a pipe"
        );
        Ok(unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) })
    };
    let (info_read, info_write) = pipe()?;
    let (block_read, block_write) = pipe()?;
    let (info_fd, block_fd) = (info_write.as_raw_fd(), block_read.as_raw_fd());
    let mut argv = argv.to_vec();
    argv.splice(
        bwrap + 1..bwrap + 1,
        [
            "--info-fd".to_string(),
            info_fd.to_string(),
            "--block-fd".to_string(),
            block_fd.to_string(),
        ],
    );
    let mut command = command(&argv)?;
    // SAFETY: fcntl is async-signal-safe: bubblewrap's ends, open across
    // its exec.
    unsafe {
        command.pre_exec(move || {
            libc::fcntl(info_fd, libc::F_SETFD, 0);
            libc::fcntl(block_fd, libc::F_SETFD, 0);
            Ok(())
        });
    }
    let mut child = command
        .spawn()
        .with_context(|| format!("running {}", argv[0]))?;
    let mut group = Group::of(
        child.id().context("the program has no process ID")?,
        RUN_ENDS,
    );
    drop((info_write, block_read));
    let sockets = tokio::task::spawn_blocking(move || {
        let sockets = crate::dns::sockets(std::fs::File::from(info_read));
        // Whatever came of it, the sandbox goes on.
        link_format::Reported::reported(
            std::io::Write::write_all(&mut std::fs::File::from(block_write), b"x"),
            "tell the parent the proxy is ready",
        );
        sockets
    })
    .await?;
    let sockets = sockets.and_then(|(udp, tcp)| {
        Ok((
            tokio::net::UdpSocket::from_std(udp)?,
            TcpListener::from_std(tcp)?,
        ))
    });
    match sockets {
        Ok((udp, tcp)) => {
            let servers = crate::dns::nameservers();
            tokio::spawn(crate::dns::serve_udp(udp, filter, servers.clone()));
            tokio::spawn(crate::dns::serve_tcp(tcp, filter, servers));
        }
        Err(err) => link_format::aside(
            link_format::Report::warning(link_format::sentence!("There is no DNS in the sandbox."))
                .why(link_format::Prose::from(link_format::Sentence::adopt(
                    &format!("{err:#}"),
                ))),
        ),
    }
    let status = child
        .wait()
        .await
        .with_context(|| format!("running {}", argv[0]))?;
    group.finish()?;
    Ok(status.code().unwrap_or(1))
}

/// Whether a program started now would own this process's terminal: its
/// input is one, and this process's group is the terminal's foreground,
/// as an interactive run is.
pub fn owns_terminal() -> bool {
    // SAFETY: these calls only inspect process and terminal identity.
    unsafe {
        libc::isatty(libc::STDIN_FILENO) == 1
            && libc::tcgetpgrp(libc::STDIN_FILENO) == libc::getpgrp()
    }
}

/// On macOS, starts `command` in a session of its own (`setsid`), with
/// no controlling terminal, where it doesn't own this process's terminal
/// ([`owns_terminal`]): it then can't type into the caller's shell
/// (`TIOCSTI` on `/dev/tty`), which Seatbelt doesn't stop. Linux's
/// bubblewrap does the same (`--new-session`); an interactive run, in
/// the terminal's foreground, keeps it. Whether it does: a session of
/// its own is a group of its own too.
pub fn own_session(command: &mut std::process::Command) -> bool {
    if !cfg!(target_os = "macos") || owns_terminal() {
        return false;
    }
    new_session(command);
    true
}

/// `command` started as the leader of a session of its own.
fn new_session(command: &mut std::process::Command) {
    use std::os::unix::process::CommandExt;
    // SAFETY: setsid is async-signal-safe; its error is the start's.
    unsafe {
        command.pre_exec(|| match libc::setsid() {
            -1 => Err(std::io::Error::last_os_error()),
            _ => Ok(()),
        });
    }
}

/// `argv` as a command, its limit of open files as this process's was.
fn command(argv: &[String]) -> anyhow::Result<tokio::process::Command> {
    let (program, args) = argv.split_first().context("nothing to run")?;
    link_secretive::process::adopt_children()
        .context("preparing to adopt the program's descendants")?;
    let mut command = tokio::process::Command::from(link_secretive::process::carried(program));
    // The owner's network is this proxy's way out and its tools', never
    // the program's: it leaves only through this proxy.
    command.env_remove(OwnerNetwork::carried_name());
    // What the run gave the program alone, under its own name from here:
    // one named as a secret is, this process took out of its own.
    let set = command.as_std().get_envs();
    let set = set.filter_map(|(name, value)| Some((name.to_owned(), value?.to_owned())));
    let mine = std::env::vars_os()
        .filter_map(|(name, _)| name.to_str()?.starts_with(GIVEN).then_some(name))
        .filter_map(|name| std::env::var_os(&name).map(|value| (name, value)));
    let given: Vec<_> = mine.chain(set).collect();
    for (carried, value) in given {
        if let Some(name) = carried.to_str().and_then(|name| name.strip_prefix(GIVEN)) {
            command.env_remove(&carried);
            command.env(name, value);
        }
    }
    // Where a part of this program leaves why it failed is told to such a
    // part alone, never to what it stands in front of.
    let own = link_secretive::process::program().and_then(|exe| exe.canonicalize());
    if !own.is_ok_and(|own| own == std::path::Path::new(program)) {
        command.env_remove(link_format::INNER);
    }
    // The program's limit is its own, as it was: some still use
    // `select`, which takes no descriptor past 1023.
    if let Some(limit) = link_secretive::process::open_files_before() {
        // SAFETY: setrlimit is async-signal-safe, and `limit` is a copy.
        unsafe {
            command.pre_exec(move || {
                libc::setrlimit(libc::RLIMIT_NOFILE, &limit);
                Ok(())
            });
        }
    }
    // The listener its proxy was handed is the proxy's alone: its
    // program never learns of it ([`crate::listen::handed`]).
    command.env_remove(link_sandbox_client::HELD_LISTENER_ENV);
    command.args(args).kill_on_drop(true);
    // A group of its own, in a session of its own where it doesn't own
    // the terminal (macOS: [`own_session`]).
    if !own_session(command.as_std_mut()) {
        command.process_group(0);
    }
    Ok(command)
}

#[cfg(test)]
mod tests {
    /// As a run's program ends, what it started may have ended too and not
    /// be reaped yet. A Mac refuses to signal such a group, and nothing in
    /// it is left to stop.
    #[test]
    fn a_group_of_finished_programs_is_stopped_already() {
        use std::os::unix::process::CommandExt;
        let home = link_test_kit::TempDir::new("finished-group");
        let leader = link_test_kit::ChildGroup::spawn(
            link_test_kit::env::command("sleep", &home).arg("300"),
        )
        .unwrap();
        let group = leader.id() as libc::pid_t;
        let mut other = link_test_kit::env::command("sh", &home)
            .args(["-c", "exit 0"])
            .process_group(group)
            .spawn()
            .unwrap();
        drop(leader);
        link_test_kit::eventually(
            "the group's other program finished",
            std::time::Duration::from_secs(10),
            || {
                // SAFETY: a zeroed record the call fills; WNOWAIT leaves the
                // child for `wait` below.
                let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
                let options = libc::WEXITED | libc::WNOHANG | libc::WNOWAIT;
                // SAFETY: this test's own child, and a record of its size.
                let seen = unsafe { libc::waitid(libc::P_PID, other.id(), &mut info, options) };
                assert_eq!(seen, 0, "{}", std::io::Error::last_os_error());
                // SAFETY: the record waitid filled.
                unsafe { info.si_pid() != 0 }
            },
        );
        let stopped = super::stop_group(group);
        other.wait().unwrap();
        stopped.unwrap();
    }

    /// A program can fork and orphan a child before spawn returns. The
    /// proxy must already adopt when its command is ready to start.
    /// Read the kernel flag before launching anything, so a regression
    /// neither races with a child nor leaves orphans for the machine's init.
    #[test]
    #[cfg(target_os = "linux")]
    fn the_proxy_adopts_before_its_program_can_start() {
        let adopting = || {
            let mut yes: libc::c_int = 0;
            // SAFETY: GET only writes this process's setting to yes.
            assert_eq!(
                unsafe {
                    libc::prctl(
                        libc::PR_GET_CHILD_SUBREAPER,
                        &mut yes as *mut libc::c_int,
                        0,
                        0,
                        0,
                    )
                },
                0,
                "reading the proxy's adoption setting: {}",
                std::io::Error::last_os_error()
            );
            yes != 0
        };
        assert!(!adopting(), "the isolated test already adopts children");
        let _command = super::command(&["/bin/true".into()]).unwrap();
        assert!(
            adopting(),
            "the program can start before the proxy adopts its orphans"
        );
    }

    /// What a run's program leaves running as it ends is handed to its
    /// proxy, the subreaper: each that ends is reaped while the run goes
    /// on, never left a zombie of a proxy that runs for days.
    #[test]
    #[cfg(target_os = "linux")]
    fn a_runs_orphans_are_reaped_while_it_runs() {
        let dir = link_test_kit::TempDir::new("orphans");
        let at = dir.path().display();
        // Three processes whose parent ends first, so they're handed to
        // this process; then the run waits (a while at most) to be told.
        let script = format!(
            "cd '{at}' && for i in 1 2 3; do (true & echo $! >> pids.part); done; \
             mv pids.part pids; i=0; \
             while [ ! -e done ] && [ $i -lt 600 ]; do sleep 0.05; i=$((i+1)); done"
        );
        let argv: Vec<String> = ["/bin/sh", "-c", &script].map(String::from).into();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut run = runtime.spawn(async move { super::run(&argv).await });
        let mut ended = None;
        let pids = dir.path().join("pids");
        let reaped = |pid: &str| !std::path::Path::new(&format!("/proc/{pid}")).exists();
        link_test_kit::wait::eventually(
            "the run's orphans reaped",
            std::time::Duration::from_secs(10),
            || {
                let pids = std::fs::read_to_string(&pids).map_err(|err| err.to_string())?;
                let left: Vec<&str> = pids.split_whitespace().filter(|pid| !reaped(pid)).collect();
                match left.is_empty() {
                    true => Ok(()),
                    false => {
                        if ended.is_none() && run.is_finished() {
                            ended = Some(match runtime.block_on(&mut run) {
                                Ok(Ok(code)) => format!("exit {code}"),
                                Ok(Err(error)) => format!("run failed: {error:#}"),
                                Err(error) => format!("joining the run failed: {error:#}"),
                            });
                        }
                        let status: Vec<String> = left
                            .iter()
                            .map(
                                |pid| match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
                                    Ok(stat) => match stat.rsplit_once(')') {
                                        Some((_, fields)) => format!(
                                            "{pid} state/parent {:?}",
                                            fields.split_whitespace().take(2).collect::<Vec<_>>()
                                        ),
                                        None => format!("{pid}: malformed process record"),
                                    },
                                    Err(error) => format!("{pid}: reading process state: {error}"),
                                },
                            )
                            .collect();
                        Err(format!(
                            "still there: {left:?}; observer {}; {status:?}; run outcome {ended:?}",
                            std::process::id(),
                        ))
                    }
                }
            },
        );
        assert!(
            ended.is_none(),
            "the run ended before its release: {ended:?}"
        );
        std::fs::write(dir.path().join("done"), "").unwrap();
        let code = runtime.block_on(run).unwrap().unwrap();
        assert_eq!(code, 0);
    }

    /// A stop ends a run whose program ignores it, and what that started
    /// in a session of its own, once the program's time to end is up: the
    /// proxy does it, whose own stop would reach neither.
    #[test]
    #[cfg(target_os = "linux")]
    fn a_program_that_ignores_a_stop_ends_with_its_time() {
        if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", ""]) {
            return;
        }
        let dir = link_test_kit::TempDir::new("ignores-stop");
        let script = r#"
import os, signal, sys, time
signal.signal(signal.SIGTERM, signal.SIG_IGN)
ready, told = os.pipe()
if os.fork() == 0:
    os.setsid()
    os.write(told, b"y")
else:
    os.read(ready, 1)
    with open(sys.argv[1] + ".part", "w") as said:
        said.write(str(os.getpid()))
    os.rename(sys.argv[1] + ".part", sys.argv[1])
time.sleep(120)
"#;
        let ready = dir.path().join("ready");
        let argv: Vec<String> = ["/usr/bin/python3", "-Ic", script]
            .map(String::from)
            .into_iter()
            .chain([ready.display().to_string()])
            .collect();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let run = runtime.spawn(async move {
            super::run_within(
                &argv,
                &Default::default(),
                std::time::Duration::from_secs(1),
            )
            .await
        });
        let ten = std::time::Duration::from_secs(10);
        link_test_kit::wait::appears("the program to run", &ready, ten);
        // SAFETY: a stop to this test's own process, whose handler passes
        // it on.
        unsafe { libc::kill(std::process::id() as libc::pid_t, libc::SIGTERM) };
        link_test_kit::wait::eventually("the run to end", ten, || run.is_finished().then_some(()));
        runtime.block_on(run).unwrap().unwrap();
        // Every process it left would be this one's child, its subreaper.
        // SAFETY: only asks whether this process has a child.
        let left = unsafe { libc::waitpid(-1, std::ptr::null_mut(), libc::WNOHANG) };
        assert_eq!(left, -1, "a process of the run's is left");
    }

    /// A run started in a session of its own leads it, with no
    /// controlling terminal to type into: its session's ID is its own.
    #[test]
    #[cfg(target_os = "linux")]
    fn a_run_in_a_session_of_its_own_never_types_into_its_terminal() {
        let home = link_test_kit::TempDir::new("session");
        let mut command = link_test_kit::env::command("/bin/sh", &home);
        command.args(["-c", "exec cat /proc/self/stat"]);
        super::new_session(&mut command);
        let output = command.output().unwrap();
        assert!(output.status.success());
        let stat = String::from_utf8(output.stdout).unwrap();
        // `pid (name) state ppid pgrp session ...`, after the name.
        let pid = stat.split_whitespace().next().unwrap();
        let fields: Vec<&str> = stat[stat.rfind(')').unwrap() + 2..]
            .split_whitespace()
            .collect();
        assert_eq!(fields[3], pid, "a session of its own: {stat}");
        assert_eq!(fields[2], pid, "a group of its own: {stat}");
    }
}
