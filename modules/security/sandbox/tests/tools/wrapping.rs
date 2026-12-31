//! What `lnk sandbox wrap` refuses, whoever asks: a cloud machine's own
//! network, and a build folder made anywhere but where the sandbox writes.

use std::io::Write;
use std::path::Path;
use std::process::Stdio;

use link_test_kit::TempDir;

use super::lnk;

/// `request` sent to `lnk sandbox wrap`, as on a cloud's machine when
/// `cloud`: whether it was wrapped, and what it said.
fn wrapped(root: &Path, request: &serde_json::Value, cloud: bool) -> (bool, String) {
    let mut wrap = lnk(root, &["wrap"])
        .envs(cloud.then_some(("LNK_TEST_ON_CLOUD", "1")))
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = wrap.stdin.take().unwrap();
    input.write_all(request.to_string().as_bytes()).unwrap();
    drop(input);
    let output = wrap.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&output.stdout).to_string()
        + &String::from_utf8_lossy(&output.stderr);
    (output.status.success(), said)
}

/// Whoever makes the confinement, an agent's too, none is given a cloud
/// machine's own network.
#[test]
fn a_clouds_own_network_is_wrapped_for_no_one() {
    if !link_test_kit::gate::bubblewrap() {
        return;
    }
    let root = TempDir::new("wrap-cloud");
    let request = serde_json::json!({
        "confinement": {
            "name": "hosted", "write": [], "read": [], "commands": "any",
            "net": {"host": {"ports": [], "localhost": false}},
        },
        "argv": ["/bin/true"],
    });
    let (ok, said) = wrapped(&root, &request, true);
    assert!(!ok && said.contains("cloud's machine"), "{said}");
}

/// A build folder, and a scratch folder in one, are made only once their
/// place is known to be the sandbox's to write: a refused confinement
/// makes none, and a link inside one leads nowhere.
#[test]
fn a_build_folder_is_made_only_where_the_sandbox_writes() {
    if !link_test_kit::gate::bubblewrap() {
        return;
    }
    let root = TempDir::new("wrap-builds");
    let request = |write: &Path, build: &Path, scratch: &Path| {
        serde_json::json!({
            "confinement": {
                "name": "builds", "write": [write], "read": [], "commands": "any",
                "builds": [build], "variables": {"SCRATCH": scratch}, "net": "closed",
            },
            "argv": ["/bin/true"],
        })
    };
    let closed = root.join(".lnk/safe/envs");
    std::fs::create_dir_all(&closed).unwrap();
    let target = closed.join("target");
    let (ok, said) = wrapped(
        &root,
        &request(&closed, &target, &target.join("tmp")),
        false,
    );
    assert!(!ok && said.contains("Link's settings"), "{said}");
    assert!(!target.exists(), "made before it was refused");

    let (work, elsewhere) = (root.join("work"), root.join("elsewhere"));
    std::fs::create_dir_all(work.join("target")).unwrap();
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, work.join("target/out")).unwrap();
    std::os::unix::fs::symlink(&elsewhere, work.join("linked")).unwrap();
    for (build, scratch) in [
        ("target", "target/out/tmp"),
        ("linked/made", "linked/made/tmp"),
    ] {
        let (ok, said) = wrapped(
            &root,
            &request(&work, &work.join(build), &work.join(scratch)),
            false,
        );
        assert!(!ok && said.contains("leads out"), "{build}: {said}");
        assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0, "{build}");
    }
}
