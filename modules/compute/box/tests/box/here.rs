//! Boxes here with no VM: Box's own placement on this machine. A box is
//! a home folder, `~/Link/Boxes/<name>/home`, and a record in Box's
//! state; its commands run from that home in its sandbox, or directly
//! where the machine's policy allows. `lnk sandbox` is a stand-in that
//! logs the spec it was given and runs the command, so what's proved is
//! Box's side: the confinement each command asks for, never the
//! sandbox's own, which its module's tests hold.

use std::path::{Path, PathBuf};
use std::process::Output;

use link_test_kit::TempDir;

fn script(path: &Path, body: &str) {
    link_test_kit::write_program(path, format!("#!/bin/sh\n{body}\n")).unwrap();
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

struct World {
    temp: TempDir,
    home: PathBuf,
    bin: PathBuf,
}

impl World {
    fn new(test: &str) -> Self {
        let temp = TempDir::new(&format!("here-{test}"));
        let home = temp.join("home");
        let bin = temp.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        // `lnk`: Box and Env are the workspace's own; `lnk sandbox`
        // logs its spec and runs what follows `--`; `ran` says what it
        // was given and in which box.
        script(
            &bin.join("lnk"),
            &format!(
                r#"case "$1" in
  box) shift; exec '{lnk_box}' "$@" ;;
  env) shift; exec '{lnk_env}' "$@" ;;
  sandbox)
    case "$2" in
      spec) cat "$5" ;;
      run) echo "$5" >> '{sandboxed}'; while [ "$1" != -- ]; do shift; done; shift; exec "$@" ;;
      describe) shift; exec '{lnk_sandbox}' "$@" ;;
    esac ;;
  module) cat '{modules}' 2>/dev/null || echo '[]' ;;
  ran) shift; echo "ran $* in $LNK_BOX_HERE at $(pwd)${{LNK_SANDBOX_CALLER_ID:+ by a tool}}" ;;
  *) echo "lnk: no $*" >&2; exit 1 ;;
esac"#,
                lnk_box = env!("CARGO_BIN_EXE_lnk-box"),
                lnk_env = link_test_kit::programs().join("lnk-env").display(),
                lnk_sandbox = link_test_kit::programs().join("lnk-sandbox").display(),
                sandboxed = temp.join("sandboxed.log").display(),
                modules = temp.join("modules.json").display(),
            ),
        );
        World { temp, home, bin }
    }

    fn run_with(&self, args: &[&str], env: &[(&str, &str)]) -> Output {
        link_test_kit::env::command(self.bin.join("lnk"), &self.home)
            .args(args)
            .env("LNK_EXE", self.bin.join("lnk"))
            .env("LNK_SERVICES", "off")
            .envs(env.iter().copied())
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> Output {
        let output = self.run_with(args, &[]);
        assert!(output.status.success(), "lnk {args:?}: {}", text(&output));
        output
    }

    fn fails(&self, args: &[&str]) -> Output {
        let output = self.run_with(args, &[]);
        assert!(
            !output.status.success(),
            "lnk {args:?} succeeded: {}",
            text(&output)
        );
        output
    }

    fn box_home(&self, name: &str) -> PathBuf {
        self.home.join("Link/Boxes").join(name).join("home")
    }

    fn sandboxed(&self) -> String {
        std::fs::read_to_string(self.temp.join("sandboxed.log")).unwrap_or_default()
    }

    fn boxes(&self) -> String {
        std::fs::read_to_string(self.home.join(".lnk/safe/boxes/boxes.toml")).unwrap_or_default()
    }

    fn policy(&self, text: &str) {
        let policy = link_files::layout::Hidden::AgentPolicy.in_home(&self.home);
        std::fs::create_dir_all(policy.parent().unwrap()).unwrap();
        std::fs::write(policy, text).unwrap();
    }
}

/// `lnk box create --here` with no VM makes a home and a record, and
/// each command acts in that home through its sandbox, its spec the one
/// captured with the home among what it writes; stopped, it isn't
/// reached; deleted, it's gone with its home.
#[test]
fn a_box_here_runs_its_commands_in_its_sandbox_from_its_home() {
    let world = World::new("sandboxed");
    let spec = world.temp.join("box-sandbox.toml");
    std::fs::write(&spec, "schema = 1\n[files]\nread = [\"/srv\"]\n").unwrap();
    let made = world.ok(&[
        "box",
        "create",
        "--here",
        "--name",
        "h1",
        "--isolation.sandbox",
        &spec.display().to_string(),
        "--yes",
    ]);
    let home = world.box_home("h1");
    assert!(home.is_dir(), "{}", text(&made));
    let boxes = world.boxes();
    assert!(boxes.contains("kind = \"sandbox\""), "{boxes}");
    assert!(
        boxes.contains("/srv") && boxes.contains(&home.display().to_string()),
        "{boxes}"
    );
    // A shell's command line and `lnk` both run in the box, from its home.
    let said = world.ok(&["box", "ssh", "h1", "--", "pwd"]);
    assert_eq!(
        String::from_utf8_lossy(&said.stdout).trim(),
        home.display().to_string()
    );
    let ran = world.ok(&["box", "run", "h1", "--", "ran", "hello"]);
    assert!(
        text(&ran).contains(&format!("ran hello in h1 at {}", home.display())),
        "{}",
        text(&ran)
    );
    let spec_file = world.home.join(".lnk/safe/boxes/here/h1.toml");
    assert_eq!(world.sandboxed().lines().count(), 2);
    assert!(
        world
            .sandboxed()
            .lines()
            .all(|l| l == spec_file.display().to_string())
    );
    // Files go into the home, never outside it.
    let file = world.temp.join("notes.txt");
    std::fs::write(&file, "hi").unwrap();
    world.ok(&["box", "copy", "h1", &file.display().to_string(), "~/in"]);
    assert_eq!(
        std::fs::read_to_string(home.join("in/notes.txt")).unwrap(),
        "hi"
    );
    world.fails(&["box", "copy", "h1", &file.display().to_string(), "../out"]);
    assert!(!world.box_home("h1").parent().unwrap().join("out").exists());
    // It's listed here, as a box of this machine.
    let listed = world.ok(&["box", "list", "--here", "--json"]);
    assert!(String::from_utf8_lossy(&listed.stdout).contains("\"h1\""));
    // A box user is a login of a machine of its own.
    let users = world.run_with(&["box", "user", "list"], &[("LNK_BOX_HERE", "h1")]);
    assert!(!users.status.success());
    assert!(
        text(&users).contains("which is a box here"),
        "{}",
        text(&users)
    );
    // Stopped, nothing runs in it; started, it does again.
    world.ok(&["box", "stop", "h1"]);
    assert!(text(&world.fails(&["box", "ssh", "h1", "--", "true"])).contains("stopped"));
    world.ok(&["box", "start", "h1"]);
    world.ok(&["box", "ssh", "h1", "--", "true"]);
    // Deleted with --yes, the record and the home both go.
    world.ok(&["box", "delete", "h1", "--yes"]);
    assert!(!world.boxes().contains("h1"));
    assert!(!home.exists() && !spec_file.exists());
}

/// A box here holding what lives only there isn't deleted, `--yes` or
/// not: the refusal names it, and its record and home stay. Once nothing
/// lives there it's deleted, and what a module couldn't take back is said.
#[test]
fn a_box_here_an_agent_lives_on_is_not_deleted() {
    let world = World::new("held");
    std::fs::write(
        world.temp.join("modules.json"),
        r#"[{"name": "holder", "installed": true, "answers": ["box.held", "box.removed"]}]"#,
    )
    .unwrap();
    script(
        &world.bin.join("lnk-holder"),
        r#"cat > /dev/null
case "$*" in
  "--link-answer box.held") [ -e "$HOME/lives" ] && lives='"Your agent main lives on h1."'
    echo '{"protocol": 1, "answer": {"lives": ['"$lives"']}}' ;;
  "--link-answer box.removed") echo '{"protocol": 1, "answer": {"stays": ["The key h1 had may still work."]}}' ;;
esac"#,
    );
    world.ok(&["box", "create", "--here", "--name", "h1", "--yes"]);
    let home = world.box_home("h1");
    std::fs::write(world.home.join("lives"), "").unwrap();
    let refused = text(&world.fails(&["box", "delete", "h1", "--yes"]));
    assert!(refused.contains("Your agent main lives on h1"), "{refused}");
    assert!(home.is_dir() && world.boxes().contains("h1"), "{refused}");
    // With no way to bring it home, the refusal's last word loses it.
    world.ok(&["box", "create", "--here", "--name", "h2", "--yes"]);
    let refused = text(&world.fails(&["box", "delete", "h2", "--yes"]));
    let lost = text(&world.ok(&by_id(&refused)));
    assert!(lost.contains("Your agent main lives on h1"), "{lost}");
    assert!(!world.boxes().contains("\"h2\"") && world.boxes().contains("\"h1\""));
    std::fs::remove_file(world.home.join("lives")).unwrap();
    let deleted = text(&world.ok(&["box", "delete", "h1", "--yes"]));
    assert!(
        deleted.contains("The key h1 had may still work"),
        "{deleted}"
    );
    assert!(
        !home.exists() && !world.boxes().contains("\"h1\""),
        "{deleted}"
    );
}

/// What a new box here is said to be for works in it: files, where its
/// sandbox runs no program, as Link's own does, and a shell where it does.
#[test]
fn a_box_here_is_offered_only_what_it_can_do() {
    let world = World::new("offered");
    let make = |name: &str, more: &[&str]| {
        let create = ["box", "create", "--here", "--name", name, "--yes"];
        text(&world.ok(&[&create, more].concat()))
    };
    let made = make("h1", &[]);
    assert!(made.contains("lnk box copy h1 <files> <dest>"), "{made}");
    assert!(!made.contains("lnk box ssh"), "{made}");
    for look in [&["box", "list"][..], &["box", "show", "h1"]] {
        let shown = text(&world.ok(look));
        assert!(shown.contains("lnk box copy h1 <files> <dest>"), "{shown}");
        assert!(!shown.contains("lnk box ssh"), "{shown}");
    }
    let made = make("d1", &["--isolation.no_sandbox"]);
    assert!(made.contains("lnk box ssh d1"), "{made}");
    let shown = text(&world.ok(&["box", "show", "d1"]));
    assert!(shown.contains("lnk box ssh d1"), "{shown}");
    let spec = world.temp.join("sh.toml");
    std::fs::write(
        &spec,
        "kind = \"sandbox\"\nschema = 1\n\n[commands]\nallow = [\"sh\"]\n",
    )
    .unwrap();
    let spec = spec.display().to_string();
    let made = make("s1", &["--isolation.sandbox", &spec]);
    assert!(made.contains("lnk box ssh s1"), "{made}");
}

/// A start writes again what a box here's hold can't be read from.
#[test]
fn a_start_of_a_box_here_ends_what_its_hold_says() {
    let world = World::new("hold-again");
    world.ok(&["box", "create", "--here", "--name", "h1", "--yes"]);
    let holds = world.home.join(".lnk/safe/boxes/holds");
    std::fs::create_dir_all(&holds).unwrap();
    std::fs::write(holds.join("h1.lock"), [0xff, 0xfe]).unwrap();
    world.ok(&["box", "start", "h1"]);
    assert!(std::fs::read(holds.join("h1.lock")).unwrap().is_empty());
}

/// The deletion by its ID that refusal `said` names, as typed.
fn by_id(said: &str) -> Vec<&str> {
    let at = said.find("box delete --id ").expect(said);
    let words = said[at..].split_whitespace().take(8);
    words.chain(["--yes"]).collect()
}

/// A box something is being moved to or from isn't deleted, by its name
/// or its ID, and one being deleted is held from the time what lives there
/// is asked until it's gone.
#[test]
fn a_box_is_never_deleted_as_something_moves_to_it() {
    let world = World::new("holds");
    std::fs::write(
        world.temp.join("modules.json"),
        r#"[{"name": "holder", "installed": true, "answers": ["box.held"]}]"#,
    )
    .unwrap();
    script(
        &world.bin.join("lnk-holder"),
        r#"cat > /dev/null
if [ -e "$HOME/lives" ]; then lives='"main"'; else
  : > "$HOME/asking"; while [ ! -e "$HOME/answer" ]; do sleep 0.02; done; fi
echo '{"protocol": 1, "answer": {"lives": ['"$lives"']}}'"#,
    );
    world.ok(&["box", "create", "--here", "--name", "h1", "--yes"]);
    let lives = world.home.join("lives");
    std::fs::write(&lives, "").unwrap();
    let refused = text(&world.fails(&["box", "delete", "h1", "--yes"]));
    let lock = world.home.join(".lnk/safe/boxes/holds/h1.lock");
    let hold = std::fs::File::options().write(true).open(lock).unwrap();
    hold.try_lock_shared().unwrap();
    for delete in [vec!["box", "delete", "h1", "--yes"], by_id(&refused)] {
        let said = text(&world.fails(&delete));
        assert!(said.contains("Didn't delete h1, which is in use"), "{said}");
    }
    hold.unlock().unwrap();
    std::fs::remove_file(lives).unwrap();
    std::thread::scope(|scope| {
        let deleting = scope.spawn(|| world.ok(&["box", "delete", "h1", "--yes"]));
        link_test_kit::wait::eventually("the question", std::time::Duration::from_secs(20), || {
            world.home.join("asking").exists()
        });
        let moves = hold.try_lock_shared();
        std::fs::write(world.home.join("answer"), "").unwrap();
        deleting.join().unwrap();
        assert!(moves.is_err());
    });
    hold.try_lock_shared().unwrap();
}

/// `--no-sandbox` runs a box's commands directly, and only where this
/// machine's policy allows it: refused before anything is made, and
/// refused again at a run once the policy forbids it.
#[test]
fn a_box_here_with_no_sandbox_runs_directly_where_policy_allows() {
    let world = World::new("direct");
    world.policy("unsandboxed = false\n");
    let refused = world.fails(&[
        "box",
        "create",
        "--here",
        "--name",
        "d1",
        "--isolation.no_sandbox",
        "--yes",
    ]);
    assert!(
        text(&refused).contains("forbids running with no sandbox"),
        "{}",
        text(&refused)
    );
    assert!(!world.box_home("d1").exists());
    assert!(!world.boxes().contains("d1"));
    world.policy("unsandboxed = true\n");
    world.ok(&[
        "box",
        "create",
        "--here",
        "--name",
        "d1",
        "--isolation.no_sandbox",
        "--yes",
    ]);
    assert!(
        world.boxes().contains("kind = \"direct\""),
        "{}",
        world.boxes()
    );
    let ran = world.ok(&["box", "run", "d1", "--", "ran", "direct"]);
    assert!(text(&ran).contains("ran direct in d1"), "{}", text(&ran));
    assert!(!text(&ran).contains("by a tool"), "{}", text(&ran));
    // What an agent's tool runs in it is still its.
    let by_tool = world.run_with(
        &["box", "run", "d1", "--", "ran", "direct"],
        &[("LNK_SANDBOX_CALLER_ID", "a1b2c3d4e5f6")],
    );
    assert!(text(&by_tool).contains("by a tool"), "{}", text(&by_tool));
    assert_eq!(world.sandboxed(), "");
    world.policy("unsandboxed = false\n");
    let later = world.fails(&["box", "run", "d1", "--", "ran", "again"]);
    assert!(
        text(&later).contains("forbids running with no sandbox"),
        "{}",
        text(&later)
    );
    // Its sandbox flags are refused together, as Agent's are.
    world.fails(&[
        "box",
        "create",
        "--here",
        "--isolation.no_sandbox",
        "--isolation.sandbox",
        "s.toml",
        "--yes",
    ]);
}

/// A box here with an environment sets it up on this machine as `lnk
/// env setup --here` does, directly with `--no-sandbox`, and runs its
/// stages at every start again at `lnk box start`.
#[test]
fn a_box_here_sets_its_environment_up_on_this_machine() {
    let world = World::new("environment");
    let env = world.temp.join("env.toml");
    std::fs::write(
        &env,
        "schema = 1\nname = \"app\"\nversion = 1\n\n[[stage]]\nname = \"hello\"\n\
         run = \"echo started >> $HOME/started\"\nsandbox = \"run.toml\"\nwhen = \"start\"\n",
    )
    .unwrap();
    std::fs::write(world.temp.join("run.toml"), "schema = 1\n").unwrap();
    let made = world.ok(&[
        "box",
        "create",
        "--here",
        "--name",
        "e1",
        "--isolation.no_sandbox",
        "--env",
        &env.display().to_string(),
        "--yes",
    ]);
    let started = || std::fs::read_to_string(world.home.join("started")).unwrap_or_default();
    assert_eq!(started(), "started\n", "{}", text(&made));
    world.ok(&["box", "stop", "e1"]);
    world.ok(&["box", "start", "e1"]);
    assert_eq!(started(), "started\nstarted\n");
    // Nothing went through a sandbox: the box runs directly.
    assert_eq!(world.sandboxed(), "");
}

/// An environment with a stage and a service, `env.toml` in `world`'s
/// folder with its sandbox file: its path.
fn with_a_service(world: &World) -> String {
    let env = world.temp.join("env.toml");
    std::fs::write(
        &env,
        "schema = 1\nname = \"app\"\nversion = 1\n\n[[stage]]\nname = \"hello\"\n\
         run = \"true\"\nsandbox = \"run.toml\"\n\n[[service]]\nname = \"db\"\n\
         run = \"sleep 300\"\nsandbox = \"run.toml\"\nready = { run = \"true\" }\n",
    )
    .unwrap();
    std::fs::write(
        world.temp.join("run.toml"),
        "schema = 1\n[files]\nread = [\"/opt\"]\n",
    )
    .unwrap();
    env.display().to_string()
}

/// Two boxes here from one environment file have services, files and logs
/// of their own: one with no sandbox leaves the other's in its sandbox,
/// and stopping or deleting one leaves the other's service.
#[test]
fn boxes_here_from_one_environment_have_services_of_their_own() {
    let world = World::new("two-owners");
    let env = with_a_service(&world);
    let create = |name: &str, more: &[&str]| {
        world.ok(&[
            &[
                "box", "create", "--here", "--name", name, "--env", &env, "--yes",
            ],
            more,
        ]
        .concat())
    };
    create("s1", &[]);
    create("s2", &["--isolation.no_sandbox"]);
    let units = |name: &str| -> Vec<String> {
        let folder = match cfg!(target_os = "macos") {
            true => world.home.join("Library/LaunchAgents"),
            false => world.home.join(".config/systemd/user"),
        };
        std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .map(|entry| entry.unwrap())
            .filter(|entry| entry.file_name().to_string_lossy().contains(name))
            .map(|entry| std::fs::read_to_string(entry.path()).unwrap())
            .collect()
    };
    let (first, second) = (units("s1"), units("s2"));
    assert_eq!((first.len(), second.len()), (1, 1), "{first:?} {second:?}");
    assert!(!first[0].contains("--no-sandbox"), "{}", first[0]);
    assert!(second[0].contains("--no-sandbox"), "{}", second[0]);
    world.ok(&["box", "stop", "s1"]);
    assert_eq!((units("s1").len(), units("s2").len()), (0, 1));
    world.ok(&["box", "start", "s1"]);
    world.ok(&["box", "delete", "s2", "--yes"]);
    assert_eq!((units("s1").len(), units("s2").len()), (1, 0));
    // What the deleted one's environment kept goes with it.
    let kept = |name: &str| {
        [".lnk/safe/envs/envs", ".lnk/data/envs/logs"]
            .iter()
            .flat_map(|folder| std::fs::read_dir(world.home.join(folder)).unwrap())
            .any(|entry| entry.unwrap().file_name().to_string_lossy().contains(name))
    };
    assert!(kept("s1") && !kept("s2"));
}

/// What a box here opens, its own sandbox's and each of its environment's
/// stages', is said before it's asked about: with no one to answer,
/// nothing is made.
#[test]
fn a_box_here_says_what_its_sandboxes_open_before_it_asks() {
    let world = World::new("opens");
    let env = with_a_service(&world);
    let spec = world.temp.join("box-sandbox.toml");
    std::fs::write(&spec, "schema = 1\n[files]\nread = [\"/srv\"]\n").unwrap();
    let refused = world.fails(&[
        "box",
        "create",
        "--here",
        "--name",
        "o1",
        "--isolation.sandbox",
        &spec.display().to_string(),
        "--env",
        &env,
    ]);
    let said = text(&refused);
    assert!(said.contains("reads /srv"), "{said}");
    assert!(said.contains("reads /opt"), "{said}");
    assert!(said.contains("--yes"), "{said}");
    assert!(!world.boxes().contains("o1") && !world.box_home("o1").exists());
}

/// Root work of an environment is a box's of its own: on a box that's
/// there, a box here made with it is refused before anything is made.
#[test]
fn a_box_here_with_root_work_is_refused_before_its_made() {
    let world = World::new("root");
    let env = with_a_service(&world);
    let rooted = std::fs::read_to_string(&env).unwrap().replace(
        "run = \"sleep 300\"\nsandbox = \"run.toml\"",
        "run = \"sleep 300\"\nuser = \"root\"",
    );
    std::fs::write(&env, rooted).unwrap();
    let refused = world.fails(&[
        "box", "create", "--here", "--name", "r1", "--env", &env, "--yes",
    ]);
    let said = text(&refused);
    assert!(
        said.contains("root") && said.contains("lnk env create"),
        "{said}"
    );
    assert!(!world.boxes().contains("r1") && !world.box_home("r1").exists());
}

/// A create that made nothing is given again as it was typed: whole where
/// the person said no, and without the options refused where some were.
#[test]
fn a_create_that_made_nothing_is_given_again_as_typed() {
    let world = World::new("again");
    let spec = world.temp.join("box-sandbox.toml");
    std::fs::write(&spec, "schema = 1\n[files]\nread = [\"/srv\"]\n").unwrap();
    let spec = spec.display().to_string();
    let typed = [
        "box",
        "create",
        "here",
        "--name",
        "n1",
        "--isolation.sandbox",
        &spec,
    ];
    let again = format!("lnk {}", typed.join(" "));
    let given = |said: &str| {
        let mut lines = said.lines().map(str::trim);
        lines.any(|line| {
            line.strip_prefix(&again)
                .is_some_and(|l| l.starts_with("  "))
        })
    };
    let refused = [&typed[..], &["--deadline", "2h", "--machine.cpus.min=4"]].concat();
    let said = text(&world.fails(&refused));
    assert!(given(&said), "{again}: {said}");
    let said = text(&world.fails(&[&typed[..], &["--image", "old"]].concat()));
    assert!(given(&said), "{again}: {said}");

    let mut terminal = link_test_kit::terminal::Terminal::open().unwrap();
    terminal.types(&["n"]).unwrap();
    let declined = link_test_kit::env::command(world.bin.join("lnk"), &world.home)
        .args(typed)
        .env("LNK_EXE", world.bin.join("lnk"))
        .env("LNK_SERVICES", "off")
        .stdin(terminal.stdio().unwrap())
        .stdout(terminal.stdio().unwrap())
        .stderr(terminal.stdio().unwrap())
        .status()
        .unwrap();
    let said = terminal.said(std::time::Duration::from_secs(30));
    assert!(!declined.success(), "{said}");
    assert!(said.contains("Didn't make"), "{said}");
    assert!(said.contains("--name n1 --isolation.sandbox"), "{said}");
    assert!(world.boxes().is_empty(), "{}", world.boxes());
}
