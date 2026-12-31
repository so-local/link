//! What a browser tool's keys take.

use super::*;

/// `[tool.browser] idle` is how long its browser stays unused, 10s to 1d.
#[test]
fn a_browsers_idle_time_reads() {
    let spec = parse("[tool.browser]\nidle = \"5m\"\n").unwrap();
    let idle = spec.tool("browser").idle.map(|idle| millis(&idle));
    assert_eq!(idle, Some(300_000));
    for (bad, says) in [
        ("[tool.browser]\nidle = \"5s\"", "idle is 10s to 1d"),
        ("[tool.web]\nidle = \"5m\"", "only [tool.browser] takes it"),
    ] {
        let refused = format!("{:#}", parse(bad).unwrap_err());
        assert!(refused.contains(says), "{refused}");
    }
}

/// `[tool.browser] program` names the browser's program by its absolute
/// path, only in the browser's table, and its flag holds it to the same
/// checks; Link's spec names none, so the browser finds one.
#[test]
fn a_browser_program_is_the_browsers_and_absolute() {
    let spec = parse("[tool.browser]\nprogram = \"/opt/chromium/chrome\"\n").unwrap();
    assert_eq!(
        spec.tool("browser").program.as_deref(),
        Some("/opt/chromium/chrome")
    );
    assert_eq!(crate::link().tool("browser").program, None);
    for (bad, said) in [
        (
            "[tool.browser]\nprogram = \"chrome\"",
            "isn't an absolute path",
        ),
        (
            "[tool.web]\nprogram = \"/opt/chromium/chrome\"",
            "only [tool.browser] takes it",
        ),
        (
            "[tools]\nprogram = \"/opt/chromium/chrome\"",
            "only [tool.browser] takes it",
        ),
    ] {
        let refused = parse(bad).expect_err(bad);
        assert!(format!("{refused:#}").contains(said), "{bad}: {refused:#}");
    }
    let binding = link_spec::Binding::of::<Spec>();
    for (value, absolute) in [("/opt/chromium/chrome", true), ("chrome", false)] {
        let args = ["--tool.browser.program", value].map(std::ffi::OsString::from);
        let (flags, rest) = link_spec::split(args, Some(&binding), None).unwrap();
        assert!(rest.is_empty());
        let read = link_spec::read_text_with::<Spec>(&named(""), &flags);
        match absolute {
            true => assert_eq!(
                read.unwrap().tool("browser").program.as_deref(),
                Some(value)
            ),
            false => {
                let refused = read.expect_err("the flag is held to the file's checks");
                assert!(
                    format!("{refused:#}").contains("[tool.browser] program"),
                    "{refused:#}"
                );
            }
        }
    }
}
