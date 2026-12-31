use super::*;

/// An archive holds what's left of a thing when each file here is in it as
/// it is now, whatever else it holds: never one changed or new since, a
/// link, or nothing at all.
#[test]
fn an_archive_holds_what_is_left_only_as_it_is_now() {
    let dir = TempDir::new("archive-holds");
    let here = machine(&dir, "here");
    agent(&here, "coder");
    let data = here.hidden.join("data/agents/coder");
    write(&data.join("chats/one"), "hello");
    write(&data.join("logs/one"), "left out");
    let long =
        here.link
            .join(CODER)
            .join("home")
            .join(format!("{}/{}", "a".repeat(90), "b".repeat(90)));
    write(&long, "a long name");
    let owner = Fake {
        leaves: vec!["logs"],
        ..Fake::default()
    };
    let out = here.archive().join("coder.tar.gz");
    export_one(&here, &owner, "coder", &out).unwrap();
    let held = || holds(&out, &here, &sel("agent.coder"), &owner).unwrap();
    assert!(held());
    // Some of it gone, a folder it can't be exported without among it.
    std::fs::remove_dir_all(here.link.join("Safe/Agents/coder")).unwrap();
    std::fs::remove_file(here.link.join(CODER).join(HOME_NOTES)).unwrap();
    assert!(held());
    let new = here.link.join(CODER).join("home/new.txt");
    write(&new, "new");
    assert!(!held());
    std::fs::remove_file(&new).unwrap();
    std::os::unix::fs::symlink("/nowhere", &new).unwrap();
    assert!(!held());
    std::fs::remove_file(&new).unwrap();
    for changed in ["# review", "# Review, and more"] {
        write(&here.link.join(CODER).join(SKILL), changed);
        assert!(!held(), "{changed}");
    }
    write(&here.link.join(CODER).join(SKILL), "# Review");
    assert!(held());
    std::fs::remove_dir_all(here.link.join(CODER)).unwrap();
    assert!(held());
    std::fs::remove_dir_all(&data).unwrap();
    assert!(!held());
}
