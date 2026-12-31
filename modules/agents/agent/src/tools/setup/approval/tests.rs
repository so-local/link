use super::*;

/// Runs the named test again in a process of its own, with a home the kit
/// owns, and says whether this is that process.
fn own_home() -> bool {
    const FIXTURE: &str = "LNK_TEST_TOOL_GRANTS_FIXTURE";
    if std::env::var_os(FIXTURE).is_some() {
        return true;
    }
    let home = link_test_kit::TempDir::short_out_of_tmp("grants");
    if !link_test_kit::gate::settings(&home.join("Safe/Agents/main/sandbox.toml")) {
        return false;
    }
    let thread = std::thread::current();
    let test = thread.name().expect("libtest names its test thread");
    let log = home.join("fixture.log");
    let mut command = link_test_kit::process::rerun(test, &home, &log).unwrap();
    command.env(FIXTURE, "1");
    let process = link_test_kit::ChildGroup::spawn(&mut command).unwrap();
    let status = link_test_kit::eventually(
        "the isolated tool grants test",
        std::time::Duration::from_secs(30),
        || process.try_status().unwrap(),
    );
    assert!(
        status.success(),
        "the fixture failed: {status}\n{}",
        link_test_kit::process::rerun_said(&log)
    );
    false
}

#[test]
fn a_sandbox_changed_between_the_review_and_the_yes_saves_nothing() {
    if !own_home() {
        return;
    }
    let reviewed = |expected: Sandbox| GrantsApproval::new("main", expected, Sandbox::link());
    sandbox_file::replace("main", &Sandbox::none()).unwrap();
    let approval = reviewed(Sandbox::none());

    let changed = Sandbox::parse("schema = 1\n[commands.macos]\ndeveloper_tools = true\n").unwrap();
    sandbox_file::replace("main", &changed).unwrap();
    let refused = approval.save().unwrap_err();
    assert!(
        refused.to_string().contains("changed while asking"),
        "{refused:#}"
    );
    assert_eq!(sandbox_file::load("main").unwrap(), changed);

    // Reviewed as it is now, the same yes saves.
    reviewed(changed).save().unwrap();
    assert_eq!(sandbox_file::load("main").unwrap(), Sandbox::link());
}
