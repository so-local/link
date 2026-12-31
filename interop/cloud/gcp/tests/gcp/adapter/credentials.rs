use super::*;

#[test]
fn a_personal_credential_file_binds_new_and_previously_saved_accounts() {
    let dir = TempDir::new("gcp-personal-credential");
    let gcloud = fake(&dir);
    let sdk = dir.join("home/.config/gcloud");
    std::fs::create_dir_all(sdk.join("configurations")).unwrap();
    std::fs::write(sdk.join("configurations/config_default"), "[auth]\naccess_token_file = /other/token\nimpersonate_service_account = other@example.iam.gserviceaccount.com\n").unwrap();
    let source = dir.join("personal.json");
    std::fs::write(
        &source,
        r#"{"type":"authorized_user","refresh_token":"fixture"}"#,
    )
    .unwrap();
    let output = lnk_gcp(&dir, &gcloud)
        .args(["connect", "--name", "user", "--credential-file"])
        .arg(source)
        .args(["--project", "my-project", "--zone", "us-central1-a"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut account: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let kept = dir.join("home/.lnk/safe/gcp/credentials/user.json");
    assert_eq!(
        account["settings"]["CLOUDSDK_AUTH_CREDENTIAL_FILE_OVERRIDE"],
        kept.display().to_string()
    );
    // Old saved accounts contain only the libraries' credential selector.
    account["settings"]
        .as_object_mut()
        .unwrap()
        .remove("CLOUDSDK_AUTH_CREDENTIAL_FILE_OVERRIDE");
    account["settings"]["CLOUDSDK_CONFIG"] = serde_json::json!(sdk);
    call(
        &dir,
        &gcloud,
        "state",
        serde_json::json!({"account":account,"id":"lnk-work"}),
    );
    let log = std::fs::read_to_string(dir.join("gcloud.log")).unwrap();
    let overrides: Vec<_> = log
        .lines()
        .filter(|line| line.starts_with("CLOUDSDK_AUTH_CREDENTIAL_FILE_OVERRIDE="))
        .collect();
    assert!(overrides.len() >= 2, "{log}");
    let configs: Vec<_> = log
        .lines()
        .filter_map(|line| line.strip_prefix("CLOUDSDK_CONFIG="))
        .collect();
    assert!(configs.len() >= 2, "{log}");
    assert!(
        configs.iter().all(|path| !Path::new(path).exists()),
        "temporary SDK state must be removed: {configs:?}"
    );
    assert!(
        // Asked about as it's given, then kept, and used as kept.
        overrides[0].ends_with("/credentials/user.new")
            && overrides[1..].iter().all(|line| *line
                == format!("CLOUDSDK_AUTH_CREDENTIAL_FILE_OVERRIDE={}", kept.display())),
        "{log}"
    );
}

/// A service account's key, made up, of `who`.
fn key(dir: &Path, who: &str) -> PathBuf {
    let file = dir.join(format!("{who}.json"));
    std::fs::write(
        &file,
        format!(
            r#"{{"type": "service_account", "client_email": "{who}@my-project.iam.gserviceaccount.com", "private_key": "made-up-{who}"}}"#
        ),
    )
    .unwrap();
    file
}

/// The files Link keeps for Google Cloud accounts, by name.
fn kept(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir.join("home/.lnk/safe/gcp/credentials"))
        .into_iter()
        .flatten()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// `lnk-gcp connect --name work` with `file`, in `project`.
fn connect(dir: &Path, gcloud: &Path, file: &Path, project: &str) -> bool {
    lnk_gcp(dir, gcloud)
        .args(["connect", "--name", "work", "--credential-file"])
        .arg(file)
        .args(["--project", project])
        .stdin(Stdio::null())
        .output()
        .unwrap()
        .status
        .success()
}

/// A connect Google refuses changes nothing: an account keeps the key it
/// had, and a new one leaves none.
#[test]
fn a_refused_connect_keeps_the_key_there_was() {
    let dir = TempDir::new("gcp-refused-connect");
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let gcloud = fake(&dir);
    let (first, second) = (key(&dir, "first"), key(&dir, "second"));
    assert!(!connect(&dir, &gcloud, &first, "mistyped"));
    assert_eq!(kept(&dir), Vec::<String>::new());

    assert!(connect(&dir, &gcloud, &first, "my-project"));
    let file = dir.join("home/.lnk/safe/gcp/credentials/work.json");
    let had = std::fs::read_to_string(&file).unwrap();
    assert!(!connect(&dir, &gcloud, &second, "mistyped"));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), had);
    assert_eq!(kept(&dir), ["work.json"]);

    // The project was asked about as the key given, not the one kept.
    assert!(connect(&dir, &gcloud, &second, "my-project"));
    let new = file.with_file_name("work.1.json");
    assert!(
        std::fs::read_to_string(new)
            .unwrap()
            .contains("made-up-second")
    );
    assert_eq!(kept(&dir), ["work.1.json", "work.json"]);
}

/// Each credential file is listed, an unfinished sign-in's too, by where
/// it is and never by what it holds.
#[test]
fn each_credential_file_is_listed() {
    let dir = TempDir::new("gcp-listed");
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let gcloud = fake(&dir);
    assert!(connect(&dir, &gcloud, &key(&dir, "first"), "my-project"));
    let sign_in = dir.join("home/.lnk/safe/gcp/credentials/sign-in");
    std::fs::create_dir_all(&sign_in).unwrap();
    std::fs::write(sign_in.join("application_default_credentials.json"), "{}").unwrap();
    let output = lnk_gcp(&dir, &gcloud)
        .args(["uninstall", "--parts", "--json"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    let parts: serde_json::Value = serde_json::from_str(&text).unwrap();
    let listed = parts.to_string();
    assert!(
        listed.contains(r#""what":"A cloud account's key""#),
        "{listed}"
    );
    assert!(listed.contains("credentials/work.json"), "{listed}");
    assert!(
        listed.contains("sign-in/application_default_credentials.json"),
        "{listed}"
    );
    assert!(!listed.contains("made-up"), "{listed}");
}

/// Connecting again keeps the key the account has until the account is
/// saved with the new one: `lnk cloud` lets the old one go then.
#[test]
fn the_key_an_account_has_stays_until_the_new_one_is_saved() {
    let dir = TempDir::new("gcp-key-again");
    let gcloud = fake(&dir);
    let account = |who: &str| -> serde_json::Value {
        let output = lnk_gcp(&dir, &gcloud)
            .args(["connect", "--name", "work", "--credential-file"])
            .arg(key(&dir, who))
            .args(["--project", "my-project"])
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        serde_json::from_slice(&output.stdout).unwrap()
    };
    let holds = |account: &serde_json::Value| {
        let file = account["settings"]["GOOGLE_APPLICATION_CREDENTIALS"]
            .as_str()
            .unwrap();
        std::fs::read_to_string(file).unwrap_or_default()
    };
    let first = account("first");
    let second = account("second");
    assert!(holds(&first).contains("made-up-first"));
    assert!(holds(&second).contains("made-up-second"));
    call(
        &dir,
        &gcloud,
        "disconnect",
        serde_json::json!({"account": first}),
    );
    assert_eq!(holds(&first), "");
    assert!(holds(&second).contains("made-up-second"));
}

/// Without gcloud a key can't be checked, which is said.
#[test]
fn a_key_no_gcloud_checked_is_said_to_be_unchecked() {
    let dir = TempDir::new("gcp-unchecked");
    let output = lnk_gcp(&dir, &dir.join("gcloud"))
        .env_remove("LNK_GCLOUD")
        .env("PATH", dir.join("no-programs"))
        .args(["connect", "--name", "work", "--credential-file"])
        .arg(key(&dir, "first"))
        .args(["--project", "my-project"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    assert!(said.contains("wasn't checked"), "{said}");
}
