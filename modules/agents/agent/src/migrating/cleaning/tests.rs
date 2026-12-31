use super::*;

fn traces(more: &[(Kind, &'static str)]) -> Vec<Trace> {
    let mut traces = vec![
        Trace::new(Kind::Home, "~/.otter"),
        Trace::new(Kind::Secrets, "~/.otter/.env"),
        Trace::new(Kind::Program, "~/.local/bin/otter"),
    ];
    traces.extend(more.iter().map(|(kind, at)| Trace::new(*kind, at)));
    traces
}

/// An install in `home` holding `files`, its agents found by `traces`.
fn install(home: &Path, traces: &[Trace], files: &[&str]) -> Found {
    for file in [".otter/.env", ".otter/memory.md", ".local/bin/otter"]
        .iter()
        .chain(files)
    {
        let path = home.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "").unwrap();
    }
    find("otter", traces, home, "501").unwrap()
}

fn record(agent: &str, places: &[&str]) -> Record {
    Record {
        agent: agent.into(),
        from: "otter".into(),
        to: "link".into(),
        kept: Kept::Install {
            harness: "otter".into(),
            places: places.iter().map(|p| Relative::new(p).unwrap()).collect(),
            services: Vec::new(),
        },
        written: None,
        copied: None,
        deleted: false,
    }
}

/// What cleaning `record` removes and leaves, relative to `home`.
fn cleaned(
    record: &Record,
    records: &[Record],
    found: &Found,
    home: &Path,
) -> (Vec<String>, Vec<(String, String)>) {
    let done = cleaning(record, records, Some(found), home).unwrap();
    let named = |path: &Path| path.strip_prefix(home).unwrap().display().to_string();
    (
        done.goes.iter().map(|p| named(p)).collect(),
        done.stays
            .iter()
            .map(|(p, needed)| (named(p), needed.clone()))
            .collect(),
    )
}

fn agent(name: &str) -> String {
    name.into()
}

/// Hermes's shape: a profile is a whole home of its own, so one left out
/// keeps its own, the program it runs and what that program runs from the
/// install's home, and the rest goes.
#[test]
fn a_profile_left_out_keeps_its_home_alone() {
    let home = link_test_kit::TempDir::new("clean-profile");
    let traces = traces(&[
        (Kind::Package, "~/.otter/code"),
        (Kind::Package, "~/.otter/tools"),
        (Kind::Profile, "~/.otter/profiles/{agent}"),
    ]);
    let found = install(
        &home,
        &traces,
        &[
            ".otter/code/bin/otter",
            ".otter/tools/python",
            ".otter/profiles/work/memory.md",
            ".otter/profiles/old/memory.md",
        ],
    );
    let main = record("main", &[".otter", ".otter/.env", ".local/bin/otter"]);
    let old = record("old", &[".otter/profiles/old"]);
    let (goes, stays) = cleaned(&main, std::slice::from_ref(&main), &found, &home);
    assert_eq!(goes, [".otter/.env", ".otter/memory.md"]);
    assert_eq!(
        stays,
        [
            (".local/bin/otter".into(), agent("old")),
            (".otter/code".into(), agent("old")),
            (".otter/profiles/old".into(), agent("old")),
            (".otter/profiles/work".into(), agent("work")),
            (".otter/tools".into(), agent("old")),
        ]
    );
    // One brought in has its own record, which removes its folder alone.
    let both = [main.clone(), old.clone()];
    let (goes, stays) = cleaned(&old, &both, &found, &home);
    assert_eq!((goes, stays.len()), (vec![".otter/profiles/old".into()], 0));
    // With no profile left, what they ran from goes with the home.
    std::fs::remove_dir_all(home.join(".otter/profiles")).unwrap();
    let found = find("otter", &traces, &home, "501").unwrap();
    let (goes, stays) = cleaned(&main, std::slice::from_ref(&main), &found, &home);
    assert_eq!(goes, [".local/bin/otter", ".otter"]);
    assert!(stays.is_empty(), "{stays:?}");
}

/// OpenClaw's shape: an agent left out runs from the home the install's
/// agents share, so only the folders of those brought in go.
#[test]
fn an_agent_sharing_the_home_keeps_all_but_the_others_folders() {
    let home = link_test_kit::TempDir::new("clean-shared");
    let traces = traces(&[
        (Kind::Agent, "~/.otter/agents/{agent}"),
        (Kind::Agent, "~/.otter/workspace{-agent}"),
    ]);
    let found = install(
        &home,
        &traces,
        &[
            ".otter/agents/main/one",
            ".otter/workspace/one",
            ".otter/agents/work/one",
            ".otter/workspace-work/one",
        ],
    );
    let main = record("main", &[".otter", ".otter/.env", ".local/bin/otter"]);
    let (goes, stays) = cleaned(&main, std::slice::from_ref(&main), &found, &home);
    assert_eq!(goes, [".otter/agents/main", ".otter/workspace"]);
    assert_eq!(
        stays,
        [
            (".local/bin/otter".into(), agent("work")),
            (".otter".into(), agent("work")),
        ]
    );
    // Brought in and not cleaned yet, it keeps its own folders alone; and
    // once it is, the whole install goes.
    let work = record("work", &[".otter/agents/work", ".otter/workspace-work"]);
    let both = [main.clone(), work.clone()];
    let (_, stays) = cleaned(&main, &both, &found, &home);
    assert_eq!(stays.len(), 2, "{stays:?}");
    let (goes, stays) = cleaned(&work, &both, &found, &home);
    assert_eq!(goes, [".otter/agents/work", ".otter/workspace-work"]);
    assert!(stays.is_empty(), "{stays:?}");
    for folder in ["agents/work", "workspace-work"] {
        std::fs::remove_dir_all(home.join(".otter").join(folder)).unwrap();
    }
    let found = find("otter", &traces, &home, "501").unwrap();
    let (goes, stays) = cleaned(&main, std::slice::from_ref(&main), &found, &home);
    assert_eq!(goes, [".local/bin/otter", ".otter"]);
    assert!(stays.is_empty(), "{stays:?}");
}

/// A home that's a link stays whole where something behind it does.
#[test]
fn a_linked_home_is_never_cleaned_through() {
    let home = link_test_kit::TempDir::new("clean-linked");
    std::fs::create_dir_all(home.join("dotfiles")).unwrap();
    std::os::unix::fs::symlink(home.join("dotfiles"), home.join(".otter")).unwrap();
    let traces = traces(&[(Kind::Profile, "~/.otter/profiles/{agent}")]);
    let found = install(&home, &traces, &[".otter/profiles/work/memory.md"]);
    let main = record("main", &[".otter"]);
    let (goes, stays) = cleaned(&main, std::slice::from_ref(&main), &found, &home);
    assert!(goes.is_empty(), "{goes:?}");
    assert_eq!(stays, [(".otter".into(), agent("work"))]);
}

/// Dotfiles linked in place of the home: with nobody left running from them,
/// the link goes, whole, and nothing behind it is moved, the install's own
/// folders under it included.
#[test]
fn a_linked_home_goes_as_the_link_alone() {
    let home = link_test_kit::TempDir::new("clean-link-alone");
    std::fs::create_dir_all(home.join("dotfiles")).unwrap();
    std::os::unix::fs::symlink(home.join("dotfiles"), home.join(".otter")).unwrap();
    let traces = traces(&[(Kind::Agent, "~/.otter/agents/{agent}")]);
    let found = install(
        &home,
        &traces,
        &[".otter/agents/main/one", ".otter/agents/work/one"],
    );
    let main = record("main", &[".otter"]);
    let work = record("work", &[".otter/agents/work"]);
    let both = [main.clone(), work.clone()];
    // The link goes with the last agent behind it, whichever that is.
    for one in [&work, &main] {
        let done = cleaning(one, &both, Some(&found), &home).unwrap();
        assert!(done.goes.is_empty(), "{:?}", done.goes);
        assert!(done.stays.is_empty(), "{:?}", done.stays);
        let [(_, others)] = done.waits.as_slice() else {
            panic!("{}: {:?}", one.agent, done.waits);
        };
        assert_eq!(others.len(), 1, "{}: {others:?}", one.agent);
        let alone = cleaning(one, std::slice::from_ref(one), Some(&found), &home);
        // With the other never brought in, it stays for that one.
        assert!(alone.unwrap().goes.is_empty(), "{}", one.agent);
    }
}
