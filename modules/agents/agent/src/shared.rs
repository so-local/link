//! One harness for all of an owner's agents on this machine, where the
//! machine says so (`agents.toml`'s `shared_harness`, off by default;
//! Linux only): Link Harness, in one sandbox, each agent behind its own
//! proxy as ever.
//!
//! Each agent's service runs its proxy alone (`lnk sandbox proxy
//! --hold`), and keeps in `~/.lnk/data/agents/shared-harnesses/<owner>/members/<agent
//! id>.json` ([`Member`]) what the shared sandbox needs for it: its
//! sandbox as it would run alone, its proxy's folder and port, and the harness's
//! environment as it would have had it alone. The owner's harness (`lnk
//! agent shared <dir>`, [`serve`]) runs one sandbox holding every
//! member's together, reaching each member's proxy at its own port,
//! and `lnk-harness serve --agents`, which answers each agent on its
//! own port, with its own key, folders and tools. A member joining or
//! leaving starts the sandbox again with the members then, once the
//! turns it's answering finish ([`stop`]). One still running after that
//! is cut short, and recovered as after any crash. With no member left,
//! it ends.
//!
//! Only an agent its harness can share (`Contract::shared`), sandboxed
//! behind its proxy, reaching nothing but through it ([`sharing`]),
//! shares; any other keeps a sandbox of its own.

use link_format::WithinExt;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::bail;
use link_agent::adapter::Boxed;
use link_agent::layout::{clear_for, own_folder};
use link_agent::service;
use link_agent::settings::{self, Settings};
use link_files::nofollow::{Dir, Kind};
use link_harness_contract::harness::{Contract, Launch, SharedAgent, SharedAgents};
use link_sandbox_client::{At, Confinement, Net, Programs, Reached, Way};
use link_sandbox_contract::spec::{Localhost, Port, Spec};
use link_secretive::Duplicate;
use serde::{Deserialize, Serialize};

/// What the owner's harness serves an agent with, while the agent runs.
#[derive(Duplicate, Debug, PartialEq, Serialize, Deserialize)]
pub struct Member {
    /// Who it is, its folders, its endpoint's port, and its harness's
    /// environment.
    pub agent: SharedAgent,
    /// Its sandbox, as it would run alone, without its proxy.
    #[duplicate]
    pub confinement: Confinement,
    /// Its proxy's sockets, and the port its harness reaches it at.
    pub reached: Reached,
    /// The harness's command (`lnk-harness serve`).
    pub argv: Vec<String>,
}

link_files::specification!(Member, include_str!("shared/member.schema.toml"));

/// Each shared harness member, which an upgrade converts.
pub(crate) fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Member>()
}

/// Whether the agent's harness, under `contract`, joins its
/// owner's one here, sandboxed as `boxed`, behind a proxy if `proxied`:
/// the machine says so, its harness can, and it reaches nothing but
/// through its proxy (no endpoint of its own; its spec opening no more
/// than the internet's hosts and its tools: no network as it is, no
/// machine of yours, no page, not your home; a local model on its proxy,
/// as on a Mac), so its sandbox is no more than its proxy and its
/// folders.
pub fn sharing(contract: &Contract, boxed: &Boxed, proxied: bool) -> bool {
    let spec = boxed.spec(false);
    let reads_home = spec.files.as_ref().is_some_and(|files| {
        files
            .read
            .iter()
            .chain(files.write.iter())
            .flatten()
            .any(|p| link_agent_contract::agent_sandbox::of_your_home(p))
    });
    link_agent::machine_settings::shared_harness().unwrap_or(false)
        && cfg!(target_os = "linux")
        && contract.shared
        && boxed.sandbox
        && proxied
        && boxed.folders.is_some()
        && spec.network.is_none()
        && spec.lan.is_none()
        && spec.browser.is_none()
        && spec.internet.as_ref().is_none_or(|i| i.tcp.is_none())
        && !reads_home
}

/// Keeps what the owner's harness serves agent `settings` with, its
/// sandbox (`confinement`) as it would run alone and its proxy's folder
/// and port, then starts the owner's harness if it isn't running: it
/// serves the agent once its next look finds it.
pub fn join(
    settings: &Settings,
    boxed: &Boxed,
    launch: &Launch,
    confinement: &Confinement,
    env: &BTreeMap<String, String>,
    foreground: bool,
) -> anyhow::Result<()> {
    let owner = settings.owner()?;
    let dir = settings::shared_harness_of(&owner);
    let Net::Proxied { proxy: proxied, .. } = &confinement.net else {
        bail!("no proxy");
    };
    let port = launch
        .serve
        .as_ref()
        .and_then(|ports| ports.first().copied())
        .within("its harness serves no port")?;
    let mut alone = confinement.duplicate();
    alone.net = Net::Closed;
    let member = Member {
        agent: SharedAgent {
            name: settings.name.clone(),
            id: settings.key(),
            owner: owner.clone(),
            home: boxed.dir.clone(),
            files: settings.files(),
            agent: boxed.folders.is_some().then(|| settings.folder().agent),
            data: boxed.folders.is_some().then(|| settings.folder().data),
            port,
            env: env.clone(),
        },
        confinement: alone,
        reached: Reached {
            dir: proxied.dir.clone(),
            port: proxied.listen.within("its proxy has no port")?,
        },
        argv: launch.argv.clone(),
    };
    record(&dir, &settings.key(), &member)?;
    start(&dir, &owner, foreground)
}

/// Keeps `member`'s record in `dir`, keyed `key`.
fn record(dir: &Path, key: &str, member: &Member) -> anyhow::Result<()> {
    let name = format!("{key}.json");
    let bytes = link_files::saved::print_json(member)?;
    folder(dir)
        .and_then(|dir| own_folder(&dir, settings::SHARED_RECORDS))
        .and_then(|records| write(&records, &name, &bytes))
        .within(format!("writing {name} in {}", dir.display()))
}

/// The harness's folder `dir`, made if it's missing, and held open: what's
/// in it is reached through this handle, never by its path, since a
/// harness that wrote the whole folder may have left a link at any name.
fn folder(dir: &Path) -> std::io::Result<Dir> {
    link_files::create_private_dir(dir)?;
    Dir::open_unlinked(dir)
}

/// The file `name` in `dir`, made if it's missing, opened with `flags`.
fn own_file(dir: &Dir, name: &str, flags: libc::c_int) -> std::io::Result<std::fs::File> {
    clear_for(dir, name, Kind::File)?;
    dir.open_file(name.as_ref(), flags | libc::O_CREAT, 0o600)
}

/// Writes `bytes` as the file `name` in `dir`, whole or not at all.
fn write(dir: &Dir, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    let staged = link_files::layout::temporary_name();
    let written = dir
        .create_new(staged.as_ref(), 0o600)
        .and_then(|mut file| {
            std::io::Write::write_all(&mut file, bytes)?;
            file.sync_all()
        })
        .and_then(|()| dir.rename(staged.as_ref(), name.as_ref()));
    if written.is_err() {
        link_format::aside_unless_missing(Path::new(&staged), dir.remove_file(staged.as_ref()));
    }
    written
}

/// Held while one of the owner's agents configures its harness and
/// joins the owner's harness in `dir`: two starting at once do it in
/// turn, never together. Let go when dropped, or when its process ends.
pub struct Configuring {
    _held: std::fs::File,
}

/// Waits until no other start of the owner's agents is configuring
/// their harness in `dir`, then holds it ([`Configuring`]).
pub fn configuring(dir: &Path) -> anyhow::Result<Configuring> {
    let lock = folder(dir)
        .and_then(|dir| own_file(&dir, "configure.lock", libc::O_RDONLY))
        .within(format!("opening {}", dir.display()))?;
    lock.lock()
        .within(format!("waiting to configure in {}", dir.display()))?;
    Ok(Configuring { _held: lock })
}

/// Every agent the owner's harness in `dir` serves, by key, as their
/// records say now: those whose proxy runs, so an agent stopped without
/// a word (killed, or its machine's power cut) leaves it at the next look,
/// and those asleep for being idle, so one stopping or waking leaves the
/// sandbox as it is.
fn members(dir: &Path) -> anyhow::Result<BTreeMap<String, Member>> {
    let mut members = recorded(dir)?;
    members.retain(|key, member| {
        link_agent::idle::asleep(key)
            || link_files::nofollow::connect(&member.reached.dir.join("out.sock")).is_ok()
    });
    Ok(members)
}

/// Whether every one of `members` is asleep: then nothing needs the
/// harness until one wakes, which starts it again.
fn all_asleep(members: &BTreeMap<String, Member>) -> bool {
    !members.is_empty() && members.keys().all(|key| link_agent::idle::asleep(key))
}

/// Ends the owner's harness whose folder is `dir`: its service, so no
/// restart starts it again.
fn end_service(dir: &Path) {
    if let Some(owner) = owner_of(dir) {
        let (label, unit) = names(&owner);
        let file = match cfg!(target_os = "macos") {
            true => link_service::plist_path_of(&label),
            false => link_service::unit_path_of(&unit),
        };
        if link_service::managed() && file.exists() {
            link_service::stop_from_within(&file);
        }
    }
}

/// The most a member's record holds, in bytes: far more than one is.
const MAX_RECORD: u64 = 16 << 20;

/// Every agent's record in `dir`, by key, running or not.
fn recorded(dir: &Path) -> anyhow::Result<BTreeMap<String, Member>> {
    let mut members = BTreeMap::new();
    let records = match Dir::open_unlinked(dir)
        .and_then(|dir| dir.folder(settings::SHARED_RECORDS.as_ref()))
    {
        Ok(records) => records,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(members),
        Err(err) => return Err(err).within(format!("reading {}", dir.display())),
    };
    let names = records
        .names()
        .within(format!("reading {}", dir.display()))?;
    for name in names {
        let Some(key) = name
            .to_str()
            .and_then(|n| n.strip_suffix(".json"))
            .filter(|key| settings::is_key(key))
        else {
            continue;
        };
        // One being written is read at the next look.
        let Ok(member) = records
            .read(&name, MAX_RECORD)
            .map_err(anyhow::Error::from)
            .and_then(|bytes| link_files::saved::parse_json::<Member>(&bytes))
        else {
            continue;
        };
        members.insert(key.to_string(), member);
    }
    Ok(members)
}

/// What `members` are, named: the same members served the same way are
/// the same sandbox.
fn generation(members: &BTreeMap<String, Member>) -> String {
    let json = serde_json::to_vec(members).unwrap_or_default();
    link_digest::sha256(&json)[..16].to_string()
}

/// `owner`'s harness's systemd unit ([`names`]).
pub fn unit_of(owner: &str) -> String {
    names(owner).1
}

/// `owner`'s harness's launchd label and systemd unit: by a hash of the
/// owner, since an owner's `@` would read as a unit template's.
fn names(owner: &str) -> (String, String) {
    let key = &link_digest::sha256(owner.as_bytes())[..12];
    (
        format!("link.shared.{key}"),
        format!("lnk-shared-{key}.service"),
    )
}

/// Starts `owner`'s harness, whose folder is `dir`, unless it runs: as a
/// service of its own where Link's services run and its agent is one,
/// else (in a terminal, or with no user's systemd) in a session of its
/// own. One runs at a time ([`serve`]'s lock).
fn start(dir: &Path, owner: &str, foreground: bool) -> anyhow::Result<()> {
    let program = link_secretive::process::program().within("finding lnk-agent")?;
    let argv = vec![
        program.display().to_string(),
        "shared".into(),
        dir.display().to_string(),
    ];
    // Opened before a service is, which opens it by its path: what's there
    // then is its own.
    let opened = open_log(dir)?;
    let log = dir.join("shared.log");
    let (label, unit) = names(owner);
    if link_service::managed() && !foreground {
        if link_service::running(&label, &unit) {
            return Ok(());
        }
        let mut env = link_secretive::process::variables(|key| {
            key == "LANG" || link_service::places(key) || key.starts_with("LNK_")
        })
        .collect::<BTreeMap<_, _>>();
        env.insert("PATH".into(), "/usr/bin:/bin:/usr/sbin:/sbin".into());
        link_agent::adapter::service_network(&mut env);
        let job = link_service::Job {
            argv: argv.clone(),
            env,
            workdir: dir.to_path_buf(),
            log,
        };
        match link_service::start(&label, &unit, &job) {
            Ok(()) => return Ok(()),
            // No service runs it: in a session of its own, as below.
            Err(_) => {
                link_format::Reported::reported(
                    link_service::stop(&label, &unit),
                    "stop the shared service before it starts again",
                );
            }
        }
    }
    let mut command = link_secretive::process::command(&argv[0]);
    command
        .args(&argv[1..])
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(opened.try_clone()?)
        .stderr(opened);
    // No agent's: the end of the one that started it isn't its end.
    link_service::apart::start(&mut command).within("starting the shared harness")?;
    Ok(())
}

/// The log of the harness whose folder is `dir`, opened to add to.
fn open_log(dir: &Path) -> anyhow::Result<std::fs::File> {
    let (name, flags) = ("shared.log", libc::O_WRONLY | libc::O_APPEND);
    let open = || {
        let dir = folder(dir)?;
        own_file(&dir, name, flags).or_else(|_| {
            // Another name of a file elsewhere (a hard link), which nothing
            // is written through: a log of its own takes the name.
            dir.remove_file(name.as_ref())?;
            own_file(&dir, name, flags)
        })
    };
    open().within(format!("opening {}", dir.join(name).display()))
}

/// How often the owner's harness looks at who it serves.
const LOOK: Duration = Duration::from_millis(500);

/// How long a recorded agent's proxy may take to start before the
/// owner's harness, serving no other, ends.
const STARTING: Duration = Duration::from_secs(20);

/// How long a harness started for an agent waits for one ending to let
/// go: well past its last look, a moment before.
const ENDING: Duration = Duration::from_secs(2);

/// `lnk agent shared <dir>`: the owner's harness, serving the agents
/// `dir` names, again whenever they change, until none is left. One at
/// a time: another is left to it. Once replaced, it starts anew then too.
#[expect(
    clippy::disallowed_methods,
    reason = "polls a lock and its members, which nothing announces"
)]
pub fn serve(dir: &Path) -> anyhow::Result<()> {
    let program = link_core::anew::Program::here().within("finding this program")?;
    let lock = serving(dir)?;
    // Another runs it: it takes this one's agent at its next look, and
    // never ends while an agent's record is new. One ending a moment ago,
    // between its last look and letting go, is waited for, and this one
    // serves.
    let waited = std::time::Instant::now();
    while lock.try_lock().is_err() {
        if waited.elapsed() > ENDING {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let mut none_since = std::time::Instant::now();
    loop {
        let members = members(dir)?;
        // A member just joining has a record before its proxy runs: given
        // a moment, then none left.
        if members.is_empty() && !recorded(dir)?.is_empty() && none_since.elapsed() < STARTING {
            std::thread::sleep(LOOK);
            continue;
        }
        if members.is_empty() {
            // Those left without a word (killed) are forgotten: their
            // next start records them again. One recorded while it waited
            // is kept, for the harness started for it.
            let mut fresh = false;
            for key in recorded(dir)?.keys() {
                match service::leave_shared(dir, key, Some(none_since.elapsed())) {
                    true => {}
                    false => fresh = true,
                }
            }
            // One recorded while it waited: waited for in turn.
            if fresh {
                none_since = std::time::Instant::now();
                continue;
            }
            // None left: its service ends, so no restart starts it again.
            end_service(dir);
            return Ok(());
        }
        // Every one asleep: none needs it until one wakes, which starts it.
        if all_asleep(&members) {
            end_service(dir);
            return Ok(());
        }
        let generation = generation(&members);
        let mut child = run(dir, &members, &generation)?;
        loop {
            std::thread::sleep(LOOK);
            if let Some(status) = child.try_wait()? {
                bail!("the shared harness ended ({status})");
            }
            let now = self::members(dir)?;
            if all_asleep(&now) {
                link_format::daemon::info!("Every agent served is asleep: ending until one wakes.");
                stop(&mut child, &agents_file(dir, &generation));
                // One woken as it ended found it running, and started none.
                if !all_asleep(&self::members(dir)?) {
                    none_since = std::time::Instant::now();
                    break;
                }
                end_service(dir);
                return Ok(());
            }
            if self::generation(&now) != generation {
                link_format::daemon::info!("The agents served changed: starting again.");
                stop(&mut child, &agents_file(dir, &generation));
                if link_agent::bridges::replaced(&program) {
                    let err = program.start();
                    link_format::daemon::warn!("starting as its new program: {err}");
                }
                none_since = std::time::Instant::now();
                break;
            }
        }
    }
}

/// The file the one that serves in `dir` holds locked, not yet locked.
fn serving(dir: &Path) -> anyhow::Result<std::fs::File> {
    folder(dir)
        .and_then(|dir| own_file(&dir, "serve.lock", libc::O_RDONLY))
        .within(format!("opening {}", dir.display()))
}

/// The file naming the agents that the harness of `generation` serves.
fn agents_file(dir: &Path, generation: &str) -> PathBuf {
    served(dir).join(format!("agents-{generation}.json"))
}

/// Writes the file naming `agents`, whom the harness of `generation`
/// serves, and gives its path.
fn serve_agents(dir: &Path, generation: &str, agents: &SharedAgents) -> anyhow::Result<PathBuf> {
    let file = agents_file(dir, generation);
    let name = file
        .file_name()
        .and_then(|name| name.to_str())
        .within("no name")?;
    let bytes = link_files::saved::print_json(agents)?;
    folder(dir)
        .and_then(|dir| own_folder(&dir, SERVED))
        .and_then(|served| write(&served, name, &bytes))
        .within(format!("writing {}", file.display()))?;
    Ok(file)
}

/// [`served`]'s name.
const SERVED: &str = "served";

/// The folder of the agents files ([`agents_file`]), which the harness
/// only reads: the folder and not the file alone, so it sees the file
/// removed ([`stop`]).
fn served(dir: &Path) -> PathBuf {
    dir.join(SERVED)
}

/// The harness's HOME, all it writes of `dir`: the records its next
/// sandbox is made from, the locks and the log stay beside it, out of
/// its reach.
fn home(dir: &Path) -> PathBuf {
    dir.join("home")
}

/// Makes the harness's HOME in `dir` and its temporary folder, and gives
/// that folder's path. An earlier harness wrote both, so anything else it
/// left at either name goes, never followed.
fn make_home(dir: &Path) -> anyhow::Result<PathBuf> {
    let tmp = home(dir).join("tmp");
    folder(dir)
        .and_then(|dir| own_folder(&dir, "home"))
        .and_then(|home| own_folder(&home, "tmp"))
        .within(format!("creating {}", tmp.display()))?;
    Ok(tmp)
}

/// Stops the shared harness for a change of its agents: asked first, by
/// removing the agents `file` it serves, so it takes no new connection,
/// the turns it's answering finish and the connections it has close, and
/// no member's turn is cut short; killed if it hasn't ended in the time
/// a harness has to stop ([`link_agent::waits::HarnessWaits::stop`]). A message arriving meanwhile waits for the new
/// harness, as one does for any start. Asked by its file, not a signal,
/// which would end its sandbox rather than reach it.
#[expect(
    clippy::disallowed_methods,
    reason = "polls a draining child until it ends"
)]
fn stop(child: &mut std::process::Child, file: &Path) {
    if std::fs::remove_file(file).is_ok() {
        let asked = std::time::Instant::now();
        while asked.elapsed() < link_agent::waits::HarnessWaits::get().stop() {
            if child.try_wait().ok().flatten().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    link_format::Reported::reported(child.kill(), "stop a child program");
    link_format::Reported::reported(child.wait(), "wait for a child program");
}

/// The owner whose harness's folder is `dir`.
fn owner_of(dir: &Path) -> Option<String> {
    dir.file_name()?.to_str().map(str::to_string)
}

/// Runs `members`' harness, named `generation`: one sandbox with every
/// member's together, reaching each one's proxy, and the harness
/// serving each.
#[expect(
    clippy::disallowed_methods,
    reason = "starts the shared bridge with the environment it builds"
)]
fn run(
    dir: &Path,
    members: &BTreeMap<String, Member>,
    generation: &str,
) -> anyhow::Result<std::process::Child> {
    let first = members.values().next().within("no agent")?;
    let agents = SharedAgents {
        agents: members.values().map(|m| m.agent.clone()).collect(),
    };
    let file = serve_agents(dir, generation, &agents)?;
    // Made before the sandbox is: a grant of its HOME follows no link.
    let tmp = make_home(dir)?;
    let confinement = together(dir, members, generation)?;
    let mut argv = first.argv.clone();
    argv.extend(["--agents".into(), file.display().to_string()]);
    let wrapped = link_sandbox_client::wrap(&confinement, &argv)?;
    let mut env = wrapped.env;
    env.insert("PATH".into(), "/usr/bin:/bin".into());
    let home = home(dir);
    env.insert("HOME".into(), home.display().to_string());
    env.insert("TMPDIR".into(), tmp.display().to_string());
    link_secretive::process::persons_umask(
        Command::new(&wrapped.argv[0])
            .args(&wrapped.argv[1..])
            .env_clear()
            .envs(&env)
            .current_dir(home),
    )
    .spawn()
    .within("starting the shared harness's sandbox")
}

/// Whether a link lies on the way to `path` below one of `roots`, such as
/// the folders of agents and teams: none there is the system's, so an agent
/// that writes there made it, and a sandbox granted it wouldn't start.
fn linked(path: &Path, roots: &[PathBuf]) -> bool {
    roots.iter().any(|root| {
        path.starts_with(root)
            && path
                .ancestors()
                .take_while(|at| at != root)
                .any(Path::is_symlink)
    })
}

/// One sandbox for every member's: their folders written and read
/// together, every other agent's hidden, the ports each serves, each
/// proxy reached at its own port, this harness's HOME written and its
/// agents' file read, and the programs each member runs.
fn together(
    dir: &Path,
    members: &BTreeMap<String, Member>,
    generation: &str,
) -> anyhow::Result<Confinement> {
    let ports: Vec<Port> = members
        .values()
        .map(|m| Port::Number(m.agent.port))
        .collect();
    let spec = Spec {
        localhost: (!ports.is_empty()).then(|| Localhost {
            ports: Some(ports),
            ..Default::default()
        }),
        ..Default::default()
    };
    let name = format!("shared-{}", &generation[..12]);
    let mut confinement = Confinement::of(
        &spec,
        At {
            name: &name,
            dir,
            home: &link_files::home_dir(),
            account: None,
            path: None,
            way: Way::Reaching(members.values().map(|m| m.reached.clone()).collect()),
        },
    )?;
    confinement.write = vec![home(dir)];
    confinement.read.push(served(dir));
    confinement.tmp_prefix = members
        .values()
        .next()
        .and_then(|m| m.confinement.tmp_prefix.clone());
    let add = |to: &mut Vec<PathBuf>, paths: &[PathBuf]| {
        for path in paths {
            if !to.contains(path) {
                to.push(path.clone());
            }
        }
    };
    for member in members.values() {
        let alone = &member.confinement;
        // A folder replaced with a link since its member started is left
        // out alone: one agent's never keeps the others from starting.
        let kept_below = |paths: &[PathBuf], roots: &[PathBuf]| -> Vec<PathBuf> {
            let (linked, kept): (Vec<_>, Vec<_>) =
                paths.iter().cloned().partition(|path| linked(path, roots));
            for path in linked {
                link_format::daemon::warn!(
                    "{} starts without {}: there's a link on the way to it now, which Link doesn't follow.",
                    link_format::clean(&member.agent.name),
                    link_format::clean(&path.display().to_string())
                );
            }
            kept
        };
        let kept = |paths: &[PathBuf]| kept_below(paths, &alone.hide);
        let mut alone = alone.duplicate();
        alone.write = kept(&alone.write);
        alone.builds_written();
        // One it can't keep now takes the folder it's in with it. Any agent
        // that writes that folder may have made the link, in a project too.
        let held = kept_below(&alone.keep, &[&alone.hide[..], &alone.write].concat());
        let lost: Vec<PathBuf> = alone
            .keep
            .iter()
            .filter(|k| !held.contains(k))
            .cloned()
            .collect();
        alone
            .write
            .retain(|write| !lost.iter().any(|k| k.starts_with(write)));
        let within = |k: &PathBuf| alone.write.iter().any(|write| k.starts_with(write));
        let held: Vec<PathBuf> = held.into_iter().filter(within).collect();
        add(&mut confinement.keep, &held);
        add(&mut confinement.write, &alone.write);
        add(&mut confinement.read, &kept(&alone.read));
        add(
            &mut confinement.write_dot_files,
            &kept(&alone.write_dot_files),
        );
        add(&mut confinement.hide, &alone.hide);
        add(&mut confinement.builds, &alone.builds);
        for (name, folder) in &alone.variables {
            confinement
                .variables
                .entry(name.clone())
                .or_insert_with(|| folder.clone());
        }
        for (name, value) in &alone.values {
            confinement
                .values
                .entry(name.clone())
                .or_insert_with(|| value.clone());
        }
        if let (Programs::Only(all), Programs::Only(its)) =
            (&mut confinement.commands, &alone.commands)
        {
            add(all, its);
        }
    }
    Ok(confinement)
}

#[cfg(test)]
mod tests;
