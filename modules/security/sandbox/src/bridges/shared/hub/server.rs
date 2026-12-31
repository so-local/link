//! The hub's one server: started in a process group of its own,
//! initialized once, and ended with its group.

use super::*;

/// The server owns a process group. Every exit path, including a failed
/// initialization, ends its group ([`crate::bridges::stop`]) and reaps
/// the direct child while the hub still exists. Cleanup never depends on
/// the host's init reaper.
pub(super) struct Server(std::process::Child);
impl std::ops::Deref for Server {
    type Target = std::process::Child;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl std::ops::DerefMut for Server {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        // Its input, where it's still held here, closed first.
        drop(self.0.stdin.take());
        crate::bridges::stop::server(self.0.id(), crate::settings::get().tool_stop);
        link_format::Reported::reported(self.0.kill(), "stop a child program");
        link_format::Reported::reported(self.0.wait(), "wait for a child program");
    }
}

/// What reads the server's output.
pub(super) type Output = BufReader<std::process::ChildStdout>;

/// `tool`'s server, started and initialized once.
pub(super) fn start_server(tool: &Tool) -> anyhow::Result<(Server, Hub, Output)> {
    // The owner's network the proxy that started it was handed, carried.
    let mut command = crate::bridges::tools::server(
        tool,
        &link_sandbox_contract::owner_network::OwnerNetwork::here(),
    );
    link_secretive::process::ends_with_parent(&mut command, libc::SIGKILL);
    crate::bridges::stop::whole(&mut command);
    let mut child = Server(
        command
            .process_group(0)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|err| crate::bridges::tools::unstarted(tool, err))?,
    );
    // Its errors, to the hub's log, at most MAX_LOG of it, and their end
    // kept, to say why it ended if it ends before it starts.
    let kept = Arc::new(Kept::default());
    if let Some(errors) = child.stderr.take() {
        let kept = kept.clone();
        std::thread::spawn(move || {
            copy_capped(
                errors,
                link_format::streams::passed(link_format::streams::Stream::Err),
                MAX_LOG,
                |bytes| kept.keep(bytes),
            );
            kept.close();
        });
    }
    let mut input = child.stdin.take().within("the server's input")?;
    let output = child.stdout.take().within("the server's output")?;
    let mut output = BufReader::new(output);
    let ask = json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {
        "protocolVersion": VERSION,
        "capabilities": {},
        "clientInfo": {"name": "link-sandbox", "version": env!("CARGO_PKG_VERSION")}}});
    writeln!(input, "{ask}")?;
    input.flush()?;
    let initialized = loop {
        let Some(line) = read_line(&mut output)? else {
            match kept.end() {
                said if said.is_empty() => bail!("tool {} ended before it started", tool.name),
                said => bail!(
                    "tool {} ended before it started; it said:\n{said}",
                    tool.name
                ),
            }
        };
        let Ok(message) = serde_json::from_slice::<Value>(&line) else {
            continue;
        };
        match (message.get("id"), message.get("method")) {
            (Some(id), None) if *id == json!(0) => {
                break message
                    .get("result")
                    .cloned()
                    .within(format!("tool {} refused to start: {message}", tool.name))?;
            }
            // Its requests of the client, refused as ever.
            (Some(id), Some(_)) => writeln!(
                input,
                "{}",
                json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601,
                    "message": "Link's sandbox doesn't pass a tool's requests to the client"}})
            )?,
            _ => {}
        }
    };
    writeln!(
        input,
        "{}",
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
    )?;
    input.flush()?;
    Ok((
        child,
        Hub {
            input: Mutex::new(Some(input)),
            pending: Default::default(),
            sessions: Default::default(),
            writers: Default::default(),
            next: AtomicU64::new(1),
            initialized,
            // Idle from its start: a hub no session reaches stops too.
            idle_since: Mutex::new(Some(Instant::now())),
            idle_changed: Default::default(),
            callers: Default::default(),
        },
        output,
    ))
}
