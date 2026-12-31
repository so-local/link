//! `lnk-hermes` passes the conformance kit (`link_harness_conformance`),
//! with the mini harness's ACP agent standing in for `hermes-acp` in
//! Hermes's sealed payload, and a stand-in for its owned gateway, so
//! nothing is downloaded.

#![cfg(unix)]

#[test]
fn it_conforms_over_acp() {
    const PROGRAMS: &str = ".lnk/exec/harnesses/hermes";
    let files = [
        (
            format!("{PROGRAMS}/manifest.json"),
            r#"{"repo":"hermes-agent","venv":"installs/0000000000000000/environments/selected","store":"tools"}"#,
        ),
        (
            format!("{PROGRAMS}/installs/0000000000000000/environments/selected/pyvenv.cfg"),
            "version = 3.11\n",
        ),
        (format!("{PROGRAMS}/tools/fixture"), ""),
        (format!("{PROGRAMS}/tools/python"), "fixture interpreter"),
        (
            format!("{PROGRAMS}/pm-runtime/pm-runtime.json"),
            r#"{"python":"../tools/python","sitePackages":"lib/python3.11/site-packages"}"#,
        ),
        (
            format!("{PROGRAMS}/pm-runtime/lib/python3.11/site-packages/fixture"),
            "",
        ),
        (
            "gateway-fixture.py".into(),
            include_str!("../../src/gateway/fixture.py"),
        ),
    ];
    let files: Vec<_> = files
        .iter()
        .map(|(path, text)| (path.as_str(), *text))
        .collect();
    link_harness_conformance::Check::new(std::path::Path::new(env!("CARGO_BIN_EXE_lnk-hermes")))
        .stand_in(
            &format!("{PROGRAMS}/hermes-agent/.hermes/bin/hermes"),
            &files,
        )
        .stand_in_entrypoint(&format!("{PROGRAMS}/hermes-agent/.hermes/bin/hermes-acp"))
        .stand_in_prelude(
            "case \" $* \" in *' gateway run '*) exec python3 \"$HOME/gateway-fixture.py\";; esac",
        )
        .tools_in_settings()
        .run();
}

/// A home whose file of variables can't be read is named, and the next
/// agent's key is still listed.
#[test]
fn it_lists_keys_past_a_home_it_cant_read() {
    link_harness_conformance::lists_keys_past_an_unreadable_home(
        std::path::Path::new(env!("CARGO_BIN_EXE_lnk-hermes")),
        "hermes",
        ".hermes/link.env",
        "ENDPOINT_KEY",
    );
}

/// A home its agent wrote, with a pipe, a folder or a link where a file of
/// it goes, holds up nothing that reads it, and leaks nothing past it.
#[test]
fn it_ends_past_a_hostile_home() {
    link_harness_conformance::ends_past_a_hostile_home(
        std::path::Path::new(env!("CARGO_BIN_EXE_lnk-hermes")),
        ".hermes",
        &[
            ".hermes/SOUL.md",
            ".hermes/config.yaml",
            ".hermes/memories/MEMORY.md",
            ".hermes/.env",
            ".hermes/cron/jobs.json",
            ".hermes/skills/.bundled_manifest",
            ".hermes/skills/.hub/lock.json",
        ],
    );
}

/// `configure` works in the home alone, whatever its agent linked there.
#[test]
fn it_configures_only_its_home() {
    link_harness_conformance::configures_only_its_home(
        std::path::Path::new(env!("CARGO_BIN_EXE_lnk-hermes")),
        "anthropic",
        &[".lnk/data/harnesses", ".hermes"],
        &[
            ".hermes/config.yaml",
            ".hermes/.env",
            ".hermes/link.env",
            ".hermes/link-tools.json",
            ".hermes/SOUL.md",
            ".lnk/data/harnesses/configured",
        ],
    );
}

/// Hermes's agent leaves Link's sandbox with its conversations, memory and
/// instructions. Its settings go whole, whatever they hold, and so does all
/// else there.
#[test]
fn it_leaves_with_its_data_alone() {
    link_harness_conformance::leaves_only(
        std::path::Path::new(env!("CARGO_BIN_EXE_lnk-hermes")),
        &[
            "~/.hermes/link-threads.json",
            "~/.hermes/state.db",
            "~/.hermes/state.db-wal",
            "~/.hermes/memories/MEMORY.md",
            "~/.hermes/SOUL.md",
            "~/.hermes/skills/s/SKILL.md",
        ],
        &[
            "~/.hermes/config.yaml",
            "~/.hermes/.env",
            "~/.hermes/home/.bash_profile",
            "~/.hermes/lsp/bin/server",
            "~/.hermes/plugins/a/plugin.yaml",
            "~/.hermes/scripts/a.sh",
            "~/.hermes/cron/jobs.json",
            "./.hermes/plugins/a/plugin.yaml",
        ],
        &["./notes.md"],
    );
}

/// A turn of the real harness reaches the address Link hands it, for every
/// provider: the one installed where `LNK_TEST_HARNESS_HOME` says.
#[test]
fn a_turn_reaches_the_model_link_hands_it() {
    link_harness_conformance::Check::new(std::path::Path::new(env!("CARGO_BIN_EXE_lnk-hermes")))
        .reaches_its_model();
}
