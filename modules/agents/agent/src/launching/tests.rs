//! What a start says when it's refused.

use super::*;

/// A harness's configure failing is refused as its own, without the
/// line asking to report a fault of Link's.
#[test]
fn a_failed_configure_is_the_harnesss() {
    let err = anyhow::anyhow!("configuring openclaw failed (exit status: 2)");
    let report = configure_failed(&Name::new("harness", "openclaw"), &err);
    assert!(!report.is_bug());
    assert!(report.headline.to_string().contains("openclaw"));
}

/// One running in a terminal is refused before anything is set up
/// again: what it reaches its model with stays what it was given.
#[test]
fn a_start_refuses_one_in_a_terminal_before_setting_up() {
    let _config = crate::tests::own_config();
    let mut settings = Settings::default();
    settings.name = "in-terminal".into();
    let _running = service::foreground_lock(&settings.name).unwrap();
    let (mut out, _) = Out::capture(false, &["lnk-agent", "start"]);
    let refused = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(launch_after(
            &mut out,
            &settings,
            "absent-harness",
            false,
            None,
        ));
    let refused = refused.err().expect("it started");
    let err = refused.headline.to_string();
    assert!(err.contains("runs in a terminal"), "{err}");
    let actions: toml::Value = crate::navigation::navigation();
    for action in [
        "agent start",
        "agent create",
        "agent restart",
        "agent harness set",
    ] {
        let fail: Vec<String> = actions[action]["fail"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap().to_owned())
            .collect();
        let typed = link_format::Command::fill(&format!("lnk {action}"), vec![]);
        for next in &refused.next.0 {
            assert!(
                link_format::nexts::declares(&fail, &next.command, &typed),
                "{action} must declare its foreground refusal hint: {}",
                next.command.text()
            );
        }
    }
}
