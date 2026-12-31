//! What's hidden or kept read only stays so when it's replaced while the
//! sandbox runs, as an editor replaces a file it saves.

use std::io::{BufRead, Read, Write};
use std::os::fd::AsRawFd;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::dotfiles::Project;
use crate::dotfiles_across::{saved, skips};

/// How long a replaced path may take to be covered on a busy machine.
const SOON: Duration = Duration::from_secs(20);

/// Runs each line it's given, and says how it went on one line.
const ASKED: &str = "echo up; while read -r line; do \
                     if out=$(eval \"$line\" 2>/dev/null); then echo \"yes $out\"; \
                     else echo no; fi; done";

/// A sandbox whose program does what it's told while its files change.
struct Told {
    run: link_test_kit::ChildGroup,
    says: std::io::BufReader<std::process::ChildStdout>,
    to: std::process::ChildStdin,
}

impl Told {
    fn start(command: &mut Command) -> Self {
        Self::saying(command, Stdio::piped())
    }

    /// Whose own words go `to`.
    fn saying(command: &mut Command, to: Stdio) -> Self {
        let pipe = Stdio::piped;
        command.stdin(pipe()).stdout(pipe()).stderr(to);
        let mut run = link_test_kit::ChildGroup::spawn(command).unwrap();
        let says = std::io::BufReader::new(run.take_stdout().unwrap());
        let to = run.take_stdin().unwrap();
        let mut told = Self { run, says, to };
        assert_eq!(told.line(), "up");
        told
    }

    fn line(&mut self) -> String {
        let mut line = String::new();
        self.says.read_line(&mut line).unwrap();
        line.trim_end().to_string()
    }

    fn ask(&mut self, script: &str) -> String {
        writeln!(self.to, "{script}").unwrap();
        self.line()
    }

    /// Waits until `script` fails in the sandbox.
    fn refuses(&mut self, script: &str) {
        link_test_kit::wait::eventually(&format!("{script:?} to be refused"), SOON, || {
            (self.ask(script) == "no").then_some(())
        });
    }
}

/// `project`'s sandbox running [`ASKED`]: `lnk sandbox run`'s.
fn run(project: &Project, hide: &[&str]) -> Command {
    let mut args = vec![
        "run",
        "--commands.toolchains",
        "shell",
        "--files.write",
        ".",
    ];
    for path in hide {
        args.extend(["--files.hide", *path]);
    }
    args.extend(["--", "/bin/bash", "-c", ASKED]);
    project.lnk(&args)
}

/// The programs `pid` started, and those they did: each one's number and what
/// it was started as.
fn started_by(pid: u32) -> Vec<(u32, Vec<String>)> {
    let mut all = Vec::new();
    let tasks = std::fs::read_dir(format!("/proc/{pid}/task"));
    // One that ended meanwhile has none.
    for task in tasks.into_iter().flatten().flatten() {
        let children = std::fs::read_to_string(task.path().join("children"));
        for child in children.unwrap_or_default().split_whitespace() {
            let child = child.parse().unwrap();
            let words = std::fs::read(format!("/proc/{child}/cmdline")).unwrap_or_default();
            let words = String::from_utf8_lossy(&words);
            let words = words.split('\0').map(str::to_string);
            all.push((child, words.collect()));
            all.extend(started_by(child));
        }
    }
    all
}

/// All that `run`, which has ended, said, on one line.
fn said(run: &mut link_test_kit::ChildGroup) -> String {
    let mut said = String::new();
    std::io::Read::read_to_string(&mut run.take_stderr().unwrap(), &mut said).unwrap();
    said.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Puts a file saying `text` in place of the one at `path`, as `sed -i`
/// does: written beside it, then renamed over it.
fn renamed_over(path: &Path, text: &str) {
    let beside = path.with_extension("beside");
    std::fs::write(&beside, text).unwrap();
    std::fs::rename(beside, path).unwrap();
}

/// Moves the folder at `path` out of the project, `to` a name in its home.
fn moved_out(project: &Project, path: &Path, to: &str) {
    std::fs::rename(path, project.home.join(to)).unwrap();
}

/// Hidden files, folders and the folders above them, each replaced twice
/// over while a run and a saved command's run are on: read by neither, and
/// still the person's own outside.
#[test]
fn what_is_hidden_is_hidden_again_once_it_is_replaced() {
    if skips() {
        return;
    }
    let project = Project::new("replaced-hidden");
    let at = |path: &str| project.dir.join(path);
    std::fs::create_dir_all(at("shut")).unwrap();
    std::fs::create_dir_all(at("a/b/private")).unwrap();
    let held = ["secret", "shut/held", "a/b/private/held"];
    for path in held {
        std::fs::write(at(path), "was").unwrap();
    }
    let mut runs = [
        Told::start(&mut run(&project, &["secret", "shut", "a/b/private"])),
        Told::start(&mut saved(
            &project,
            &[&at("secret"), &at("shut"), &at("a/b/private")],
            ASKED,
        )),
    ];
    let still = |runs: &mut [Told]| {
        for run in runs {
            for path in held {
                run.refuses(&format!("grep -E 'was|one|two' {path}"));
                // Into the empty folder that covers one, or nowhere.
                run.ask(&format!("echo x > {path}"));
            }
            assert_eq!(run.ask("mv a moved"), "no", "the folder above");
            assert_eq!(run.ask("echo x > plain"), "yes");
        }
    };
    still(&mut runs);
    for round in ["one", "two"] {
        renamed_over(&at("secret"), round);
        still(&mut runs);
        // As an editor that keeps the old one does.
        std::fs::rename(at("secret"), at("secret~")).unwrap();
        std::fs::write(at("secret"), round).unwrap();
        still(&mut runs);
        moved_out(&project, &at("shut"), &format!("shut-{round}"));
        std::fs::create_dir(at("shut")).unwrap();
        std::fs::write(at("shut/held"), round).unwrap();
        still(&mut runs);
        moved_out(&project, &at("a"), &format!("a-{round}"));
        std::fs::create_dir_all(at("a/b/private")).unwrap();
        std::fs::write(at("a/b/private/held"), round).unwrap();
        still(&mut runs);
        for path in held {
            assert_eq!(std::fs::read_to_string(at(path)).unwrap(), round);
        }
    }
}

/// A dot file that's replaced is read only again, and still read.
#[test]
fn what_is_kept_is_kept_again_once_it_is_replaced() {
    if skips() {
        return;
    }
    let project = Project::new("replaced-kept");
    let at = |path: &str| project.dir.join(path);
    std::fs::write(at("lefthook.yml"), "was").unwrap();
    let mut told = Told::start(&mut run(&project, &[]));
    assert_eq!(told.ask("echo x > lefthook.yml"), "no");
    renamed_over(&at("lefthook.yml"), "new");
    told.refuses("true >> lefthook.yml");
    assert_eq!(told.ask("cat lefthook.yml"), "yes new");
    moved_out(&project, &at(".git"), "was");
    std::fs::create_dir_all(at(".git/hooks")).unwrap();
    std::fs::write(at(".git/config"), "").unwrap();
    told.refuses("true >> .git/config");
    assert_eq!(told.ask("echo x > .git/hooks/pre-commit"), "no");
    assert_eq!(told.ask("mv .git moved"), "no");
    assert_eq!(std::fs::read_to_string(at(".git/config")).unwrap(), "");
}

/// A program can win the moment before a path is covered again: with its own
/// file put there, or yours taken away. What was replaced, and what's gone, is
/// said as the run ends, whoever did it.
#[test]
fn what_a_program_may_have_put_or_taken_is_said() {
    if skips() {
        return;
    }
    let project = Project::new("replaced-raced");
    let at = |path: &str| project.dir.join(path);
    for path in ["lefthook.yml", "secret"] {
        std::fs::write(at(path), "was").unwrap();
    }
    let mut told = Told::start(&mut run(&project, &["secret"]));
    let races = "for i in 1 2 3; do \
                 (while [ ! -e stop ]; do echo mine > own$i; mv -f own$i lefthook.yml; done) >/dev/null 2>&1 & \
                 (while [ ! -e stop ]; do mv secret taken; done) >/dev/null 2>&1 & \
                 done";
    assert_eq!(told.ask(races), "yes");
    let won = |path: &str| match std::fs::read_to_string(at(path)) {
        Ok(holds) => holds == "mine\n",
        Err(_) => path == "secret",
    };
    for path in ["lefthook.yml", "secret"] {
        link_test_kit::wait::eventually("the program to win", SOON, || {
            renamed_over(&at(path), "yours");
            told.ask("sleep 0.05");
            won(path).then_some(())
        });
    }
    std::fs::write(at("stop"), "").unwrap();
    drop(told.to);
    link_test_kit::wait::eventually("the run to end", SOON, || told.run.try_status().unwrap());
    let said = said(&mut told.run);
    let covered = |path: &str| format!("{} was replaced while", at(path).display());
    let ended = |how: &str, path: &str| format!("{how}: {}", at(path).display());
    for says in [
        covered("lefthook.yml"),
        ended("by you or by its program", "lefthook.yml"),
        ended("which a later run could open", "secret"),
    ] {
        assert!(said.contains(&says), "{says}: {said}");
    }
}

/// What's put there as the program ends is said too: here its helper hears of
/// both at once.
#[test]
fn what_is_put_as_the_program_ends_is_said() {
    if skips() {
        return;
    }
    let project = Project::new("replaced-last");
    let kept = project.dir.join("lefthook.yml");
    std::fs::write(&kept, "was").unwrap();
    let mut told = Told::start(&mut run(&project, &[]));
    let run = told.run.id();
    let is = |at: usize, what: &str| {
        let all = started_by(run).into_iter();
        let mut all = all.filter(|(_, words)| words.get(at).is_some_and(|x| x.ends_with(what)));
        all.next().map(|(pid, _)| pid)
    };
    let helper = is(1, "cover").unwrap();
    let signal = |signal| {
        // SAFETY: a signal to a process of this test's own run.
        assert_eq!(unsafe { libc::kill(helper as i32, signal) }, 0);
    };
    // At rest, or it looks once more by itself.
    link_test_kit::wait::eventually("the helper to rest", SOON, || {
        let stat = std::fs::read_to_string(format!("/proc/{helper}/stat")).unwrap();
        stat.contains(") S ").then_some(())
    });
    signal(libc::SIGSTOP);
    renamed_over(&kept, "yours");
    assert_eq!(told.ask("echo mine > own && mv -f own lefthook.yml"), "yes");
    assert!(is(0, "bwrap").is_some());
    drop(told.to);
    link_test_kit::wait::eventually("the program to end", SOON, || {
        is(0, "bwrap").is_none().then_some(())
    });
    signal(libc::SIGCONT);
    link_test_kit::wait::eventually("the run to end", SOON, || told.run.try_status().unwrap());
    let said = said(&mut told.run);
    let says = format!("by you or by its program: {}", kept.display());
    assert!(said.contains(&says), "{said}");
}

/// A program that keeps changing a folder with hidden files in it keeps the
/// helper busy for a part of the time alone, and what's replaced meanwhile is
/// still hidden.
#[test]
fn a_folder_that_changes_all_the_while_costs_little() {
    if skips() {
        return;
    }
    let project = Project::new("replaced-busy");
    std::fs::create_dir(project.dir.join("in")).unwrap();
    let names: Vec<String> = (0..101).map(|at| format!("in/secret{at}")).collect();
    for name in &names {
        std::fs::write(project.dir.join(name), "was").unwrap();
    }
    let hide: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut told = Told::start(&mut run(&project, &hide));
    let busy = "for i in 1 2 3; do \
                (while [ ! -e stop ]; do chmod 755 in; done) >/dev/null 2>&1 & \
                done";
    assert_eq!(told.ask(busy), "yes");
    let all = started_by(told.run.id()).into_iter();
    let mut all = all.filter(|(_, words)| words.get(1).is_some_and(|word| word == "cover"));
    let (helper, _) = all.next().unwrap();
    let used = || {
        let stat = std::fs::read_to_string(format!("/proc/{helper}/stat")).unwrap();
        let after = stat.rsplit_once(')').unwrap().1;
        let ticks = after.split_whitespace().skip(11).take(2);
        ticks
            .map(|ticks| ticks.parse::<u32>().unwrap())
            .sum::<u32>()
    };
    let before = used();
    // Its own time by a busy machine's clock too: never more than this.
    assert_eq!(told.ask("sleep 2"), "yes");
    let used = used() - before;

    renamed_over(&project.dir.join("in/secret0"), "yours");
    told.refuses("grep yours in/secret0");
    std::fs::write(project.dir.join("stop"), "").unwrap();
    // A hundred ticks a second.
    assert!(used < 100, "{used} hundredths of a second in two");
}

/// A file's name is never taken for the helper's own word, whatever bytes are
/// in it: a second name still stops the program.
#[test]
fn a_file_name_cant_speak_for_the_helper() {
    if skips() {
        return;
    }
    let project = Project::new("replaced-named");
    let at = |path: &str| project.dir.join(path);
    std::fs::write(at("secret"), "was").unwrap();
    let bytes: Vec<u8> = (1..=255).filter(|byte| *byte != b'/').collect();
    // A name is 255 bytes at most, so each half has a file of its own, the
    // short ones beside them what ends a text and says another thing after.
    let (low, high) = bytes.split_at(100);
    for name in [low, high, b"n\x04\x03", b"\x05\x03", b"\x01\x03"] {
        let name = std::os::unix::ffi::OsStrExt::from_bytes(name);
        let name: &std::ffi::OsStr = name;
        std::fs::hard_link(at("secret"), project.dir.join(name)).unwrap();
        let mut told = Told::start(&mut run(&project, &["secret"]));
        told.refuses("grep was secret");
        std::fs::write(at("new"), "new").unwrap();
        std::fs::hard_link(at("new"), at("other")).unwrap();
        std::fs::rename(at("new"), at("secret")).unwrap();
        let what = format!("the run beside {name:?} to be stopped");
        let status =
            link_test_kit::wait::eventually(&what, SOON, || told.run.try_status().unwrap());
        assert!(!status.success());
        let said = said(&mut told.run);
        assert!(said.contains("was given a second name"), "{name:?}: {said}");
        std::fs::remove_file(at("other")).unwrap();
    }
}

/// What can't be covered stops the program, and says so: a link put where
/// a hidden file was.
#[test]
fn a_program_is_stopped_where_what_is_hidden_cant_be_hidden_again() {
    if skips() {
        return;
    }
    let project = Project::new("replaced-link");
    let secret = project.dir.join("secret");
    std::fs::write(&secret, "was").unwrap();
    let mut told = Told::start(&mut run(&project, &["secret"]));
    assert_eq!(told.ask("cat secret"), "no");
    std::fs::remove_file(&secret).unwrap();
    std::os::unix::fs::symlink("file", &secret).unwrap();
    let status = link_test_kit::wait::eventually("the sandbox to be stopped", SOON, || {
        told.run.try_status().unwrap()
    });
    assert!(!status.success());
    let said = said(&mut told.run);
    let link = format!("{} is a link now", secret.display());
    assert!(said.contains(&link), "{said}");
}

/// A program is stopped though nothing reads what the run says of it: it may
/// hold its own terminal still, and what's said would wait on that.
#[test]
fn a_program_is_stopped_before_that_is_said() {
    if skips() {
        return;
    }
    let project = Project::new("replaced-unread");
    let at = |path: &str| project.dir.join(path);
    std::fs::write(at("secret"), "was").unwrap();
    std::fs::write(at("lefthook.yml"), "was").unwrap();
    let (mut reads, mut writes) = std::io::pipe().unwrap();
    let to = Stdio::from(writes.try_clone().unwrap());
    let mut told = Told::saying(&mut run(&project, &["secret"]), to);
    let fd = writes.as_raw_fd();
    let waits = |waits: bool| {
        let flags = if waits { 0 } else { libc::O_NONBLOCK };
        // SAFETY: a descriptor this holds.
        assert_eq!(unsafe { libc::fcntl(fd, libc::F_SETFL, flags) }, 0);
    };
    // As full as it gets, so one byte more waits.
    waits(false);
    while writes.write(b".").is_ok() {}
    waits(true);
    // Said of while it goes on, and the last as it's stopped.
    renamed_over(&at("lefthook.yml"), "yours");
    told.refuses("true >> lefthook.yml");
    std::fs::remove_file(at("secret")).unwrap();
    std::os::unix::fs::symlink("file", at("secret")).unwrap();
    let run = told.run.id();
    let goes_on = || {
        let all = started_by(run).into_iter();
        let mut all = all.filter(|(_, words)| words[0].ends_with("bwrap"));
        all.next().is_some()
    };
    link_test_kit::wait::eventually("the program to be stopped", SOON, || {
        (!goes_on()).then_some(())
    });
    drop(writes);
    let mut said = String::new();
    reads.read_to_string(&mut said).unwrap();
    let ended = || told.run.try_status().unwrap();
    let status = link_test_kit::wait::eventually("the run to end", SOON, ended);
    assert!(!status.success());
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    for one in ["lefthook.yml", "secret is a link now"] {
        assert!(said.contains(one), "{one}: {said}");
    }
}

/// A machine that refuses only what hides a folder again is told as the run
/// starts, never once a folder is replaced, which would stop the program.
#[test]
fn a_machine_that_cant_hide_a_folder_again_is_said_at_the_start() {
    use std::os::unix::process::CommandExt;
    if skips() {
        return;
    }
    let project = Project::new("replaced-refused");
    let folder = project.dir.join("private");
    std::fs::create_dir(&folder).unwrap();
    let mut command = run(&project, &["private"]);
    // SAFETY: makes only system calls.
    unsafe { command.pre_exec(|| refuses_to(libc::SYS_fsopen)) };
    let mut told = Told::start(&mut command);
    std::fs::rename(&folder, project.dir.join("was")).unwrap();
    std::fs::create_dir(&folder).unwrap();
    // Said while the program runs: one that ended first is told nothing.
    let errors = told.run.take_stderr().unwrap();
    let (says, hears) = std::sync::mpsc::channel();
    let reading = std::thread::spawn(move || {
        for line in std::io::BufReader::new(errors).lines() {
            says.send(line.unwrap()).unwrap();
        }
    });
    let mut said = String::new();
    while !said.contains("can't cover a path again") {
        let line = hears.recv_timeout(SOON);
        let line = line.unwrap_or_else(|err| panic!("{err}: {said}"));
        said = format!("{said} {}", line.trim());
    }
    assert_eq!(told.ask("true"), "yes");
    drop(told.to);
    let ended = || told.run.try_status().unwrap();
    let status = link_test_kit::wait::eventually("the run to end", SOON, ended);
    assert!(status.success(), "{said}");
    reading.join().unwrap();
}

/// Has this process, and all it starts, be refused the system call `number`,
/// as a machine's own policy refuses one.
fn refuses_to(number: libc::c_long) -> std::io::Result<()> {
    let does = |code: u32, more, k| libc::sock_filter {
        code: code as u16,
        jt: 0,
        jf: more,
        k,
    };
    let mut refuses = [
        does(libc::BPF_LD | libc::BPF_W | libc::BPF_ABS, 0, 0),
        does(
            libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K,
            1,
            number as u32,
        ),
        does(
            libc::BPF_RET | libc::BPF_K,
            0,
            libc::SECCOMP_RET_ERRNO | libc::EPERM as u32,
        ),
        does(libc::BPF_RET | libc::BPF_K, 0, libc::SECCOMP_RET_ALLOW),
    ];
    let program = libc::sock_fprog {
        len: refuses.len() as u16,
        filter: refuses.as_mut_ptr(),
    };
    // SAFETY: plain prctls, the last of a program that outlives the call.
    let set = unsafe {
        libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0
            && libc::prctl(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER, &program) == 0
    };
    match set {
        true => Ok(()),
        false => Err(std::io::Error::last_os_error()),
    }
}

/// `command`, on mounts and limits of its own, `first` run there before it.
/// None: this machine can't, or it isn't root's run: anyone else sees the
/// machine's folders as nobody's there, which Link trusts no settings in.
fn apart(command: &Command, project: &Project, first: &str) -> Option<Command> {
    const APART: [&str; 3] = ["-Urm", "--propagation", "shared"];
    let tried = [&APART[..], &["true"]].concat();
    if !link_test_kit::gate::root() || !link_test_kit::gate::program("unshare", &tried) {
        return None;
    }
    let mut own = link_test_kit::env::command("unshare", &project.home);
    own.args(APART).args(["sh", "-ec"]);
    own.arg(format!("{first}\nexec \"$@\"")).arg("sh");
    own.arg(command.get_program()).args(command.get_args());
    let given = command.get_envs();
    own.envs(given.filter_map(|(name, value)| Some((name, value?))));
    own.current_dir(command.get_current_dir().unwrap_or(&project.dir));
    Some(own)
}

/// Another program may take every watch a user has. What's hidden is hidden
/// again all the same, and the run says how.
#[test]
fn what_is_hidden_is_hidden_again_with_no_watch_to_be_had() {
    if skips() {
        return;
    }
    let project = Project::new("replaced-unwatched");
    let secret = project.dir.join("secret");
    std::fs::write(&secret, "was").unwrap();
    let none = "echo 0 > /proc/sys/user/max_inotify_instances";
    let Some(mut run) = apart(&run(&project, &["secret"]), &project, none) else {
        return;
    };
    let mut told = Told::start(&mut run);
    for round in ["one", "two"] {
        renamed_over(&secret, round);
        told.refuses("grep -E 'was|one|two' secret");
        // With nothing there its cover goes, so nothing tells of the next.
        std::fs::remove_file(&secret).unwrap();
        told.refuses("ls secret");
        std::fs::write(&secret, round).unwrap();
        told.refuses("grep -E 'was|one|two' secret");
    }
    drop(told.to);
    link_test_kit::wait::eventually("the run to end", SOON, || told.run.try_status().unwrap());
    let said = said(&mut told.run);
    assert!(said.contains("looks at each hidden path"), "{said}");
}

/// A disk mounted over a folder that holds a hidden file, and one over the
/// hidden file's own folder, show nothing of what's hidden.
#[test]
fn a_disk_mounted_while_it_runs_opens_nothing_hidden() {
    if skips() {
        return;
    }
    let project = Project::new("replaced-disk");
    let vault = project.dir.join("vault");
    std::fs::create_dir_all(vault.join("in")).unwrap();
    std::fs::write(vault.join("in/secret"), "was").unwrap();
    let hide = ["vault/in/secret", "later", "outer/in"];
    let Some(mut run) = apart(&run(&project, &hide), &project, ":") else {
        return;
    };
    let mut told = Told::start(&mut run);
    assert_eq!(told.ask("cat vault/in/secret"), "no");
    let pid = told.run.id().to_string();
    let mounted = |script: &str| {
        let mut nsenter = link_test_kit::env::command("nsenter", &project.home);
        nsenter.args([
            "-t",
            &pid,
            "-U",
            "-m",
            "--preserve-credentials",
            "sh",
            "-ec",
        ]);
        nsenter.arg(format!("cd {}\n{script}", project.dir.display()));
        assert!(nsenter.status().unwrap().success(), "{script}");
    };
    mounted(
        "mkdir ../disk && mount -t tmpfs none ../disk && mkdir ../disk/in && \
         echo one > ../disk/in/secret && mount --bind ../disk vault",
    );
    told.refuses("grep -E 'was|one' vault/in/secret");
    assert_eq!(told.ask("ls vault"), "yes in");
    mounted("mkdir later && mount --bind ../disk/in later");
    told.refuses("grep one later/secret");
    // One that comes with the folder above it was never covered.
    mounted(
        "mkdir -p ../both/in outer && mount --bind ../disk/in ../both/in && \
         mount --rbind ../both outer",
    );
    told.refuses("grep one outer/in/secret");
    mounted("umount later && umount vault");
    told.refuses("grep -E 'was|one' vault/in/secret");
}

/// A hidden path that isn't there as a run starts is hidden once it is.
#[test]
fn what_is_hidden_is_hidden_as_soon_as_it_is_made() {
    if skips() {
        return;
    }
    let project = Project::new("replaced-later");
    let at = |path: &str| project.dir.join(path);
    let hide = [&at("secret"), &at("a/b/held")];
    let mut runs = [
        Told::start(&mut run(&project, &["secret", "a/b/held"])),
        Told::start(&mut saved(
            &project,
            &hide.map(|path| path.as_path()),
            ASKED,
        )),
    ];
    std::fs::write(at("secret"), "one").unwrap();
    std::fs::create_dir_all(at("a/b/held")).unwrap();
    std::fs::write(at("a/b/held/in"), "one").unwrap();
    for run in &mut runs {
        run.refuses("grep one secret");
        run.refuses("grep one a/b/held/in");
        assert_eq!(run.ask("echo x > a/b/plain"), "yes");
    }
    assert_eq!(std::fs::read_to_string(at("a/b/held/in")).unwrap(), "one");
}

/// A second name a program gives a file, in the moment before that's covered
/// again, would outlast the cover: the program is stopped, and told which file
/// to remove. One the file had already, or an editor's for a moment, stops
/// nothing.
#[test]
fn a_second_name_made_before_the_cover_stops_the_program() {
    if skips() {
        return;
    }
    let project = Project::new("replaced-linked");
    let at = |path: &str| project.dir.join(path);
    std::fs::create_dir_all(at("in/deep")).unwrap();
    std::fs::create_dir_all(project.home.join("apart")).unwrap();
    std::fs::write(at("lefthook.yml"), "was").unwrap();
    std::fs::write(at("secret"), "was").unwrap();
    // As its own editor saves it, and one with a name the sandbox can't see.
    let linked = |path: &str, text: &str| {
        let beside = at("beside");
        std::fs::write(&beside, text).unwrap();
        std::fs::remove_file(at(path)).unwrap();
        std::fs::hard_link(&beside, at(path)).unwrap();
        std::fs::remove_file(&beside).unwrap();
    };
    let apart = |path: &str, text: &str| {
        let apart = project.home.join("apart").join(text);
        std::fs::write(&apart, text).unwrap();
        std::fs::remove_file(at(path)).unwrap();
        std::fs::hard_link(&apart, at(path)).unwrap();
    };
    for path in ["secret", "lefthook.yml"] {
        let mut told = Told::start(&mut run(&project, &["secret"]));
        for round in ["one", "two"] {
            linked(path, round);
            told.refuses(&format!("true >> {path}"));
            apart(path, &format!("{round}-{path}"));
            told.refuses(&format!("true >> {path}"));
        }
        let mine = at("in/deep/mine");
        let gone = |told: Told, ending: bool| {
            let Told { mut run, to, .. } = told;
            // With no more to read, the program ends.
            let to = (!ending).then_some(to);
            let ended = || run.try_status().unwrap();
            let status = link_test_kit::wait::eventually("the sandbox to end", SOON, ended);
            let said = said(&mut run);
            drop(to);
            let remove = format!("rm {}", mine.display());
            assert!(said.contains(&remove), "{path}: {said}");
            std::fs::remove_file(&mine).unwrap();
            status
        };
        // As a program does that opened it before the cover, and names it by
        // that long after, once nothing looks any more.
        assert_eq!(told.ask("sleep 1"), "yes");
        std::fs::hard_link(at(path), &mine).unwrap();
        assert!(!gone(told, false).success());

        let told = Told::start(&mut run(&project, &["secret"]));
        std::fs::write(at("beside"), "new").unwrap();
        // Before it's put there, so no cover can come first.
        std::fs::hard_link(at("beside"), &mine).unwrap();
        std::fs::rename(at("beside"), at(path)).unwrap();
        assert!(!gone(told, false).success());

        // As the last thing it does: too late to be stopped, and said.
        let mut told = Told::start(&mut run(&project, &["secret"]));
        linked(path, "last");
        told.refuses(&format!("true >> {path}"));
        std::fs::hard_link(at(path), &mine).unwrap();
        assert!(gone(told, true).success());
    }
}

/// A hidden file that has a second name in what the sandbox sees is open by
/// that one, and the run says so.
#[test]
fn a_hidden_file_with_a_second_name_is_said() {
    if skips() {
        return;
    }
    let project = Project::new("replaced-named");
    std::fs::write(project.dir.join("secret"), "was").unwrap();
    std::fs::create_dir(project.dir.join("in")).unwrap();
    let other = project.dir.join("in/other");
    std::fs::hard_link(project.dir.join("secret"), &other).unwrap();
    let mut told = Told::start(&mut run(&project, &["secret"]));
    assert_eq!(told.ask("cat secret"), "no");
    let says = std::io::BufReader::new(told.run.take_stderr().unwrap());
    let (found, finds) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut lines = says.lines().map_while(Result::ok);
        let named = lines.any(|line| line.contains(&other.display().to_string()));
        found.send(named).unwrap();
    });
    assert!(finds.recv_timeout(SOON).unwrap(), "not said");
}

/// Two runs at once in a folder that's no repository: neither writes in the
/// empty folder that keeps it none, and it goes with the last.
#[test]
fn a_second_run_writes_nothing_in_a_firsts_empty_head() {
    if skips() {
        return;
    }
    let project = Project::new("replaced-head");
    std::fs::remove_dir_all(project.dir.join(".git")).unwrap();
    let mut runs = [(); 2].map(|()| Told::start(&mut run(&project, &[])));
    for run in &mut runs {
        assert_eq!(run.ask("echo x > HEAD/x"), "no");
    }
    for run in runs {
        drop(run.to);
        let ended = || run.run.try_status().unwrap();
        link_test_kit::wait::eventually("the run to end", SOON, ended);
    }
    assert!(!project.dir.join("HEAD").exists());
}

/// A project moved while a run is on: what the run made empty there goes with
/// it, and so does what its program made where a person's tools would run it.
#[test]
fn a_project_moved_during_a_run_is_left_as_clean() {
    if skips() {
        return;
    }
    let project = Project::new("replaced-moved");
    std::fs::remove_dir_all(project.dir.join(".git")).unwrap();
    std::fs::write(project.dir.join("lefthook.yml"), "").unwrap();
    std::fs::remove_dir(project.dir.join(".husky")).unwrap();
    let mut told = Told::start(&mut run(&project, &[]));
    let to = project.home.join("elsewhere");
    std::fs::rename(&project.dir, &to).unwrap();
    // Another now, which that run has no part in.
    std::fs::create_dir_all(project.dir.join(".idea")).unwrap();
    std::fs::write(project.dir.join(".lefthook.toml"), "yours").unwrap();
    assert_eq!(told.ask("echo x > .lefthook.toml"), "yes");
    assert_eq!(told.ask("echo x > kept"), "yes");
    drop(told.to);
    let ended = || told.run.try_status().unwrap();
    link_test_kit::wait::eventually("the run to end", SOON, ended);
    let names = |at: &Path| {
        let names = std::fs::read_dir(at).unwrap();
        let mut names: Vec<_> = names.map(|one| one.unwrap().file_name()).collect();
        names.sort();
        names
    };
    assert_eq!(names(&to), ["kept", "lefthook.yml"]);
    assert_eq!(names(&project.dir), [".idea", ".lefthook.toml"]);
}
