//! What `lnk env here` leaves when it's stopped, and what two runs of one
//! file at once make of its services.
use std::process::{Child, ChildStdin};
use std::time::Duration;

use link_env::here::{self, Action, Request};
use link_env_contract::values::Given;
use link_env_fixture::*;
use link_test_kit::wait;

const LIMIT: Duration = Duration::from_secs(20);

/// Environment `app` of `text` in `world`, kept as a run reads it.
fn kept(world: &World, text: &str) {
    let envs = world.dir.join("home/.lnk/safe/envs/envs/app");
    std::fs::create_dir_all(&envs).unwrap();
    std::fs::write(envs.join("env.toml"), text).unwrap();
    std::fs::write(
        envs.join("s.toml"),
        "schema = 1\nname = \"s\"\nversion = 1\n",
    )
    .unwrap();
}

/// `action` on [`kept`]'s environment, running, and its input, whose
/// closing stops it; what it says is in `<said>.log`.
fn sent(world: &World, action: Action, said: &str) -> (Child, ChildStdin) {
    asked(world, action, said, |command| {
        command.env("LNK_EXE", world.bin.join("boxlnk"));
    })
}

/// [`sent`], its command as `with` makes it.
fn asked(
    world: &World,
    action: Action,
    said: &str,
    with: impl FnOnce(&mut Command),
) -> (Child, ChildStdin) {
    let mut command = world.command(&["env", "here"]);
    with(&mut command);
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(std::fs::File::create(world.dir.join(format!("{said}.log"))).unwrap())
        .spawn()
        .unwrap();
    let (seal_to, _rest) = link_core::announced(child.stdout.take().unwrap()).unwrap();
    let request = Request {
        workdir: None,
        run: None,
        owner: Default::default(),
        name: "app".into(),
        file: Some("env.toml".into()),
        action,
        given: link_secretive::Sealed::seal_json(&Given::default(), &seal_to, here::about("app"))
            .unwrap(),
        mark: "lnk-env-test".into(),
        direct: false,
    };
    let mut input = child.stdin.take().unwrap();
    let mut line = serde_json::to_vec(&request).unwrap();
    line.push(b'\n');
    input.write_all(&line).unwrap();
    (child, input)
}

/// A run whose stage does `run`.
fn job(run: &str) -> Action {
    Action::Run {
        stages: vec![
            link_env::stage::Run {
                upstream: None,
                protected: None,
                name: "command".into(),
                run: run.into(),
                sandbox: Some("schema = 1\nname = \"s\"\nversion = 1\n".into()),
                user: None,
                timeout: None,
            }
            .into(),
        ],
        variables: Default::default(),
        secrets: Default::default(),
        out: None,
        profile: None,
    }
}

/// A stage that takes a stop for its end lets no other start, and what
/// ignores the stop is ended before this is.
#[test]
fn a_stop_ends_what_ignores_it_and_starts_no_other_stage() {
    let world = World::new("stopping");
    let at = |name: &str| world.dir.join(name).display().to_string();
    kept(
        &world,
        &format!(
            "schema = 1\nname = \"app\"\nversion = 1\n\
             [[stage]]\nname = \"first\"\nsandbox = \"s.toml\"\nrun = '''\n\
             sh -c 'trap \"\" TERM; echo $$ > {pid}.new; mv {pid}.new {pid}; exec sleep 300' &\n\
             trap 'exit 0' TERM\nwhile :; do sleep 0.05; done\n'''\n\
             [[stage]]\nname = \"second\"\nsandbox = \"s.toml\"\nrun = 'touch {second}'\n",
            pid = at("pid"),
            second = at("second"),
        ),
    );
    let (mut child, input) = sent(&world, Action::Setup, "setup");
    wait::appears("the stage", &world.dir.join("pid"), LIMIT);
    let pid: i32 = world.read("pid").trim().parse().unwrap();
    drop(input);
    let status = child.wait().unwrap();
    // Killed already: only its being reaped may take a moment.
    let ended = wait::within("its end", LIMIT, || {
        // SAFETY: signal 0 only asks whether the process is there.
        let there = unsafe { libc::kill(pid, 0) };
        there != 0
    });
    assert!(!status.success());
    assert!(
        !world.dir.join("second").exists(),
        "{}",
        world.read("setup.log")
    );
    assert!(ended.is_ok(), "what ignored the stop still runs");
}

/// A start whose service's port a run has is refused naming the run, not
/// some other program.
#[test]
fn a_start_names_the_run_that_has_its_services_port() {
    let world = World::new("run-port");
    let taken = link_test_kit::net::HeldNumber::port();
    let port = taken.number() as u16;
    let started = world.dir.join("started");
    kept(
        &world,
        &format!(
            "schema = 1\nname = \"app\"\nversion = 1\n\
             [[service]]\nname = \"db\"\nsandbox = \"s.toml\"\n\
             run = 'touch {}; exec sleep 300'\nready = {{ port = {port} }}\n",
            started.display()
        ),
    );
    let (mut run, input) = sent(&world, job("exec sleep 300"), "run");
    wait::appears("the run's service", &started, LIMIT);
    let _answers = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    let (mut start, _input) = sent(&world, Action::Start, "start");
    assert!(!start.wait().unwrap().success());
    let said = world.read("start.log");
    assert!(said.contains("taken by a run of app"), "{said}");
    drop(input);
    run.wait().unwrap();
}

/// A run whose service another run of the same file has waits for that
/// run's end, saying so, and then starts its own: the first's stops with
/// it, under whoever else used it.
#[test]
fn a_second_run_of_a_file_waits_for_the_firsts_service() {
    let world = World::new("two-runs");
    let at = |name: &str| world.dir.join(name).display().to_string();
    kept(
        &world,
        &format!(
            "schema = 1\nname = \"app\"\nversion = 1\n\
             [[service]]\nname = \"db\"\nsandbox = \"s.toml\"\n\
             run = '''echo up >> {ups}; trap 'rm -f {up}; exit 0' TERM; touch {up}; while :; do sleep 0.05; done'''\n\
             ready = {{ run = 'test -f {up}' }}\n",
            ups = at("ups"),
            up = at("up"),
        ),
    );
    let go = at("go");
    let (mut first, _first) = sent(
        &world,
        job(&format!(
            "touch {}; until [ -f {go} ]; do sleep 0.05; done",
            at("first-runs")
        )),
        "first",
    );
    wait::appears("the first run", &world.dir.join("first-runs"), LIMIT);
    let (mut second, _second) = sent(&world, job(&format!("test -f {}", at("up"))), "second");
    wait::eventually("the second to say it waits", LIMIT, || {
        world.read("second.log").contains("another run of app")
            || world.read("second.log").contains("lnk-env-test")
    });
    std::fs::write(&go, "").unwrap();
    assert!(
        first.wait().unwrap().success(),
        "{}",
        world.read("first.log")
    );
    assert!(
        second.wait().unwrap().success(),
        "{}",
        world.read("second.log")
    );
    let said = world.read("second.log");
    assert!(
        said.contains("service db") && said.contains("another run of app"),
        "{said}"
    );
    assert_eq!(world.read("ups"), "up\nup\n", "{said}");
}

/// A run started inside another, by one of its stages, never waits for
/// what the outer one holds, which ends only after it: it's refused at
/// once, saying so.
#[test]
fn a_run_inside_the_one_it_would_wait_for_is_refused_at_once() {
    let world = World::new("inner-run");
    kept(
        &world,
        "schema = 1\nname = \"app\"\nversion = 1\n\
         [[service]]\nname = \"db\"\nsandbox = \"s.toml\"\nrun = 'exec sleep 300'\n\
         ready = { run = 'true' }\n",
    );
    // This test's own process stands for the outer run: the inner one's
    // parent, holding the service.
    let held = world.dir.join("home/.lnk/safe/envs/held");
    std::fs::create_dir_all(&held).unwrap();
    let mut lock = std::fs::File::create(held.join("service-app.db.lock")).unwrap();
    link_files::fs::lock(&lock).unwrap();
    writeln!(lock, "app\n{}", std::process::id()).unwrap();
    let (mut inner, _input) = sent(&world, job("true"), "inner");
    let ended = wait::within("the inner run's end", LIMIT, || {
        inner.try_wait().unwrap().is_some()
    });
    let said = world.read("inner.log");
    if ended.is_err() {
        inner.kill().unwrap();
        inner.wait().unwrap();
    }
    assert!(ended.is_ok(), "it waits for its own parent: {said}");
    assert!(!inner.wait().unwrap().success());
    assert!(
        said.contains("service db") && said.contains("inside"),
        "{said}"
    );
}

/// A start whose second service never gets ready leaves none of what it
/// started, and one of an environment that ran already leaves that.
#[cfg(target_os = "linux")]
#[test]
fn a_start_that_fails_stops_the_services_it_started() {
    let world = World::new("start-undone");
    // No service manager, so its services run detached, given none of this
    // test's variables: its lnk names its programs itself.
    program(
        &world.bin.join("systemctl"),
        "echo 'Failed to connect to bus: No medium found' >&2\nexit 1",
    );
    let lnk = world.bin.join("servelnk");
    program(
        &lnk,
        &format!(
            "case \"$1 $2\" in\n\
             \"env serve\") shift; export LNK_EXE='{}'; exec '{}' \"$@\" ;;\n\
             \"sandbox run\") while [ \"$1\" != -- ]; do shift; done; shift; exec \"$@\" ;;\n\
             esac\nexit 1",
            lnk.display(),
            env_bin()
        ),
    );
    let sends = |action| {
        let (mut child, _input) = asked(&world, action, "start", |command| {
            command.env_remove("LNK_SERVICES").env("LNK_EXE", &lnk);
        });
        child.wait().unwrap()
    };
    let service = |name: &str, ready: &str| {
        let pid = world.dir.join(format!("{name}.pid"));
        format!(
            "[[service]]\nname = \"{name}\"\nsandbox = \"s.toml\"\n\
             run = 'echo $$ > {0}; exec sleep 300'\n\
             ready = {{ run = '{ready}', timeout = \"2s\" }}\n",
            pid.display()
        )
    };
    let first = service(
        "first",
        &format!("kill -0 $(cat {}/first.pid)", world.dir.display()),
    );
    let head = "schema = 1\nname = \"app\"\nversion = 1\n";
    let both = format!("{head}{first}{}", service("second", "false"));
    let runs = |name: &str| {
        let pid = world.read(&format!("{name}.pid"));
        let stat = std::fs::read_to_string(format!("/proc/{}/stat", pid.trim()));
        !pid.is_empty() && stat.is_ok_and(|stat| !stat.contains(") Z "))
    };

    kept(&world, &both);
    assert!(!sends(Action::Start).success());
    let (left, told) = ((runs("first"), runs("second")), world.read("start.log"));
    assert!(sends(Action::Stop).success(), "{}", world.read("start.log"));
    assert_eq!(left, (false, false), "{told}");

    // The first's number is a zombie's here, which a signal still reaches.
    std::fs::remove_file(world.dir.join("first.pid")).unwrap();
    kept(&world, &format!("{head}{first}"));
    assert!(
        sends(Action::Start).success(),
        "{}",
        world.read("start.log")
    );
    assert!(runs("first"));
    kept(&world, &both);
    assert!(!sends(Action::Start).success());
    let (left, told) = ((runs("first"), runs("second")), world.read("start.log"));
    assert!(sends(Action::Stop).success(), "{}", world.read("start.log"));
    assert_eq!(left, (true, false), "{told}");
    assert!(!runs("first"), "a stop ends it");
}
