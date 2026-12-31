//! `lnk sandbox workers --install` where root's launcher is of a newer
//! release.

use link_test_kit::TempDir;

/// The user no file is any other's of.
const NOBODY: u32 = 65534;

/// A newer launcher of root's sets itself up, and this one is never copied
/// over it.
#[test]
fn a_newer_launcher_is_never_replaced_by_an_older_one() {
    let home = TempDir::new("workers-newer");
    let kind = home.join("kind.toml");
    std::fs::write(
        &kind,
        "kind = \"box\"\nos = \"ubuntu-24.04\"\narch = \"arm64\"\n",
    )
    .unwrap();
    let copy = home.join("roots-copy");
    link_test_kit::write_program(
        &copy,
        "#!/bin/sh\ncase \"$*\" in --version) echo 'lnk-sandbox 99.0.0' ;; \
         *) echo \"$*\" >> \"$0.ran\" ;; esac\n",
    )
    .unwrap();
    // With no way to become root, so one that installs itself all the same
    // fails the test and leaves this machine as it was.
    let mut command = link_test_kit::env::command("/usr/bin/setpriv", &home);
    command.arg("--no-new-privs");
    if link_test_kit::users::root() {
        for path in [home.path(), &kind, &copy] {
            std::os::unix::fs::chown(path, Some(NOBODY), Some(NOBODY)).unwrap();
        }
        let nobody = NOBODY.to_string();
        command.args(["--reuid", &nobody, "--regid", &nobody, "--clear-groups"]);
    }
    let out = command
        .arg(env!("CARGO_BIN_EXE_lnk-sandbox"))
        .args(["workers", "--install"])
        .env(link_machine::machine::TEST_KIND_FILE, &kind)
        .env(link_core::release::TEST_NEWER_COPY, &copy)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(home.join("roots-copy.ran")).unwrap(),
        "workers --install\n"
    );
}
