//! What `lnk storage` says and how it exits where no cloud is needed:
//! a list that's empty, a mistake in what was typed, a JSON reply, and
//! the yes asked before a bucket is made, of a stand-in rclone.

link_test_kit::program!(system);

use link_test_kit::{TempDir, env, write_program};

#[path = "output/checking.rs"]
mod checking;
#[path = "output/deleting.rs"]
mod deleting;
#[path = "output/hosted.rs"]
mod hosted;
#[path = "output/keychain.rs"]
mod keychain;
#[path = "output/linked.rs"]
mod linked;
#[path = "output/refused.rs"]
mod refused;
#[path = "output/setting_up.rs"]
mod setting_up;
#[path = "output/strangers.rs"]
mod strangers;
#[path = "output/twice.rs"]
mod twice;
#[path = "output/unmounted.rs"]
mod unmounted;

fn storage(home: &TempDir, args: &[&str]) -> std::process::Output {
    let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
    env::command(program, home).args(args).output().unwrap()
}

fn said(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn no_clouds_is_a_list_that_says_how_to_make_one() {
    let home = TempDir::new("storage-empty");
    let out = storage(&home, &["list"]);
    assert!(out.status.success(), "{}", said(&out.stderr));
    assert!(said(&out.stdout).contains("No clouds are connected yet."));
    assert!(said(&out.stderr).contains("lnk storage create <type>"));
    let json = storage(&home, &["list", "--json"]);
    assert_eq!(said(&json.stdout).trim(), "[]");
}

/// A cloud account connected for boxes (`lnk cloud connect gcp`) holds
/// no storage until `lnk storage create` makes it: the empty list names
/// that account and the one command, never "no clouds are connected".
#[test]
fn a_connected_cloud_account_with_no_storage_names_the_step_that_makes_it() {
    let home = TempDir::new("storage-connected");
    let lnk = home.join("lnk");
    write_program(
        &lnk,
        "#!/bin/sh\n[ \"$*\" = 'cloud list --json' ] || exit 1\n\
         echo '[{\"name\": \"gcp\", \"kind\": \"gcp\"}, {\"name\": \"work\", \"kind\": \"aws\"}]'\n",
    )
    .unwrap();
    let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
    let out = env::command(program, &home)
        .env("LNK_EXE", &lnk)
        .arg("list")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", said(&out.stderr));
    let (stdout, stderr) = (said(&out.stdout), said(&out.stderr));
    assert!(!stdout.contains("No clouds are connected"), "{stdout}");
    assert!(stdout.contains("gcp"), "{stdout}");
    assert!(stderr.contains("lnk storage create gcp"), "{stderr}");
    assert!(
        stderr.contains("lnk storage create aws --cloud work"),
        "{stderr}"
    );
}

/// Each bucket is listed by its ID, `bucket:<id>`, beside its name; a
/// file with a bucket that has none is refused, naming how to fix it.
#[test]
fn a_bucket_is_listed_by_its_id() {
    let home = TempDir::new("storage-bucket-id");
    let safe = home.join(".lnk/safe/storage");
    std::fs::create_dir_all(&safe).unwrap();
    std::fs::create_dir_all(home.join("Link/Drive")).unwrap();
    let disk = format!(
        "schema = 1\n[[cloud]]\nname = \"disk\"\nkind = \"drive\"\npath = \"{0}/disk\"\n\
         [cloud.buckets.personal]\nid = \"a1b2c3d4e5f6\"\nname = \"local-link/personal\"\n\n",
        home.display()
    );
    std::fs::write(safe.join("clouds.toml"), &disk).unwrap();
    let json = storage(&home, &["list", "--json"]);
    assert!(json.status.success(), "{}", said(&json.stderr));
    let listed: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    link_test_kit::ids::assert_named(&listed);
    let bucket = &listed[0]["buckets"][0];
    assert_eq!(bucket["resource"], "bucket:a1b2c3d4e5f6", "{listed}");
    assert_eq!(bucket["bucket"], "local-link/personal");
    assert!(bucket["owner"].is_null(), "{listed}");
    for bucket in ["", "id = \"old\"\n"] {
        std::fs::write(
            safe.join("clouds.toml"),
            format!(
                "{disk}[[cloud]]\nname = \"old\"\nkind = \"drive\"\npath = \"{0}/old\"\n\
                 [cloud.buckets.personal]\n{bucket}name = \"local-link/personal\"\n",
                home.display()
            ),
        )
        .unwrap();
        let refused = storage(&home, &["list"]);
        assert!(!refused.status.success());
        let why = said(&refused.stderr);
        assert!(
            why.contains("remove the [[cloud]] entry named old"),
            "{why}"
        );
    }
}

/// A cloud's state (`lnk storage show <name> --json`) says what's yours by
/// its kind, so a bug report stands in for each: its bucket's name and ID,
/// its remote and who it's only for.
#[test]
fn a_clouds_state_says_what_is_yours_by_its_kind() {
    let home = TempDir::new("storage-kinds");
    let safe = home.join(".lnk/safe/storage");
    std::fs::create_dir_all(&safe).unwrap();
    std::fs::create_dir_all(home.join("Link/Drive")).unwrap();
    std::fs::write(
        safe.join("clouds.toml"),
        "schema = 1\n[[cloud]]\nname = \"acme\"\nkind = \"aws\"\nregion = \"us-east-1\"\n\
         only_for = \"agent:k3v9q2x7m1ab\"\n\
         [cloud.buckets.\"agent:k3v9q2x7m1ab\"]\nid = \"a1b2c3d4e5f6\"\nname = \"acme-merger\"\n",
    )
    .unwrap();
    let out = storage(&home, &["show", "acme", "--json"]);
    assert!(out.status.success(), "{}", said(&out.stderr));
    let shown = said(&out.stdout).replace(": ", ":");
    for typed in [
        r#"{"bucket":"acme-merger"}"#,
        r#"{"bucket":"bucket:a1b2c3d4e5f6"}"#,
        r#"{"remote":"acme:acme-merger"}"#,
        r#""label":"Only for","value":{"owner":"agent:k3v9q2x7m1ab's files"}"#,
        r#""label":"Holds","value":{"owner":"agent:k3v9q2x7m1ab's files"}"#,
    ] {
        assert!(shown.contains(typed), "{typed}: {shown}");
    }
}

/// A cloud that can't be listed again says why, and what to run next.
#[test]
fn a_cloud_that_refuses_a_refresh_says_why() {
    let home = TempDir::new("storage-refresh-refused");
    std::fs::create_dir_all(home.join("disk/local-link/personal")).unwrap();
    let safe = home.join(".lnk/safe/storage");
    std::fs::create_dir_all(&safe).unwrap();
    std::fs::create_dir_all(home.join("Link/Drive")).unwrap();
    std::fs::write(
        safe.join("clouds.toml"),
        format!(
            "schema = 1\n[[cloud]]\nname = \"disk\"\nkind = \"drive\"\npath = \"{}/disk\"\n\
             drive = \"{}\"\n\
             [cloud.buckets.personal]\nid = \"a1b2c3d4e5f6\"\nname = \"local-link/personal\"\n",
            home.display(),
            link_storage::drives::identify(&home.join("disk")).unwrap()
        ),
    )
    .unwrap();
    let rclone = home.join("rclone");
    write_program(
        &rclone,
        "#!/bin/sh\necho 'the drive is unplugged' >&2\nexit 1\n",
    )
    .unwrap();
    let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
    let out = env::command(program, &home)
        .env("LNK_RCLONE", &rclone)
        .args(["list", "--tree", "--refresh"])
        .output()
        .unwrap();
    let err = said(&out.stderr);
    assert!(!out.status.success(), "{err}");
    assert!(err.contains("the drive is unplugged"), "{err}");
    assert!(err.contains("lnk storage list"), "{err}");
}

#[test]
fn a_mistake_exits_with_the_usage_code_and_a_next_on_stderr() {
    let home = TempDir::new("storage-usage");
    for (args, text) in [
        (vec!["delete", "../x"], "is no cloud's name"),
        (vec!["disconnect", "nope"], "No cloud nope is connected"),
        (vec!["show", "nope"], "No cloud nope is connected"),
        (vec!["keys", "--owner", "notanid"], "isn't an owner's ID"),
        (
            vec!["leave", "--owner", "x:Not-An-Id"],
            "isn't an owner's ID",
        ),
        (
            vec!["create", "aws", "--path", "/x"],
            "--path is for a drive cloud",
        ),
    ] {
        let out = storage(&home, &args);
        assert_eq!(
            out.status.code(),
            Some(2),
            "{args:?}: {}",
            said(&out.stderr)
        );
        assert!(out.stdout.is_empty(), "{args:?}");
        let err = said(&out.stderr);
        assert!(err.contains(text), "{args:?}: {err}");
        assert!(err.contains("Next"), "{args:?} has no next: {err}");
    }
}

#[test]
fn what_a_program_reads_stays_json_on_stdout() {
    let home = TempDir::new("storage-json");
    let found = storage(&home, &["find"]);
    assert!(found.status.success(), "{}", said(&found.stderr));
    assert_eq!(said(&found.stdout).trim(), "[]");
}

/// A `lnk` that lists one module, `shelf`, keeping owners of the kind
/// `job` and nothing else: no module keeps an `agent`. Its program,
/// `lnk-shelf`, is beside it.
fn shelf(home: &TempDir) -> std::path::PathBuf {
    let jobs = home.join("Jobs/build");
    std::fs::create_dir_all(&jobs).unwrap();
    let lnk = home.join("lnk");
    write_program(
        &lnk,
        r#"#!/bin/sh
case "$*" in
  "module list --json")
    echo '[{"name": "shelf", "installed": true, "answers": ["storage.folders", "storage.owner"]}]' ;;
  *) exit 1 ;;
esac
"#,
    )
    .unwrap();
    write_program(
        &home.join("lnk-shelf"),
        format!(
            r#"#!/bin/sh
case "$*" in
  "--link-answer storage.folders")
    cat > /dev/null
    echo '{{"protocol": 1, "answer": {{"owned": [{{"owner": "job:k3v9q2x7m1ab", "name": "build", "root": "{jobs}", "running": false}}]}}}}' ;;
  "--link-answer storage.owner")
    read -r asked
    case "$asked" in
      *'"kind":"job"'*'"name":"build"'*|*'"kind":"job"'*'"name":"k3v9q2x7m1ab"'*)
        found='{{"here": {{"owner": "job:k3v9q2x7m1ab", "name": "build"}}}}' ;;
      *'"kind":"job"'*) found='"none"' ;;
      *) found='"unkept"' ;;
    esac
    echo '{{"protocol": 1, "answer": '"$found"'}}' ;;
  *) exit 1 ;;
esac
"#,
            jobs = jobs.display()
        ),
    )
    .unwrap();
    lnk
}

fn storage_with(home: &TempDir, lnk: &std::path::Path, args: &[&str]) -> std::process::Output {
    let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
    env::command(program, home)
        .env("LNK_EXE", lnk)
        .args(args)
        .output()
        .unwrap()
}

/// With no agent module, only another module keeping owners of its own
/// kind, `lnk storage` lists, finds, exports and lets go of that kind's
/// folders by their IDs, and refuses a kind no module keeps, saying so.
#[test]
fn owners_of_any_kind_work_with_no_agent_module() {
    let home = TempDir::new("storage-owners");
    let lnk = shelf(&home);
    let run = |args: &[&str]| storage_with(&home, &lnk, args);
    let listed = run(&["list", "--json"]);
    assert!(listed.status.success(), "{}", said(&listed.stderr));
    assert_eq!(said(&listed.stdout).trim(), "[]");
    let tree = run(&["list", "--tree", "--json"]);
    assert!(tree.status.success(), "{}", said(&tree.stderr));
    let tree: serde_json::Value = serde_json::from_slice(&tree.stdout).unwrap();
    assert!(tree.get("job:k3v9q2x7m1ab").is_some(), "{tree}");
    let exported = run(&["export", "--owner", "job:k3v9q2x7m1ab"]);
    assert!(exported.status.success(), "{}", said(&exported.stderr));
    assert_eq!(said(&exported.stdout).trim(), "null");
    let left = run(&["leave", "--owner", "job:k3v9q2x7m1ab"]);
    assert!(left.status.success(), "{}", said(&left.stderr));
    let found = run(&["find", "--owner", "job:build"]);
    assert!(found.status.success(), "{}", said(&found.stderr));
    assert_eq!(said(&found.stdout).trim(), "[]");
    for (owner, says) in [
        (
            "agent:main",
            "no module here keeps owners of the kind agent",
        ),
        ("job:other", "no job named other"),
    ] {
        let refused = run(&[
            "connect",
            "drive",
            "--path",
            "/nowhere",
            "--bucket",
            "b",
            "--owner",
            owner,
            "--owner-bucket",
            "c",
        ]);
        assert_eq!(refused.status.code(), Some(2), "{}", said(&refused.stderr));
        assert!(
            said(&refused.stderr).contains(says),
            "{}",
            said(&refused.stderr)
        );
    }
}

/// A `lnk` that lists one module, `broken`, which answers
/// `storage.folders` by failing, saying why on stderr.
fn broken(home: &TempDir) -> std::path::PathBuf {
    let lnk = home.join("lnk");
    write_program(
        &lnk,
        r#"#!/bin/sh
case "$*" in
  "module list --json")
    echo '[{"name": "broken", "installed": true, "answers": ["storage.folders"]}]' ;;
  *) exit 1 ;;
esac
"#,
    )
    .unwrap();
    write_program(
        &home.join("lnk-broken"),
        r#"#!/bin/sh
cat > /dev/null
echo "starting" >&2
echo "Error: its settings.toml is missing" >&2
exit 3
"#,
    )
    .unwrap();
    lnk
}

/// Your bucket and an owner's whose module isn't here, in one cloud.
fn two_buckets(home: &TempDir) {
    let safe = home.join(".lnk/safe/storage");
    std::fs::create_dir_all(&safe).unwrap();
    std::fs::create_dir_all(home.join("Link/Drive")).unwrap();
    std::fs::create_dir_all(home.join("disk")).unwrap();
    std::fs::write(
        safe.join("clouds.toml"),
        format!(
            "schema = 1\n[[cloud]]\nname = \"disk\"\nkind = \"drive\"\npath = \"{}/disk\"\n\
             drive = \"{}\"\n\
             [cloud.buckets.personal]\nid = \"p1e2r3s4o5n6\"\nname = \"local-link/personal\"\n\
             [cloud.buckets.\"agent:k3v9q2x7m1ab\"]\nid = \"a1g2e3n4t5b6\"\nname = \"local-link/agent-k3v9q2x7m1ab\"\nencrypted = true\n",
            home.display(),
            link_storage::drives::identify(&home.join("disk")).unwrap()
        ),
    )
    .unwrap();
}

/// Listing and showing clouds reads only their settings: a module that
/// fails to say which folders it keeps doesn't stop them, and an owner's
/// bucket is listed by its ID whether or not its module is here.
#[test]
fn clouds_are_listed_whatever_a_module_answers() {
    let home = TempDir::new("storage-list-broken");
    let lnk = broken(&home);
    two_buckets(&home);
    let run = |args: &[&str]| storage_with(&home, &lnk, args);
    let listed = run(&["list", "--json"]);
    assert!(listed.status.success(), "{}", said(&listed.stderr));
    let listed: serde_json::Value = serde_json::from_slice(&listed.stdout).unwrap();
    let buckets = &listed[0]["buckets"];
    assert_eq!(buckets.as_array().map(Vec::len), Some(2), "{listed}");
    assert!(buckets[0]["owner"].is_null(), "{listed}");
    assert_eq!(
        buckets[1]["owner"],
        serde_json::json!({"workload": "agent:k3v9q2x7m1ab", "name": "agent:k3v9q2x7m1ab"}),
        "{listed}"
    );
    let table = run(&["list"]);
    assert!(table.status.success(), "{}", said(&table.stderr));
    assert!(
        said(&table.stdout).contains("agent:k3v9q2x7m1ab's files"),
        "{}",
        said(&table.stdout)
    );
    let shown = run(&["show", "disk"]);
    assert!(shown.status.success(), "{}", said(&shown.stderr));
    assert!(said(&shown.stdout).contains("agent:k3v9q2x7m1ab's files"));
}

/// A command that touches your files goes on without a module that fails
/// to say which folders it keeps, warning of it with what it said.
#[test]
fn a_failed_answer_is_a_warning_naming_the_module_and_why() {
    let home = TempDir::new("storage-tree-broken");
    let lnk = broken(&home);
    two_buckets(&home);
    let tree = storage_with(&home, &lnk, &["list", "--tree", "--json"]);
    let err = said(&tree.stderr);
    assert!(tree.status.success(), "{err}");
    let tree: serde_json::Value = serde_json::from_slice(&tree.stdout).unwrap();
    assert!(tree.get("personal").is_some(), "{tree}");
    assert!(
        err.contains("broken") && err.contains("its settings.toml is missing"),
        "{err}"
    );
}

/// A person's `list` and `show` are readouts, never JSON: each cloud by
/// its name, each folder it holds, and whether its bucket is encrypted;
/// `--json` is the reply programs read.
#[test]
fn list_and_show_are_readouts_for_a_person() {
    let home = TempDir::new("storage-readout");
    two_buckets(&home);
    let listed = storage(&home, &["list"]);
    assert!(listed.status.success(), "{}", said(&listed.stderr));
    let text = said(&listed.stdout);
    assert!(!text.trim_start().starts_with(['[', '{']), "{text}");
    for says in [
        "disk (drive at",
        "Your files",
        "agent:k3v9q2x7m1ab's files",
        "local-link/personal",
        "rclone crypt",
        "off",
    ] {
        assert!(text.contains(says), "{says}: {text}");
    }
    let shown = storage(&home, &["show", "disk"]);
    assert!(shown.status.success(), "{}", said(&shown.stderr));
    let text = said(&shown.stdout);
    assert!(!text.trim_start().starts_with(['[', '{']), "{text}");
    for says in [
        "Name",
        "disk",
        "Your files",
        "agent:k3v9q2x7m1ab's files",
        "Encryption",
        "rclone crypt, file and folder names too",
        "Password",
    ] {
        assert!(text.contains(says), "{says}: {text}");
    }
    let json = storage(&home, &["list", "--json"]);
    let listed: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(listed[0]["name"], "disk", "{listed}");
    assert_eq!(listed[0]["buckets"][1]["encrypted"], true, "{listed}");
}

/// A stand-in rclone, `rclone` in `home`, writing each run's arguments to
/// `rclone.log`: storage of the rclone type `b2`, which holds buckets.
fn bucket_rclone(home: &TempDir) -> std::path::PathBuf {
    let rclone = home.join("rclone");
    write_program(
        &rclone,
        format!(
            r#"#!/bin/sh
echo "$*" >> "{log}"
case "$*" in
  *"config providers"*) echo '[{{"Name": "b2", "Options": []}}]' ;;
  *"backend features"*) echo '{{"Features": {{"BucketBased": true}}}}' ;;
esac
"#,
            log = home.join("rclone.log").display()
        ),
    )
    .unwrap();
    rclone
}

/// A bucket is billed by its cloud, so `lnk storage create` and the first
/// `lnk storage push` to a cloud make one only after a yes: with no
/// terminal to ask and no `--yes`, each makes nothing and names `--yes`;
/// with it, the bucket is made.
#[test]
fn a_bucket_is_made_only_after_a_yes() {
    let home = TempDir::new("storage-billed");
    let rclone = bucket_rclone(&home);
    let run = |args: &[&str]| {
        let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
        env::command(program, &home)
            .env("LNK_RCLONE", &rclone)
            .args(args)
            .output()
            .unwrap()
    };
    let made = || {
        std::fs::read_to_string(home.join("rclone.log"))
            .unwrap_or_default()
            .lines()
            .any(|line| line.contains(" mkdir b2:"))
    };
    let create = ["create", "b2", "--setting", "account=x"];
    let refused = run(&create);
    assert_eq!(refused.status.code(), Some(2), "{}", said(&refused.stderr));
    let says = said(&refused.stderr);
    assert!(
        says.contains("Make a bucket for your files in b2, billed by that cloud?")
            && says.contains("--yes"),
        "{says}"
    );
    assert!(!made(), "a bucket was made without a yes");
    run(&[&create[..], &["--yes"]].concat());
    assert!(made(), "--yes makes the bucket");

    // A cloud with no bucket for your files yet: the first push makes it.
    std::fs::remove_file(home.join("rclone.log")).unwrap();
    let safe = home.join(".lnk/safe/storage");
    std::fs::write(
        safe.join("clouds.toml"),
        "schema = 1\n[[cloud]]\nname = \"b2\"\nkind = \"rclone\"\nbackend = \"b2\"\n",
    )
    .unwrap();
    std::fs::write(safe.join("rclone.conf"), "[b2]\ntype = b2\n").unwrap();
    std::fs::create_dir_all(home.join("Link/Drive")).unwrap();
    std::fs::write(home.join("Link/Drive/a.txt"), "a\n").unwrap();
    let file = home.join("Link/Drive/a.txt").display().to_string();
    let refused = run(&["push", &file]);
    assert_eq!(refused.status.code(), Some(2), "{}", said(&refused.stderr));
    let says = said(&refused.stderr);
    assert!(
        says.contains("billed by that cloud") && says.contains("--yes"),
        "{says}"
    );
    assert!(!made(), "a bucket was made without a yes");
    let pushed = run(&["push", &file, "--yes"]);
    assert!(made(), "{}", said(&pushed.stderr));
}

/// The docs say `lnk storage create` connects the cloud first when none
/// is connected. It learns there's none from `lnk cloud list --json`,
/// never from the words `lnk cloud env` refuses with.
#[test]
fn create_connects_the_cloud_when_none_is_connected() {
    let home = TempDir::new("storage-connects");
    let lnk = home.join("lnk");
    write_program(&home.join("lnk-cloud"), "#!/bin/sh\nexit 1\n").unwrap();
    write_program(
        &lnk,
        format!(
            r#"#!/bin/sh
echo "$*" >> "{log}"
case "$*" in
  "module list --json") echo '[{{"name": "cloud", "installed": true, "answers": []}}]' ;;
  "cloud list --json") echo '[]' ;;
  "cloud env gcp --json") echo "No cloud account is named gcp." >&2; exit 2 ;;
  "cloud connect gcp"*) exit 1 ;;
  *) exit 1 ;;
esac
"#,
            log = home.join("lnk.log").display()
        ),
    )
    .unwrap();
    let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
    // The cloud module is the one above, where none is built beside it.
    let path = format!("{}:/usr/bin:/bin", home.display());
    let out = env::command(program, &home)
        .env("LNK_EXE", &lnk)
        .env("PATH", path)
        .args(["create", "gcp", "--yes"])
        .output()
        .unwrap();
    let log = std::fs::read_to_string(home.join("lnk.log")).unwrap_or_default();
    assert!(
        log.contains("cloud connect gcp"),
        "create never connected the cloud: {log:?} {}",
        said(&out.stderr)
    );
}

/// `lnk storage push photos/2019` takes its path in Link Drive from
/// anywhere; when nothing is there, the refusal names `~/Link/Drive`, so
/// a person with the folder elsewhere knows where to put it.
#[test]
fn push_of_a_path_not_in_link_drive_names_link_drive() {
    let home = TempDir::new("storage-push-elsewhere");
    two_buckets(&home);
    std::fs::create_dir_all(home.join("disk/local-link/personal")).unwrap();
    let rclone = bucket_rclone(&home);
    let elsewhere = home.join("elsewhere/photos/2019");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("a.jpg"), "a\n").unwrap();
    let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
    let out = env::command(program, &home)
        .current_dir(home.join("elsewhere"))
        .env("LNK_RCLONE", &rclone)
        .args(["push", "photos/2019"])
        .output()
        .unwrap();
    let says = said(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{says}");
    assert!(
        says.contains("photos/2019 has no files in ~/Link/Drive"),
        "{says}"
    );
    // Its Next names a folder to push, never a list that can't fix a
    // path, and no issue is offered for a person's path.
    assert!(says.contains("lnk storage push <folder>"), "{says}");
    assert!(!says.contains("check the clouds they go to"), "{says}");
    assert!(!says.contains("Report it"), "{says}");
}

/// The settings of a cloud `name` of a folder on this machine, mounted,
/// with one bucket, `bucket`, for `folder`, its ID as Link mints one:
/// twelve letters and digits.
fn drive_cloud(home: &TempDir, name: &str, folder: &str, encrypted: bool) -> String {
    std::fs::create_dir_all(home.join(name).join("bucket")).unwrap();
    let drive = link_storage::drives::identify(&home.join(name)).unwrap();
    format!(
        "[[cloud]]\nname = \"{name}\"\nkind = \"drive\"\npath = \"{}/{name}\"\n\
         drive = \"{drive}\"\n\
         [cloud.buckets.\"{folder}\"]\nid = \"{name:k<12}\"\nname = \"bucket\"\n\
         encrypted = {encrypted}\n",
        home.display()
    )
}

/// The folder of the job [`shelf`] keeps, with one file, pushed to one
/// cloud, `disk`, encrypted: the `lnk` to run with.
fn job_with_a_cloud(home: &TempDir) -> std::path::PathBuf {
    let lnk = shelf(home);
    std::fs::write(home.join("Jobs/build/report.md"), "a report").unwrap();
    let safe = home.join(".lnk/safe/storage");
    std::fs::create_dir_all(&safe).unwrap();
    std::fs::write(
        safe.join("clouds.toml"),
        format!(
            "schema = 1\n{}",
            drive_cloud(home, "disk", "job:k3v9q2x7m1ab", true)
        ),
    )
    .unwrap();
    lnk
}

/// What a push sends is copied first, never a second name of an owner's
/// file, which an archive of it would refuse; and a push stopped in any
/// way, killed outright too, leaves no copy.
#[test]
fn a_push_killed_outright_leaves_no_copy_of_a_file() {
    use std::os::unix::fs::MetadataExt;
    let home = TempDir::new("storage-killed-gather");
    let lnk = job_with_a_cloud(&home);
    let rclone = home.join("rclone");
    write_program(
        &rclone,
        format!(
            r#"#!/bin/sh
case "$*" in
  *"backend features"*) echo '{{"Hashes": ["md5"], "Features": {{}}}}' ;;
  *" lsjson "*) echo '[]' ;;
  *"backend encode"*) while [ "$1" != -- ]; do shift; done; shift; printf '%s\n' "$@" ;;
  *" copy "*) : > '{}'; exec sleep 600 ;;
esac
"#,
            // In the bucket, where alone what sends to it can write.
            home.join("disk/bucket/sending").display()
        ),
    )
    .unwrap();
    let root = home.join("Jobs/build");
    let mut command = env::command(
        std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into()),
        &home,
    );
    command
        .env("LNK_EXE", &lnk)
        .env("LNK_RCLONE", &rclone)
        .args(["push", &root.display().to_string(), "--yes"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let push = link_test_kit::process::ChildGroup::spawn(&mut command).unwrap();
    let limit = std::time::Duration::from_secs(20);
    link_test_kit::wait::appears(
        "the engine sending",
        &home.join("disk/bucket/sending"),
        limit,
    );
    let copies = || -> Vec<std::path::PathBuf> {
        std::fs::read_dir(home.join(".lnk/safe/storage/runs"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|kind| kind == "files"))
            .collect()
    };
    let sent = copies()[0].join("part/report.md");
    assert_eq!(std::fs::read_to_string(sent).unwrap(), "a report");
    let names = std::fs::metadata(root.join("report.md")).unwrap().nlink();
    assert_eq!(names, 1, "its file has a second name while it's sent");
    // SAFETY: a plain signal to the one process the guard owns.
    unsafe { libc::kill(push.id() as libc::pid_t, libc::SIGKILL) };
    link_test_kit::wait::eventually("the copy going", limit, || copies().is_empty());
}

/// A folder's owner that goes on running while its folder is pushed can
/// swap a folder in it for a link after Link looked. Nothing the link
/// leads to is sent, and the rest is.
#[test]
fn a_push_while_its_owner_runs_sends_nothing_from_outside_its_folder() {
    let home = TempDir::new("storage-swapped");
    let lnk = job_with_a_cloud(&home);
    let module = home.join("lnk-shelf");
    let runs = std::fs::read_to_string(&module)
        .unwrap()
        .replace("\"running\": false", "\"running\": true");
    write_program(&module, runs).unwrap();
    let root = home.join("Jobs/build");
    std::fs::create_dir_all(root.join("notes")).unwrap();
    std::fs::write(root.join("notes/diary"), "the job's own").unwrap();
    let private = home.join("private");
    std::fs::create_dir_all(&private).unwrap();
    std::fs::write(private.join("diary"), "a person's own").unwrap();
    // It swaps the folder once the files are gathered, as the engine is
    // first run, which then opens each file by its name, as rclone does.
    let rclone = home.join("rclone");
    write_program(
        &rclone,
        format!(
            r#"#!/bin/sh
case "$*" in
  *"backend features"*) echo '{{"Hashes": ["md5"], "Features": {{}}}}'; exit 0 ;;
  *" lsjson "*) echo '[]'; exit 0 ;;
  *"backend encode"*)
    rm -rf '{root}/notes'
    ln -s '{private}' '{root}/notes'
    while [ "$1" != -- ]; do shift; done
    shift
    printf '%s\n' "$@"
    exit 0 ;;
esac
while [ $# -gt 0 ]; do
  case "$1" in
    copy|cryptcheck) did=$1 from=$2 ;;
    --files-from-raw) list=$2 ;;
  esac
  shift
done
[ -n "$did" ] || exit 0
while read -r file || [ -n "$file" ]; do
  if [ "$did" = copy ]; then
    mkdir -p "$(dirname "{sent}/$file")"
    cp -p "$from/$file" "{sent}/$file"
  else
    echo "= $file"
  fi
done < "$list"
"#,
            root = root.display(),
            private = private.display(),
            sent = home.join("disk/bucket/sent").display(),
        ),
    )
    .unwrap();
    let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
    let written = std::fs::metadata(root.join("report.md")).unwrap();
    let pushed = env::command(program, &home)
        .env("LNK_EXE", &lnk)
        .env("LNK_RCLONE", &rclone)
        .args(["push", &root.display().to_string(), "--yes"])
        .output()
        .unwrap();
    assert!(pushed.status.success(), "{}", said(&pushed.stderr));
    let sent =
        |file: &str| std::fs::read_to_string(home.join("disk/bucket/sent").join(file)).unwrap();
    assert!(root.join("notes").is_symlink(), "nothing was swapped");
    assert_eq!(sent("notes/diary"), "the job's own");
    assert_eq!(sent("report.md"), "a report");
    assert_eq!(
        std::fs::metadata(home.join("disk/bucket/sent/report.md"))
            .unwrap()
            .modified()
            .unwrap(),
        written.modified().unwrap()
    );
    assert_eq!(
        std::fs::read_dir(home.join(".lnk/safe/storage/runs"))
            .unwrap()
            .count(),
        0
    );
}

/// `lnk storage list` reads what's recorded and never waits on a command
/// that holds it, such as a long push.
#[test]
fn a_list_waits_on_no_other_command() {
    let home = TempDir::new("storage-list-held");
    two_buckets(&home);
    let lock = std::fs::File::create(home.join(".lnk/safe/storage/lock-personal")).unwrap();
    lock.lock().unwrap();
    let mut command = env::command(
        std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into()),
        &home,
    );
    command
        .args(["list"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let list = link_test_kit::process::ChildGroup::spawn(&mut command).unwrap();
    let status = link_test_kit::wait::eventually(
        "the list ending while a push holds the record",
        std::time::Duration::from_secs(20),
        || list.try_status().ok().flatten(),
    );
    assert!(status.success());
}

/// A bucket's key longer than one Keychain item, as a Google Cloud
/// service account's is, is saved with its section and read back whole.
#[test]
fn a_key_longer_than_a_keychain_item_is_saved_with_its_section() {
    use link_storage::rclone::Rclone;
    use link_test_kit::{ChildGroup, keychain, process};
    const FIXTURE: &str = "LNK_STORAGE_KEYCHAIN_FIXTURE";
    if let Some(dir) = std::env::var_os(FIXTURE) {
        let rclone = Rclone::with("rclone".into(), dir.as_ref()).unwrap();
        let long = format!("{{\"private_key\":\"{}\"}}", "made-up".repeat(500));
        for key in [&long, "short", &long] {
            let given = [("service_account_credentials", key)];
            rclone.set_section("gcs", &given).unwrap();
            let config = std::path::Path::new(&dir).join("rclone.conf");
            let read = link_storage::rclone::section(&config, "gcs").unwrap();
            assert_eq!(
                read.unwrap(),
                [("service_account_credentials".to_string(), key.to_string())]
            );
        }
        return;
    }
    let home = TempDir::new("storage-keychain-long");
    let safe = home.join(".lnk/safe/storage");
    std::fs::create_dir_all(&safe).unwrap();
    let thread = std::thread::current();
    let log = home.join("fixture.log");
    let mut command = process::rerun(thread.name().unwrap(), &home, &log).unwrap();
    command.env(FIXTURE, &safe).env(
        keychain::SECURITY,
        keychain::stand_in(&home.join("keychain")),
    );
    let child = ChildGroup::spawn(&mut command).unwrap();
    let status = link_test_kit::eventually(
        "the section written over the stand-in",
        std::time::Duration::from_secs(30),
        || child.try_status().unwrap(),
    );
    assert!(status.success(), "{}", process::rerun_said(&log));
}

/// A Keychain that refuses partway, at a save or at a removal, leaves the
/// section as it was: its secrets, its list and its config file. One that
/// then refuses to take the old ones back is said.
#[test]
#[cfg(unix)]
fn a_section_the_keychain_refuses_partway_is_put_back() {
    use link_storage::rclone::Rclone;
    use link_test_kit::{ChildGroup, keychain, process};
    const FIXTURE: &str = "LNK_STORAGE_KEYCHAIN_PARTWAY_FIXTURE";
    if let Some(dir) = std::env::var_os(FIXTURE) {
        let dir = std::path::PathBuf::from(dir);
        let files = || {
            ["rclone.conf", "rclone-keychain.toml"]
                .map(|file| std::fs::read_to_string(dir.join(file)).unwrap())
        };
        let rclone = Rclone::with("rclone".into(), &dir).unwrap();
        let had = [
            ("account", "old"),
            ("secret_access_key", "old"),
            ("session_token", "old"),
        ];
        rclone.set_section("aws", &had).unwrap();
        let before = files();
        let section = || {
            let config = dir.join("rclone.conf");
            link_storage::rclone::section(&config, "aws")
                .unwrap()
                .unwrap()
        };
        let refuse = |what: &str| std::fs::write(dir.join("refuse"), what).unwrap();
        let old = |settings: Vec<(String, String)>| {
            assert_eq!(settings.len(), 3, "{settings:?}");
            assert!(
                settings.iter().all(|(_, value)| value == "old"),
                "{settings:?}"
            );
        };

        // A save, with a secret new to the section saved before it.
        refuse("add session_token");
        let given = [
            ("account", "new"),
            ("password", "new"),
            ("secret_access_key", "new"),
            ("session_token", "new"),
        ];
        let refused = format!("{:#}", rclone.set_section("aws", &given).unwrap_err());
        assert!(refused.contains("session_token"), "{refused}");
        assert!(!refused.contains("old settings"), "{refused}");
        old(section());
        assert_eq!(files(), before);

        // A removal, once the config file is written.
        refuse("delete session_token");
        let given = [("account", "new"), ("secret_access_key", "new")];
        rclone.set_section("aws", &given).unwrap_err();
        old(section());
        assert_eq!(files(), before);

        // Everything, from the first refusal on.
        refuse("lock session_token");
        let given = [("secret_access_key", "new"), ("session_token", "new")];
        let refused = format!("{:#}", rclone.set_section("aws", &given).unwrap_err());
        assert!(
            refused.contains("old settings") && refused.contains("secret_access_key"),
            "{refused}"
        );
        return;
    }
    let home = TempDir::new("storage-keychain-partway");
    let safe = home.join(".lnk/safe/storage");
    std::fs::create_dir_all(&safe).unwrap();
    let real = keychain::stand_in(&home.join("keychain"));
    // The stand-in, refusing what `refuse` in the config's folder says.
    let security = home.join("security");
    write_program(
        &security,
        format!(
            r#"#!/bin/sh
real={real:?} refuse={refuse:?}
no() {{ echo 'security: refused' >&2; exit 36; }}
[ -f "$refuse" ] && read -r how what < "$refuse"
[ "$how" = locked ] && {{ [ "$1" = -i ] && cat > /dev/null; no; }}
if [ "$1" = -i ]; then
  read -r line
  case "$how $line" in
    "add "*"$what"*) no ;;
    "lock "*"$what"*) echo locked > "$refuse"; no ;;
  esac
  printf '%s\n' "$line" | "$real" -i
  exit
fi
case "$how $*" in "delete delete-"*"$what"*) no ;; esac
exec "$real" "$@"
"#,
            refuse = safe.join("refuse")
        ),
    )
    .unwrap();
    let thread = std::thread::current();
    let log = home.join("fixture.log");
    let mut command = process::rerun(thread.name().unwrap(), &home, &log).unwrap();
    command
        .env(FIXTURE, &safe)
        .env(keychain::SECURITY, &security);
    let child = ChildGroup::spawn(&mut command).unwrap();
    let status = link_test_kit::eventually(
        "the section put back over the stand-in",
        std::time::Duration::from_secs(30),
        || child.try_status().unwrap(),
    );
    assert!(status.success(), "{}", process::rerun_said(&log));
}
