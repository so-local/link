//! `lnk-sandbox`: the sandbox module's commands. `lnk` runs it for `lnk
//! sandbox ...`.

use link_format::{Done, Out, Report, WithinExt};
use link_sandbox::cli::{self, Command};

mod commands;

fn main() -> std::process::ExitCode {
    // Safe to hold a secret before anything else: no core dump, no other
    // process of this user reading it.
    link_secretive::process::guard();
    link_core::saved::own(&[
        link_sandbox::settings::saved,
        link_sandbox::bridges::tools::saved,
        link_sandbox_client::grants::saved,
        commands::stop::saved,
        link_spec::saved_seen,
    ]);
    link_core::describe_component!(link_sandbox_contract::Spec);
    let invoked = cli::parse();
    link_format::run_with(output_machine(&invoked), |out| try_main(out, invoked))
}

/// How this machine shows a run and where its failure's record goes. A
/// part of a wrapped command ([`cli::wrapped`]) is given neither, since it
/// would find both through its program's `HOME`: its errors still render.
fn output_machine(invoked: &cli::Invoked) -> link_format::Machine {
    let wrapped = match invoked {
        cli::Invoked::Page(_) => true,
        cli::Invoked::Command(parsed) => parsed.words.first().is_some_and(|w| cli::wrapped(w)),
    };
    match wrapped {
        true => link_format::Machine::default(),
        false => link_settings::output::machine(),
    }
}

fn try_main(out: &mut Out, invoked: cli::Invoked) -> Result<Done, Report> {
    let parsed = match invoked {
        cli::Invoked::Page(page) => {
            link_sandbox::bridges::open::request(&page)?;
            return Ok(Done::shown());
        }
        cli::Invoked::Command(parsed) => *parsed,
    };
    let fields = parsed.fields;
    match parsed.command.command {
        Command::Answer(question) => {
            commands::log::answer(&question)?;
            Ok(Done::shown())
        }
        Command::SandboxRun(given) => commands::run::run_command(out, given, fields),
        Command::SandboxLearn(given) => commands::learn::learn_command(out, given, fields),
        Command::SpecShow(show) => commands::spec::show(out, &show, fields),
        Command::ToolAdd(given) => {
            commands::tool::tool(out, commands::tool::ToolCommand::Add(given))
        }
        Command::ToolList(given) => {
            commands::tool::tool(out, commands::tool::ToolCommand::List(given))
        }
        Command::ToolCallList(given) => {
            commands::tool::tool(out, commands::tool::ToolCommand::Calls(given))
        }
        Command::ToolRemove(given) => {
            commands::tool::tool(out, commands::tool::ToolCommand::Remove(given))
        }
        Command::QuestionList(given) => commands::asks::asks(out, given),
        Command::SandboxAnswer(given) => commands::asks::answer(given),
        Command::SandboxEnter(entered) => commands::enter::enter(out, entered),
        Command::SandboxCheck(given) => commands::check::check_command(out, given, fields),
        Command::PermissionList(_) => commands::permissions::permissions(out),
        Command::LogShow(given) => commands::log::log_command(out, given),
        Command::SandboxStop(given) => commands::stop::stop(out, given.name),
        Command::SandboxStart(given) => commands::stop::start(out, given.name),
        Command::SandboxOnStop(given) => commands::stop::on_stop(&given.name, &given.args),
        Command::SandboxShow(given) => commands::log::show(out, given),
        Command::SandboxList(given) => commands::stop::list(out, given),
        Command::SandboxPlaceholders(given) => Ok(Done::passed(
            link_sandbox_confine::linux::mounts::run(commands::run::placeholders(given))?,
        )),
        Command::SandboxDescribe(_) => commands::opening::describe(out),
        Command::SandboxWrap(_) => commands::proxy::wrap(out),
        Command::SandboxProxy(given) => commands::proxy::proxy(given),
        Command::SandboxBridge(given) => {
            commands::proxy::bridge(link_sandbox_route::bridge::Started {
                socket: given.socket,
                keys: given.keys,
                settings: given.settings,
                runtime: given.runtime,
            })
        }
        Command::SandboxConfine(given) => commands::confine::confine(given),
        Command::SandboxWorker(given) => commands::confine::worker(given),
        Command::SandboxWorkers(given) => {
            #[cfg(target_os = "linux")]
            {
                commands::workers::workers(out, given)?;
                Ok(Done::shown())
            }
            #[cfg(not(target_os = "linux"))]
            {
                let _ = given;
                Err(anyhow::anyhow!("worker identities are Linux's").into())
            }
        }
        Command::SandboxCover(_) => {
            #[cfg(target_os = "linux")]
            {
                link_sandbox_confine::linux::covers::run()?;
                Ok(Done::shown())
            }
            #[cfg(not(target_os = "linux"))]
            Err(anyhow::anyhow!("only a sandbox on Linux is covered again").into())
        }
        Command::SandboxDnsSocket(given) => commands::proxy::dns_socket(given.pid, given.fd),
        Command::SandboxRefusals(given) => Ok(Done::passed(commands::run::exit_code(
            link_sandbox_confine::here()?.refusals(&given.exec, &given.argv)?,
        ))),
        Command::SandboxTryExec(given) => commands::check::try_exec_command(given),
        Command::SandboxLookup(given) => commands::proxy::lookup_command(given),
        Command::SandboxProxyInside(given) => commands::proxy::proxy_inside(given),
        Command::SandboxLoopback(given) => commands::proxy::loopback(given),
        Command::SandboxMcpRemote(given) => {
            // Its errors are its log's, which whoever started it keeps.
            link_format::daemon::logs();
            commands::proxy::runtime()
                .within("starting a runtime")?
                .block_on(link_sandbox::bridges::remote::bridge(&given.url))?;
            Ok(Done::shown())
        }
        Command::SandboxMcpShared(given) => commands::tool::mcp_shared(given),
        Command::SandboxMcpNamespace(given) => {
            link_format::daemon::keeps_running();
            commands::proxy::runtime()
                .within("starting a runtime")?
                .block_on(link_sandbox::bridges::tools::namespace::serve(
                    &given.file,
                    given.by,
                    given.held,
                    given.vouches,
                ))?;
            Ok(Done::shown())
        }
        Command::SandboxConnect(given) => commands::proxy::connect(given),
    }
}

#[cfg(test)]
mod tests {
    /// The boot service reaps with a command line the worker program takes.
    /// The service is a systemd unit, so the test is Linux's alone.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_reap_service_runs_a_command_the_program_takes() {
        let unit = super::commands::workers::reap_unit(std::path::Path::new(
            "/usr/local/lib/lnk/lnk-sandbox",
        ));
        let exec = unit
            .lines()
            .find_map(|l| l.strip_prefix("ExecStart="))
            .unwrap();
        let words: Vec<std::ffi::OsString> = exec.split(' ').map(Into::into).collect();
        let parsed = link_sandbox::cli::parse_from(words).unwrap();
        let link_sandbox::cli::Command::SandboxWorkers(workers) = parsed.command.command else {
            panic!("expected workers: {exec}");
        };
        assert!(workers.reap, "{exec}");
    }

    use super::*;
    use crate::commands::*;
    use clap::CommandFactory;
    use link_sandbox::opening::Opening;
    use link_sandbox::spec::Spec;
    use link_sandbox_client::{Confinement, Net};
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    #[test]
    fn the_cli_is_consistent() {
        cli::Cli::command().debug_assert();
        // A command renamed is renamed among a wrapped command's parts.
        for part in cli::WRAPPED {
            assert!(
                cli::Cli::command().find_subcommand(part).is_some(),
                "{part}"
            );
        }
    }

    /// The commands that run with the owner's own `HOME`: what a person
    /// types, and what Local Link starts beside a sandbox, never around
    /// one.
    const OWNERS: &[&str] = &[
        "answer",
        "bridge",
        "check",
        "describe",
        "enter",
        "learn",
        "list",
        "log",
        "mcp-namespace",
        "mcp-shared",
        "on-stop",
        "permission",
        "question",
        "run",
        "show",
        "spec",
        "start",
        "stop",
        "tool",
        "tool-call",
        "workers",
        "wrap",
    ];

    /// A new command says whose `HOME` it runs with: one that is part of a
    /// wrapped command and isn't listed as such would find its settings and
    /// its records' folder through a folder an agent writes.
    #[test]
    fn every_command_is_a_wrapped_commands_part_or_the_owners() {
        let cli = cli::Cli::command();
        let words: Vec<_> = cli.get_subcommands().map(|c| c.get_name()).collect();
        for word in &words {
            assert!(
                cli::wrapped(word) != OWNERS.contains(word),
                "{word}: list it in `cli::WRAPPED` if `wrap` puts it around a program, else here"
            );
        }
        for word in OWNERS {
            assert!(words.contains(word), "{word} isn't a command");
        }
    }

    /// A spec with every key, but its OS tables.
    const FULL: &str = r#"
name = "all"
version = 1
[files]
write = ["~/w"]
read = ["~/r"]
write_dot_files = ["~/w"]
hide = ["~/w/s"]
[network]
mode = "proxy"
[internet]
hosts = ["*"]
tcp = ["a.com:22"]
per_minute = 60
[lan]
hosts = ["nas.local"]
[localhost]
ports = [8080]
models = [11434]
[tools]
names = ["gh"]
[browser]
hosts = ["*"]
[commands]
allow = ["sh"]
developer_tools = true
"#;

    /// `lnk sandbox run` as `args` give it (`lnk sandbox run` first), read
    /// by the program's own entry: what it opens, and its command.
    fn run_of(args: &[&str]) -> (Opening, Vec<String>) {
        let (_, rest) = args.split_at(3);
        let line = ["lnk-sandbox", "run"]
            .iter()
            .chain(rest)
            .map(std::ffi::OsString::from);
        let parsed = cli::parse_from(line).unwrap();
        let Command::SandboxRun(run) = parsed.command.command else {
            panic!("not run");
        };
        let opening = Opening::of(run.spec, parsed.fields, run.upstream, run.yes);
        (opening, run.commands)
    }

    /// Every key of a spec is a field flag, its key path: a file and its
    /// flags make the same spec.
    #[test]
    fn every_key_of_a_spec_is_a_field_flag() {
        let file: Spec = link_spec::parse(FULL).unwrap();
        let value = toml::Value::try_from(&file).unwrap();
        let mut args = vec!["lnk", "sandbox", "run"];
        let flags: Vec<String> = link_spec::flags_of(&file).unwrap();
        args.extend(flags.iter().map(String::as_str));
        args.extend(["--", "sh"]);
        let (opening, _) = run_of(&args);
        let given = link_spec::over(&Spec::default(), &opening.fields).unwrap();
        assert_eq!(toml::Value::try_from(&given).unwrap(), value);
    }

    #[test]
    fn flags_write_a_spec_and_a_file_takes_them_over_it() {
        let (opening, _) = run_of(&[
            "lnk",
            "sandbox",
            "run",
            "--files.write",
            "work",
            "--internet.hosts",
            "a.com",
            "--files.hide",
            "~/x",
            "--",
            "bash",
        ]);
        let spec = opening.flags_spec().unwrap();
        let files = spec.files.unwrap();
        assert!(Path::new(&files.write.unwrap()[0]).is_absolute());
        assert_eq!(files.hide.unwrap(), ["~/x"]);
        assert_eq!(spec.internet.unwrap().hosts.unwrap(), ["a.com"]);
    }

    #[test]
    fn a_flags_path_may_climb_but_the_spec_it_writes_never_does() {
        assert_eq!(
            link_sandbox_confine::lexical(Path::new("/a/b/../c/./d")),
            Path::new("/a/c/d")
        );
        assert_eq!(
            link_sandbox_confine::lexical(Path::new("/../x")),
            Path::new("/x")
        );
        let (opening, _) = run_of(&[
            "lnk",
            "sandbox",
            "run",
            "--files.write",
            "../x",
            "--files.read",
            "~/a/../b",
            "--",
            "sh",
        ]);
        let files = opening.flags_spec().unwrap().files.unwrap();
        let write = files.write.unwrap();
        let above = std::env::current_dir().unwrap().parent().unwrap().join("x");
        assert_eq!(Path::new(&write[0]), above);
        let read = files.read.unwrap();
        assert_eq!(Path::new(&read[0]), link_files::home_dir().join("b"));
        // What the spec's paths are read as takes them.
        let home = link_files::home_dir();
        for path in write.iter().chain(&read) {
            link_spec::path(Path::new(path), Path::new("/"), &home).unwrap();
        }
    }

    /// The sandbox `lnk sandbox run` makes of `flags`.
    fn run_sandbox(flags: &[&str]) -> Confinement {
        let args: Vec<&str> = ["lnk", "sandbox", "run"]
            .into_iter()
            .chain(flags.iter().copied())
            .chain(["--", "sh"])
            .collect();
        let (opening, _) = run_of(&args);
        link_secretive::Duplicate::duplicate(&*opening.opened("same").unwrap().sandbox)
    }

    /// What each flag opens: `--internet.hosts` the internet through the
    /// proxy, `--files.read ~` the home, `--browser.hosts` pages.
    #[test]
    fn each_flag_opens_what_it_names() {
        let proxied = |flags: &[&str]| match run_sandbox(flags).net {
            Net::Proxied { proxy, ports } => {
                let open = proxy.pages().is_some();
                (proxy, ports, open)
            }
            other => panic!("{flags:?}: {other:?}"),
        };
        let (proxy, ports, open) = proxied(&["--internet.hosts", "*"]);
        assert!(proxy.hosts.is_empty() && !proxy.no_internet && ports.is_empty() && !open);
        let (proxy, ..) = proxied(&["--internet.hosts", "a.com", "--internet.hosts", "*.b.com"]);
        assert_eq!(proxy.hosts, ["a.com", "*.b.com"]);
        let (proxy, ..) = proxied(&[
            "--internet.hosts",
            "*",
            "--internet.tcp",
            "a.com:22",
            "--internet.per_minute",
            "60",
        ]);
        assert_eq!(
            (proxy.tcp, proxy.per_minute),
            (vec!["a.com:22".into()], Some(60))
        );
        let (proxy, ports, _) = proxied(&[
            "--internet.hosts",
            "*",
            "--tools.names",
            "gh",
            "--localhost.models",
            "11434",
            "--localhost.ports",
            "8080",
        ]);
        assert_eq!(proxy.tools(), ["gh"]);
        assert_eq!(proxy.models(), BTreeSet::from([11434]));
        assert_eq!(ports, BTreeSet::from([8080]));
        let (proxy, _, open) = proxied(&["--internet.hosts", "a.com", "--browser.hosts", "a.com"]);
        assert!(open && proxy.pages().unwrap() == ["a.com"]);
        let (proxy, _, open) = proxied(&["--internet.hosts", "*", "--browser.hosts", "*"]);
        assert!(open && proxy.pages().unwrap() == ["*"]);
        let (w, h) = ("/nowhere/work", "/nowhere/work/secrets");
        let home = run_sandbox(&["--files.read", "~", "--files.write", w, "--files.hide", h]);
        assert!(home.read_home && home.read.is_empty() && home.net == Net::Closed);
        assert_eq!(home.write, [PathBuf::from(w)]);
        assert!(home.hide.contains(&PathBuf::from(h)));
        // The network as it is: its own mode, every localhost port with it,
        // and refused on a cloud's machine, where it's the cloud's network.
        let host = ["lnk", "sandbox", "run", "--network.mode", "host"];
        let host = [&host[..], &["--internet.hosts", "*", "--", "sh"]].concat();
        let (opening, _) = run_of(&host);
        match link_sandbox_proxy::lan::on_cloud() {
            false => assert!(matches!(
                opening.opened("same").unwrap().sandbox.net,
                Net::Host {
                    localhost: false,
                    ..
                }
            )),
            true => {
                let err = format!("{:#}", opening.opened("same").err().unwrap());
                assert!(err.contains("isn't taken on a cloud's machine"), "{err}");
            }
        }
    }

    #[test]
    fn a_run_is_refused_before_it_starts_unless_its_program_is_listed() {
        let sh = link_sandbox_confine::resolve(
            &link_files::find_program("sh", &std::env::var_os("PATH").unwrap()).unwrap(),
        );
        assert!(
            listed(
                std::slice::from_ref(&sh),
                &["sh".into()],
                |_, _| unreachable!()
            )
            .is_ok()
        );
        let err = listed(&[sh], &["ls".into()], |refusal, _| refusal).unwrap_err();
        let headline = err.headline.to_string();
        assert!(headline.contains("isn't one of the programs"), "{headline}");
    }

    /// What isn't listed is named with what lets it run: the toolchain that
    /// has it, with or without a specification; another folder, where the
    /// sandbox writes its own; else a run that learns it.
    #[test]
    fn a_program_that_isnt_listed_is_named_with_what_lets_it_run() {
        let policy = run_sandbox(&["--files.write", "/nowhere/work"]);
        let lets = |command: &str, program: &Path, spec: Option<&str>| {
            let typed = link_format::cmd!("lnk sandbox run --files.write . -- x");
            let program = link_sandbox_confine::resolve(program);
            let refusal = Report::error("No.".into());
            let spec = spec.map(Path::new);
            lets_run(refusal, command, &program, &policy, spec, typed)
        };
        let next = |report: Report| report.next.0[0].command.text();
        let sh = link_files::find_program("sh", &std::env::var_os("PATH").unwrap()).unwrap();
        let shell = "lnk sandbox run --files.write . --commands.toolchains shell -- x";
        for spec in [None, Some("app.toml")] {
            assert_eq!(next(lets("sh", &sh, spec)), shell);
            assert_eq!(next(lets(sh.to_str().unwrap(), &sh, spec)), shell);
        }
        // Another file of that name isn't what a toolchain grants.
        let own = Path::new("/nowhere/sh");
        let learn = |spec| next(lets("/nowhere/sh", own, spec));
        assert_eq!(learn(None), "lnk sandbox learn -- /nowhere/sh");
        assert_eq!(
            learn(Some("app.toml")),
            "lnk sandbox learn --spec app.toml -- /nowhere/sh"
        );
        let built = lets("./sh", Path::new("/nowhere/work/sh"), None);
        assert!(built.next.0.is_empty());
        let why = built.why.as_ref().unwrap().to_string();
        assert!(why.contains("the toolchain that compiles it"), "{why}");
    }

    /// What a person asked a sandbox to run or open, and it won't, is theirs
    /// to change, never a fault of Link's to report.
    #[test]
    fn a_grant_that_cant_be_made_is_a_refusal_not_a_fault() {
        let temp = link_test_kit::TempDir::new("not-granted");
        let folder = temp.canonicalize().unwrap();
        let work = folder.join("work");
        std::fs::create_dir(&work).unwrap();
        let program = work.join("hello");
        link_test_kit::write_program(&program, "#!/bin/sh\n").unwrap();
        let [folder, work, program] = [&folder, &work, &program].map(|at| at.to_str().unwrap());
        for (allow, says) in [
            (program, "so it could replace it: what's built there runs"),
            (work, "it could put a program there: what's built there"),
            (folder, "name each program instead"),
            ("no-such-program", "not found"),
        ] {
            let line = ["lnk", "sandbox", "run", "--files.write", work];
            let (opening, _) =
                run_of(&[&line[..], &["--commands.allow", allow, "--", "sh"]].concat());
            let report = Report::from(opening.opened("same").err().unwrap());
            let said = report.headline.to_string();
            assert!(said.contains(says), "{said}");
            assert_eq!(report.exit, link_format::Exit::Usage, "{said}");
        }
    }

    #[test]
    fn flags_make_a_sandbox_of_absolute_paths() {
        let (opening, command) = run_of(&[
            "lnk",
            "sandbox",
            "run",
            "--files.write",
            "work",
            "--internet.hosts",
            "*",
            "--localhost.ports",
            "11434",
            "--",
            "bash",
            "-l",
        ]);
        assert_eq!(command, ["bash", "-l"]);
        let sandbox = opening.opened("run-1").unwrap().sandbox;
        assert!(sandbox.write[0].is_absolute() && sandbox.write[0].ends_with("work"));
        let Net::Proxied { proxy, ports, .. } = &sandbox.net else {
            panic!("{:?}", sandbox.net)
        };
        assert!(!proxy.no_internet && proxy.hosts.is_empty());
        assert_eq!(ports, &BTreeSet::from([11434]));
        assert_eq!(sandbox.hide, link_sandbox_contract::hidden_dirs());
        let (_, command) = run_of(&["lnk", "sandbox", "run", "--allow", "root", "--", "x"]);
        assert!(flagless(&command).is_err());
    }
}

#[cfg(test)]
link_test_kit::program!(unit);
