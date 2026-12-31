//! Root's keeper of a newer release, which another user of this machine
//! follows, is never replaced by an older one.
use super::*;

/// `lnk secret keeper create` has a newer copy of root's set itself up,
/// and copies nothing over it.
#[test]
fn a_newer_keeper_is_never_replaced_by_an_older_one() {
    let mut world = World::new("keeper-newer");
    let copy = world.dir.join("roots-copy");
    let program = |version: &str| {
        link_test_kit::write_program(
            &copy,
            format!(
                "#!/bin/sh\ncase \"$*\" in --version) echo 'lnk-secret {version}' ;; \
                 *) echo \"$*\" >> \"$0.ran\" ;; esac\n"
            ),
        )
        .unwrap();
    };
    link_test_kit::write_program(
        &world.dir.join("sudo"),
        "#!/bin/sh\necho \"$*\" >> \"$(dirname \"$0\")/sudo.log\"\nexit 1\n",
    )
    .unwrap();
    world.env = vec![
        ("LNK_SUDO", world.dir.join("sudo")),
        (link_core::release::TEST_NEWER_COPY, copy.clone()),
    ];
    let sudo = world.dir.join("sudo.log");

    program("99.0.0");
    let out = world.run(&["keeper", "create"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(!sudo.exists(), "an older build was copied over a newer one");
    assert_eq!(
        std::fs::read_to_string(world.dir.join("roots-copy.ran")).unwrap(),
        "keeper create\n"
    );

    // One no newer is replaced, as root.
    program("0.0.0");
    assert!(!world.run(&["keeper", "create"]).status.success());
    assert!(sudo.exists());
}
