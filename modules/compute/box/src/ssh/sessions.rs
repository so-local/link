//! A box's SSH sessions: the connection, shared while it is used and
//! closed with the box, scripts and commands run, ports forwarded.

use super::*;
use link_format::Address;

/// `ssh` to `ip` as [`USER`], with Link's key and known hosts, and
/// `options` (ssh's own, before the host: after it, they'd be the remote
/// command). A new box's host key is accepted the first time and pinned
/// after, unless `lnk box create` pinned it first from the box's console
/// ([`pin`]); a known box's are kept under its [`alias`], wherever it is.
/// The remote command, if any, goes after this.
///
/// Nothing of this machine reaches the box through it, whatever the
/// user's `~/.ssh/config` says: no forwarded keys, no X11, no port, no
/// command run here, and no key or certificate but Link's: it reads no
/// SSH settings (`-F none`) but for their `ProxyJump`, kept as a
/// ProxyCommand that reaches the jump host as your settings say.
pub fn command(ip: &str, options: &[&str]) -> anyhow::Result<Command> {
    connection(ip, options, false)
}

/// [`command`], but with `forwards`, ports forwarded: `options`', and
/// the user's config's, which ssh can't clear without clearing both.
fn connection(ip: &str, options: &[&str], forwards: bool) -> anyhow::Result<Command> {
    if let Some(name) = ip.strip_prefix(crate::machine::PREFIX) {
        ensure!(
            !forwards,
            "VM guest forwarding requires an authorized VM service grant"
        );
        return crate::machine::ssh(name, options);
    }
    ensure!(
        ip.parse::<std::net::IpAddr>().is_ok(),
        "{ip:?} isn't an address"
    );
    let machine = at(ip);
    let alias = machine.as_ref().and_then(alias);
    let proxy = match Reach::here()? {
        Reach::Direct => None,
        Reach::Tunnel => {
            let machine = machine.as_ref().within(format!(
                "no box of yours is at {ip}, so there's no tunnel to it (LNK_BOX_SSH=tunnel)"
            ))?;
            // A tunnel goes to a box by its id, not its address: two boxes
            // last seen there (one stopped, its address since given to
            // the other) would make it the wrong one.
            let seen = crate::state::Boxes::load()?
                .boxes
                .iter()
                .filter(|m| m.ip.as_deref() == Some(ip))
                .count();
            if seen != 1 {
                return Err(link_format::refused(anyhow::anyhow!(
                    "{seen} of your boxes were last seen at {ip}, so which one a tunnel goes to \
                     isn't known: lnk box list --refresh learns their addresses again"
                )));
            }
            let adapter = link_cloud_contract::adapter(&machine.kind)?;
            Some(proxy_command(&adapter, machine)?)
        }
    };
    // Your settings' jump host, the one thing of them a box connection
    // keeps: reached as they say, by its own ssh.
    let proxy = match proxy {
        Some(proxy) => Some(proxy),
        None => user_jump(ip)?
            .map(|jump| jump_proxy(&ssh()?, &jump))
            .transpose()?,
    };
    if let Some(alias) = &alias {
        adopt(ip, alias)?;
    }
    let (known, checks) = super::hosts::checking(alias.as_deref().unwrap_or(ip))?;
    let mut command = link_secretive::process::command(ssh()?);
    command
        .args(["-F", "none"])
        .arg("-i")
        .arg(key()?)
        .args(["-o", "IdentitiesOnly=yes"])
        .args(["-o", "IdentityAgent=none"])
        .arg("-o")
        .arg(format!("UserKnownHostsFile={}", option_path(&known)?));
    // The box's certificate, signed here when it's due: a box made with
    // certificates takes nothing else.
    if let Some(cert) = machine
        .as_ref()
        .map(certs::certificate)
        .transpose()?
        .flatten()
    {
        command
            .arg("-o")
            .arg(format!("CertificateFile={}", option_path(&cert)?));
    }
    if let Some(alias) = &alias {
        command.arg("-o").arg(format!("HostKeyAlias={alias}"));
    }
    if let Some(proxy) = &proxy {
        command.arg("-o").arg(format!("ProxyCommand={proxy}"));
    }
    // On the command line, these come before the config file's.
    command
        .args(["-o", "ForwardAgent=no"])
        .args(["-o", "ForwardX11=no"])
        .args(["-o", "PermitLocalCommand=no"]);
    if !forwards {
        // Clears the command line's too.
        command.args(["-o", "ClearAllForwardings=yes"]);
    }
    command
        .arg("-o")
        .arg(format!("StrictHostKeyChecking={checks}"))
        .args(["-o", "ConnectTimeout=10"])
        .args(["-o", "ServerAliveInterval=30"])
        .args(options)
        // Never read as an option, whatever it holds.
        .arg("--")
        .arg(format!("{USER}@{ip}"));
    Ok(command)
}

/// The jump host your SSH settings give the box at `ip` (`ProxyJump`),
/// as `ssh -G` resolves them; None when they give none.
fn user_jump(ip: &str) -> anyhow::Result<Option<String>> {
    let output = link_secretive::process::command(ssh()?)
        .arg("-G")
        .arg("--")
        .arg(format!("{USER}@{ip}"))
        .stdin(Stdio::null())
        .output()
        .within("running ssh -G")?;
    if !output.status.success() {
        anyhow::bail!(
            "ssh -G failed ({}): {}",
            output.status,
            stderr_tail(&output.stderr)
        );
    }
    Ok(jump_of(&String::from_utf8_lossy(&output.stdout)))
}

/// The `proxyjump` in `ssh -G`'s `resolved` settings, unless it's none.
fn jump_of(resolved: &str) -> Option<String> {
    resolved
        .lines()
        .filter_map(|line| line.trim().split_once(' '))
        .find(|(name, _)| name.eq_ignore_ascii_case("proxyjump"))
        .map(|(_, value)| value.trim().to_string())
        .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("none"))
}

/// ssh's ProxyCommand for `jump` (`[user@]host[:port]`, comma-separated
/// hops): `ssh -W` through its last hop, the hops before it its `-J`,
/// each run with your SSH settings, as a jump host needs. Every word in
/// single quotes for the shell ssh runs it with, and `%` doubled but in
/// ssh's own `%h` and `%p`.
fn jump_proxy(ssh: &std::path::Path, jump: &str) -> anyhow::Result<String> {
    let program = ssh.display().to_string();
    ensure!(
        !program.contains(['\'', '\\']) && !jump.contains(['\'', '\\']),
        "a jump host or ssh's path has a quote or a backslash, which ssh's ProxyCommand can't take"
    );
    let quoted = |word: &str| format!("'{}'", word.replace('%', "%%"));
    let (before, last) = match jump.rsplit_once(',') {
        Some((before, last)) => (Some(before), last),
        None => (None, jump),
    };
    ensure!(
        !last.is_empty() && !last.starts_with('-'),
        "{jump:?} isn't a jump host"
    );
    let mut words = vec![quoted(&program)];
    if let Some(before) = before {
        words.extend(["-J".to_string(), quoted(before)]);
    }
    words.extend([
        "-W".to_string(),
        "'[%h]:%p'".to_string(),
        "--".to_string(),
        quoted(last),
    ]);
    Ok(words.join(" "))
}

/// The last few KB of what ssh said on stderr.
fn stderr_tail(stderr: &[u8]) -> String {
    link_format::said_as_written(stderr)
}

/// Waits (up to `timeout`) until the box at `ip` takes SSH.
#[expect(clippy::disallowed_methods, reason = "polls a box until it answers")]
pub fn wait(ip: &str, timeout: Duration) -> anyhow::Result<()> {
    let start = Instant::now();
    let mut last = String::new();
    while start.elapsed() < timeout {
        match command(ip, &["-o", "BatchMode=yes"])?
            .arg("true")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .output()
        {
            Ok(output) if output.status.success() => return Ok(()),
            Ok(output) => last = stderr_tail(&output.stderr),
            Err(err) => last = err.to_string(),
        }
        std::thread::sleep(Duration::from_secs(5));
    }
    if !last.is_empty() {
        link_format::aside_failed("reach the box over ssh", &last);
    }
    Err(said(
        Report::error(sentence!(
            "Couldn't reach the box at {}, which didn't take SSH.",
            Address::new(ip)
        ))
        .why(prose!("It was tried for {} seconds.", timeout.as_secs()))
        .next(
            cmd!("lnk box list --refresh"),
            "ask its cloud for its state",
        ),
    ))
}

/// How long a box's shared connection stays open after its last use, in
/// seconds.
const PERSIST: u32 = 60;

/// Whether one connection to a box is shared by the commands run there.
pub(super) enum Shared {
    /// It's open: these options use it.
    Open(Vec<String>),
    /// Opening it failed: SSH doesn't get in.
    Failed,
    /// It can't be shared here: each command connects on its own.
    Off,
}

/// One SSH connection to the box at `ip`, shared by the several `lnk box
/// run` a command makes (a move makes four or more, an agent list one per
/// box): the first opens it in the background, and it closes [`PERSIST`]
/// seconds after the last. Its socket is in `~/.lnk/safe/boxes/mux`, 700.
pub(super) fn shared(ip: &str) -> Shared {
    if ip.starts_with(crate::machine::PREFIX) {
        return Shared::Off;
    }
    let Ok(dir) = dir().map(|dir| dir.join("mux")) else {
        return Shared::Off;
    };
    // ssh's socket name (`%C`) is 40 characters, plus 17 while it's made,
    // and a socket's path is at most 103 bytes on a Mac: longer, and ssh
    // fails rather than connecting on its own.
    if dir.as_os_str().len() + 1 + 40 + 17 > 100 || link_files::create_private_dir(&dir).is_err() {
        return Shared::Off;
    }
    let Ok(path) = control_path(&dir) else {
        return Shared::Off;
    };
    // One opens it; any other waits for it and uses it.
    let Ok(_lock) = crate::state::lock(&dir.join(format!("{ip}.lock"))) else {
        return Shared::Off;
    };
    let Ok(mut check) = command(ip, &["-o", &path, "-O", "check"]) else {
        return Shared::Off;
    };
    if !check
        .stdin(Stdio::null())
        .output()
        .is_ok_and(|said| said.status.success())
    {
        // `-f`: back once it's in, with nothing of this one's open, so
        // whoever reads this command's output isn't kept waiting.
        let persist = format!("ControlPersist={PERSIST}");
        let Ok(open) = command(
            ip,
            &[
                "-o",
                "BatchMode=yes",
                "-o",
                "ControlMaster=yes",
                "-o",
                &path,
                "-o",
                &persist,
                "-N",
                "-f",
            ],
        ) else {
            return Shared::Off;
        };
        match opened(ip, &path, open) {
            Ok(true) => {}
            Ok(false) => return Shared::Failed,
            Err(why) => {
                link_format::aside_failed(
                    "share one SSH connection to the box",
                    &format!("{why:#}"),
                );
                return Shared::Off;
            }
        }
    }
    Shared::Open(vec![
        "-o".into(),
        "ControlMaster=no".into(),
        "-o".into(),
        path,
    ])
}

/// Runs `open`, which opens the shared connection to `ip` whose socket is
/// `path`: whether SSH got in. The connection is no command's own: an agent
/// that opened it and stops would cut off another's. So what reaches the
/// box for it is started apart, and the connection, which makes a session
/// of its own once it's in, is kept apart too.
fn opened(ip: &str, path: &str, mut open: Command) -> anyhow::Result<bool> {
    open.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if !link_service::apart::spawn(&mut open)?.wait()?.success() {
        return Ok(false);
    }
    let said = command(ip, &["-o", path, "-O", "check"])?
        .stdin(Stdio::null())
        .output()?;
    let said = String::from_utf8_lossy(&said.stderr);
    if let Some(pid) = master(&said) {
        link_service::apart::made(pid)?;
    }
    Ok(true)
}

/// The process of a shared connection, as `ssh -O check` says it: `Master
/// running (pid=123)`. None where it closed since.
fn master(said: &str) -> Option<u32> {
    let (_, pid) = said.split_once("(pid=")?;
    pid.split_once(')')?.0.parse().ok()
}

/// Closes the shared connection to `ip`, if one is open: the box is new
/// or gone, and its address may be another's.
pub fn close(ip: &str) {
    let Ok(dir) = dir().map(|dir| dir.join("mux")) else {
        return;
    };
    if !dir.is_dir() {
        return;
    }
    let Ok(path) = control_path(&dir) else {
        return;
    };
    if let Ok(mut exit) = command(ip, &["-o", &path, "-O", "exit"]) {
        match exit.stdin(Stdio::null()).stdout(Stdio::null()).output() {
            Ok(output) if output.status.success() => {}
            Ok(output) => link_format::aside_failed(
                "close the shared SSH connection",
                &stderr_tail(&output.stderr),
            ),
            Err(err) => link_format::aside_failed("close the shared SSH connection", &err),
        }
    }
}

/// Whether SSH to the box at `ip` gets in (once, without asking). It
/// opens the shared connection the commands after it use.
pub fn can_login(ip: &str) -> anyhow::Result<bool> {
    match shared(ip) {
        Shared::Open(_) => return Ok(true),
        Shared::Failed => return Ok(false),
        Shared::Off => {}
    }
    Ok(command(ip, &["-o", "BatchMode=yes"])?
        .arg("true")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success()))
}

/// Whether the box at `ip` lets this computer in with its certificate
/// alone (once, without asking, on a connection of its own): it trusts
/// this computer's authority.
pub fn certified_login(ip: &str) -> anyhow::Result<bool> {
    Ok(command(
        ip,
        &[
            "-o",
            "BatchMode=yes",
            "-o",
            "ControlPath=none",
            "-o",
            "PubkeyAcceptedAlgorithms=ssh-ed25519-cert-v01@openssh.com",
        ],
    )?
    .arg("true")
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .status()
    .is_ok_and(|s| s.success()))
}

/// Appends `public_key` to `ubuntu`'s `authorized_keys` on the box at
/// `ip`, unless it's there: for a key the cloud let in for a minute only.
pub fn append_key(ip: &str, public_key: &str) -> anyhow::Result<()> {
    let key = public_key.trim();
    ensure!(
        !key.is_empty() && !key.contains(['\n', '\r']),
        "that isn't one public key"
    );
    let key = crate::setup::quote(key);
    run_script(
        ip,
        &format!(
            "umask 077\nmkdir -p \"$HOME/.ssh\"\n\
             grep -qxF {key} \"$HOME/.ssh/authorized_keys\" 2>/dev/null || \
             echo {key} >> \"$HOME/.ssh/authorized_keys\"\n"
        ),
    )
}

/// Runs `script` on the box with `sh`, and returns what it printed. It
/// goes over the box's shared connection, so several in turn connect
/// once.
pub fn script_output(ip: &str, script: &str) -> anyhow::Result<String> {
    use std::io::Write;
    let mut options: Vec<String> = match shared(ip) {
        Shared::Open(options) => options,
        Shared::Failed | Shared::Off => Vec::new(),
    };
    options.extend(["-o".into(), "BatchMode=yes".into()]);
    let options: Vec<&str> = options.iter().map(String::as_str).collect();
    let mut child = command(ip, &options)?
        .args(["sh", "-s"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .within("running ssh")?;
    // Read as it comes, so a chatty ssh never blocks on a full pipe.
    let errors = child.stderr.take().map(|mut stderr| {
        std::thread::spawn(move || {
            use std::io::Read;
            let mut kept = Vec::new();
            let mut chunk = [0u8; 4096];
            while let Ok(read) = stderr.read(&mut chunk) {
                if read == 0 {
                    break;
                }
                link_format::keep_said(&mut kept, &chunk[..read]);
            }
            kept
        })
    });
    child
        .stdin
        .take()
        .within("no input to ssh")?
        .write_all(script.as_bytes())?;
    let read = capped(child.stdout.take().within("no output from ssh")?);
    let status = child.wait()?;
    let stdout = read.within("reading the script's output")?;
    let said_by_ssh = match errors.map(|reader| reader.join()) {
        Some(Ok(kept)) => stderr_tail(&kept),
        Some(Err(_)) => "its error reader stopped early".to_string(),
        None => String::new(),
    };

    if !status.success() {
        if !said_by_ssh.is_empty() {
            link_format::aside_failed("run the script on the box", &said_by_ssh);
        }
        return Err(said(
            Report::error(sentence!("Couldn't run the script on the box.")).next(
                cmd!("lnk box list --refresh"),
                "ask its cloud for its state",
            ),
        ));
    }
    Ok(String::from_utf8_lossy(&stdout).into_owned())
}

/// All of `from`, a box's answer, up to [`crate::constants::MOST_OUTPUT`]:
/// more is refused, never held.
fn capped(from: impl std::io::Read) -> std::io::Result<Vec<u8>> {
    capped_at(from, crate::constants::MOST_OUTPUT)
}

/// [`capped`], at `most` bytes.
fn capped_at(from: impl std::io::Read, most: u64) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut read = Vec::new();
    from.take(most + 1).read_to_end(&mut read)?;
    if read.len() as u64 > most {
        return Err(std::io::Error::other(format!(
            "the box answered more than {most} bytes"
        )));
    }
    Ok(read)
}

/// Runs `command`, a box's, its output reaching your terminal clean
/// ([`link_format::clean`]), line by line: a box's program never moves
/// your cursor, retitles your window or writes what it hides. Output to
/// anything but a terminal passes through untouched, as do the bytes of a
/// session with a terminal of its own (`-t`).
fn shown(mut command: Command, input: Option<&[u8]>) -> anyhow::Result<ExitStatus> {
    use link_format::streams::{Stream, passed};
    let out = link_format::streams::stdout_is_terminal();
    let err = link_format::streams::stderr_is_terminal();
    if out {
        command.stdout(Stdio::piped());
    }
    if err {
        command.stderr(Stdio::piped());
    }
    if input.is_some() {
        command.stdin(Stdio::piped());
    }
    let mut child = command.spawn().within("running ssh")?;
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        std::io::Write::write_all(&mut stdin, input)?;
    }
    let errors = child
        .stderr
        .take()
        .map(|from| std::thread::spawn(move || cleaned(from, passed(Stream::Err))));
    if let Some(from) = child.stdout.take() {
        cleaned(from, passed(Stream::Out))?;
    }
    if let Some(errors) = errors
        && errors.join().is_err()
    {
        link_format::aside_failed("wait for a thread in shown", &"it panicked");
    }
    child.wait().within("running ssh")
}

/// Each line of `from` written to `to` clean ([`link_format::clean`]), one
/// longer than [`crate::constants::MOST_OF_A_LINE`] in parts of that.
fn cleaned(from: impl std::io::Read, mut to: impl std::io::Write) -> std::io::Result<()> {
    use std::io::{BufRead, Read};
    let most = crate::constants::MOST_OF_A_LINE;
    let mut from = std::io::BufReader::new(from);
    let mut held = Vec::new();
    // Whether part of the line is shown already.
    let mut begun = false;
    loop {
        let room = (most - held.len()) as u64;
        let over = from.by_ref().take(room).read_until(b'\n', &mut held)? == 0;
        let ends = held.last() == Some(&b'\n');
        if over && held.is_empty() && !begun {
            return Ok(());
        }
        let whole = match (ends, over) {
            (true, _) => held.len() - 1,
            (false, true) => held.len(),
            // Its output ended: the next read says so.
            (false, false) if held.len() < most => continue,
            (false, false) => held.len() - cut_short(&held),
        };
        let part = link_format::clean(&String::from_utf8_lossy(&held[..whole]));
        begun = !ends && !over;
        match begun {
            true => write!(to, "{part}")?,
            false => writeln!(to, "{part}")?,
        }
        to.flush()?;
        if over {
            return Ok(());
        }
        held.drain(..whole + usize::from(ends));
    }
}

/// How many bytes at the end of `text` start a character the rest of
/// which hasn't come.
fn cut_short(text: &[u8]) -> usize {
    text.utf8_chunks()
        .last()
        .map(|chunk| chunk.invalid())
        .filter(|end| std::str::from_utf8(end).is_err_and(|err| err.error_len().is_none()))
        .map_or(0, <[u8]>::len)
}

/// Runs `script` on the box with `sh`, in this terminal.
pub fn run_script(ip: &str, script: &str) -> anyhow::Result<()> {
    let mut command = command(ip, &["-o", "BatchMode=yes"])?;
    command.args(["sh", "-s"]);
    let status = shown(command, Some(script.as_bytes()))?;
    if !status.success() {
        return Err(said(
            Report::error(sentence!("Couldn't finish setting up the box."))
                .why(prose!(
                    "The script on the box ended with {}.",
                    status.to_string()
                ))
                .next(
                    cmd!("lnk box list --refresh"),
                    "ask its cloud for its state",
                ),
        ));
    }
    Ok(())
}

/// Runs `remote` on the box ([`crate::setup::command_line`]), with a
/// terminal for its questions.
pub fn interactive(ip: &str, remote: &[String]) -> anyhow::Result<ExitStatus> {
    let terminal = remote.is_empty() || std::io::IsTerminal::is_terminal(&std::io::stdin());
    let mut command = command(ip, if terminal { &["-t"] } else { &[] })?;
    if !remote.is_empty() {
        command.arg(crate::setup::command_line(remote));
    }
    match terminal {
        true => command.status().within("running ssh"),
        false => shown(command, None),
    }
}

/// Runs `lnk` on the box with `args`, each quoted for its shell. A
/// terminal only when both ends here are one: otherwise bytes pass
/// through untouched.
pub fn run_lnk(ip: &str, staged: bool, args: &[String]) -> anyhow::Result<ExitStatus> {
    use std::io::IsTerminal;
    let terminal = std::io::stdin().is_terminal() && link_format::streams::stdout_is_terminal();
    let follows = if ip.starts_with(crate::machine::PREFIX) {
        String::new()
    } else {
        crate::setup::for_box(staged)?
    };
    let network = if let Some(name) = ip.strip_prefix(crate::machine::PREFIX) {
        crate::machine::inspect(name)?
            .bootstrap
            .as_ref()
            .and_then(|b| b.network.as_ref())
            .map(|_| {
                format!(
                    "HTTP_PROXY={0} HTTPS_PROXY={0} http_proxy={0} https_proxy={0} ",
                    link_box_contract::GUEST_PROXY
                )
            })
            .unwrap_or_default()
    } else {
        String::new()
    };
    // Run for another command's own: the box's run leaves what it says
    // when it fails in a folder there, which this run hands up to it.
    let inner = link_format::inner::leaves().then(inner_there);
    let handing = inner
        .as_deref()
        .map(|dir| format!("{}=\"$HOME/{dir}\" ", link_format::HAND_UP))
        .unwrap_or_default();
    // What an agent's tool runs there is still its, which only tightens.
    let by_tool = std::env::var_os(link_core::CALLER_ID)
        .map(|id| {
            format!(
                "{}={} ",
                link_core::CALLER_ID,
                crate::setup::quote(&id.to_string_lossy())
            )
        })
        .unwrap_or_default();
    let mut remote = vec![format!(
        "{network}{follows}{handing}{by_tool}\"$HOME/.lnk/exec/bin/lnk\""
    )];
    remote.extend(args.iter().map(|a| crate::setup::quote(a)));
    let mut options: Vec<String> = match shared(ip) {
        Shared::Open(options) => options,
        Shared::Failed | Shared::Off => Vec::new(),
    };
    if terminal {
        // Errors only: no "Shared connection to ... closed." after.
        options.extend(["-t".into(), "-o".into(), "LogLevel=ERROR".into()]);
    } else {
        options.extend(["-o".into(), "BatchMode=yes".into()]);
    }
    let options: Vec<&str> = options.iter().map(String::as_str).collect();
    let mut command = command(ip, &options)?;
    command.arg(remote.join(" "));
    let status = match terminal {
        true => command.status().within("running ssh"),
        false => shown(command, None),
    }?;
    // A run that ended well left nothing there: only a failure asks again.
    if let Some(dir) = inner.filter(|_| !status.success()) {
        hand_up(ip, &dir);
    }
    Ok(status)
}

/// The folder on a box, from its home, where an `lnk` run there for
/// another command's own leaves what it says when it fails: this run's
/// own, by its process and time.
fn inner_there() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let records = link_files::layout::Hidden::Logs.at_default(std::path::Path::new(".lnk"));
    format!(
        "{}/inner/box-run-{}-{nanos}",
        records.display(),
        std::process::id()
    )
}

/// What the box's run that failed left in `dir` there, the latest, handed
/// up to the command that ran this one, and `dir` removed. Never fails
/// the run: a box that doesn't answer leaves only its exit.
fn hand_up(ip: &str, dir: &str) {
    let script = format!(
        "d=\"$HOME/{dir}\"\nf=$(ls \"$d\"/*.json 2>/dev/null | tail -n 1)\n\
         [ -n \"$f\" ] && cat \"$f\"\nrm -rf \"$d\"\n"
    );
    let Ok(left) = script_output(ip, &script) else {
        return;
    };
    if let Some(inner) = link_format::inner::Inner::read(left.trim()) {
        link_format::inner::leave(&inner);
    }
}

/// `ssh -R`: the box gets a SOCKS proxy on its loopback, `port`, whose
/// connections leave from this machine: the one on this machine's
/// loopback at `to` (never ssh's own, which reaches anything here). Runs
/// until the connection drops or `until`, a script the box runs over it,
/// ends; fails at once if the port is taken there. What the script said,
/// but its empty lines.
pub fn forward(
    ip: &str,
    port: u16,
    to: u16,
    until: &str,
) -> anyhow::Result<(ExitStatus, Vec<String>)> {
    let remote = format!("127.0.0.1:{port}:127.0.0.1:{to}");
    let mut running = connection(
        ip,
        &[
            "-T",
            "-o",
            "BatchMode=yes",
            "-o",
            "ExitOnForwardFailure=yes",
            "-o",
            "ServerAliveCountMax=3",
            "-R",
            &remote,
        ],
        true,
    )?
    .arg(until)
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .spawn()
    .within("running ssh")?;
    let mut said = running.stdout.take().within("no output from ssh")?;
    // Read as it comes, for as long as it runs: only its last lines, the
    // empty ones dropped, are kept.
    let mut kept = Vec::new();
    let mut some = [0; 4096];
    let read = loop {
        match std::io::Read::read(&mut said, &mut some) {
            Ok(0) => break Ok(()),
            Ok(n) if (kept.len() + n) as u64 > crate::constants::MOST_OUTPUT => {
                break Err(anyhow::anyhow!("the box said too much"));
            }
            Ok(n) => {
                kept.extend_from_slice(&some[..n]);
                if kept.iter().all(|byte| *byte == b'\n') {
                    kept.clear();
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(err) => break Err(err.into()),
        }
    };
    if read.is_err() {
        running.kill().within("ending ssh")?;
    }
    let status = running.wait().within("running ssh")?;
    read.within("reading what the box said")?;
    let lines = String::from_utf8_lossy(&kept)
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect();
    Ok((status, lines))
}

/// [`forward`] to a Unix socket on the box, `socket` in its runtime
/// folder, made only its user's: its folder made and a socket a
/// connection before left removed first, over a connection of their own.
/// `ready` is handed the socket's whole path on the box before the
/// forward runs.
pub fn forward_socket(
    ip: &str,
    socket: &str,
    to: u16,
    ready: impl FnOnce(&str),
) -> anyhow::Result<ExitStatus> {
    let prepare = link_box_contract::forward::socket_forward_prepare(socket)?;
    let mut made = command(ip, &["-o", "BatchMode=yes"])?
        .arg(prepare)
        .stdin(std::process::Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .within("running ssh")?;
    let home = capped(made.stdout.take().within("no output from ssh")?);
    let status = made.wait().within("running ssh")?;
    let home = home.within("reading the socket's folder")?;
    ensure!(
        status.success(),
        "couldn't make the socket's folder on the box ({status})"
    );
    let remote = link_box_contract::forward::socket_forward(
        &String::from_utf8_lossy(&home),
        socket,
        &to.to_string(),
    )?;
    // The forward is `<path>:127.0.0.1:<port>`; the path holds no `:`.
    ready(
        remote
            .split_once(':')
            .map_or(remote.as_str(), |(path, _)| path),
    );
    connection(
        ip,
        &[
            "-N",
            "-o",
            "BatchMode=yes",
            "-o",
            "ExitOnForwardFailure=yes",
            "-o",
            "ServerAliveCountMax=3",
            "-R",
            &remote,
        ],
        true,
    )?
    .stdin(std::process::Stdio::null())
    .status()
    .within("running ssh")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Your settings' jump host is read from `ssh -G`, and nothing else.
    #[test]
    fn a_jump_host_is_read_from_your_settings() {
        let resolved = "user ubuntu\nidentityfile ~/.ssh/id_rsa\nproxyjump admin@bastion:2222\n";
        assert_eq!(jump_of(resolved).as_deref(), Some("admin@bastion:2222"));
        assert_eq!(jump_of("user ubuntu\nproxyjump none\n"), None);
        assert_eq!(jump_of("user ubuntu\n"), None);
    }

    /// A jump host is reached by its own ssh, with your settings: its
    /// hops before the last are that ssh's `-J`, and every word is
    /// quoted for the shell, `%` doubled but in ssh's own tokens.
    #[test]
    fn a_box_is_offered_links_key_alone_through_its_jump_host() {
        let ssh = std::path::Path::new("/usr/bin/ssh");
        assert_eq!(
            jump_proxy(ssh, "bastion").unwrap(),
            "'/usr/bin/ssh' -W '[%h]:%p' -- 'bastion'"
        );
        assert_eq!(
            jump_proxy(ssh, "a%b,me@last:22").unwrap(),
            "'/usr/bin/ssh' -J 'a%%b' -W '[%h]:%p' -- 'me@last:22'"
        );
        assert!(jump_proxy(ssh, "it's").is_err());
        assert!(jump_proxy(ssh, "a,-oProxyCommand=x").is_err());
    }

    /// A box's answer read whole is bounded: past the cap, it's refused.
    #[test]
    fn a_boxs_output_is_bounded() {
        assert_eq!(
            capped_at(&b"twelve bytes"[..], 12).unwrap(),
            b"twelve bytes"
        );
        assert!(capped_at(&b"thirteen byte"[..], 12).is_err());
    }

    /// What a box prints reaches your terminal without its escapes, line
    /// by line.
    #[test]
    fn a_boxs_output_is_cleaned() {
        let mut shown = Vec::new();
        cleaned(&b"ok\x1b]0;owned\x07\r\nnext\x1b[2J\n"[..], &mut shown).unwrap();
        assert_eq!(String::from_utf8(shown).unwrap(), "ok]0;owned\nnext[2J\n");
    }

    /// A line that never ends is shown as it comes, only a part of it
    /// ever held, and a character on two parts' edge stays whole.
    #[test]
    fn a_boxs_endless_line_is_never_held_whole() {
        use std::cell::Cell;
        struct Said<'a>(&'a [u8], &'a Cell<usize>);
        impl std::io::Read for Said<'_> {
            fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
                let read = self.0.read(into)?;
                self.1.set(self.1.get() + read);
                Ok(read)
            }
        }
        /// What's shown, and the most that was read and not shown yet.
        struct Screen<'a>(Vec<u8>, &'a Cell<usize>, usize);
        impl std::io::Write for Screen<'_> {
            fn write(&mut self, some: &[u8]) -> std::io::Result<usize> {
                self.2 = self.2.max(self.1.get() - self.0.len());
                self.0.extend_from_slice(some);
                Ok(some.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let line = format!("x{}", "\u{e9}".repeat(1024 * 1024));
        let read = Cell::new(0);
        let mut screen = Screen(Vec::new(), &read, 0);
        cleaned(Said(line.as_bytes(), &read), &mut screen).unwrap();
        assert!(screen.2 <= 256 * 1024, "{} bytes held", screen.2);
        assert!(screen.0 == format!("{line}\n").into_bytes());
    }
}
