//! The adapter's unit tests.

use super::*;

/// `lnk agent show --instructions` composes the prompt with the agent's
/// notes, as its harness does.
#[test]
fn the_prompt_printed_reads_the_notes() {
    let root = link_test_kit::TempDir::new("notes");
    let folder = link_agent_contract::folder::Folder {
        home: root.path().join("home"),
        agent: root.path().join("agent"),
        data: root.path().join("data"),
    };
    assert!(notes_read(&folder).is_empty());
    let notes = folder
        .agent
        .join(link_harness_contract::harness::layout::NOTES);
    std::fs::create_dir_all(notes.parent().unwrap()).unwrap();
    assert_eq!(notes_read(&folder), [notes.parent().unwrap()]);
}

/// A harness not here is refused with the harnesses there are and
/// how another is added, not a bare refusal of its name.
#[test]
fn a_harness_not_here_names_those_there_are_and_how_to_add_one() {
    let err = format!("{:#}", Adapter::find("nope").err().unwrap());
    assert!(
        err.contains("link, mini, openclaw, hermes, deepseek"),
        "{err}"
    );
    assert!(err.contains("lnk agent harness list"), "{err}");
    // `lnk` hands the agent any name of a harness's shape: none is
    // refused before by a list of values.
    let set = crate::cli::command();
    let set = set
        .find_subcommand("harness")
        .and_then(|h| h.find_subcommand("set"))
        .unwrap();
    let named = set
        .get_arguments()
        .find(|a| a.get_id() == "harness")
        .unwrap();
    assert!(named.get_possible_values().is_empty());
}

/// A harness name nothing here answers to is the person's to fix:
/// refused as a usage error, never a fault of Link's to report.
#[test]
fn an_unknown_harness_is_refused_naming_it() {
    for name in ["test-no-such-harness", "a/b"] {
        let err = Adapter::find(name).err().unwrap();
        let report = link_format::Report::from(err);
        assert!(!report.is_bug(), "{name}");
        assert_eq!(report.exit, link_format::Exit::Usage, "{name}");
        assert!(report.headline.to_string().contains(name), "{name}");
    }
}

#[test]
fn mini_is_selected_by_its_harness_name_and_resolves_to_its_module() {
    use clap::Parser;
    assert_eq!(settings::module_of("mini"), "mini-harness");
    let crate::cli::Command::HarnessSet(options) =
        crate::cli::Cli::try_parse_from(["lnk-agent", "harness", "set", "mini"])
            .unwrap()
            .command
    else {
        panic!("agent harness set")
    };
    assert_eq!(options.harness, "mini");
    let error = crate::cli::Cli::try_parse_from(["lnk-agent", "harness", "set", "mini-harness"])
        .err()
        .unwrap();
    assert!(error.to_string().contains("name the harness"), "{error}");
}

/// An adapter too old to say which version wrote an install is
/// refused with a command that updates it, `lnk upgrade`: there is no
/// `lnk module update`.
#[test]
#[cfg(unix)]
fn an_adapter_that_cant_say_the_version_names_lnk_upgrade() {
    let root = link_test_kit::TempDir::new("written");
    let program = root.path().join("lnk-h");
    link_test_kit::write_program(&program, "#!/bin/sh\nexit 2\n").unwrap();
    let adapter = Adapter {
        name: "h".into(),
        program,
    };
    let said = adapter.written(root.path()).unwrap_err().to_string();
    assert!(said.contains("(lnk upgrade)"), "{said}");
    assert!(!said.contains("lnk module update"), "{said}");
}

/// Every `Adapter` of a program shares its answers, asked once; a
/// program replaced, or rewritten in place, is asked again.
#[test]
#[cfg(unix)]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn answers_are_asked_once_a_program_and_again_when_it_changes() {
    let root = link_test_kit::TempDir::new("answers");
    let (program, log) = (root.path().join("lnk-h"), root.path().join("asked"));
    let script = |version: u32| {
        format!(
            "#!/bin/sh\n[ \"$1\" = ready ] && exit 0\necho \"$1\" >> '{}'\n\
             echo '{{\"version\": {version}}}'\n",
            log.display()
        )
    };
    let adapter = || Adapter {
        name: "h".into(),
        program: program.clone(),
    };
    let asked = || {
        std::fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .count()
    };
    link_test_kit::write_program(&program, script(1)).unwrap();
    let (first, second) = (adapter(), adapter());
    assert_eq!(first.contract().unwrap().version, 1);
    assert_eq!(second.contract().unwrap().version, 1);
    assert_eq!(first.contract().unwrap().version, 1);
    assert_eq!(asked(), 1, "asked once for every Adapter of the program");
    // Replaced, as an install does.
    link_test_kit::write_program(&program, script(22)).unwrap();
    assert_eq!(first.contract().unwrap().version, 22);
    assert_eq!(adapter().contract().unwrap().version, 22);
    assert_eq!(asked(), 2);
    // Rewritten in place, then run once no other test's child, forked
    // as it was written, holds it open ("text file busy").
    std::fs::write(&program, script(333)).unwrap();
    for _ in 0..100 {
        match link_secretive::process::command(&program)
            .arg("ready")
            .status()
        {
            Err(e) if e.raw_os_error() == Some(libc::ETXTBSY) => {
                std::thread::sleep(std::time::Duration::from_millis(20))
            }
            _ => break,
        }
    }
    assert_eq!(second.contract().unwrap().version, 333);
    assert_eq!(asked(), 3);
}
