//! `lnk-deepseek` passes the conformance kit (`link_harness_conformance`),
//! with the mini harness's ACP agent standing in for `dsh`: Node's place
//! in its programs folder holds the stand-in, and `dsh`'s files say the
//! pinned release is installed, so nothing is downloaded.

#![cfg(unix)]

#[test]
fn it_conforms_over_acp() {
    let pins: serde_json::Value =
        serde_json::from_str(include_str!("../../externals.json")).unwrap();
    let (node, dsh) = (
        pins["node"]["version"].as_str().unwrap(),
        pins["deepseek"]["version"].as_str().unwrap(),
    );
    // Node and `dsh` where Link installs them, its programs folder.
    let programs = link_files::layout::Hidden::DeepseekPrograms.relative_to_home();
    let programs = programs.display();
    let package = format!("{programs}/dsh/lib/node_modules/@deepseek-ai/dsh");
    let manifest = serde_json::json!({ "version": dsh }).to_string();
    link_harness_conformance::Check::new(std::path::Path::new(env!("CARGO_BIN_EXE_lnk-deepseek")))
        .stand_in(
            &format!("{programs}/node-v{node}/bin/node"),
            &[
                (&format!("{package}/package.json"), &manifest),
                (&format!("{package}/lib/bin.js"), ""),
            ],
        )
        .tools_in_settings()
        .without_native_state()
        .run();
}

/// A home whose file of variables can't be read is named, and the next
/// agent's key is still listed.
#[test]
fn it_lists_keys_past_a_home_it_cant_read() {
    link_harness_conformance::lists_keys_past_an_unreadable_home(
        std::path::Path::new(env!("CARGO_BIN_EXE_lnk-deepseek")),
        "deepseek",
        ".dsh/link.env",
        "ENDPOINT_KEY",
    );
}

/// A home its agent wrote, with a pipe, a folder or a link where a file of
/// it goes, holds up nothing that reads it, and leaks nothing past it.
#[test]
fn it_ends_past_a_hostile_home() {
    link_harness_conformance::ends_past_a_hostile_home(
        std::path::Path::new(env!("CARGO_BIN_EXE_lnk-deepseek")),
        ".dsh",
        &[".dsh/AGENTS.md", ".dsh/settings.json", ".dsh/link.env"],
    );
}

/// `configure` works in the home alone, whatever its agent linked there.
#[test]
fn it_configures_only_its_home() {
    link_harness_conformance::configures_only_its_home(
        std::path::Path::new(env!("CARGO_BIN_EXE_lnk-deepseek")),
        "anthropic",
        &[".lnk/data/harnesses", ".dsh"],
        &[
            ".dsh/link.env",
            ".dsh/AGENTS.md",
            ".dsh/link-tools.json",
            ".dsh/link.patch.yml",
            ".dsh/link-guard.mjs",
            ".dsh/.credentials.yaml",
            ".dsh/cordis.patch.yml",
            ".dsh/profiles/web/cordis.patch.yml",
        ],
    );
}

/// DeepSeek Harness's agent leaves Link's sandbox with its conversations, memory and
/// instructions. Its settings go whole, whatever they hold, and so does all
/// else there.
#[test]
fn it_leaves_with_its_data_alone() {
    link_harness_conformance::leaves_only(
        std::path::Path::new(env!("CARGO_BIN_EXE_lnk-deepseek")),
        &[
            "~/.dsh/threads.json",
            "~/.dsh/sessions/a.jsonl",
            "~/.dsh/AGENTS.md",
        ],
        &[
            "~/.dsh/profiles/acp/cordis.patch.yml",
            "~/.dsh/cordis.patch.yml",
            "~/.dsh/settings.json",
            "~/.dsh/.env",
            "~/.dsh/link.patch.yml",
            "./.env",
        ],
        &["./notes.md"],
    );
}

/// A turn of the real harness reaches the address Link hands it, for every
/// provider: the one installed where `LNK_TEST_HARNESS_HOME` says.
#[test]
fn a_turn_reaches_the_model_link_hands_it() {
    link_harness_conformance::Check::new(std::path::Path::new(env!("CARGO_BIN_EXE_lnk-deepseek")))
        .reaches_its_model();
}
