//! Signing in as a person does: never without a terminal, never into the
//! person's own gcloud login, and gcloud installed when it's missing.

use super::*;

/// With no terminal, no interactive gcloud sign-in starts: the connect
/// stops at once and names the way that needs none.
#[test]
fn with_no_terminal_a_login_is_refused_naming_the_credential_file() {
    let dir = TempDir::new("gcp-login-no-terminal");
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let gcloud = fake(&dir);
    let output = lnk_gcp(&dir, &gcloud)
        .env("FAKE_SIGNED_OUT", "1")
        .args(["connect", "--name", "gcp"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{said}");
    assert!(said.contains("--credential-file"), "{said}");
    assert!(!said.contains("EOFError"), "{said}");
    let log = std::fs::read_to_string(dir.join("gcloud.log")).unwrap_or_default();
    assert!(
        !log.lines().any(|line| line.starts_with("auth ")),
        "a sign-in started with no terminal: {log}"
    );
}

/// Run by itself, not by `lnk cloud connect`, it describes no account: it
/// names the command that keeps one, with what was given.
#[test]
fn an_account_is_described_to_lnk_cloud_alone() {
    let dir = TempDir::new("gcp-connect-alone");
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let gcloud = fake(&dir);
    let output = lnk_gcp(&dir, &gcloud)
        .env_remove(link_cloud_contract::CONNECTING)
        .args(["connect", "--name", "work", "--machine"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{said}");
    assert!(output.stdout.is_empty(), "{said}");
    let again = "lnk cloud connect gcp --name work --machine";
    assert!(said.contains(again), "{said}");
    // Nor to a terminal, whatever ran it.
    let mut terminal = link_test_kit::terminal::Terminal::open().unwrap();
    let output = lnk_gcp(&dir, &gcloud)
        .args(["connect", "--name", "work", "--machine"])
        .stdin(Stdio::null())
        .stdout(terminal.stdio().unwrap())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert!(!output.status.success());
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(said.contains(again), "{said}");
    let shown = terminal.said(std::time::Duration::from_secs(30));
    assert!(shown.is_empty(), "{shown}");
}

/// The sign-in for buckets is Link's own: the person's application
/// default credentials, in their gcloud folder, stay as they were.
#[test]
fn a_connect_keeps_the_persons_own_application_default_login() {
    let dir = TempDir::new("gcp-login-own");
    let gcloud = fake(&dir);
    let sdk = dir.join("home/.config/gcloud");
    std::fs::create_dir_all(&sdk).unwrap();
    let theirs = sdk.join("application_default_credentials.json");
    let own = r#"{"type": "authorized_user", "refresh_token": "the-persons-own"}"#;
    std::fs::write(&theirs, own).unwrap();
    let (connected, stdout, said) = typed(
        &dir,
        &gcloud,
        &["connect", "--name", "gcp", "--project", "my-project"],
    );
    assert!(connected, "{said}");
    assert_eq!(
        std::fs::read_to_string(&theirs).unwrap(),
        own,
        "the connect overwrote the person's own application default credentials"
    );
    let account: serde_json::Value = serde_json::from_slice(&stdout).unwrap();
    let kept = account["settings"]["GOOGLE_APPLICATION_CREDENTIALS"]
        .as_str()
        .unwrap();
    assert!(
        std::fs::read_to_string(kept).unwrap().contains("\"link\""),
        "{kept}"
    );
    // The sign-in ran in a gcloud folder of Link's, gone after.
    let log = std::fs::read_to_string(dir.join("gcloud.log")).unwrap();
    let lines: Vec<&str> = log.lines().collect();
    let at = lines
        .iter()
        .position(|line| line.starts_with("auth application-default login"))
        .unwrap();
    let config = lines[at + 1..]
        .iter()
        .take_while(|line| line.starts_with("CLOUDSDK_"))
        .find_map(|line| line.strip_prefix("CLOUDSDK_CONFIG="))
        .unwrap_or_else(|| panic!("the sign-in ran in the person's gcloud folder: {log}"));
    assert_ne!(Path::new(config), sdk);
    assert!(!Path::new(config).exists(), "{config} was left behind");
}

/// A folder to be the whole of `PATH`, holding a fake `curl` that keeps
/// what it was asked for and fails, as with no network: the install
/// gcloud needs is started, and nothing is fetched. Beside it are only
/// the programs the installer runs before `curl`, so a gcloud the machine
/// has (GitHub's Ubuntu runners keep one in /usr/bin) is never found.
fn no_network(dir: &Path) -> PathBuf {
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    for program in ["mktemp", "rm"] {
        let real = ["/usr/bin", "/bin"]
            .iter()
            .map(|folder| Path::new(folder).join(program))
            .find(|path| path.is_file())
            .unwrap_or_else(|| panic!("no {program} in /usr/bin or /bin"));
        std::os::unix::fs::symlink(real, bin.join(program)).unwrap();
    }
    link_test_kit::write_program(
        &bin.join("curl"),
        format!(
            "#!/bin/sh\necho \"$*\" >> {}\necho 'curl: (6) Could not resolve host' >&2\nexit 6\n",
            dir.join("curl.log").display()
        ),
    )
    .unwrap();
    bin
}

/// A box's call finds no gcloud: it installs it, as the README promises,
/// rather than sending the person back to `lnk cloud connect`. And a
/// connect with no terminal installs it too, with no one to ask.
#[test]
fn a_box_installs_gcloud_when_its_missing() {
    let dir = TempDir::new("gcp-install");
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let bin = no_network(&dir);
    let path = bin.display().to_string();
    let account = serde_json::json!({
        "name": "gcp", "kind": "gcp", "place": "us-central1-a", "project": "my-project",
        "env": {}
    });
    let mut child = lnk_gcp(&dir, Path::new("unused"))
        .env_remove("LNK_GCLOUD")
        .env("PATH", &path)
        .arg("defaults")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(
            serde_json::json!({"account": account})
                .to_string()
                .as_bytes(),
        )
        .unwrap();
    let output = child.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(
        !said.contains("lnk cloud connect gcp installs it"),
        "{said}"
    );
    assert!(said.contains("Installing gcloud"), "{said}");
    let fetched = std::fs::read_to_string(dir.join("curl.log")).unwrap_or_default();
    assert!(
        fetched.contains("dl.google.com") && fetched.contains("google-cloud-cli-"),
        "{fetched}"
    );

    std::fs::remove_file(dir.join("curl.log")).unwrap();
    let key = dir.join("key.json");
    std::fs::write(
        &key,
        r#"{"type": "service_account", "client_email": "ci@my-project.iam.gserviceaccount.com", "project_id": "my-project", "private_key": "secret"}"#,
    )
    .unwrap();
    let output = lnk_gcp(&dir, Path::new("unused"))
        .env_remove("LNK_GCLOUD")
        .env("PATH", &path)
        .args(["connect", "--name", "ci", "--credential-file"])
        .arg(&key)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    let fetched = std::fs::read_to_string(dir.join("curl.log")).unwrap_or_default();
    assert!(fetched.contains("google-cloud-cli-"), "{said}");
}

/// gcloud signed in as a service account hands out no key: its key is
/// asked for instead.
#[test]
fn gclouds_service_account_login_needs_its_key() {
    let dir = TempDir::new("adapter-robot");
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let gcloud = fake(&dir);
    let mut terminal = link_test_kit::terminal::Terminal::open().unwrap();
    let output = lnk_gcp(&dir, &gcloud)
        .env("FAKE_ACCOUNT", "ci@my-project.iam.gserviceaccount.com")
        .args(["connect", "--name", "gcp"])
        .stdin(terminal.stdio().unwrap())
        .stderr(terminal.stdio().unwrap())
        .output()
        .unwrap();
    let said = terminal.said(std::time::Duration::from_secs(30));
    assert!(!output.status.success());
    assert!(said.contains("service account"), "{said}");
    assert!(said.contains("--credential-file"), "{said}");
}
