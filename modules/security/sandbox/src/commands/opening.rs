//! What a command opens a sandbox from: its spec and flags, made one confinement, and what it asks first.

use std::path::{Path, PathBuf};

use anyhow::ensure;
use link_format::{
    Foreign, Note, Out, Path as Shown, Question, Refuser, Report, Table, WithinExt, cmd, prose,
    sentence,
};
use link_sandbox::opening::Opening;
use link_sandbox::spec::{self, Spec};
use link_sandbox_client::Wrap;
use link_sandbox_client::{At, Confinement, Programs, ProxyAt, Way};
use link_secretive::Duplicate;

/// A sandbox as its spec and flags make it.
pub(crate) struct Opened {
    /// What it runs in: its spec's, with what every sandbox hides and its
    /// programs found.
    pub(crate) sandbox: spec::Resolved,
    /// The spec's file, when it's from one.
    pub(crate) read: Option<link_spec::Read<Spec>>,
    /// What it opens, as its spec says: without what every sandbox hides.
    pub(crate) confinement: spec::Resolved,
    /// The files and folders its spec names to read or write, through every
    /// link: none of what its toolchains and programs open.
    pub(crate) named: Vec<PathBuf>,
}

/// What `lnk sandbox`'s flags open: the spec and confinement they make.
pub(crate) trait Makes {
    fn flags_spec(&self) -> anyhow::Result<Spec>;
    fn spec(&self) -> anyhow::Result<(Spec, Option<link_spec::Read<Spec>>)>;
    fn opened(&self, name: &str) -> anyhow::Result<Opened>;
}

/// Flag path `p` as a spec holds it: absolute (from `here`, but `~`)
/// with no `..`. Refused from `/`, where a tool's server runs: a tool
/// written for its own folder (`--write .`) would mean the whole machine.
pub(crate) fn flag_path(p: &Path, here: &Path) -> anyhow::Result<String> {
    let text = p.to_string_lossy();
    let climbs = p.components().any(|c| c == std::path::Component::ParentDir);
    if (text == "~" || text.starts_with("~/")) && !climbs {
        return Ok(text.into_owned());
    }
    let abs = match text.strip_prefix("~/") {
        Some(rest) => link_files::try_home_dir()?.join(rest),
        None => {
            ensure!(
                p.is_absolute() || here != Path::new("/"),
                "{}: a path from /, where a tool's server runs: give it in full",
                p.display()
            );
            here.join(p)
        }
    };
    Ok(link_sandbox_confine::lexical(&abs).display().to_string())
}

impl Makes for Opening {
    /// The spec the field flags write, on this OS: their paths absolute
    /// (from this folder, but `~`) with no `..`, which a spec's file
    /// can't have. Flags aren't checked as a spec's file is: a path from
    /// `/` is refused ([`flag_path`]), and `/` itself, as any folder
    /// holding Link's settings, by the wrap.
    fn flags_spec(&self) -> anyhow::Result<Spec> {
        let here = std::env::current_dir().within("finding this folder")?;
        let mut spec = link_spec::over(&Spec::default(), &self.fields)?.on(spec::Os::here())?;
        if let Some(files) = &mut spec.files {
            for list in [
                &mut files.write,
                &mut files.read,
                &mut files.keep,
                &mut files.hide,
                &mut files.write_dot_files,
            ]
            .into_iter()
            .flatten()
            {
                *list = list
                    .iter()
                    .map(|p| flag_path(Path::new(p), &here))
                    .collect::<anyhow::Result<_>>()?;
            }
        }
        Ok(spec)
    }

    /// The spec these make on this OS: the file's (if any) with the
    /// flags over it, and the file read.
    fn spec(&self) -> anyhow::Result<(Spec, Option<link_spec::Read<Spec>>)> {
        let os = spec::Os::here();
        let read = self
            .spec
            .as_deref()
            .map(link_spec::read_spec::<Spec>)
            .transpose()?;
        let file = match &read {
            Some(read) => read.spec.on(os)?,
            None => Spec::default(),
        };
        let flags = self.flags_spec()?;
        Ok((file.with(&flags), read))
    }

    /// The sandbox these make, named `name`, every refusal checked.
    fn opened(&self, name: &str) -> anyhow::Result<Opened> {
        let (spec, read) = self.spec()?;
        let home = link_files::try_home_dir()?;
        // The account's own home, where its tools are, when HOME is an
        // agent's or a test's.
        let account =
            link_machine::machine::account_home().map(|home| home.canonicalize().unwrap_or(home));
        let dir = match &read {
            Some(read) => read.dir.clone(),
            None => std::env::current_dir()?,
        };
        // A file may be anyone's: what it opens is checked whole. Flags
        // alone are this user's, or Link's own (an agent's memory, in its
        // folder); Link's settings stay closed to both.
        let path = link_files::absolute_path(&std::env::var_os("PATH").unwrap_or_default());
        let way = Way::Proxy(ProxyAt {
            upstream: self.upstream.clone(),
            dir: link_sandbox::run_proxy_dir()?,
            ..Default::default()
        });
        // What it asks for and can't have is the asker's to change.
        let confinement = Confinement::of(
            &spec,
            At {
                name,
                dir: &dir,
                home: &home,
                account: account.as_deref(),
                path: Some(&path),
                way,
            },
        )
        .and_then(spec::Resolved::new)
        .map_err(link_format::refused)?;
        // An agent's tool types no more than a file may ask for.
        let by_tool = link_sandbox_contract::run_by_an_agents_tool();
        if read.is_some() || by_tool {
            let checked = spec::check(
                &confinement,
                &spec::Machine {
                    home: &home,
                    settings: &link_files::try_installation_dir()?,
                    hidden: &link_sandbox_contract::hidden_dirs(),
                    spec: read.as_ref().map(|read| read.path.as_path()),
                    run_path: &path,
                },
            );
            match checked {
                Err(why) if by_tool => return Err(for_the_owner(why)),
                checked => checked?,
            }
        }
        spec::network_here(&confinement, spec::on_cloud())?;
        let mut sandbox = confinement.duplicate();
        sandbox.set_programs(spec::programs(
            &confinement,
            &link_sandbox_confine::programs::temp_folders(),
        )?);
        sandbox.hide_more(link_sandbox_contract::hidden_dirs());
        let files = spec.files.iter();
        let named = files
            .flat_map(|files| files.read.iter().chain(&files.write).flatten())
            .map(|path| {
                let path = link_spec::path(Path::new(path), &dir, &home)?;
                Ok(link_sandbox_confine::resolve(&path))
            })
            .collect::<anyhow::Result<_>>()?;
        Ok(Opened {
            named,
            sandbox,
            read,
            confinement,
        })
    }
}

/// `lnk sandbox describe`: what each specification it's sent opens on
/// this machine, as a run here would show it, for a caller that asks
/// about several at once. Runs nothing and remembers nothing; a program
/// is named as the specification names it, since one may be installed
/// before the run.
pub(crate) fn describe(out: &mut Out) -> Result<link_format::Done, Report> {
    let asked: link_sandbox_contract::opens::Asked =
        serde_json::from_reader(std::io::stdin().lock()).within("reading the request on stdin")?;
    let home = link_files::try_home_dir()?;
    let account =
        link_machine::machine::account_home().map(|home| home.canonicalize().unwrap_or(home));
    let path = link_files::absolute_path(&std::env::var_os("PATH").unwrap_or_default());
    let dir = home.join(&asked.dir);
    let mut described = link_sandbox_contract::opens::Described::new();
    for (name, text) in &asked.specs {
        let opens = (|| {
            let spec = link_spec::parse_spec::<Spec>(text)?.on(spec::Os::here())?;
            let confinement = spec::Resolved::new(Confinement::of(
                &spec,
                At {
                    name,
                    dir: &dir,
                    home: &home,
                    account: account.as_deref(),
                    path: Some(&path),
                    way: Way::Proxy(ProxyAt::default()),
                },
            )?)?;
            let programs = match &confinement.commands {
                Programs::Only(programs) => Some(programs.as_slice()),
                Programs::Any => None,
            };
            anyhow::Ok(link_sandbox_contract::opens::Opens {
                lines: confinement.describe(),
                opens: confinement.opens(programs),
            })
        })()
        .within(format!(
            "reading the sandbox specification {}",
            link_format::clean(name)
        ))?;
        described.insert(name.clone(), opens);
    }
    // A protocol on stdout: its caller reads this and nothing else.
    let mut answer = serde_json::to_vec(&described).within("writing what they open")?;
    answer.push(b'\n');
    out.data(&answer);
    Ok(link_format::Done::shown())
}

/// A confinement as a caller sent it: none with no wall, which has
/// nothing to confine or check.
pub(crate) fn door(sandbox: Wrap) -> anyhow::Result<Confinement> {
    match sandbox {
        Wrap::Confinement(confinement) => Ok(confinement),
        Wrap::Unwalled(_) => anyhow::bail!("no wall: nothing confines its program"),
    }
}

/// What a run leaves behind: its rules, its proxy's sockets, and its
/// wire's pause, a name no sandbox has again.
pub(crate) fn clean_up(policy: &Confinement) {
    link_sandbox_client::forget(&policy.name);
    if let Ok(dir) = link_sandbox_proxy::wire::dir() {
        link_format::Reported::reported(
            link_sandbox_proxy::wire::resume(&dir, &policy.name),
            "resume the proxy after opening",
        );
    }
    if let Some(proxy) = link_sandbox::proxy_of(policy) {
        link_format::aside_unless_missing(&proxy.dir, std::fs::remove_dir_all(&proxy.dir));
        link_format::aside_unless_missing(
            AsRef::<std::path::Path>::as_ref(&link_sandbox::etc_dir(&proxy.dir)),
            std::fs::remove_dir_all(link_sandbox::etc_dir(&proxy.dir)),
        );
    }
}

/// The environment `lnk sandbox run` keeps: nothing that could be a
/// secret (tokens, `SSH_AUTH_SOCK`). `SSL_CERT_FILE` among it, whose file
/// the sandbox lets it read, so a machine behind a proxy that re-signs
/// TLS reaches the internet from inside too.
const KEPT: &[&str] = &[
    "PATH",
    "HOME",
    "XDG_CONFIG_HOME",
    "TERM",
    "COLORTERM",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TZ",
    "USER",
    "LOGNAME",
    "SHELL",
    "SSL_CERT_FILE",
];

/// The environment of `policy`'s program, before what the sandbox sets and
/// what it's given: [`KEPT`], none of this process's secrets, and on a Mac
/// with the developer tools granted, a `PATH` that finds the real ones.
pub(crate) fn kept(policy: &Confinement) -> impl Iterator<Item = (String, String)> {
    let tools = policy
        .developer_tools
        .then(link_sandbox_contract::toolchains::DeveloperTools::here)
        .flatten();
    link_secretive::process::variables(|key| KEPT.contains(&key)).map(move |(name, value)| {
        match tools.filter(|_| name == "PATH") {
            Some(tools) => {
                let path = tools.on_path(value.as_ref());
                (name, path.into_string().unwrap_or(value))
            }
            None => (name, value),
        }
    })
}

/// What `--with-fd` gives a run, read from that descriptor to its end,
/// then closed: a pipe its caller wrote.
pub(crate) fn read_with(fd: i32) -> anyhow::Result<link_sandbox_client::RunWith> {
    link_sandbox_client::RunWith::read_fd(fd)
}

/// A report if `command` starts with a flag, one `run` or `learn` doesn't
/// take (`--allow`, say), which would be run as the program.
pub(crate) fn flagless(command: &[String]) -> Result<(), Report> {
    match command.first() {
        Some(first) if first.starts_with('-') => Err(Report::error(sentence!(
            "{} isn't a flag of this command.",
            Foreign::new(first)
        ))
        .why(prose!("The command to run goes after --."))
        .exit(link_format::Exit::Usage)
        .next(cmd!("lnk sandbox run --help"), "see the flags it takes")),
        _ => Ok(()),
    }
}

/// A refusal unless what `opened` writes leaves the home folder itself
/// alone: `--files.write .` typed there asks for it, and it holds Link's
/// settings and the person's keys. Refused before anything starts, with
/// the folder to write instead: `instead`, the command typed with one.
pub(crate) fn home_itself(opened: &Opened, instead: link_format::Command) -> Result<(), Report> {
    let home = link_files::try_home_dir()?;
    let home = link_sandbox_confine::resolve(&home);
    if !opened
        .confinement
        .write
        .iter()
        .any(|path| link_sandbox_confine::resolve(path) == home)
    {
        return Ok(());
    }
    Err(Report::refusal(
        Refuser::Sandbox,
        sentence!("The sandbox never writes your home folder itself."),
    )
    .why(prose!(
        "{} holds Link's settings and your keys. Name a folder in it, or type {} in that folder.",
        Shown::new(&home),
        Foreign::new(".")
    ))
    .next(instead, "write only that folder"))
}

/// A report unless `command`'s program is one of `programs`: a run is
/// refused before it starts, not when its first program is. `lets` adds
/// what lets that program's file run.
pub(crate) fn listed(
    programs: &[PathBuf],
    command: &[String],
    lets: impl FnOnce(Report, &Path) -> Report,
) -> Result<(), Report> {
    let Some(first) = command.first() else {
        return Err(Report::error(sentence!("There's nothing to run."))
            .why(prose!("The command to run goes after --."))
            .exit(link_format::Exit::Usage));
    };
    let found = match first.contains('/') {
        true => std::path::absolute(first).ok(),
        false => link_files::find_program(
            first,
            &link_files::absolute_path(&std::env::var_os("PATH").unwrap_or_default()),
        ),
    };
    let found = found.map(|p| link_sandbox_confine::resolve(&p));
    match found {
        Some(program) if link_sandbox_confine::programs::listed(programs, &program) => Ok(()),
        Some(program) => {
            let refusal = Report::refusal(
                Refuser::Sandbox,
                sentence!(
                    "{} ({}) isn't one of the programs it may run.",
                    Foreign::new(first),
                    Shown::new(&program)
                ),
            );
            Err(lets(refusal, &program))
        }
        None => Err(
            Report::error(sentence!("{} is not found.", Foreign::new(first)))
                .exit(link_format::Exit::SandboxNotFound),
        ),
    }
}

/// `refusal` with why a run under `policy` doesn't start `first`, whose file
/// is `program`, and what does: a folder it's built in, where the sandbox
/// writes the one it's in; `typed` again with the toolchain that has it; or
/// what finds the programs to list in `spec`.
pub(crate) fn lets_run(
    refusal: Report,
    first: &str,
    program: &Path,
    policy: &Confinement,
    spec: Option<&Path>,
    typed: link_format::Command,
) -> Report {
    use link_sandbox_confine::programs::{BUILD_INSTEAD, temp_folders};
    let temp = temp_folders();
    if policy
        .write
        .iter()
        .chain(&temp)
        .any(|at| program.starts_with(at))
    {
        return refusal.why(link_format::Sentence::adopt(&format!(
            "The sandbox may write the folder it's in, so it could replace it: {BUILD_INSTEAD}."
        )));
    }
    let refusal = refusal.why(prose!("Its [commands] allow doesn't list it."));
    let path = link_files::absolute_path(&std::env::var_os("PATH").unwrap_or_default());
    let toolchain = Path::new(first)
        .file_name()
        .and_then(|name| name.to_str())
        // A toolchain grants the one of that name on PATH, never another.
        .filter(|name| {
            link_files::find_program(name, &path)
                .is_some_and(|found| link_sandbox_confine::resolve(&found) == program)
        })
        .and_then(link_sandbox_contract::toolchains::providing);
    if let Some((_, word)) = toolchain {
        return refusal.next(
            typed.and(&format!("--commands.toolchains {word}")),
            "grant the toolchain that has it",
        );
    }
    let first = Foreign::new(first);
    refusal.next(
        match spec {
            Some(spec) => cmd!("lnk sandbox learn --spec {} -- {}", Shown::new(spec), first),
            None => cmd!("lnk sandbox learn -- {}", first),
        },
        "see which programs it runs, to list them",
    )
}

/// Shows what a spec not run before (or opening something else since:
/// its text, or a link under a path it names, changed) opens, and asks;
/// remembers it once allowed. `yes` answers for you.
pub(crate) fn asked(
    out: &mut Out,
    read: &link_spec::Read<Spec>,
    opened: &Opened,
    yes_given: bool,
) -> Result<(), Report> {
    let programs = match &opened.sandbox.commands {
        Programs::Only(programs) => Some(programs.as_slice()),
        Programs::Any => None,
    };
    let opens = opened.confinement.opens(programs);
    let mut seen = link_spec::Seen::load("sandboxes")?;
    if seen.knows(&read.path, &opens) {
        return Ok(());
    }
    if !yes_given {
        out.block(Note(sentence!(
            "{} hasn't run here before, or opens something else now.",
            Shown::new(&read.path)
        )));
        let mut table = Table::new(["IT OPENS"], sentence!("It opens nothing."));
        for line in opened.confinement.describe() {
            table.row([Foreign::new(&line)]);
        }
        out.now(table);
    }
    let allowed = out.ask(Question::confirm(sentence!("Run it?"), true).yes(yes_given))?;
    if !allowed {
        return Err(Report::refusal(Refuser::Person, sentence!("Not run.")));
    }
    Ok(seen.remember(&read.path, &opens)?)
}

/// Refuses an agent's tool what only the owner asks for, with the command as
/// typed, for their own terminal.
fn for_the_owner(why: anyhow::Error) -> anyhow::Error {
    #[expect(
        clippy::disallowed_methods,
        reason = "shown back as typed, never parsed"
    )]
    let typed: Vec<String> = std::env::args().skip(1).collect();
    link_format::refused(anyhow::anyhow!(
        "Only you run that, so nothing ran: {why:#}. To mean it, type lnk sandbox {} in your own \
         terminal",
        typed.join(" ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A run and inspection use this loader: neither may grant programs
    /// merely because the same fields came from flags instead of a file.
    #[test]
    fn files_and_flags_have_the_same_program_grants() {
        use link_sandbox::cli::{self, Command};

        link_core::descriptor::uses(&[link_spec::Exported::of::<Spec>]);
        let dir = link_test_kit::TempDir::new("sandbox-default-grants");
        let file = dir.join("sandbox.toml");
        let load = |file: Option<&Path>, flags: &[&str]| {
            let mut args = vec!["lnk-sandbox".into(), "run".into()];
            if let Some(file) = file {
                args.extend(["--spec".into(), file.as_os_str().to_owned()]);
            }
            args.extend(flags.iter().map(std::ffi::OsString::from));
            args.extend(["--".into(), "sh".into()]);
            let parsed = cli::parse_from(args).unwrap();
            let Command::SandboxRun(run) = parsed.command.command else {
                panic!("a sandbox run");
            };
            Opening::of(run.spec, parsed.fields, run.upstream, run.yes)
                .spec()
                .unwrap()
                .0
        };

        std::fs::write(&file, "schema = 1\nkind = 'sandbox'\n").unwrap();
        let closed = load(None, &[]);
        assert_eq!(closed, load(Some(&file), &[]));
        assert!(closed.commands.is_none());

        std::fs::write(
            &file,
            "schema = 1\nkind = 'sandbox'\n[commands]\nallow = ['sh']\n",
        )
        .unwrap();
        let allowed = load(None, &["--commands.allow", "sh"]);
        assert_eq!(allowed, load(Some(&file), &[]));
        assert_eq!(
            load(Some(&file), &["--commands.allow", "git"]),
            load(None, &["--commands.allow", "git"])
        );
    }

    /// A tool's server runs in `/`: a path it gives from there, as one
    /// written for its own folder would (`--write .`), is refused, never
    /// read as the whole machine (or `/usr`, from `usr`).
    #[test]
    fn flags_from_slash_name_no_folder_by_a_relative_path() {
        let root = Path::new("/");
        for relative in [".", "..", "work", "./work", "../work"] {
            let err = flag_path(Path::new(relative), root).unwrap_err();
            assert!(
                format!("{err:#}").contains("give it in full"),
                "{relative}: {err:#}"
            );
        }
        assert_eq!(
            flag_path(Path::new("/srv/work"), root).unwrap(),
            "/srv/work"
        );
        assert_eq!(
            flag_path(Path::new("."), Path::new("/srv")).unwrap(),
            "/srv"
        );
    }
}
