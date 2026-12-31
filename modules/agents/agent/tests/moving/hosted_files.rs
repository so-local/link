//! `lnk storage push` and `pull` for an agent a cloud hosts, as `lnk
//! storage` asks this module (`storage.folders`, then `storage.home`):
//! its folders there, reached by storage's file actions.

use std::io::Write;
use std::process::Stdio;

use serde_json::{Value, json};

use super::*;

impl World {
    /// `question` asked of `lnk-agent` with `input`, as `lnk storage`
    /// asks it: its answer, or what it said on stderr.
    fn answer(&self, question: &str, input: Value) -> Result<Value, String> {
        let current = match question {
            "storage.folders" => link_storage_contract::FOLDERS.protocol().current,
            _ => link_storage_contract::HOME.protocol().current,
        };
        let mut child = self
            .lnk_agent_command(&["--link-answer", question])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let asked = json!({"protocol": current, "question": input});
        child
            .stdin
            .take()
            .unwrap()
            .write_all(asked.to_string().as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        match out.status.success() {
            true => Ok(serde_json::from_slice::<Value>(&out.stdout).unwrap()["answer"].clone()),
            false => Err(String::from_utf8_lossy(&out.stderr).into_owned()),
        }
    }
}

/// The calls the host was sent of `action`.
fn sent(world: &World, action: &str) -> usize {
    host_calls(world)
        .iter()
        .filter(|c| c["action"] == action)
        .count()
}

/// An agent a cloud hosts has its folders there, laid out here as an
/// agent's folder on a machine is: a file pushed from `home/` and
/// `agent/skills/` is written there by storage's file actions, a push of
/// what's the same sends nothing, and a pull brings each file back. A
/// file that isn't text is refused before anything is written, and
/// folders the account keeps for another customer are refused as not
/// found, by name.
#[test]
fn a_push_then_a_pull_round_trips_a_hosted_agents_files() {
    let world = World::new("hosted-files");
    ok(&world.lnk_agent(&["create", "work", "--cloud", "host", "--yes"]));
    let folders = world.answer("storage.folders", Value::Null).unwrap();
    let work = folders["owned"]
        .as_array()
        .unwrap()
        .iter()
        .find(|owned| owned["name"] == "work")
        .unwrap_or_else(|| panic!("{folders}"))
        .clone();
    let root = world.here.join("Link/Agents/work");
    assert_eq!(work["root"], root.display().to_string());
    assert_eq!(work["account"], "host");
    write(&root.join("home/notes.txt"), "hello");
    write(&root.join("agent/skills/test/SKILL.md"), "# Test\n");
    let home = |way: &str, paths: &[&str]| json!({"way": way, "owned": work, "paths": paths, "replace": false, "dry_run": false});

    let pushed = world.answer("storage.home", home("push", &[""])).unwrap();
    assert_eq!(
        pushed,
        json!({"sent": ["home/notes.txt", "agent/skills/test/SKILL.md"], "same": 0, "differ": []})
    );
    let reads = sent(&world, "storage.file.read");
    let again = world.answer("storage.home", home("push", &[""])).unwrap();
    assert_eq!(again, json!({"sent": [], "same": 2, "differ": []}));
    // The listing's hashes say what's the same: no file is read for it.
    assert_eq!(sent(&world, "storage.file.read"), reads);

    std::fs::remove_dir_all(root.join("home")).unwrap();
    let pulled = world
        .answer("storage.home", home("pull", &["home"]))
        .unwrap();
    assert_eq!(
        pulled,
        json!({"sent": ["home/notes.txt"], "same": 0, "differ": []})
    );
    assert_eq!(
        std::fs::read_to_string(root.join("home/notes.txt")).unwrap(),
        "hello"
    );
    // Pulled again, the same here by its hash: nothing is read.
    let reads = sent(&world, "storage.file.read");
    let same = world
        .answer("storage.home", home("pull", &["home"]))
        .unwrap();
    assert_eq!(same, json!({"sent": [], "same": 1, "differ": []}));
    assert_eq!(sent(&world, "storage.file.read"), reads);

    let writes = sent(&world, "storage.file.write");
    std::fs::write(root.join("home/photo.jpg"), [0xff, 0xd8, 0xff]).unwrap();
    let refused = world
        .answer("storage.home", home("push", &["home"]))
        .unwrap_err();
    assert!(refused.contains("home/photo.jpg isn't text"), "{refused}");
    assert_eq!(sent(&world, "storage.file.write"), writes);
    std::fs::remove_file(root.join("home/photo.jpg")).unwrap();

    write(&world.root.join("host/others-folders"), "");
    let refused = world
        .answer("storage.home", home("push", &["home"]))
        .unwrap_err();
    assert!(refused.contains("No such folder"), "{refused}");
    assert_eq!(sent(&world, "storage.file.write"), writes);
    let refused = world
        .answer("storage.home", home("pull", &["home"]))
        .unwrap_err();
    assert!(refused.contains("No such folder"), "{refused}");
}

/// A file that differs at the other end is kept there and named, either
/// way, until it's asked to be replaced, and a dry run says what would go
/// and changes nothing.
#[test]
fn a_file_that_differs_is_kept_until_its_replaced() {
    let world = World::new("hosted-files-differ");
    ok(&world.lnk_agent(&["create", "work", "--cloud", "host", "--yes"]));
    let folders = world.answer("storage.folders", Value::Null).unwrap();
    let owned = folders["owned"].as_array().unwrap();
    let work = owned.iter().find(|owned| owned["name"] == "work").unwrap();
    let root = world.here.join("Link/Agents/work");
    let here = |name: &str| std::fs::read_to_string(root.join("home").join(name)).ok();
    let go = |way: &str, replace: bool, dry_run: bool| {
        let asked = json!({
            "way": way, "owned": work, "paths": ["home"], "replace": replace, "dry_run": dry_run
        });
        world.answer("storage.home", asked).unwrap()
    };
    let moved = |sent: &[&str], differ: &[&str]| json!({"sent": sent, "same": 0, "differ": differ});
    let (old, new) = ("home/old.txt", "home/new.txt");

    write(&root.join(old), "first");
    assert_eq!(go("push", false, false), moved(&[old], &[]));
    write(&root.join(old), "edited here");
    write(&root.join(new), "new");
    let writes = sent(&world, "storage.file.write");
    assert_eq!(go("push", false, true), moved(&[new], &[old]));
    assert_eq!(go("push", true, true), moved(&[new, old], &[]));
    assert_eq!(sent(&world, "storage.file.write"), writes);
    assert_eq!(go("push", false, false), moved(&[new], &[old]));

    // The account has "first" still, which a pull would put over the edit.
    std::fs::remove_file(root.join(new)).unwrap();
    assert_eq!(go("pull", false, true), moved(&[new], &[old]));
    assert_eq!(go("pull", true, true), moved(&[new, old], &[]));
    assert_eq!(here("new.txt"), None);
    assert_eq!(go("pull", false, false), moved(&[new], &[old]));
    assert_eq!(here("old.txt").unwrap(), "edited here");
    assert_eq!(here("new.txt").unwrap(), "new");
    let pulled = go("pull", true, false);
    assert_eq!(pulled["sent"], json!([old]));
    assert_eq!(here("old.txt").unwrap(), "first");

    write(&root.join(old), "edited here");
    assert_eq!(go("push", true, false)["sent"], json!([old]));
    write(&root.join(old), "again");
    go("pull", true, false);
    assert_eq!(here("old.txt").unwrap(), "edited here");
}
