//! A start's field flags and `lnk agent spec show`.

use super::*;

/// A start's field flags are the lines of its spec: laid over its
/// `--spec` file, or over the agent's own spec without one, kept, and
/// printed back by `lnk agent spec show`.
#[test]
fn a_starts_field_flags_are_lines_of_its_spec() {
    let world = World::new("field-flags");
    let given = world.home.join("given.toml");
    std::fs::write(&given, "schema = 1\n[turns]\nrounds = 7\n").unwrap();
    let given = given.display().to_string();
    ok(&world.start_on_owned_port(
        "flagged",
        &[
            "create",
            "flagged",
            "--harness",
            "fake",
            "--spec",
            &given,
            "--turns.calls",
            "5",
        ],
    ));
    let printed = ok(&world.lnk(&["spec", "show", "flagged"]));
    assert!(printed.contains("rounds = 7"), "{printed}");
    assert!(printed.contains("calls = 5"), "{printed}");
    // Without a file, the flags edit the agent's own spec, keeping the rest.
    ok(&world.start_on_owned_port("flagged", &["start", "-a", "flagged", "--turns.calls", "6"]));
    let printed = ok(&world.lnk(&["spec", "show", "flagged"]));
    assert!(printed.contains("rounds = 7"), "{printed}");
    assert!(printed.contains("calls = 6"), "{printed}");
    // A file alone, and flags alone, print the spec they make.
    let alone = ok(&world.lnk(&["spec", "show", "--spec", &given, "--turns.calls", "3"]));
    assert!(
        alone.contains("rounds = 7") && alone.contains("calls = 3"),
        "{alone}"
    );
    // An agent and a file are two specs: naming both is refused before
    // either is read.
    let both = world.lnk(&["spec", "show", "flagged", "--spec", &given]);
    assert_eq!(both.status.code(), Some(2), "{both:?}");
    // JSON is the spec itself, what a file holds, whose each key is
    // left to the text.
    let json: serde_json::Value =
        serde_json::from_str(&ok(&world.lnk(&["spec", "show", "flagged", "--json"]))).unwrap();
    assert_eq!(json["turns"]["calls"], 6, "{json}");
    assert!(
        json.get("from").is_none() && json.get("spec").is_none(),
        "{json}"
    );
    // A key the shape lacks, and a flag start lacks, are refused.
    for args in [
        &["start", "-a", "flagged", "--turns.colour", "red"][..],
        &["start", "-a", "flagged", "--model", "local/qwen3"],
    ] {
        let out = world.lnk(args);
        assert!(!out.status.success(), "{args:?}");
    }
}

/// A person who types `lnk agent --help` finds how to bring an agent in
/// from another harness: the list names `migrate`, and its own help names
/// the harnesses it brings in and the flag that removes the old install.
#[test]
fn the_help_names_migrate_its_harnesses_and_clean() {
    let world = World::new("help-migrate");
    let listed = ok(&world.lnk(&["--help"]));
    assert!(listed.contains("migrate"), "{listed}");
    let help = ok(&world.lnk(&["migrate", "--help"])).to_lowercase();
    for named in [
        "openclaw", "hermes", "deepseek", "--clean", "--from", "--to",
    ] {
        assert!(
            help.contains(named),
            "migrate --help doesn't name {named}: {help}"
        );
    }
}

/// Every `[window]` flag is its file key: a spec made of `--window.<key>
/// <value>` alone and one made of the file's `<key> = <value>` print the
/// same spec, so `--window.compact_at never` is `compact_at = "never"`
/// and a number is a number, never a word.
#[test]
fn every_window_flag_is_its_file_key() {
    let world = World::new("window-flags");
    for (key, flag, file) in [
        ("max", "8000", "8000"),
        ("unknown", "4096", "4096"),
        ("margin", "0.1", "0.1"),
        ("answer", "0.2", "0.2"),
        ("compact_at", "0.5", "0.5"),
        ("compact_at", "never", "\"never\""),
        ("save_notes", "true", "true"),
        ("save_notes", "false", "false"),
        ("past_price_jump", "true", "true"),
    ] {
        let path = world.home.join(format!("window-{key}.toml"));
        std::fs::write(&path, format!("schema = 1\n[window]\n{key} = {file}\n")).unwrap();
        let from_file = ok(&world.lnk(&[
            "spec",
            "show",
            "--json",
            "--spec",
            &path.display().to_string(),
        ]));
        let from_flag =
            ok(&world.lnk(&["spec", "show", "--json", &format!("--window.{key}"), flag]));
        let (from_file, from_flag): (serde_json::Value, serde_json::Value) = (
            serde_json::from_str(&from_file).unwrap(),
            serde_json::from_str(&from_flag).unwrap(),
        );
        assert_eq!(
            from_flag["window"], from_file["window"],
            "--window.{key} {flag} against {key} = {file}"
        );
        assert!(
            from_file["window"].get(key).is_some(),
            "{key} = {file} printed nothing: {from_file}"
        );
    }
}
