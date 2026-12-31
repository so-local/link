//! `wrap`: a program wrapped to run inside its confinement on this OS,
//! by its network: the wall alone where it's closed or the host's; on
//! Linux, this machine's ports relayed in ([`looped`]); its proxy, in a
//! network of its own ([`namespaced`]) or on this machine's loopback
//! ([`listening`]); other sandboxes' proxies ([`reaching`]).

mod args;
mod launch;
mod listening;
mod looped;
mod namespaced;
mod reaching;
mod routed;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::ensure;
use link_format::WithinExt;
use link_sandbox_client::{Confinement, Handed, Handing, Net, Proxy, Unwalled, Wrapped};
use link_sandbox_contract::net::Upstream;
use link_secretive::Duplicate;

use crate::{bridges, check_name, rules_file, spec};
use listening::on_loopback;
use looped::looped;
use namespaced::namespaced;
use reaching::reaching;

pub use launch::Launch;
pub use listening::seatbelted;
pub use namespaced::{etc_dir, etc_hosts_path, resolv_conf_path};
pub use routed::{ROUTES_HANDED, Routed, handed, routes_file};

/// `argv`, wrapped to run inside `confinement` on this OS, and what to
/// add to its environment; the rules it needs (macOS) written first,
/// where nothing sandboxed can edit them. A confinement opening Link's
/// settings, a folder inside them or a write of one holding them, is
/// refused.
pub fn wrap(confinement: &Confinement, argv: &[String]) -> anyhow::Result<Wrapped> {
    wrap_as(confinement, argv, false, Secrets::Files, Files::Resolve)
}

/// [`wrap`], for `lnk sandbox learn` on macOS: every program it runs is
/// reported in the system log, allowed ([`reports`]).
pub fn wrap_learning(
    confinement: &crate::spec::Resolved,
    argv: &[String],
) -> anyhow::Result<Wrapped> {
    wrap_as(confinement, argv, true, Secrets::Files, Files::Resolved)
}

/// [`wrap`], for a caller that starts what it returns at once, handing
/// its proxy its routes ([`handed`]) on a pipe: none is written.
pub fn wrap_handing(
    confinement: &crate::spec::Resolved,
    argv: &[String],
) -> anyhow::Result<Wrapped> {
    wrap_as(confinement, argv, false, Secrets::Handed, Files::Resolved)
}

/// [`wrap`], for a caller that starts what it returns at once (`lnk sandbox
/// wrap`, asked to hand): its proxy's routes come back with it, for the
/// caller to hand on a pipe ([`handed`]); none is written.
pub fn wrap_handed(confinement: &Confinement, argv: &[String]) -> anyhow::Result<Handing> {
    let wrapped = wrap_as(confinement, argv, false, Secrets::Handed, Files::Resolve)?;
    Ok(Handing {
        wrapped,
        handed: Handed(handed(confinement)?),
    })
}

pub(crate) fn wrap_resolved(confinement: &Confinement, argv: &[String]) -> anyhow::Result<Wrapped> {
    wrap_as(confinement, argv, false, Secrets::Files, Files::Resolved)
}

enum Files {
    Resolve,
    Resolved,
}

/// How a proxy is given its routes, which may hold credentials.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Secrets {
    /// In a file of Link's settings (600), read as it starts: for a proxy
    /// something else starts later (an agent's service).
    Files,
    /// Handed on a pipe by whoever starts it ([`handed`]), at once (`lnk
    /// sandbox run`): never on the disk.
    Handed,
}

/// An error unless every path `confinement` names is plain
/// ([`link_sandbox_client::plain_path`]).
fn check_paths(confinement: &Confinement) -> anyhow::Result<()> {
    let dirs = match &confinement.net {
        Net::Loopback { dir, .. } => vec![dir],
        Net::Proxied { proxy, .. } => vec![&proxy.dir],
        Net::Reaching { reached, .. } => reached.iter().map(|r| &r.dir).collect(),
        Net::Closed | Net::Host { .. } => Vec::new(),
    };
    for path in confinement
        .write
        .iter()
        .chain(&confinement.read)
        .chain(&confinement.write_dot_files)
        .chain(&confinement.keep)
        .chain(&confinement.hide)
        .chain(dirs)
    {
        ensure!(
            link_sandbox_client::plain_path(path),
            "{:?} has a control character",
            path.display().to_string()
        );
    }
    Ok(())
}

fn wrap_as(
    confinement: &Confinement,
    argv: &[String],
    learning: bool,
    secrets: Secrets,
    files: Files,
) -> anyhow::Result<Wrapped> {
    check_name(&confinement.name)?;
    check_paths(confinement)?;
    // What it was given reaches what no sandbox does: the giver's to
    // change, never a fault of Link's. Whoever made the confinement, and
    // before any folder of it is made.
    protected_closed(
        confinement,
        &link_files::try_installation_dir()?,
        &link_files::try_link_dir()?,
    )
    .map_err(link_format::refused)?;
    spec::network_here(confinement, spec::on_cloud()).map_err(link_format::refused)?;
    let resolved = match &files {
        Files::Resolve => link_sandbox_confine::resolve_files(confinement)?,
        Files::Resolved => confinement.duplicate(),
    };
    link_sandbox_confine::never_written(&resolved.write).map_err(link_format::refused)?;
    check(confinement, argv)?;
    // Checked: what its last run closed is opened, before anything's made
    // in it.
    let named = link_sandbox_confine::reopen(&resolved)?;
    for build in &confinement.builds {
        // Now that none is closed.
        check_build(build, &confinement.write)?;
        inside(build, &confinement.write)?;
        // One it writes whole is there, or its program's to make.
        if confinement.write.contains(build) {
            continue;
        }
        std::fs::create_dir_all(build).within(format!("making {}", build.display()))?;
    }
    // Its toolchains' scratch, each a folder inside one of its builds,
    // made with it, and named to its program by its variable.
    let mut variables = BTreeMap::new();
    for (name, folder) in &confinement.variables {
        inside(folder, &confinement.builds)?;
        std::fs::create_dir_all(folder).within(format!("making {}", folder.display()))?;
        variables.insert(name.clone(), folder.display().to_string());
    }
    let mut wrapped = wrap_built(confinement, argv, learning, secrets, files, named)?;
    for (name, value) in variables {
        wrapped.env.entry(name).or_insert(value);
    }
    // A Mac's developer tools and SDK, found out here: nothing inside asks
    // xcrun, whose cache the sandbox closes.
    let developer = confinement
        .developer_tools
        .then(link_sandbox_contract::toolchains::DeveloperTools::here)
        .flatten();
    for (name, value) in developer.map(|tools| tools.variables()).unwrap_or_default() {
        wrapped.env.entry(name).or_insert(value);
    }
    // What its toolchains carry of the owner's own settings (git's
    // identity), never over what its caller set.
    for (name, value) in &confinement.values {
        wrapped
            .env
            .entry(name.clone())
            .or_insert_with(|| value.clone());
    }
    Ok(wrapped)
}

/// An error unless `folder`, through every link in its path, is still
/// inside one of `folders`: a program leaves links where it writes, and
/// one of them would have this make a folder where it leads.
fn inside(folder: &Path, folders: &[std::path::PathBuf]) -> anyhow::Result<()> {
    let at = link_sandbox_confine::resolve(folder);
    ensure!(
        folders
            .iter()
            .any(|within| at.starts_with(link_sandbox_confine::resolve(within))),
        "{} leads out of the folder it's in, through a link",
        folder.display()
    );
    Ok(())
}

/// What refuses `confinement` or `argv` before anything of the person's is
/// changed for it.
fn check(confinement: &Confinement, argv: &[String]) -> anyhow::Result<()> {
    // A build folder (a toolchain's, or a folder being installed into),
    // made before it's granted: each under a folder it writes, never
    // elsewhere.
    for build in &confinement.builds {
        ensure!(
            confinement
                .write
                .iter()
                .any(|write| build.starts_with(write)),
            "{} isn't under a folder it writes",
            build.display()
        );
        check_build(build, &confinement.write)?;
        inside(build, &confinement.write)?;
    }
    for (name, folder) in &confinement.variables {
        ensure!(
            confinement
                .builds
                .iter()
                .any(|build| folder.starts_with(build)),
            "{name}: {} isn't inside a build folder",
            folder.display()
        );
    }
    crate::requirements::check(
        "lnk sandbox wrap",
        confinement.commands.requirement_policy(),
    )?;
    ensure!(!argv.is_empty(), "nothing to run");
    for path in confinement.write.iter().chain(&confinement.read) {
        ensure!(
            path.is_absolute(),
            "{} isn't an absolute path",
            path.display()
        );
    }
    if cfg!(target_os = "linux") {
        link_sandbox_confine::linux::check_commands(&confinement.commands, true)?;
    }
    match &confinement.net {
        Net::Reaching { .. } => ensure!(
            cfg!(target_os = "linux"),
            "a sandbox reaching other proxies runs on Linux only"
        ),
        Net::Proxied { proxy, ports } => {
            let reached = ports.union(&route_ports(proxy)).copied().collect();
            check_proxy(proxy, &reached)?;
            let port = proxy.listen.unwrap_or_default();
            ensure!(
                !cfg!(target_os = "macos")
                    || !reached.contains(&port) && !proxy.serve.contains(&port),
                "port {port} is the proxy's own"
            );
        }
        Net::Closed | Net::Loopback { .. } | Net::Host { .. } => {}
    }
    Ok(())
}

/// The person's labels, brought beside Link's programs for the run to read.
/// What can't be is said, and the run goes on with the words last copied.
fn follow_labels() {
    let followed = link_secretive::process::program()
        .and_then(|program| program.canonicalize())
        .map_err(anyhow::Error::from)
        .and_then(|program| link_settings::labels::follow(&program));
    match followed {
        Ok(refused) if refused.is_empty() => {}
        Ok(refused) => link_format::daemon::warn!(
            "Link says its own words for the {} label: yours isn't one line it can use",
            refused.join(" and ")
        ),
        Err(err) => link_format::daemon::warn!("your labels weren't copied: {err:#}"),
    }
}

/// An error where `build` is a link: it would grant where that leads.
fn check_build(build: &Path, write: &[std::path::PathBuf]) -> anyhow::Result<()> {
    ensure!(
        write.iter().any(|written| written == build)
            || !std::fs::symlink_metadata(build).is_ok_and(|m| m.file_type().is_symlink()),
        "{} is a link: a build folder is a folder",
        build.display()
    );
    Ok(())
}

/// [`wrap_as`], checked, its build folders made. `named`: what git's
/// settings name for its folders.
fn wrap_built(
    confinement: &Confinement,
    argv: &[String],
    learning: bool,
    secrets: Secrets,
    files: Files,
    named: link_sandbox_confine::Named,
) -> anyhow::Result<Wrapped> {
    // Resolve the masks only after the protected roots exist. Preparing
    // them here also covers direct module callers that never went through lnk.
    link_settings::execution::prepare()?;
    follow_labels();

    let resolved = matches!(files, Files::Resolved);
    let mut rules = link_sandbox_confine::Rules::opened(confinement, resolved, named)?;
    // The person's labels, beside Link's programs: read by every run that
    // writes one, written by none.
    if let Some(copy) =
        link_untrusted::copy_beside(&link_secretive::process::program()?.canonicalize()?)
        && copy.is_file()
    {
        rules.common.read.push(link_sandbox_confine::resolve(&copy));
    }
    let profile = rules_file(&confinement.name)?;
    let profile = match cfg!(target_os = "macos") {
        true => profile.with_file_name(format!("rules-{}.sb", link_files::random_token()?)),
        false => profile,
    };
    let (proxied, ports) = match &confinement.net {
        // macOS: its rules alone reach its ports.
        Net::Loopback { dir, .. } if cfg!(target_os = "linux") => {
            let exe = link_secretive::process::program()?.canonicalize()?;
            return looped(rules, dir, &profile, &exe, argv);
        }
        Net::Reaching { .. } => {
            let exe = link_secretive::process::program()?.canonicalize()?;
            return reaching(confinement, rules, &profile, &exe, argv);
        }
        Net::Closed | Net::Loopback { .. } | Net::Host { .. } => {
            rules.macos.report_execs = learning;
            return Ok(Wrapped {
                argv: link_sandbox_confine::wrap(&rules, &profile, argv)?,
                env: Default::default(),
            });
        }
        Net::Proxied { proxy, ports } => (proxy, ports),
    };
    let models = route_ports(proxied);
    let exe = link_secretive::process::program()?.canonicalize()?;
    // This program runs inside a proxied sandbox, as Link's own: ssh's
    // ProxyCommand (`connect`) and a page's opener (`BROWSER`).
    if let Some(programs) = &mut rules.common.commands {
        programs.push(link_sandbox_confine::resolve(&exe));
    }
    let way = Proxied {
        name: &confinement.name,
        proxy: proxied,
        ports,
    };
    if cfg!(target_os = "linux") {
        namespaced(&way, rules, &profile, &exe, argv, secrets)
    } else if cfg!(target_os = "macos") {
        let port = proxied.listen.unwrap_or_default();
        // This program, read only, but not its folder: `sandbox connect`
        // runs in the sandbox (ssh's ProxyCommand).
        let mut rules = seatbelted(rules, ports, &models, port);
        rules.common.read.push(link_sandbox_confine::resolve(&exe));
        // Certificate checks, end to end through a proxy that reaches the
        // internet.
        rules.macos.certificates = !proxied.no_internet;
        rules.macos.report_execs = learning;
        let wrapped = link_sandbox_confine::wrap(&rules, &profile, argv)?;
        on_loopback(&way, port, &exe, wrapped, secrets, true)
    } else {
        anyhow::bail!("Link has no sandbox for this OS")
    }
}

/// `argv` with no wall ([`Unwalled`]), as it is, under its proxy on
/// `listen` of this machine's loopback (none: a free port), and what its
/// environment gets: the proxy's address where it's pointed there, and
/// Link's ways out on it. Nothing holds the program to it. Its proxy's
/// secrets in files of Link's settings, as [`wrap`]'s, or with `hand`,
/// handed back as [`wrap_handed`]'s.
pub fn unwalled(unwalled: &Unwalled, argv: &[String], hand: bool) -> anyhow::Result<Handing> {
    ensure!(
        link_sandbox_contract::box_workers::controller()?.is_none(),
        "ordinary-box work requires a sandbox and an unprivileged worker"
    );
    check_name(&unwalled.name)?;
    ensure!(!argv.is_empty(), "nothing to run");
    link_settings::execution::prepare()?;
    follow_labels();
    let proxy = &unwalled.proxy;
    let models = route_ports(proxy);
    check_proxy(proxy, &models)?;
    let port = proxy.listen.unwrap_or_default();
    ensure!(!models.contains(&port), "port {port} is the proxy's own");
    let exe = link_secretive::process::program()?.canonicalize()?;
    let way = Proxied {
        name: &unwalled.name,
        proxy,
        ports: &BTreeSet::new(),
    };
    let secrets = match hand {
        true => Secrets::Handed,
        false => Secrets::Files,
    };
    let wrapped = on_loopback(&way, port, &exe, argv.to_vec(), secrets, unwalled.pointed)?;
    let handed = match hand {
        true => routed::handed_of(&unwalled.name, proxy)?,
        false => Vec::new(),
    };
    Ok(Handing {
        wrapped,
        handed: Handed(handed),
    })
}

/// This machine's ports `proxy`'s routes serve (its model runtimes').
fn route_ports(proxy: &Proxy) -> BTreeSet<u16> {
    proxy
        .routes
        .iter()
        .flat_map(|r| r.ports.iter().copied())
        .collect()
}

/// An error unless `proxy`'s rules are each one it serves: its endpoints
/// free of `reached` (this machine's ports its program reaches), its
/// routes ones it can mount, the tools they name defined here, its
/// upstream, hosts and machines of your network.
fn check_proxy(proxy: &Proxy, reached: &BTreeSet<u16>) -> anyhow::Result<()> {
    for endpoint in &proxy.tcp {
        link_sandbox_contract::net::check_endpoint(endpoint)?;
    }
    link_sandbox_client::confinement::wildcard_ports_free(&proxy.tcp, reached)?;
    link_sandbox_route::check_routes(&proxy.routes)?;
    // Each tool named is one defined here: its rules, outside.
    if let Some(route) = proxy.route("mcp") {
        let tools: link_sandbox_client::routes::Tools = link_sandbox_route::given(&route.given)?;
        for tool in &tools.tools {
            bridges::tools::load(&link_sandbox_proxy::wire::dir()?, tool)?;
        }
    }
    Upstream::parse(&proxy.upstream)?;
    for host in &proxy.hosts {
        link_sandbox_contract::net::check_host(host)?;
    }
    for entry in &proxy.lan {
        link_sandbox_contract::net::check_lan(entry)?;
    }
    // Whoever made the confinement: a cloud's private ranges are its
    // network.
    spec::lan_here(&proxy.lan, spec::on_cloud())
}

/// A sandbox whose only way out is its proxy ([`Net::Proxied`]), or a
/// program with no wall beside its proxy ([`Unwalled`]), its parts at
/// hand.
struct Proxied<'a> {
    /// Its name, its wire's and its proxy's files'.
    name: &'a str,
    proxy: &'a Proxy,
    /// This machine's ports it reaches, but its models'.
    ports: &'a BTreeSet<u16>,
}

/// Safes stay closed by every path. Installed programs may be read but
/// never written, nor may their parents be written to replace either root.
/// Inside a memory service's folder only its writable runtime and its
/// read-only handoff are granted; its records and log stay closed
/// (`link_files::layout::in_memory_runtime`).
fn protected_closed(confinement: &Confinement, hidden: &Path, home: &Path) -> anyhow::Result<()> {
    let boundaries = &link_files::layout::LAYOUT.boundaries;
    let mut safes = vec![
        hidden.join(&boundaries.hidden_safe),
        home.join(&boundaries.home_safe),
    ];
    safes.extend(link_files::layout::system_safes());
    let programs = [
        hidden.join(&boundaries.exec),
        link_files::layout::SystemRoot::Exec.path(),
    ];
    let places = |path: &Path| [path.to_owned(), link_sandbox_confine::resolve(path)];
    let memory = link_files::layout::Hidden::SharedMemory.at(hidden);
    for path in confinement.write.iter().chain(&confinement.read) {
        let write = confinement.write.contains(path);
        for at in places(path) {
            ensure!(
                !at.starts_with(&memory)
                    || link_files::layout::in_memory_runtime(&at, hidden, write),
                "{} is a memory service's record, which no sandbox reaches",
                path.display()
            );
        }
    }
    for safe in &safes {
        for protected in places(safe) {
            for path in confinement.write.iter().chain(&confinement.read) {
                ensure!(
                    places(path).iter().all(|at| !at.starts_with(&protected)),
                    "{} is in Link's settings, which no sandbox reaches",
                    path.display()
                );
            }
        }
    }
    for root in safes.iter().chain(&programs) {
        for protected in places(root) {
            for path in &confinement.write {
                ensure!(
                    places(path)
                        .iter()
                        .all(|at| !at.starts_with(&protected) && !protected.starts_with(at)),
                    "{} reaches or holds Link's settings or installed programs ({}), which no sandbox writes",
                    path.display(),
                    root.display()
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
