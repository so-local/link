use super::*;

#[test]
fn foreground_delete_refusal_has_declared_navigation() {
    let refusal = foreground_refusal("terminal-main");
    let actions: toml::Value = crate::navigation::navigation();
    let fail: Vec<String> = actions["agent delete"]["fail"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap().to_owned())
        .collect();
    let typed = cmd!("lnk agent delete terminal-main --yes --delete-files");
    assert!(!refusal.next.0.is_empty());
    for suggestion in &refusal.next.0 {
        assert!(
            link_format::nexts::declares(&fail, &suggestion.command, &typed),
            "the foreground refusal offers an undeclared failure hint: {}",
            suggestion.command.text()
        );
    }
}

/// Each agent running when asked runs the program an upgrade replaced,
/// so it's named with the restart that starts it on the new one; a
/// stopped agent isn't.
#[test]
fn a_running_agent_is_named_with_its_restart() {
    let names = ["link-up".to_string(), "idle".to_string()];
    let running = running(&names, &[true, false], |_| None);
    assert_eq!(
        running,
        [link_core::uninstall::Running {
            what: "Your agent link-up".into(),
            restart: ["agent", "restart", "--agent", "link-up"]
                .map(Into::into)
                .to_vec(),
        }]
    );
}

/// An uninstall names how many originals `lnk agent migrate --clean`
/// set aside and where, so they're accounted for before they go with
/// the agents. None set aside adds nothing.
#[test]
fn an_uninstall_names_the_homes_set_aside() {
    assert_eq!(aside_kept_note(&[]), None);
    let one = aside_kept_note(&[PathBuf::from("/x/work-openclaw-2026-12-24")])
        .expect("a note for one home");
    assert!(one.contains("keeps 1 folder it set aside,"), "{one}");
    let two = aside_kept_note(&[
        PathBuf::from("/x/work-openclaw-2026-12-24"),
        PathBuf::from("/x/main-claude-2026-12-24"),
    ])
    .expect("a note for two homes");
    assert!(two.contains("keeps 2 folders it set aside,"), "{two}");
}

/// What a person keeps of their agents is all of it: every location of
/// the module's is in the part, but the programs, which go with it.
#[test]
fn uninstalling_claims_every_location_of_the_module() {
    use link_files::layout::{Kind, owners};
    let (link, hidden, runtime) = (
        std::path::Path::new("/link"),
        std::path::Path::new("/h"),
        std::path::Path::new("/r"),
    );
    let ours = |owner: &str| owners().get(owner).is_some_and(|o| o.module == "agent");
    let claimed: Vec<PathBuf> = HOME
        .iter()
        .map(|at| at.at_default(link))
        .chain(HIDDEN.iter().map(|at| at.at_default(hidden)))
        .chain(RUNTIME.iter().map(|at| at.at_default(runtime)))
        .collect();
    let home = Home::ALL
        .iter()
        .map(|at| (at.owner(), at.kind(), at.at_default(link)));
    let hidden = Hidden::ALL
        .iter()
        .map(|at| (at.owner(), at.kind(), at.at_default(hidden)));
    let runtime = Runtime::ALL
        .iter()
        .map(|at| (at.owner(), at.kind(), at.at_default(runtime)));
    for (owner, kind, path) in home.chain(hidden).chain(runtime) {
        assert!(
            !ours(owner) || kind == Kind::Exec || claimed.iter().any(|at| path.starts_with(at)),
            "uninstalling deletes {} though the agents are kept",
            path.display()
        );
    }
}

/// Every location that holds a harness's home, with the keys a
/// harness keeps there, goes with the agents and is never carried in
/// an image, nor is what a harness run outside an agent keeps.
#[test]
fn uninstalling_takes_every_harness_home_as_a_secret() {
    let hidden = std::path::Path::new("/hidden");
    for at in Hidden::ALL {
        let home = at.at(hidden).join("main/harnesses/hermes");
        let outside = at.at(hidden).starts_with("/hidden/data/harnesses");
        if outside || link_files::layout::in_harness_home(&home, hidden) {
            assert!(HIDDEN.contains(at), "{at:?} isn't uninstalled");
            assert!(HIDDEN_SECRETS.contains(at), "{at:?} isn't a secret");
        }
    }
    assert!(HIDDEN_SECRETS.iter().all(|at| HIDDEN.contains(at)));
}
