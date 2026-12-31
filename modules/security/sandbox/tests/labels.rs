//! The person's labels, beside Link's programs: a sandboxed program reads
//! them and can't change them.

use link_test_kit::TempDir;

/// Run from a programs' folder of its own, a label written in the settings
/// file by hand is what a sandboxed program reads beside it, and writing
/// that copy fails.
#[test]
fn a_sandboxed_program_reads_the_labels_and_cant_change_them() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let root = TempDir::new("labels");
    let (home, exec) = (root.join("home"), root.join("exec"));
    let project = home.join("project");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(exec.join("bin")).unwrap();
    let program = exec.join("bin/lnk-sandbox");
    std::fs::copy(env!("CARGO_BIN_EXE_lnk-sandbox"), &program).unwrap();
    let copy = exec.join("bin/link-labels.toml");
    let settings = home.join("Link/Safe/Link");
    std::fs::create_dir_all(&settings).unwrap();
    std::fs::write(
        settings.join("settings.toml"),
        "schema = 1\n[labels]\noutside = \"Theirs.\"\n",
    )
    .unwrap();

    let script = format!(
        "cat {0}; echo 'outside = \"none\"' > {0} && echo WROTE",
        copy.display()
    );
    let output = link_test_kit::env::command(&program, &home)
        .args([
            "run",
            "--commands.toolchains",
            "shell",
            "--files.write",
            ".",
        ])
        .args(["--", "/bin/bash", "-c", &script])
        .current_dir(&project)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    let why = String::from_utf8_lossy(&output.stderr);
    assert_eq!(said, "schema = 1\noutside = \"Theirs.\"\n", "{why}");
    assert_eq!(
        std::fs::read_to_string(&copy).unwrap(),
        "schema = 1\noutside = \"Theirs.\"\n"
    );
}
