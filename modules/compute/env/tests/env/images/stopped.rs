//! A build stopped at each of its steps, and what the next finds of it.

use super::*;

/// Starts the build of `world`'s image as a terminal's foreground job,
/// waits until `under_way`, and sends its whole group Ctrl-C, as a
/// terminal does.
fn build_interrupted(world: &World, under_way: impl Fn() -> bool) -> std::process::Child {
    build_signaled(world, under_way, libc::SIGINT)
}

/// [`build_interrupted`], its group sent `signal` instead.
fn build_signaled(
    world: &World,
    under_way: impl Fn() -> bool,
    signal: libc::c_int,
) -> std::process::Child {
    let stderr = std::fs::File::create(world.dir.join("stderr")).unwrap();
    let mut command = world.command(&[
        "env",
        "image",
        "create",
        "--cloud",
        "aws",
        "--spec",
        &world.env_arg(),
        "--yes",
    ]);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(stderr);
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let child = command.spawn().unwrap();
    link_test_kit::wait::eventually(
        "the build under way",
        std::time::Duration::from_secs(20),
        || under_way().then_some(()),
    );
    link_test_kit::process::signal_group(&child, signal);
    child
}

/// [`build_interrupted`]'s end: how it ended, and what it said.
fn build_stopped(
    world: &World,
    under_way: impl Fn() -> bool,
) -> (std::process::ExitStatus, String) {
    let mut child = build_interrupted(world, under_way);
    let ended = link_test_kit::wait::eventually(
        "the stopped build's end",
        std::time::Duration::from_secs(20),
        || child.try_wait().unwrap(),
    );
    (ended, world.read("stderr"))
}

/// Ctrl-C while an image's stages run deletes the box it's built on
/// before the build ends, and says so at once.
#[test]
fn a_build_stopped_in_a_stage_deletes_its_box() {
    if !box_identity() {
        return;
    }
    let world = World::new("build-stopped-in-stage");
    let slow = FILE.replace("echo deps >> stages", "echo deps >> stages; exec sleep 300");
    std::fs::write(&world.env, slow).unwrap();
    let machine = format!("app-image-{}", &hash_of(&world)[..6]);
    let stages = format!("boxes.d/{machine}/home/stages");
    let (ended, said) = build_stopped(&world, || world.read(&stages).contains("deps"));
    assert_eq!(world.read("boxes"), "", "the box still runs: {said}");
    assert_eq!(world.read("removed"), format!("{machine}\n"));
    assert_eq!(ended.code(), Some(130), "{said}");
    assert!(said.contains("Stopping"), "{said}");
    assert!(!world.read("lnk.log").contains("box image create"));
}

/// Ctrl-C while a build's box is asked for never cuts off its cloud's
/// answer, so the box that's made is known and deleted; once it's made,
/// its setup isn't waited for.
#[test]
fn a_build_stopped_as_its_box_is_made_deletes_it() {
    let world = World::new("build-stopped-in-create");
    let machine = format!("app-image-{}", &hash_of(&world)[..6]);
    let root = world.dir.display();
    std::fs::write(
        world.dir.join("on-create"),
        format!("touch {root}/asked; sleep 1\n"),
    )
    .unwrap();
    std::fs::write(world.dir.join("on-made"), "exec sleep 300\n").unwrap();
    let (ended, said) = build_stopped(&world, || world.dir.join("asked").exists());
    assert_eq!(world.read("removed"), format!("{machine}\n"), "{said}");
    assert_eq!(world.read("boxes"), "", "the box still runs: {said}");
    assert_eq!(ended.code(), Some(130), "{said}");
}

/// A second Ctrl-C quits before the box is deleted, and says the command
/// that deletes it: the box its cloud is still making is one this
/// computer knows.
#[test]
fn a_build_quit_before_its_box_is_deleted_says_how_to() {
    let world = World::new("build-quit");
    let machine = format!("app-image-{}", &hash_of(&world)[..6]);
    let root = world.dir.display();
    std::fs::write(
        world.dir.join("on-create"),
        format!("touch {root}/asked; while ! [ -f {root}/answer ]; do sleep 0.1; done\n"),
    )
    .unwrap();
    let asked = world.dir.join("asked");
    let mut child = build_interrupted(&world, || asked.exists());
    link_test_kit::wait::eventually(
        "what the first Ctrl-C says",
        std::time::Duration::from_secs(20),
        || world.read("stderr").contains("Stopping").then_some(()),
    );
    link_test_kit::process::interrupt_group(&child);
    let ended = child.wait().unwrap();
    let said = world.read("stderr");
    assert_eq!(ended.code(), Some(130), "{said}");
    assert!(
        said.contains(&format!("lnk box delete {machine}")),
        "{said}"
    );
    std::fs::write(world.dir.join("answer"), "").unwrap();
    link_test_kit::wait::eventually(
        "the box its cloud was making",
        std::time::Duration::from_secs(20),
        || (world.read("boxes") == format!("{machine}\n")).then_some(()),
    );
}

/// A closed terminal hangs its command up twice, from its shell and as its
/// session ends: that's one stop, which deletes the box.
#[test]
fn a_build_whose_terminal_closes_deletes_its_box() {
    if !box_identity() {
        return;
    }
    let world = World::new("build-hung-up");
    let slow = FILE.replace("echo deps >> stages", "echo deps >> stages; exec sleep 300");
    std::fs::write(&world.env, slow).unwrap();
    let machine = format!("app-image-{}", &hash_of(&world)[..6]);
    let stages = format!("boxes.d/{machine}/home/stages");
    let mut child = build_signaled(
        &world,
        || world.read(&stages).contains("deps"),
        libc::SIGHUP,
    );
    link_test_kit::wait::eventually(
        "what the first hang-up says",
        std::time::Duration::from_secs(20),
        || world.read("stderr").contains("Stopping").then_some(()),
    );
    link_test_kit::process::signal_group(&child, libc::SIGHUP);
    link_test_kit::wait::eventually(
        "the stopped build's end",
        std::time::Duration::from_secs(20),
        || child.try_wait().unwrap(),
    );
    let said = world.read("stderr");
    assert_eq!(world.read("boxes"), "", "the box still runs: {said}");
    assert_eq!(world.read("removed"), format!("{machine}\n"));
}

/// Ctrl-C as the image is saved says the cloud may still be saving it, and
/// what shows it.
#[test]
fn a_build_stopped_in_its_save_names_the_image() {
    if !box_identity() {
        return;
    }
    let world = World::new("build-stopped-in-save");
    let root = world.dir.display();
    std::fs::write(
        world.dir.join("on-save"),
        format!("touch {root}/saving; exec sleep 300\n"),
    )
    .unwrap();
    let (ended, said) = build_stopped(&world, || world.dir.join("saving").exists());
    assert_eq!(world.read("boxes"), "", "the box still runs: {said}");
    assert_eq!(ended.code(), Some(130), "{said}");
    assert!(said.contains("lnk box image list aws --hash"), "{said}");
}

/// An image whose save failed starts no box: it's deleted, and built again.
#[test]
fn an_image_whose_save_failed_is_built_again() {
    if !box_identity() {
        return;
    }
    let world = World::new("image-failed");
    std::fs::write(world.dir.join("services-up"), "").unwrap();
    std::fs::write(world.dir.join("image-left"), "failed").unwrap();
    let (ok, said) = started(&world);
    assert!(ok, "{said}");
    let name = format!("app-{}\n", &hash_of(&world)[..8]);
    assert_eq!(world.read("images-deleted"), name, "{said}");
    assert!(world.read("lnk.log").contains("box image create"), "{said}");
}

/// An image its cloud is still saving is waited for, whether a box or the
/// image is asked for, and none is built: the build would be paid for, and
/// its name is taken. Ready, it's said before anything is billed.
#[test]
fn an_image_still_being_saved_is_waited_for() {
    if !box_identity() {
        return;
    }
    for command in [&["env", "create"][..], &["env", "image", "create"]] {
        let world = World::new(&format!("image-pending-{}", command.len()));
        std::fs::write(world.dir.join("services-up"), "").unwrap();
        let image = format!("images.d/{}/app", hash_of(&world));
        std::fs::create_dir_all(world.dir.join(image)).unwrap();
        let left = world.dir.join("image-left");
        std::fs::write(&left, "pending").unwrap();
        let (ok, said) = std::thread::scope(|scope| {
            let start = scope.spawn(|| ran(&world, command));
            let waits = || {
                let said_so = world.read("lnk.log").matches("box image list").count() >= 3;
                (said_so || start.is_finished()).then_some(())
            };
            link_test_kit::wait::eventually(
                "the start asks again",
                std::time::Duration::from_secs(20),
                waits,
            );
            // Read by the start alone, so it's never half gone.
            if left.exists() {
                std::fs::remove_file(&left).unwrap();
            }
            start.join().unwrap()
        });
        assert!(ok, "{said}");
        assert!(said.contains("is still saving the image"), "{said}");
        let log = world.read("lnk.log");
        assert!(!log.contains("box image create"), "{log}");
        if command.len() == 3 {
            assert!(!log.contains("box create"), "{log}");
            let (ok, said) = ran(&world, command);
            assert!(ok && said.contains("already"), "{said}");
        }
    }
}

/// `lnk env create` in `world`: whether it made the box, and what it said.
fn started(world: &World) -> (bool, String) {
    ran(world, &["env", "create"])
}

/// `command` in `world`, in aws from its file: whether it succeeded, and
/// what it said.
fn ran(world: &World, command: &[&str]) -> (bool, String) {
    let spec = world.env_arg();
    let output = world
        .command(&[command, &["--cloud", "aws", "--spec", &spec, "--yes"]].concat())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let said = [output.stdout, output.stderr].concat();
    (
        output.status.success(),
        String::from_utf8_lossy(&said).into_owned(),
    )
}
