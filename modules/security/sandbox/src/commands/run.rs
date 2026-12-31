//! `lnk sandbox run`: a program in a sandbox.

use std::path::{Path, PathBuf};

use link_format::{Done, Out, Path as Shown, Refuser, Report, WithinExt, prose, sentence};
use link_sandbox::cli::{self};
use link_sandbox::opening::Opening;
use link_sandbox::spec::{self};
use link_sandbox_client::Programs;
use link_sandbox_client::Wrapped;
use link_sandbox_contract::owner_network::OwnerNetwork;
use link_sandbox_contract::toolchains::without_given_tools;

use super::scratch::Scratch;
use super::*;

pub(crate) fn run_command(
    out: &mut Out,
    cli::SandboxRunArgs {
        spec,
        upstream,
        yes,
        with_fd,
        commands: command,
    }: cli::SandboxRunArgs,
    fields: link_spec::FieldFlags,
) -> Result<Done, Report> {
    let opening = Opening::of(spec, fields, upstream, yes);
    flagless(&command)?;
    // Refused here, before anything starts, as the proxy and the bridge
    // it starts would refuse them out of sight.
    link_sandbox::settings::read_from(&link_sandbox_proxy::wire::dir()?)?;
    let name = started(&format!("run-{}", std::process::id()))?;
    let with = with_fd.map(read_with).transpose()?;
    let mut opened = opening.opened(&name)?;
    home_itself(
        &opened,
        link_format::cmd!("lnk sandbox run --files.write <folder> -- <command>"),
    )?;
    if let Programs::Only(programs) = &opened.sandbox.commands {
        listed(programs, &command, |refusal, program| {
            let spec = opening.spec.as_deref();
            let policy = &opened.confinement;
            lets_run(refusal, &command[0], program, policy, spec, out.typed())
        })?;
    }
    if let Some(read) = &opened.read {
        asked(out, read, &opened, opening.yes)?;
    }
    let env = match with {
        Some(with) => {
            let home = link_files::try_home_dir()?;
            let path = link_files::absolute_path(&std::env::var_os("PATH").unwrap_or_default());
            let machine = spec::Machine {
                home: &home,
                settings: &link_files::try_installation_dir()?,
                hidden: &link_sandbox_contract::hidden_dirs(),
                spec: opened.read.as_ref().map(|read| read.path.as_path()),
                run_path: &path,
            };
            opened.sandbox.given(with, &machine)?
        }
        None => Default::default(),
    };
    made(&opened.sandbox)?;
    Ok(Done::passed(run(
        out,
        &opened.sandbox,
        &opened.named,
        &command,
        None,
        env,
        None,
    )?))
}

/// What a sandbox started now goes by: `name` and a word of its own, since
/// a specification starts many, and a process's number comes back once it's
/// ended, when what was said of the last one's would hold for the next.
pub(super) fn started(name: &str) -> anyhow::Result<String> {
    let mut own = link_files::random_token().within("naming the sandbox")?;
    own.truncate(link_sandbox::constants::STARTED_CHARS);
    Ok(format!("{name}-{own}"))
}

/// Where a sandbox's calls are logged, stopped and paused, when it isn't
/// under its confinement's own name in this user's settings.
pub(crate) struct Wired {
    pub(crate) name: String,
    pub(crate) dir: std::path::PathBuf,
    /// Where its proxy says what it carried; None: the runtime folder.
    pub(crate) traffic: Option<std::path::PathBuf>,
}

/// Whether variable `name`, given to a run, is one Link's own programs
/// outside the sandbox read too, the desktop session's among them, or are
/// loaded by.
fn for_program_alone(name: &str) -> bool {
    link_sandbox_contract::check_launch_variable(name).is_err()
        || link_sandbox_route::desktop::DESKTOP_VARS.contains(&name)
        || [
            "XAUTHORITY",
            "GLIBC_TUNABLES",
            link_sandbox::constants::SCRATCH_SUFFIX_VAR,
        ]
        .contains(&name)
}

/// Each folder `policy` writes that isn't there, made as it starts, as a
/// build folder is: a grant can't reach a folder that isn't there, so
/// what the program wrote in it would be lost with the run. Its spec's
/// folders were checked as it was read, and resolved through no link: they
/// are checked again here, so none is made for a run that's then refused.
fn made(policy: &spec::Resolved) -> anyhow::Result<()> {
    link_sandbox_confine::never_written(&policy.write).map_err(link_format::refused)?;
    for folder in &policy.write {
        if std::fs::symlink_metadata(folder).is_err() {
            std::fs::create_dir_all(folder).within(format!("making {}", folder.display()))?;
        }
    }
    Ok(())
}

/// `err` as a refusal, where a link in a folder the sandbox writes is why:
/// `typed`, the command that said so, again with that folder's dot files
/// opened. Any other error as it is.
fn unkept(err: anyhow::Error, typed: Option<link_format::Command>) -> Report {
    let Some(link_sandbox_confine::Unkept { link, folders }) = err.downcast_ref() else {
        return err.into();
    };
    let refusal = Report::refusal(
        Refuser::Sandbox,
        sentence!("{} is a link.", Shown::new(link)),
    )
    .why(prose!(
        "Your git, editor and shell run what's there outside the sandbox, so it's kept read only, \
         and the sandbox could point a link elsewhere. A folder or a file in its place is kept."
    ));
    // One kept by name is kept whatever dot files are opened.
    let Some(typed) = typed.filter(|_| !folders.is_empty()) else {
        return refusal;
    };
    let opened = folders.iter().fold(typed, |typed, folder| {
        typed.and_with(
            "--files.write_dot_files {}",
            vec![Shown::new(folder).into()],
        )
    });
    refusal.next(opened, "let the sandbox write them")
}

/// Runs `command` under `policy`, whose spec opens `named`, and its exit
/// status; in `home` (its `HOME` and working folder) when given; `given`, variables its caller
/// gives it (`--with-fd`), under those the sandbox sets; `wire`, where
/// its calls are logged when not in this user's settings by its name.
pub(crate) fn run(
    out: &mut Out,
    policy: &spec::Resolved,
    named: &[PathBuf],
    command: &[String],
    home: Option<&Path>,
    mut given: std::collections::BTreeMap<String, String>,
    wire: Option<&Wired>,
) -> Result<i32, Report> {
    ready(out, home.is_none())?;
    let scratch = Scratch::of(policy).within("making its folder for temporary files")?;
    let policy = match &scratch {
        Some((policy, scratch)) => {
            given.extend(scratch.env());
            policy
        }
        None => policy,
    };
    // Its proxy's secrets are handed to it on a pipe as it starts, never
    // written; it removes any other file it reads, as nothing starts it
    // again.
    let Wrapped { mut argv, env } = link_sandbox::wrap_handing(policy, command)
        .map_err(|err| unkept(err, home.is_none().then(|| out.typed())))?;
    let env = without_given_tools(env, &given);
    // A proxy's line, its command's words as its arguments write them,
    // read back as the wrap wrote it.
    let words = cli::SandboxProxyArgs::default().argv();
    let mut proxied = false;
    if let Some((exe, line)) = argv
        .split_first()
        .filter(|(_, line)| line.starts_with(&words))
    {
        let mut proxy = cli::SandboxProxyArgs::from_argv(line)
            .map_err(|err| anyhow::anyhow!("reading the proxy's line: {err}"))?;
        if let Some(launch) = &proxy.launch {
            link_sandbox::Launch::given(
                launch,
                given
                    .keys()
                    .filter(|name| !for_program_alone(name))
                    .cloned(),
            )?;
        }
        if let Some(wire) = wire {
            proxy.name = Some(wire.name.clone());
            proxy.wire = Some(wire.dir.clone());
            if let Some(traffic) = &wire.traffic {
                proxy.traffic = Some(traffic.clone());
            }
        }
        proxy.delete_routes = true;
        argv = std::iter::once(exe.clone()).chain(proxy.argv()).collect();
        proxied = true;
    }
    // The proxy in front of the program, and the bridges it starts, are
    // Link's: what they read too is carried past them to the program.
    let given: std::collections::BTreeMap<String, String> = given
        .into_iter()
        .filter_map(|(name, value)| match proxied && for_program_alone(&name) {
            // The sandbox's own is set over it, as over any other.
            true if env.contains_key(&name) => None,
            true => Some((format!("{}{name}", link_sandbox_proxy::run::GIVEN), value)),
            false => Some((name, value)),
        })
        .collect();
    let handed = link_sandbox::handed(policy)?;
    // The program writes to this terminal itself.
    let _hand = out.hand_over();
    // The owner's network, carried to the proxy in front of the program
    // in its one variable, since the proxy's own proxy variables point
    // the program at it: the proxy hands it to its tools' servers, and
    // never to the program, which keeps only the certificate authorities
    // it may read ([`OwnerNetwork::sandboxed`]). A login in a proxy's
    // address stays here.
    let owner = OwnerNetwork::here();
    let outside = match proxied {
        true => Some(owner.clone().without_logins().carried()),
        false => None,
    };
    let authorities = owner.sandboxed();
    let elsewhere = match home {
        None => elsewhere(policy, named, command)?,
        Some(_) => None,
    };
    // Only what it keeps and is given: none of this process's secrets.
    let start = |program: &str| {
        let mut child = link_secretive::process::command(program);
        child
            .env_clear()
            .envs(kept(policy))
            .envs(outside.iter().map(|(name, value)| (name, value)))
            .envs(&authorities)
            .envs(&given)
            .envs(&env);
        if let Some(home) = home {
            child.env("HOME", home).current_dir(home);
        }
        if let Some(folder) = elsewhere {
            child.current_dir(folder);
        }
        link_secretive::process::ends_with_parent(&mut child, libc::SIGTERM);
        // It runs the person's program, itself or through the sandbox.
        #[cfg(unix)]
        link_secretive::process::persons_umask(&mut child);
        child
    };
    // Asked to stop, what it runs is killed if it hasn't ended in time, as
    // a proxy in front of it does: one that hangs would never end.
    #[cfg(unix)]
    link_secretive::process::kill_once_asked(link_sandbox_contract::constants::RUN_ENDS);
    // Its dot files' placeholders, where nothing is handed on: held here,
    // and bubblewrap started from here, as `sandbox placeholders` in
    // front of it would, with no process of its own between.
    let exe = link_secretive::process::program()
        .and_then(|e| e.canonicalize())
        .ok();
    if handed.is_empty()
        && let Some(args) = exe
            .as_deref()
            .and_then(|exe| link_sandbox_confine::linux::mounts::stage(exe, &argv))
    {
        let code = link_sandbox_confine::linux::mounts::held(
            placeholders_of(args)?,
            start,
            link_secretive::process::Terminal::Reaches,
        );
        clean_up(policy);
        return Ok(code?);
    }
    let mut child = start(&argv[0]);
    child.args(&argv[1..]).envs(told(&argv[0]));
    // macOS: a session of its own where it doesn't own the terminal, so
    // it never types into it.
    link_sandbox_proxy::run::own_session(&mut child);
    link_secretive::process::hand_to(
        &mut child,
        handed.iter().map(|(name, secret)| (name.as_str(), secret)),
    );
    // Stopped (a job cancelled, its services ended), it waits on what it
    // runs, then cleans up as at any end.
    let status = link_secretive::process::adopt_children()
        .and_then(|()| child.spawn())
        .and_then(|mut child| {
            #[cfg(unix)]
            link_secretive::process::stand_in_front(
                child.id(),
                link_secretive::process::Terminal::Reaches,
            );
            let status = child.wait();
            let cleaned =
                link_secretive::process::end_left(link_sandbox_contract::constants::BUBBLEWRAP);
            if status.is_err() {
                link_format::Reported::reported(cleaned, "end the sandbox's adopted processes");
            } else {
                cleaned?;
            }
            status
        })
        .within(format!("running {}", argv[0]));
    clean_up(policy);
    let status = status?;
    part_failed(status, command)?;
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return Ok(128 + signal);
    }
    Ok(status.code().unwrap_or(1))
}

/// The folder a run or a watch of `command` starts in instead of this one
/// ([`starts_elsewhere`]). None on Linux, whose sandbox starts it in its own
/// home folder.
pub(super) fn elsewhere(
    policy: &link_sandbox_client::Confinement,
    named: &[PathBuf],
    command: &[String],
) -> anyhow::Result<Option<&'static Path>> {
    if !cfg!(target_os = "macos") {
        return Ok(None);
    }
    let here = std::env::current_dir().within("finding this folder")?;
    Ok(starts_elsewhere(policy, named, &here, command))
}

/// Where a Mac starts `command` when it can't open `here`, the folder it's
/// run from: `/`, which every sandbox there reads and none writes. Left in
/// `here`, a shell and Python fail before they do anything, since each reads
/// the folder it starts in. None where `policy` opens `here`, or its spec
/// names something in it (`named`), and a path from it still means
/// something: what a toolchain or a program opens there, no one typed.
fn starts_elsewhere(
    policy: &link_sandbox_client::Confinement,
    named: &[PathBuf],
    here: &Path,
    command: &[String],
) -> Option<&'static Path> {
    let from_here = command
        .first()
        .is_some_and(|program| program.contains('/') && !program.starts_with('/'));
    let programs = match &policy.commands {
        Programs::Only(programs) => programs.as_slice(),
        _ => &[],
    };
    let opened = policy
        .read
        .iter()
        .chain(&policy.write)
        .chain(&policy.builds)
        .chain(policy.variables.values())
        .chain(programs)
        .any(|path| here.starts_with(path))
        || named.iter().any(|path| path.starts_with(here));
    // Its temporary files, under a prefix of theirs in `/tmp`.
    let temporary = policy.tmp_prefix.is_some() && here.starts_with("/private/tmp");
    let shared = link_sandbox_client::socket_folders();
    let systems = link_sandbox_client::SYSTEM_FOLDERS
        .iter()
        .any(|folder| here.starts_with(folder))
        && !shared.iter().any(|folder| here.starts_with(folder));
    (!from_here && !opened && !policy.read_home && !temporary && !systems).then(|| Path::new("/"))
}

/// The variable that tells `program`, where it's a part of this one around
/// the sandbox (its proxy), to leave why it failed for this run, which has
/// your settings and so keeps the record. None for any other program.
pub(super) fn told(program: &str) -> Option<(String, String)> {
    let own = link_secretive::process::program().and_then(|exe| exe.canonicalize());
    let records = link_settings::output::records()
        .filter(|_| own.is_ok_and(|own| own == Path::new(program)))?;
    let folder = link_format::inner::folder(&records);
    Some((link_format::INNER.into(), folder.display().to_string()))
}

/// This run's failure when what ended with `status` was a part of this
/// program around the sandbox, which left why ([`told`]): `command`'s own
/// failure leaves nothing, and stays its exit status.
pub(super) fn part_failed(
    status: std::process::ExitStatus,
    command: &[String],
) -> Result<(), Report> {
    if status.success() {
        return Ok(());
    }
    let program = command.first().map_or("the command", String::as_str);
    let failed =
        link_format::child_failed(status, anyhow::anyhow!("running {program} in the sandbox"));
    match failed
        .chain()
        .any(|cause| cause.is::<link_format::inner::Inner>())
    {
        true => Err(failed.into()),
        false => Ok(()),
    }
}

/// A program's exit status as a shell gives it: its code, or 128 and
/// the signal that ended it.
/// The placeholder stage `lnk-sandbox placeholders` is given.
pub(crate) fn placeholders(
    given: cli::SandboxPlaceholdersArgs,
) -> link_sandbox_confine::linux::mounts::Placeholders {
    link_sandbox_confine::linux::mounts::Placeholders {
        dir: given.dir,
        paths: given.paths,
        command: given.command,
    }
}

/// The placeholder stage this program wrote for itself to run
/// (`args`, after its `placeholders`), read as its command line is.
fn placeholders_of(
    args: &[String],
) -> anyhow::Result<link_sandbox_confine::linux::mounts::Placeholders> {
    let line = ["lnk-sandbox", "placeholders"]
        .into_iter()
        .map(std::ffi::OsString::from)
        .chain(args.iter().map(std::ffi::OsString::from));
    match link_sandbox::cli::parse_from(line)?.command.command {
        cli::Command::SandboxPlaceholders(given) => Ok(placeholders(given)),
        _ => anyhow::bail!("not the placeholder stage"),
    }
}

pub(crate) fn exit_code(status: std::process::ExitStatus) -> i32 {
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return 128 + signal;
    }
    status.code().unwrap_or(1)
}

#[cfg(test)]
mod tests {
    /// No two starts of one name go by the same, so a pause of one that
    /// ended never holds for another.
    #[test]
    fn each_start_has_a_name_of_its_own() {
        let [one, two] = [(); 2].map(|()| super::started("run-42").unwrap());
        assert!(one != two && one.starts_with("run-42-"), "{one} {two}");
        link_sandbox::check_name(&one).unwrap();
    }

    /// What Link's own programs outside the sandbox read, or are loaded
    /// by, is the program's alone when a run is given it.
    #[test]
    fn what_links_own_programs_read_is_for_the_program_alone() {
        for name in ["DISPLAY", "WAYLAND_DISPLAY", "XDG_RUNTIME_DIR"]
            .into_iter()
            .chain(["DBUS_SESSION_BUS_ADDRESS", "XAUTHORITY", "GLIBC_TUNABLES"])
        {
            assert!(super::for_program_alone(name), "{name}");
        }
        assert!(!super::for_program_alone("DATABASE_URL"));
    }

    /// A Mac's run starts in `/` only from a folder it can open nothing in:
    /// anywhere else a path it's given from there still leads somewhere.
    #[test]
    fn a_run_starts_elsewhere_only_from_a_folder_it_opens_nothing_in() {
        use link_sandbox_client::{At, Confinement, Way};
        use std::path::{Path, PathBuf};
        let paths = |paths: &[&str]| paths.iter().map(PathBuf::from).collect::<Vec<_>>();
        let named = |policy: &Confinement, named: &[&str], here: &str, program: &str| {
            let command = [program.to_string()];
            super::starts_elsewhere(policy, &paths(named), Path::new(here), &command)
        };
        let elsewhere =
            |policy: &Confinement, here: &str, program: &str| named(policy, &[], here, program);
        let none = || {
            let at = At {
                name: "x",
                dir: Path::new("/specs"),
                home: Path::new("/Users/me"),
                account: None,
                path: None,
                way: Way::Proxy(Default::default()),
            };
            let mut policy = Confinement::of(&Default::default(), at).unwrap();
            policy.commands = super::Programs::Only(paths(&["/bin/sh"]));
            policy
        };
        let temporary = "/private/var/folders/ab/cd/T/tmp.x";
        for here in ["/Users/me/code", temporary] {
            assert_eq!(
                elsewhere(&none(), here, "sh"),
                Some(Path::new("/")),
                "{here}"
            );
        }
        // A folder the system's own rules read, and a program in this one.
        assert_eq!(elsewhere(&none(), "/usr/share", "sh"), None);
        assert_eq!(elsewhere(&none(), "/Users/me/code", "./tool"), None);
        // Itself, and one above it.
        for opened in ["/Users/me/code", "/Users/me"] {
            let [mut read, mut write] = [(); 2].map(|()| none());
            read.read = paths(&[opened]);
            write.write = paths(&[opened]);
            for policy in [read, write] {
                assert_eq!(elsewhere(&policy, "/Users/me/code", "sh"), None, "{opened}");
            }
        }
        // A file in it that its spec names, never what a toolchain reads.
        let mut inside = none();
        inside.read = paths(&["/Users/me/.cargo/bin"]);
        inside.commands = super::Programs::Only(paths(&["/Users/me/.cargo/bin/cargo"]));
        let root = Some(Path::new("/"));
        assert_eq!(elsewhere(&inside, "/Users/me", "sh"), root);
        let notes = ["/Users/me/notes"];
        assert_eq!(named(&inside, &notes, "/Users/me", "sh"), None);
        let mut beside = none();
        beside.read = paths(&["/Users/me/codes"]);
        assert!(elsewhere(&beside, "/Users/me/code", "sh").is_some());
    }
}
