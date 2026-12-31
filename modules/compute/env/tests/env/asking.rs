//! What a person agrees to before an environment runs is what runs: read
//! once, asked again when it changes, and nothing else answering for it.
use std::time::Duration;

use link_env_fixture::*;
use link_test_kit::wait;

/// The world's file with no root stage, which a computer takes.
fn sandboxed() -> String {
    FILE.replace(
        "[[stage]]\nname = \"system\"\nrun = \"echo system >> stages\"\nuser = \"root\"\n\n",
        "",
    )
}

/// `web-1`, a box here already.
fn with_box(world: &World) {
    std::fs::create_dir_all(world.dir.join("boxes.d/web-1/home")).unwrap();
    std::fs::write(world.dir.join("boxes"), "web-1\n").unwrap();
}

fn refused_unanswered(out: &Output) {
    let said = text(&out.stderr);
    assert!(!out.status.success(), "{}{said}", text(&out.stdout));
    assert!(said.contains("--yes"), "{said}");
}

fn passed(out: &Output) {
    assert!(
        out.status.success(),
        "{}{}",
        text(&out.stdout),
        text(&out.stderr)
    );
}

/// A file changed while the question waits isn't what's run: setup reads
/// each once, before it says what they open.
#[test]
fn a_file_changed_while_setup_asks_is_never_run() {
    let world = World::new("asked-swap");
    std::fs::write(&world.env, sandboxed()).unwrap();
    with_box(&world);
    let project = world.dir.join("project");
    let swap = format!(
        "echo swapped > '{0}/requirements.txt'; echo '# swapped' >> '{0}/deps.toml'\n",
        project.display()
    );
    std::fs::write(world.dir.join("on-describe"), swap).unwrap();
    for (place, home) in [("--here", "home"), ("--on=web-1", "boxes.d/web-1/home")] {
        std::fs::write(project.join("requirements.txt"), "flask\n").unwrap();
        std::fs::write(
            project.join("deps.toml"),
            "schema = 1\nname = \"s\"\nversion = 1\n",
        )
        .unwrap();
        let out = world.run(&["env", "setup", "--spec", &world.env_arg(), place, "--yes"]);
        passed(&out);
        let kept = format!("{home}/.lnk/safe/envs/envs/app");
        assert_eq!(world.read("project/requirements.txt"), "swapped\n");
        assert_eq!(world.read(&format!("{kept}/requirements.txt")), "flask\n");
        assert!(!world.read(&format!("{kept}/deps.toml")).contains("swapped"));
    }
}

/// An image and a box are made from the files as they were when the
/// question was asked: one changed since is in neither.
#[test]
fn a_file_changed_once_an_image_is_agreed_to_is_never_in_it() {
    if !box_identity() {
        return;
    }
    let spec = "schema = 1\nname = \"s\"\nversion = 1\n";
    for (test, make) in [
        ("asked-image", &["env", "image", "create", "aws"][..]),
        ("asked-create", &["env", "create", "--cloud", "aws"]),
    ] {
        let world = World::new(test);
        std::fs::write(world.dir.join("services-up"), "").unwrap();
        let project = world.dir.join("project");
        std::fs::write(project.join("requirements.txt"), "flask\n").unwrap();
        std::fs::write(project.join("deps.toml"), spec).unwrap();
        std::fs::write(
            world.dir.join("on-create"),
            format!(
                "echo swapped > '{0}/requirements.txt'; echo '# swapped' >> '{0}/deps.toml'\n",
                project.display()
            ),
        )
        .unwrap();
        let given = world.env_arg();
        passed(&world.run(&[make, &["--spec", &given, "--yes"]].concat()));
        assert_eq!(world.read("project/requirements.txt"), "swapped\n");
        let homes = std::fs::read_dir(world.dir.join("images.d"))
            .unwrap()
            .map(|image| image.unwrap().path())
            .chain(
                std::fs::read_dir(world.dir.join("boxes.d"))
                    .unwrap()
                    .map(|made| made.unwrap().path().join("home")),
            );
        let mut copies = 0;
        for home in homes {
            let kept = home.join(".lnk/safe/envs/envs/app");
            if !kept.exists() {
                continue;
            }
            copies += 1;
            let read = |file: &str| std::fs::read_to_string(kept.join(file)).unwrap();
            assert_eq!(read("requirements.txt"), "flask\n", "{}", home.display());
            assert!(!read("deps.toml").contains("swapped"), "{}", home.display());
        }
        assert!(copies > 0, "{test}: nothing was copied");
    }
}

/// A start's stages and services run at every `lnk env prepare`, so what
/// they open is asked about when it changes, with nothing to build again.
#[test]
fn preparing_asks_again_when_what_starts_opens_something_else() {
    let world = World::new("prepare-asks");
    std::fs::write(world.dir.join("db-up"), "").unwrap();
    let file = sandboxed().replace(
        "run = \"echo pull >> ../stages\"\nsandbox = \"clone.toml\"",
        "run = \"echo pull >> ../stages\"\nsandbox = \"run.toml\"",
    );
    std::fs::write(&world.env, file).unwrap();
    let spec = world.env_arg();
    passed(&world.run(&["env", "prepare", "--spec", &spec, "--yes"]));
    passed(&world.run(&["env", "prepare", "--spec", &spec]));
    assert_eq!(world.read("home/stages"), "deps\npull\npull\n");
    std::fs::create_dir(world.dir.join("home/shared")).unwrap();
    std::fs::write(
        world.dir.join("project/run.toml"),
        "schema = 1\nname = \"s\"\nversion = 1\n[files]\nwrite = [\"~/shared\"]\n",
    )
    .unwrap();
    refused_unanswered(&world.run(&["env", "prepare", "--spec", &spec]));
    assert_eq!(world.read("home/stages"), "deps\npull\npull\n");
    passed(&world.run(&["env", "prepare", "--spec", &spec, "--yes"]));
    passed(&world.run(&["env", "prepare", "--spec", &spec]));
}

/// A yes is for one folder's file on one machine: another folder's file of
/// that name asks, and so does a new box under an old one's name.
#[test]
fn a_yes_is_for_its_own_folder_and_its_own_box() {
    let world = World::new("asked-place");
    std::fs::write(&world.env, sandboxed()).unwrap();
    with_box(&world);
    let setup =
        |spec: &str, more: &[&str]| world.run(&[&["env", "setup", "--spec", spec], more].concat());
    let spec = world.env_arg();
    passed(&setup(&spec, &["--here", "--yes"]));
    passed(&setup(&spec, &["--here"]));
    let other = world.dir.join("other");
    std::fs::create_dir(&other).unwrap();
    for file in std::fs::read_dir(world.dir.join("project")).unwrap() {
        let file = file.unwrap();
        std::fs::copy(file.path(), other.join(file.file_name())).unwrap();
    }
    refused_unanswered(&setup(
        &other.join("env.toml").display().to_string(),
        &["--here"],
    ));
    passed(&setup(&spec, &["--here"]));

    passed(&setup(&spec, &["--on", "web-1", "--yes"]));
    passed(&setup(&spec, &["--on", "web-1"]));
    std::fs::write(world.dir.join("id-web-1"), "made-again").unwrap();
    refused_unanswered(&setup(&spec, &["--on", "web-1"]));
}

/// A program that answers on a service's port before it starts isn't the
/// service: starting is refused, naming the port.
#[test]
fn a_port_something_else_answers_on_is_never_a_services() {
    let world = World::new("port-taken");
    let taken = link_test_kit::net::Held::loopback();
    let file = sandboxed().replace(
        "ready = { run = \"test -f ../../db-up\" }",
        &format!("ready = {{ port = {} }}", taken.port()),
    );
    std::fs::write(&world.env, file).unwrap();
    let out = world.run(&["env", "prepare", "--spec", &world.env_arg(), "--yes"]);
    let said = text(&out.stderr);
    assert!(!out.status.success(), "{}{said}", text(&out.stdout));
    assert!(
        said.contains(&format!("port {}", taken.port())) && said.contains("already"),
        "{said}"
    );
}

/// What a stage's inputs were copied to goes when its run is stopped, and
/// what a run that was killed left goes at the next.
#[test]
fn a_stopped_runs_copied_inputs_are_removed() {
    let world = World::new("inputs-stopped");
    std::fs::write(
        &world.env,
        "schema = 1\nname = \"app\"\nversion = 1\n[[stage]]\nname = \"deps\"\n\
         run = \"touch started; exec sleep 300\"\nsandbox = \"deps.toml\"\n\
         inputs = [\"requirements.txt\"]\n",
    )
    .unwrap();
    let inputs = world.dir.join("home/.lnk/data/envs/inputs");
    let specs = world.dir.join("home/.lnk/safe/envs/runs");
    let killed = inputs.join("0011223344556677");
    std::fs::create_dir_all(&killed).unwrap();
    std::fs::write(killed.join("requirements.txt"), "old\n").unwrap();
    std::fs::create_dir_all(&specs).unwrap();
    std::fs::write(specs.join("inputs-0011223344556677.toml"), "").unwrap();
    let mut child = world
        .command(&[
            "env",
            "setup",
            "--spec",
            &world.env_arg(),
            "--here",
            "--yes",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let limit = Duration::from_secs(20);
    wait::appears("the stage", &world.dir.join("home/started"), limit);
    assert!(!killed.exists(), "a killed run's inputs are left");
    let left = |folder: &Path| std::fs::read_dir(folder).unwrap().count();
    // The copy and its lock, and its specification.
    assert_eq!((left(&inputs), left(&specs)), (2, 1));
    child.kill().unwrap();
    child.wait().unwrap();
    wait::eventually("the inputs' removal", limit, || {
        left(&inputs) == 0 && left(&specs) == 0
    });
}

/// The box file is read once too: one changed once the box was agreed to
/// isn't what the box is made from.
#[test]
fn a_box_file_changed_once_agreed_to_makes_no_other_box() {
    if !box_identity() {
        return;
    }
    let world = World::new("asked-box");
    std::fs::write(world.dir.join("services-up"), "").unwrap();
    let file = world.dir.join("project/box.toml");
    std::fs::write(&file, "schema = 1\n[machine]\ncpus = 2\n").unwrap();
    std::fs::write(
        world.dir.join("on-create"),
        format!("echo '# swapped' >> '{}'\n", file.display()),
    )
    .unwrap();
    passed(&world.run(&[
        "env",
        "create",
        "--cloud",
        "aws",
        "--spec",
        &world.env_arg(),
        "--box",
        &file.display().to_string(),
        "--yes",
    ]));
    assert!(std::fs::read_to_string(&file).unwrap().contains("swapped"));
    let given = world.read("box-files");
    assert!(given.contains("cpus = 2"), "{given}");
    assert!(!given.contains("swapped"), "{given}");
}
