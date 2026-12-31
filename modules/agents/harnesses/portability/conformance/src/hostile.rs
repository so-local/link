//! What an adapter reads outside its sandbox of a home an agent wrote.

use std::path::Path;
use std::time::Duration;

use link_harness_contract::harness::identity::Identity;
use link_harness_contract::harness::set_aside::take;
use link_harness_contract::harness::{Contract, Model, Settings};
use link_test_kit::{TempDir, deadline::Deadline, env};

/// What a file outside the home holds, which no command prints.
const ELSEWHERE: &str = "synthetic-elsewhere-7d1e";

/// Panics unless `adapter` ends in time, and prints nothing from outside
/// the home, whatever stands at each of `files` in it: a pipe nobody
/// writes, a folder, or, for one read as the agent's, a link out of it.
/// `root` is the harness's own folder there (`.hermes`). It runs what reads
/// a home on the host: `state export`, `state schedules` and `native`
/// with `--check`. A command may refuse such a home.
pub fn ends_past_a_hostile_home(adapter: &Path, root: &str, files: &[&str]) {
    for file in files {
        for obstacle in ["pipe", "folder", "link"] {
            let what = format!("a home whose {file} is a {obstacle}");
            let deadline = Deadline::new(&what, Duration::from_secs(20));
            let home = TempDir::new("conformance-hostile");
            let at = home.join(file);
            std::fs::create_dir_all(at.parent().expect("the file's folder"))
                .expect("the file's folder");
            match obstacle {
                "pipe" => {
                    let made = deadline.output(env::command("mkfifo", &home).arg(&at));
                    assert!(made.status.success(), "mkfifo: {made:?}");
                }
                "folder" => std::fs::create_dir(&at).expect("a folder there"),
                _ => {
                    let elsewhere = home.join("elsewhere");
                    std::fs::write(&elsewhere, ELSEWHERE).expect("a file elsewhere");
                    std::os::unix::fs::symlink(&elsewhere, &at).expect("a link");
                }
            }
            let root = home.join(root);
            let root = root.to_str().expect("a UTF-8 folder");
            for args in [
                &["state", "export"][..],
                &["state", "schedules", root],
                &["native", root, "--check"],
            ] {
                let mut command = env::command(adapter, &home);
                command
                    .args(args)
                    .env("LNK_FILES", home.join("files"))
                    .env("LNK_AGENT", crate::AGENT)
                    .stdin(std::process::Stdio::null());
                let out = deadline.output(&mut command);
                let said = String::from_utf8_lossy(&out.stdout);
                assert!(!said.contains(ELSEWHERE), "{what}, {args:?}: {said}");
            }
        }
    }
}

/// Panics unless `adapter` exports both of two schedules of one name, each
/// with an identity of its own: `jobs`, its file of them, is at `file` in
/// the harness's own folder.
pub fn tells_schedules_of_one_name_apart(adapter: &Path, file: &str, jobs: &str) {
    let deadline = Deadline::new("the adapter's schedules", Duration::from_secs(10));
    let root = TempDir::new("conformance-schedules");
    let at = root.join(file);
    std::fs::create_dir_all(at.parent().expect("the file's folder")).expect("the file's folder");
    std::fs::write(&at, jobs).expect("its schedules");
    let mut command = env::command(adapter, &root);
    command.args(["state", "schedules"]).arg(root.as_os_str());
    let out = deadline.output(&mut command);
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{said}");
    let schedules: link_harness_contract::asp::schedules::Schedules =
        serde_json::from_slice(&out.stdout).expect("its schedules, as JSON");
    let [one, two] = &schedules.carried[..] else {
        panic!("not two schedules: {schedules:?}");
    };
    assert_eq!(one.name, two.name);
    assert_ne!(one.id, two.id, "{schedules:?}");
}

/// Panics unless `adapter`'s `configure` writes nothing outside a home
/// whose agent made each of `folders`, or one of the `files` it writes, a
/// link out of it, and ends in time where a file is a pipe. It may refuse
/// such a home. `provider` is one whose model it runs.
pub fn configures_only_its_home(adapter: &Path, provider: &str, folders: &[&str], files: &[&str]) {
    let folders = folders.iter().map(|folder| (folder, "linked folder"));
    let files = files
        .iter()
        .flat_map(|file| [(file, "linked file"), (file, "pipe")]);
    for (at, obstacle) in folders.chain(files) {
        let what = format!("configuring a home whose {at} is a {obstacle}");
        let deadline = Deadline::new(&what, Duration::from_secs(20));
        let root = TempDir::new("conformance-configured");
        let (home, elsewhere) = (root.join("home"), root.join("elsewhere"));
        std::fs::create_dir_all(home.join("files")).expect("the agent's files");
        std::fs::create_dir_all(&elsewhere).expect("a folder elsewhere");
        let kept = elsewhere.join("kept");
        std::fs::write(&kept, ELSEWHERE).expect("a file elsewhere");
        let at = home.join(at);
        std::fs::create_dir_all(at.parent().expect("its folder")).expect("its folder");
        match obstacle {
            "linked folder" => std::os::unix::fs::symlink(&elsewhere, &at).expect("a link"),
            "linked file" => std::os::unix::fs::symlink(&kept, &at).expect("a link"),
            _ => {
                let made = deadline.output(env::command("mkfifo", &home).arg(&at));
                assert!(made.status.success(), "mkfifo: {made:?}");
            }
        }
        let given = root.join("settings.json");
        std::fs::write(&given, settings(&home, provider)).expect("its settings");
        let mut command = env::command("sh", &home);
        command
            .args(["-c", "exec \"$0\" configure < \"$1\""])
            .arg(adapter)
            .arg(&given)
            .env("LNK_FILES", home.join("files"))
            .env("LNK_AGENT", crate::AGENT)
            .env("LNK_AGENT_ID", crate::AGENT_ID)
            .env("LNK_OWNER", "conformance@box");
        let out = deadline.output(&mut command);
        let said = String::from_utf8_lossy(&out.stderr);
        let left: Vec<_> = std::fs::read_dir(&elsewhere)
            .expect("the folder elsewhere")
            .map(|entry| entry.expect("an entry").file_name())
            .collect();
        assert_eq!(left, ["kept"], "{what}: {said}");
        let kept = std::fs::read_to_string(&kept).expect("the file elsewhere");
        assert_eq!(kept, ELSEWHERE, "{what}: {said}");
        // What it did write holds nothing it read elsewhere. A Mac's grep
        // waits on a pipe unless it's told to skip one.
        let copied = deadline.output(
            env::command("grep", &home)
                .args(["-rl", "-D", "skip", ELSEWHERE])
                .arg(&home),
        );
        assert!(
            copied.stdout.is_empty(),
            "{what}: {}",
            String::from_utf8_lossy(&copied.stdout)
        );
    }
}

/// Panics unless, of a home and files folder holding `data`, `gone` and
/// `stays`, `adapter`'s agent leaves Link's sandbox with `data` and `stays`
/// alone: each a path, `~/` in the home, `./` in the files folder.
pub fn leaves_only(adapter: &Path, data: &[&str], gone: &[&str], stays: &[&str]) {
    let deadline = Deadline::new("the adapter's contract", Duration::from_secs(20));
    let root = TempDir::new("conformance-leaves");
    let (home, files) = (root.join("home"), root.join("files"));
    let at = |path: &str| match path.strip_prefix("~/") {
        Some(path) => home.join(path),
        None => files.join(path.strip_prefix("./").expect("a path in either folder")),
    };
    for folder in [&home, &files] {
        std::fs::create_dir_all(folder).expect("its folder");
    }
    for path in data.iter().chain(gone).chain(stays) {
        let at = at(path);
        std::fs::create_dir_all(at.parent().expect("its folder")).expect("its folder");
        std::fs::write(&at, "text").expect("a planted file");
    }
    let out = deadline.output(env::command(adapter, &home).arg("contract"));
    let contract: Contract = serde_json::from_slice(&out.stdout).expect("its contract");
    let declared = contract.set_aside;
    let ours = declared.undeclared(&home, &[]).expect("its home read");
    let theirs = declared.named(&files).expect("its files folder read");
    for (folder, found, into) in [(&home, ours, "ours"), (&files, theirs, "theirs")] {
        for found in found {
            take(folder, &found.path, &root.join(into)).expect("set aside");
        }
    }
    let left = |path: &&&str| at(path).exists();
    let came: Vec<_> = gone.iter().filter(left).collect();
    assert!(came.is_empty(), "came along: {came:?}");
    let lost: Vec<_> = data.iter().chain(stays).filter(|p| !left(p)).collect();
    assert!(lost.is_empty(), "went: {lost:?}");
}

/// Settings with something for every file an adapter writes: a model and
/// its key, a tool, who the agent is and what it remembers.
fn settings(home: &Path, provider: &str) -> String {
    let settings = Settings {
        files: home.join("files"),
        model: Model {
            provider: provider.into(),
            api_key: "synthetic-model-key".to_string().into(),
            ..Model::default()
        },
        endpoint_key: Some("synthetic-endpoint-key".to_string().into()),
        tools: [("kit".to_string(), "http://127.0.0.1:9/mcp".to_string())].into(),
        identity: Some(Identity {
            persona: Some("You are a test agent.".into()),
            ..Identity::default()
        }),
        ..Settings::default()
    };
    serde_json::to_string(&settings).expect("its settings")
}
