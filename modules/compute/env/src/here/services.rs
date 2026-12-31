//! Services and agents: started, served in the background, and waited
//! on until ready.

use super::*;

impl Here<'_> {
    /// Whether `service` answers as ready now.
    pub(super) fn ready(&self, service: &Service) -> bool {
        match (service.ready.port, &service.ready.run) {
            (Some(port), _) => std::net::TcpStream::connect_timeout(
                &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
                Duration::from_millis(500),
            )
            .is_ok(),
            (None, Some(run)) => self
                .confined(
                    service.sandbox.as_deref(),
                    service.user.as_ref(),
                    &sh(run),
                    Vec::new(),
                    Values::None,
                )
                .and_then(|mut child| {
                    let status = child.wait();
                    untrack(&child);
                    Ok(status?.success())
                })
                .unwrap_or(false),
            (None, None) => true,
        }
    }

    /// Waits until `service` is ready, its timeout, or `child` (the
    /// service, when this started it) ends first.
    #[expect(
        clippy::disallowed_methods,
        reason = "polls a service until it's ready"
    )]
    fn wait_ready(&self, service: &Service, mut child: Option<&mut Child>) -> anyhow::Result<()> {
        let started = Instant::now();
        let timeout = service.ready.timeout.get();
        // A command's check is a sandbox each time: asked less often the
        // longer it waits.
        let mut pause = Duration::from_millis(250);
        loop {
            let ready = self.ready(service);
            // Asked after: one that ended isn't what answers.
            if let Some(child) = child.as_deref_mut()
                && let Some(status) = child.try_wait()?
            {
                say(self.mark, &format!("failed {}", service.name));
                bail!(
                    "service {} ended before it was ready ({status})",
                    service.name
                );
            }
            if ready {
                say(
                    self.mark,
                    &format!(
                        "service {} {:.1}",
                        service.name,
                        started.elapsed().as_secs_f64()
                    ),
                );
                return Ok(());
            }
            if started.elapsed() > timeout {
                say(self.mark, &format!("failed {}", service.name));
                bail!(
                    "service {} wasn't ready after {}s",
                    service.name,
                    timeout.as_secs()
                );
            }
            std::thread::sleep(pause);
            pause = next_pause(pause, service.ready.run.is_some());
        }
    }

    /// Keeps the services this run may start from every other run on this
    /// machine until this ends, whatever ends it: each by its port, else by
    /// its name in this environment. A service another run started stops at
    /// that run's end, so it's never shared, and this waits for the end,
    /// saying whose it is. One a started environment runs is any run's.
    pub(super) fn hold_services(&self) -> anyhow::Result<()> {
        let mut wanted = Vec::new();
        for service in self.file.services() {
            let (label, unit) = service_names(self.key, &service.name);
            if !link_service::running(&label, &unit) {
                wanted.push((run_lock(self.key, service), service));
            }
        }
        // In one order, so two runs never each wait for the other.
        wanted.sort_by(|a, b| a.0.cmp(&b.0));
        wanted.dedup_by(|a, b| a.0 == b.0);
        link_files::create_private_dir(&locks_dir())?;
        for (path, service) in wanted {
            let what = || format!("holding {}", path.display());
            let mut file = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(&path)
                .within(what())?;
            if !link_files::fs::try_lock(&file).within(what())? {
                let (whose, pid) = holding(&path).within(what())?;
                // It ends only once this does.
                if pid.is_some_and(inside) {
                    bail!(
                        "service {} is the run of {whose}'s that this one was started inside, \
                         which can't end while this waits for it: run this once that one ends, \
                         or give its service another {}",
                        service.name,
                        match service.ready.port {
                            Some(_) => "port",
                            None => "name",
                        }
                    );
                }
                link_format::aside(link_format::Note(link_format::sentence!(
                    "{} waits for another run of {}, which has its own: it starts once that run ends.",
                    link_format::Foreign::new(&format!("service {}", service.name)),
                    link_format::Foreign::new(&whose)
                )));
                link_files::fs::lock(&file).within(what())?;
            }
            file.set_len(0).within(what())?;
            write!(file, "{}\n{}", self.key, std::process::id()).within(what())?;
            held().push(file);
        }
        Ok(())
    }

    /// A job's service: none when it's up already (the box was started
    /// with it), else started here, waited on, and stopped at the job's
    /// end.
    pub(super) fn service_for_job(&self, service: &Service) -> anyhow::Result<Option<Child>> {
        if self.ready(service) {
            self.own_port(service)?;
            say(self.mark, &format!("service {} 0.0", service.name));
            return Ok(None);
        }
        // A service is given the variables and never a secret: the file
        // doesn't choose where one goes, and as root it would read them.
        let cwd = self.workdir()?;
        let mut child = self.confined_in(
            service.sandbox.as_deref(),
            service.user.as_ref(),
            &sh(&service.run),
            Vec::new(),
            Values::None,
            service.ready.port,
            &cwd,
            false,
        )?;
        if let Err(err) = self.wait_ready(service, Some(&mut child)) {
            stop_group(child.id());
            untrack(&child);
            link_format::Reported::reported(child.wait(), "wait for a child program");
            return Err(err);
        }
        Ok(Some(child))
    }

    /// Every service, started in order ([`Self::start_service`]). One that
    /// doesn't start leaves none this start started: whoever asked for it
    /// is told it failed, and stops nothing. Those that ran already go on.
    pub(super) fn start_services(&self, file: &Path) -> anyhow::Result<()> {
        let mut started = Vec::new();
        for service in self.file.services() {
            let (label, unit) = service_names(self.key, &service.name);
            if !link_service::running(&label, &unit) {
                started.push(service);
            }
            if let Err(err) = self.start_service(service, file) {
                link_format::Reported::reported(
                    self.stop_each(started.into_iter().rev()),
                    "stop what the failed start started",
                );
                return Err(err);
            }
        }
        Ok(())
    }

    /// A service of a box started with the environment: a background
    /// service (`lnk env serve`), which outlives this, waited on.
    fn start_service(&self, service: &Service, file: &Path) -> anyhow::Result<()> {
        let (label, unit) = service_names(self.key, &service.name);
        if service.ready.port.is_some() && self.ready(service) {
            self.own_port(service)?;
        }
        let path = self.dir.join(file);
        let mut argv = vec![
            lnk_path()?,
            "env".into(),
            "serve".into(),
            "--spec".into(),
            path.display().to_string(),
            service.name.clone(),
        ];
        if self.direct {
            argv.push("--no-sandbox".into());
        }
        let job = link_service::Job {
            argv,
            // All it has beside what a service manager gives it.
            env: link_sandbox_contract::owner_network::OwnerNetwork::here()
                .without_logins()
                .variables()
                .clone(),
            workdir: self.workdir()?,
            log: log_path(self.key, &service.name),
        };
        link_service::start(&label, &unit, &job)?;
        link_service::keep_after_logout(&format!("service {}", service.name));
        self.wait_ready(service, None)
    }

    /// An error unless what answers on `service`'s port is `service`
    /// itself, running already: anything else there would pass for it.
    fn own_port(&self, service: &Service) -> anyhow::Result<()> {
        let Some(port) = service.ready.port else {
            return Ok(());
        };
        let (label, unit) = service_names(self.key, &service.name);
        if link_service::running(&label, &unit) {
            return Ok(());
        }
        say(self.mark, &format!("failed {}", service.name));
        match holder(&files_dir(""), self.key, port, link_service::running)? {
            Some(held) => bail!(
                "service {}'s port {port} is taken by {held}, which runs on this machine: \
                 stop what it runs for first, or give this one another port",
                service.name
            ),
            None if let Some(whose) = held_by_another(&run_lock(self.key, service))? => bail!(
                "service {}'s port {port} is taken by a run of {whose} on this machine: wait \
                 for it to end, or give this one another port",
                service.name
            ),
            None => bail!(
                "something else answers on service {}'s port {port} already: stop it first, \
                 or give this one another port",
                service.name
            ),
        }
    }

    /// The background services a start started, stopped.
    pub(super) fn stop_services(&self) -> anyhow::Result<()> {
        self.stop_each(self.file.services())
    }

    /// Each of `services` stopped, whatever another's error, one error
    /// saying each that wasn't.
    fn stop_each<'s>(&self, services: impl IntoIterator<Item = &'s Service>) -> anyhow::Result<()> {
        let failed = services.into_iter().filter_map(|service| {
            let (label, unit) = service_names(self.key, &service.name);
            link_service::stop(&label, &unit)
                .within(format!("stopping service {}", service.name))
                .err()
        });
        let one = failed.reduce(|first, next| anyhow::anyhow!("{first:#}; {next:#}"));
        one.map_or(Ok(()), Err)
    }

    /// The stopped services' logs and this environment's files removed.
    pub(super) fn forget(&self) -> anyhow::Result<()> {
        for service in self.file.services() {
            let log = log_path(self.key, &service.name);
            gone(&log, std::fs::remove_file(&log))?;
            let start = link_service::start_path(&log);
            gone(&start, std::fs::remove_file(&start))?;
        }
        gone(self.dir, std::fs::remove_dir_all(self.dir))
    }
}

/// What a run holds while it may have `service` of environment `key`
/// started: its port's, since only one program has a port, else its own.
fn run_lock(key: &str, service: &Service) -> PathBuf {
    let name = match service.ready.port {
        Some(port) => format!("port-{port}.lock"),
        None => format!("service-{key}.{}.lock", service.name),
    };
    locks_dir().join(name)
}

/// Where [`run_lock`]s are.
fn locks_dir() -> PathBuf {
    link_files::layout::Hidden::Envs.path().join("held")
}

/// What [`Here::hold_services`] holds, let go by this process's end.
static HELD: Mutex<Vec<std::fs::File>> = Mutex::new(Vec::new());

fn held() -> std::sync::MutexGuard<'static, Vec<std::fs::File>> {
    HELD.lock().unwrap_or_else(|e| e.into_inner())
}

/// The environment whose run holds `lock` now, if one does and it isn't
/// this one.
fn held_by_another(lock: &Path) -> anyhow::Result<Option<String>> {
    if !held().is_empty() {
        return Ok(None);
    }
    let file = match std::fs::File::open(lock) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err).within(format!("reading {}", lock.display())),
    };
    match link_files::fs::try_lock(&file).within(format!("reading {}", lock.display()))? {
        true => Ok(None),
        false => Ok(Some(holding(lock)?.0)),
    }
}

/// The environment whose run holds `lock`, and that run's process, as it
/// wrote them ([`Here::hold_services`]).
fn holding(lock: &Path) -> std::io::Result<(String, Option<u32>)> {
    let text = std::fs::read_to_string(lock)?;
    let mut lines = text.lines();
    let whose = lines.next().unwrap_or_default().to_string();
    Ok((whose, lines.next().and_then(|pid| pid.parse().ok())))
}

/// Whether this process was started, however far down, by process `pid`.
fn inside(pid: u32) -> bool {
    let mut at = std::process::id();
    while at > 1 {
        match parent(at) {
            Some(above) if above == pid => return true,
            Some(above) => at = above,
            None => return false,
        }
    }
    false
}

/// The process that started `pid`; none once it's gone.
#[cfg(target_os = "linux")]
fn parent(pid: u32) -> Option<u32> {
    // Its name, in parentheses, may hold any character: the parent is the
    // second word after it.
    match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(stat) => stat
            .rsplit_once(')')?
            .1
            .split_whitespace()
            .nth(1)?
            .parse()
            .ok(),
        Err(err) => {
            link_format::aside_failed("find what started this run", &err);
            None
        }
    }
}

/// The process that started `pid`; none once it's gone.
#[cfg(not(target_os = "linux"))]
fn parent(pid: u32) -> Option<u32> {
    let asked = link_secretive::process::command("ps")
        .args(["-o", "ppid=", "-p", &pid.to_string()])
        .stdin(Stdio::null())
        .output();
    match asked {
        Ok(said) => String::from_utf8_lossy(&said.stdout).trim().parse().ok(),
        Err(err) => {
            link_format::aside_failed("find what started this run", &err);
            None
        }
    }
}

/// The service of another environment here, of those with their files in
/// `folder`, that `running` says runs and that's ready on `port`: its
/// unit's own words. None when none of them has it, `key`'s own aside.
fn holder(
    folder: &Path,
    key: &str,
    port: u16,
    running: impl Fn(&str, &str) -> bool,
) -> anyhow::Result<Option<String>> {
    for entry in std::fs::read_dir(folder).within(format!("reading {}", folder.display()))? {
        let entry = entry?;
        let other = entry.file_name().to_string_lossy().into_owned();
        if other == key || !entry.path().is_dir() {
            continue;
        }
        for file in std::fs::read_dir(entry.path())? {
            let file = file?.path();
            // Its sandbox specifications lie beside it and read as none.
            let Ok(read) = file::read(&file) else {
                continue;
            };
            for service in read.file.services() {
                let (label, unit) = service_names(&other, &service.name);
                if service.ready.port == Some(port) && running(&label, &unit) {
                    return Ok(Some(format!("service {} of {other}", service.name)));
                }
            }
        }
    }
    Ok(None)
}

/// An error unless `path` was `removed` or wasn't there.
fn gone(path: &Path, removed: std::io::Result<()>) -> anyhow::Result<()> {
    match removed {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
            Err(err).within(format!("removing {}", path.display()))
        }
        _ => Ok(()),
    }
}

/// `lnk env serve --spec <file> <service>`: a service of a started environment,
/// in its sandbox, until it's stopped: what its background service runs.
/// It's given the variables, never a secret: a background service's
/// file is on the disk. `direct`, in no sandbox, where the machine's
/// policy allows it.
pub fn serve(path: &Path, name: &str, direct: bool) -> anyhow::Result<i32> {
    if direct {
        link_sandbox_contract::isolation::check_unsandboxed()?;
    }
    let read = file::read(path)?;
    let service = read.file.service(name)?;
    let given = Given::default();
    let here = Here {
        upstream: None,
        protected: None,
        file: &read.file,
        key: &read.file.name,
        dir: &read.dir,
        home: link_files::try_home_dir()?,
        mark: "",
        given: &given,
        kind: link_machine::machine::kind()?,
        direct,
    };
    let cwd = here.workdir()?;
    let mut child = here.confined_in(
        service.sandbox.as_deref(),
        service.user.as_ref(),
        &sh(&service.run),
        Vec::new(),
        Values::None,
        service.ready.port,
        &cwd,
        false,
    )?;
    let status = child.wait()?;
    Ok(status.code().unwrap_or(1))
}

/// The wait after `pause` before a service is asked again whether it's
/// ready: a port's check is a connection, at once; a command's a
/// sandbox, so twice as long each time, up to 2 seconds.
fn next_pause(pause: Duration, by_command: bool) -> Duration {
    match by_command {
        true => (pause * 2).min(Duration::from_secs(2)),
        false => pause,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A port another environment's running service has is said to be
    /// its; one that's stopped, or this one's own, holds nothing.
    #[test]
    fn a_port_is_held_by_another_environments_running_service_alone() {
        let folder = link_test_kit::TempDir::new("env-ports");
        for key in ["agent-a.app", "agent-b.app"] {
            std::fs::create_dir(folder.join(key)).unwrap();
            std::fs::write(
                folder.join(key).join("env.toml"),
                "schema = 1\nname = \"app\"\nversion = 1\n[[service]]\nname = \"db\"\n\
                 run = \"true\"\nsandbox = \"db.toml\"\nready = { port = 5432 }\n",
            )
            .unwrap();
            std::fs::write(folder.join(key).join("db.toml"), "schema = 1\n").unwrap();
        }
        let held = |port, up: &str| {
            holder(&folder, "agent-b.app", port, |_, unit| unit.contains(up)).unwrap()
        };
        assert_eq!(
            held(5432, "agent-a").as_deref(),
            Some("service db of agent-a.app")
        );
        assert_eq!(held(5432, "agent-b"), None);
        assert_eq!(held(5432, "nothing"), None);
        assert_eq!(held(80, "agent-a"), None);
    }

    /// A run is inside each process above it, and no other.
    #[test]
    fn a_run_is_inside_what_started_it() {
        // SAFETY: getppid has no failure.
        let started = unsafe { libc::getppid() } as u32;
        assert!(inside(started));
        assert!(!inside(u32::MAX));
    }

    #[test]
    fn a_command_is_asked_less_often_the_longer_it_waits() {
        let mut pause = Duration::from_millis(250);
        let mut waits = Vec::new();
        for _ in 0..5 {
            pause = next_pause(pause, true);
            waits.push(pause.as_millis());
        }
        assert_eq!(waits, [500, 1000, 2000, 2000, 2000]);
        let port = Duration::from_millis(250);
        assert_eq!(next_pause(port, false), port);
    }
}
