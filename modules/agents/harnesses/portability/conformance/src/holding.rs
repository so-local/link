//! What an adapter lists of what it holds, from homes an agent wrote.

use std::path::Path;
use std::time::Duration;

use link_test_kit::{TempDir, deadline::Deadline, env};

/// Panics unless `adapter` lists harness `harness`'s key in the home
/// after ones that hold it back: `file` (its `.env`-style file of
/// variables, in its home) a pipe nobody writes, a link, a file behind a
/// linked folder and a folder. It answers `uninstall --parts --json` in
/// time, lists none of those, and names each it couldn't read.
pub fn lists_keys_past_an_unreadable_home(adapter: &Path, harness: &str, file: &str, key: &str) {
    let deadline = Deadline::new(
        "the adapter's list of what it holds",
        Duration::from_secs(10),
    );
    let root = TempDir::new("conformance-holding");
    let homes = link_files::layout::Hidden::AgentData.in_home(&root);
    let in_home = |agent: &str| {
        let home = homes
            .join(agent)
            .join(link_files::layout::harness_homes_folder())
            .join(harness);
        std::fs::create_dir_all(&home).expect("the agent's home");
        home.join(file)
    };
    let folder = |file: &Path| {
        let folder = file.parent().expect("the file's folder").to_path_buf();
        std::fs::create_dir_all(&folder).expect("the file's folder");
        folder
    };
    let text = format!("{key}=\"synthetic\"\n");
    let elsewhere = root.join("elsewhere");
    std::fs::create_dir(&elsewhere).expect("a folder elsewhere");
    let name = Path::new(file).file_name().expect("the file's name");
    std::fs::write(elsewhere.join(name), &text).expect("a file elsewhere");

    let pipe = in_home("a-pipe");
    folder(&pipe);
    let made = deadline.output(env::command("mkfifo", &root).arg(&pipe));
    assert!(made.status.success(), "mkfifo: {made:?}");
    let link = in_home("b-link");
    folder(&link);
    std::os::unix::fs::symlink(elsewhere.join(name), &link).expect("a link");
    let behind = in_home("c-behind");
    let linked = folder(&behind);
    std::fs::remove_dir(&linked).expect("the folder a link takes the place of");
    std::os::unix::fs::symlink(&elsewhere, &linked).expect("a linked folder");
    let inside = in_home("d-folder");
    std::fs::create_dir_all(&inside).expect("a folder where the file goes");
    let next = in_home("z-next");
    folder(&next);
    std::fs::write(&next, &text).expect("the next agent's file");

    let mut command = env::command(adapter, &root);
    command.args(["uninstall", "--parts", "--json"]);
    let out = deadline.output(&mut command);
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{said}");
    let listed: serde_json::Value = serde_json::from_slice(&out.stdout).expect("its JSON");
    let held = listed["parts"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|part| part["credentials"].as_array().cloned().unwrap_or_default())
        .map(|held| held["kept"].as_str().unwrap_or_default().to_string())
        .collect::<Vec<_>>();
    assert_eq!(
        held,
        [format!("{} (only yours)", next.display())],
        "{listed}"
    );
    // Said on lines of the terminal's width: compared without its breaks.
    let said: String = said.split_whitespace().collect();
    for unread in [&pipe, &link, &behind, &inside] {
        let path = unread.display().to_string();
        assert!(said.contains(&path), "{path} isn't named: {said}");
    }
}
