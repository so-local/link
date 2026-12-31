//! What a compiler makes runs in the folders a sandbox writes, where its
//! toolchain is granted, and nowhere else.

use super::*;

/// `script` in a shell with the project and `more` to write and `toolchain`
/// granted beside the shell's: what it printed, and what was said.
fn run(world: &World, toolchain: &str, write: &str, script: &str) -> (String, String) {
    let shell = ["run", "--commands.toolchains", "shell"];
    let its = ["--commands.toolchains", toolchain, "--files.write", write];
    let command = ["--", "/bin/sh", "-c", script];
    let output = world.lnk(&[&shell[..], &its, &command].concat()).output();
    let output = output.unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        said.split_whitespace().collect::<Vec<_>>().join(" "),
    )
}

/// Makes a program by copying one: a compiler here may be missing, and a
/// linker's own output is no more than bytes in a file.
const MADE: &str = "mkdir -p deep && cp /usr/bin/true deep/made && ./deep/made && echo ran";

#[test]
fn what_is_compiled_runs_where_the_toolchain_compiles() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let world = World::new("compiled");
    for toolchain in ["c", "rust", "go"] {
        let (ran, said) = run(&world, toolchain, ".", MADE);
        assert_eq!(ran, "ran\n", "{toolchain}: {said}");
    }
    for toolchain in ["git", "node", "python", "shell"] {
        let (ran, said) = run(&world, toolchain, ".", MADE);
        assert_eq!(ran, "", "{toolchain}");
        assert!(
            said.contains("--commands.toolchains c, go or rust"),
            "{said}"
        );
    }
    // Never from a folder for temporary files, nor in one only read.
    let shared = "cp /usr/bin/true /tmp/made && /tmp/made && echo ran";
    assert_eq!(run(&world, "c", ".", shared).0, "");
    let beside = world.home.join("beside");
    std::fs::create_dir(&beside).unwrap();
    std::fs::copy("/usr/bin/true", beside.join("made")).unwrap();
    let output = world
        .lnk(&["run", "--commands.toolchains", "shell"])
        .args(["--commands.toolchains", "c", "--files.write", "."])
        .args(["--files.read", "~/beside", "--", "/bin/sh", "-c"])
        .arg("cat ~/beside/made > /dev/null && echo read; ~/beside/made && echo ran")
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout), "read\n");
}

/// Also where the folder is made as the run starts, holds the program the
/// run is given, or is reached through a link of root's, as any other's is
/// refused.
#[test]
fn what_is_compiled_runs_through_a_link_and_as_the_runs_own_program() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let world = World::new("compiled-link");
    let real = world.home.join("real");
    std::fs::create_dir_all(real.join("app")).unwrap();
    std::fs::write(real.join("app/Cargo.toml"), "").unwrap();
    std::os::unix::fs::symlink(&real, world.home.join("linked")).unwrap();
    std::os::unix::fs::symlink(real.join("app"), world.home.join("direct")).unwrap();
    // Inside, a folder is where it really is.
    let mut writes = vec![("~/later", "~/later")];
    if link_test_kit::gate::root() {
        writes.extend([("~/linked/app", "~/real/app"), ("~/direct", "~/real/app")]);
    }
    for (write, there) in writes {
        let script = format!("cd {there} && {MADE}");
        let (ran, said) = run(&world, "rust", write, &script);
        assert_eq!(ran, "ran\n", "{write}: {said}");
    }
    std::fs::copy("/usr/bin/true", real.join("made")).unwrap();
    let output = world
        .lnk(&["run", "--commands.toolchains", "rust"])
        .args(["--files.write", "~/real", "--"])
        .arg(real.join("made"))
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
}

/// `check` expects it, and a file is asked about again once what it opens
/// grew.
#[test]
fn a_compilers_grant_is_checked_and_shown() {
    if !link_test_kit::gate::sandbox_with_landlock()
        || !link_test_kit::out_of_tmp(Path::new(env!("CARGO_TARGET_TMPDIR")))
    {
        return;
    }
    let world = World::for_specs("compiled-check");
    let grants = [
        "--commands.toolchains",
        "shell",
        "--commands.toolchains",
        "c",
    ];
    let check = [&["check"][..], &grants, &["--files.write", "."]].concat();
    let output = world.lnk(&check).output().unwrap();
    let shown = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{shown}");
    let runs = "allowed  run a file it wrote through /proc/self/fd";
    assert!(shown.contains(runs), "{shown}");
    let file = world.home.join("app.toml");
    let text = "schema = 1\n[files]\nwrite = [\"~/work\"]\n[commands]\ntoolchains = [\"c\"]\n";
    std::fs::write(&file, text).unwrap();
    let run = ["run", "--spec", "../app.toml", "--", "cc", "--version"];
    let output = world.lnk(&run).output().unwrap();
    let asked = String::from_utf8_lossy(&output.stderr);
    assert!(asked.contains("runs any program made in"), "{asked}");
}

/// `script` run by a shell with `toolchains` granted beside its own and the
/// project to write: what it printed, and what was said.
fn granted(world: &World, toolchains: &[&str], script: &str) -> (String, String) {
    let mut args = vec!["run", "--commands.toolchains", "shell"];
    for toolchain in toolchains {
        args.extend(["--commands.toolchains", toolchain]);
    }
    args.extend(["--files.write", ".", "--", "/bin/sh", "-c", script]);
    let output = world.lnk(&args).output().unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        said.split_whitespace().collect::<Vec<_>>().join(" "),
    )
}

/// A script in a folder the sandbox writes runs by its own name where its
/// interpreter may, as `venv/bin/pip` and `node_modules/.bin/tsc` are run.
#[cfg(target_os = "linux")]
#[test]
fn a_script_it_wrote_runs_where_its_interpreter_may() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let world = World::new("scripts-written");
    let python = "python3 -m venv --without-pip env/deep && \
        printf '#!%s/env/deep/bin/python3\\nprint(\"ran\")\\n' \"$PWD\" > env/deep/bin/tool && \
        chmod +x env/deep/bin/tool && env/deep/bin/tool";
    let (ran, said) = granted(&world, &["python"], python);
    assert_eq!(ran, "ran\n", "{said}");
    // By a link to it, as a package's commands are.
    let linked = "mkdir -p node_modules/.bin node_modules/tool && \
        printf '#!/bin/sh\\necho ran\\n' > node_modules/tool/run && chmod +x node_modules/tool/run && \
        ln -s ../tool/run node_modules/.bin/tool && node_modules/.bin/tool";
    let (ran, said) = granted(&world, &[], linked);
    assert_eq!(ran, "ran\n", "{said}");
    // Not where its interpreter isn't granted, whose toolchain is named.
    let other = "printf '#!%s\\nprint(1)\\n' /usr/bin/python3 > other && chmod +x other && ./other";
    let (ran, said) = granted(&world, &[], other);
    assert_eq!(ran, "", "{said}");
    assert!(said.contains("--commands.toolchains python"), "{said}");
}

/// Nothing compiled runs with it: not by its name, as a script's
/// interpreter, by a chain of them, or by a descriptor of it.
#[cfg(target_os = "linux")]
#[test]
fn a_script_brings_nothing_compiled_with_it() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let world = World::new("scripts-compiled");
    let made = "cp /usr/bin/true made; ";
    let mut through = Vec::new();
    for way in [
        "./made",
        "printf '#!%s/made\\n' \"$PWD\" > s; chmod +x s; ./s",
        "printf '#!./made\\n' > s; chmod +x s; ./s",
        "printf '#!%s/made\\n' \"$PWD\" > a; printf '#!%s/a\\n' \"$PWD\" > s; chmod +x a s; ./s",
        "ln -s made l; ./l",
        "exec 7<made; /proc/self/fd/7",
        "exec 7<made; /dev/fd/7",
        "exec 7<made; rm made; /proc/self/fd/7",
        // Ways the watch once read as itself, or not at all.
        "/dev/stdin <made",
        "ln -s /proc/self/fd/0 l; ./l <made",
        "mkdir -p in; cp made in/x; printf '#!/bin/sh\\n' > x; chmod +x x; ln -s /proc/self/cwd/x l; cd in; ../l",
        "exec 7<made; printf '#!/proc/self/fd/7\\n' > s; chmod +x s; ./s",
        "exec 7<made; printf '#!/dev/fd/7\\n' > s; chmod +x s; ./s",
        "cp made \"$(printf 'x\\r')\"; printf '#!/bin/sh\\n' > x; chmod +x x; printf '#!%s/x\\r\\n' \"$PWD\" > s; chmod +x s; ./s",
        "cp made \"$(printf 'x\\377')\"; printf '#!%s/x\\377\\n' \"$PWD\" > s; chmod +x s; ./s",
        "mkdir gone; cd gone; rmdir ../gone; ../made",
        "/proc/self/cwd/made",
        "/proc/self/root/$PWD/made",
        "/proc/$$/cwd/made",
    ] {
        let script = format!("rm -rf made s a l x* in; {made}{way} && echo ran");
        let (ran, _) = granted(&world, &["python"], &script);
        if !ran.is_empty() {
            through.push(way);
        }
    }
    assert!(through.is_empty(), "{through:#?}");
    let (_, said) = granted(&world, &["python"], "cp /usr/bin/true made; ./made");
    assert!(
        said.contains("--commands.toolchains c, go or rust"),
        "{said}"
    );
}

/// Nothing runs from a temporary folder, and its refusal names what works:
/// a script's interpreter, a folder it writes, never a grant it has.
#[cfg(target_os = "linux")]
#[test]
fn a_refusal_in_a_temporary_folder_names_what_works() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let world = World::new("scripts-temporary");
    let script = "printf '#!/bin/sh\\necho ran\\n' > /tmp/s; chmod +x /tmp/s; /tmp/s";
    let (ran, said) = granted(&world, &["c"], script);
    assert_eq!(ran, "");
    assert!(said.contains("/bin/sh /tmp/s"), "{said}");
    assert!(!said.contains("--commands.toolchains"), "{said}");
    let (ran, said) = granted(
        &world,
        &["c"],
        "cp /usr/bin/true /tmp/m; /tmp/m && echo ran",
    );
    assert_eq!(ran, "");
    assert!(
        said.contains("move it to a folder the sandbox writes"),
        "{said}"
    );
    assert!(!said.contains("--commands.toolchains"), "{said}");
}

/// A folder granted by a link to it is the folder it leads to: its scripts
/// run, and nothing compiled there does. Only root's own link is followed.
#[cfg(target_os = "linux")]
#[test]
fn a_folder_granted_by_a_link_runs_scripts_alone() {
    if !link_test_kit::gate::root() || !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let world = World::new("scripts-linked");
    std::fs::create_dir(world.home.join("real")).unwrap();
    std::os::unix::fs::symlink(world.home.join("real"), world.home.join("linked")).unwrap();
    let script = "cd ~/real && printf '#!/bin/sh\\necho script\\n' > s && chmod +x s && ./s; \
                  cp /usr/bin/true made && ./made && echo compiled";
    let (ran, said) = run(&world, "python", "~/linked", script);
    assert_eq!(ran, "script\n", "{said}");
}

/// What runs the same as ever: a program again by its own link in `/proc`,
/// and a search of `PATH` past folders without it.
#[cfg(target_os = "linux")]
#[test]
fn programs_start_as_they_do_outside() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let world = World::new("scripts-others");
    let again = r#"python3 -c 'import os
os.execv("/proc/self/exe", ["python3", "-c", "print(1)"])'"#;
    let (ran, said) = granted(&world, &["python"], again);
    assert_eq!(ran, "1\n", "{said}");
    let search = "PATH=/nowhere:/usr/bin:/bin; env true && echo ran; ./missing";
    let (ran, said) = granted(&world, &[], search);
    assert_eq!(ran, "ran\n", "{said}");
    assert!(said.contains("not found"), "{said}");
}
