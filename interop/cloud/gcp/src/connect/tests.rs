//! Connecting as this machine's service account, with a stand-in for
//! its metadata server, and what each reader makes of such an account.

use std::cell::RefCell;
use std::collections::BTreeMap;

use super::*;

/// A metadata server that answers from `values`, or isn't there, and
/// keeps the paths it was asked.
struct Fake {
    values: Option<BTreeMap<&'static str, &'static str>>,
    asked: RefCell<Vec<String>>,
}

impl Fake {
    fn new(values: &[(&'static str, &'static str)]) -> Self {
        Self {
            values: Some(values.iter().copied().collect()),
            asked: RefCell::default(),
        }
    }
}

impl Metadata for Fake {
    fn read(&self, path: &str) -> anyhow::Result<Reading> {
        self.asked.borrow_mut().push(path.to_string());
        Ok(match &self.values {
            None => Reading::NoServer,
            Some(values) => match values.get(path) {
                Some(value) => Reading::Found((*value).to_string()),
                None => Reading::Missing,
            },
        })
    }
}

const EMAIL: &str = "box@my-project.iam.gserviceaccount.com";

fn compute_engine() -> Fake {
    Fake::new(&[
        ("instance/service-accounts/default/email", EMAIL),
        ("project/project-id", "my-project"),
        ("instance/zone", "projects/123456789/zones/europe-west2-b"),
    ])
}

fn options(project: Option<&str>, zone: Option<&str>) -> Connect {
    Connect {
        credential_file: None,
        machine: true,
        name: "services".into(),
        project: project.map(str::to_string),
        zone: zone.map(str::to_string),
    }
}

fn headline(report: &Report) -> String {
    serde_json::to_string(&report.headline).unwrap()
}

#[test]
fn a_machine_names_its_account_project_and_zone() {
    let metadata = compute_engine();
    let Ok(Who::Machine {
        email,
        project,
        zone,
    }) = this_machine(&typed(), &metadata, &options(None, None))
    else {
        panic!("not this machine's account");
    };
    assert_eq!(email, EMAIL);
    assert_eq!(project.as_deref(), Some("my-project"));
    assert_eq!(zone.as_deref(), Some("europe-west2-b"));
}

#[test]
fn flags_name_the_project_and_zone_instead() {
    let metadata = compute_engine();
    let Ok(Who::Machine { project, zone, .. }) = this_machine(
        &typed(),
        &metadata,
        &options(Some("other"), Some("us-east1-b")),
    ) else {
        panic!("not this machine's account");
    };
    // Connect takes the flags' own; the machine's aren't read.
    assert_eq!((project, zone), (None, None));
    assert_eq!(
        *metadata.asked.borrow(),
        ["instance/service-accounts/default/email"]
    );
}

#[test]
fn a_machine_with_no_metadata_server_is_refused() {
    let metadata = Fake {
        values: None,
        asked: RefCell::default(),
    };
    let Err(report) = this_machine(&typed(), &metadata, &options(None, None)) else {
        panic!("connected with no metadata server");
    };
    assert!(headline(&report).contains("no Google metadata server"));
    assert_eq!(report.exit, Exit::Usage);
    // Under the account's own name: another's is replaced else.
    assert_eq!(
        report.next.0[0].command.text(),
        "lnk cloud connect gcp --name work --credential-file key.json"
    );
}

#[test]
fn a_machine_with_no_service_account_is_refused() {
    let metadata = Fake::new(&[("project/project-id", "my-project")]);
    let Err(report) = this_machine(&typed(), &metadata, &options(None, None)) else {
        panic!("connected with no service account");
    };
    assert!(headline(&report).contains("no service account attached"));
}

#[test]
fn settings_name_one_kind_of_credential() {
    let named = |names: &[&str]| credential(|name| names.contains(&name));
    assert_eq!(named(&[CREDENTIALS, OVERRIDE]), Some(Credential::File));
    assert_eq!(named(&["GCE_METADATA_HOST"]), Some(Credential::Machine));
    assert_eq!(named(&[CREDENTIALS, "GCE_METADATA_HOST"]), None);
    assert_eq!(named(&["CLOUDSDK_CORE_PROJECT"]), None);
}

#[test]
fn the_metadata_settings_read() {
    let settings = metadata::settings();
    assert_eq!(settings.host_variable, "GCE_METADATA_HOST");
    assert!(!settings.host.is_empty());
}

const SIGNED_IN: &str = "playground@my-project.iam.gserviceaccount.com";

/// A folder holding `file`, written with `text`, and the file's path.
fn written(file: &str, text: &str) -> (link_test_kit::TempDir, PathBuf) {
    let dir = link_test_kit::TempDir::new("gcp-key");
    let path = dir.join(file);
    std::fs::write(&path, text).unwrap();
    (dir, path)
}

fn key_of(email: &str) -> String {
    serde_json::json!({
        "type": "service_account",
        "client_email": email,
        "project_id": "my-project",
        "private_key": "not a real key",
    })
    .to_string()
}

/// As `lnk cloud connect` runs it, for an account with a name of its own.
fn typed() -> Out {
    let words = [
        "lnk",
        "cloud",
        "connect",
        "gcp",
        "--name",
        "work",
        "--machine",
    ];
    Out::capture(false, &words).0
}

fn refusal(result: anyhow::Result<Who>) -> String {
    match result {
        Ok(_) => panic!("connected"),
        Err(err) => format!("{err:#}"),
    }
}

#[test]
fn the_signed_in_service_accounts_named_key_connects() {
    let (_dir, path) = written("key.json", &key_of(SIGNED_IN));
    let Ok(Who::Service { email, project, .. }) =
        service_key(SIGNED_IN, Some(&path), &by_key(&typed()))
    else {
        panic!("not the service account");
    };
    assert_eq!(email, SIGNED_IN);
    assert_eq!(project.as_deref(), Some("my-project"));
}

#[test]
fn no_named_key_is_refused_naming_the_flag() {
    let said = refusal(service_key(SIGNED_IN, None, &by_key(&typed())));
    assert!(said.contains(SIGNED_IN), "{said}");
    let again = "lnk cloud connect gcp --name work --credential-file key.json";
    assert!(said.contains(again), "{said}");
    assert!(!said.contains("GOOGLE_APPLICATION_CREDENTIALS"), "{said}");
}

#[test]
fn another_accounts_key_is_refused_naming_the_variable() {
    let other = "someone@other-project.iam.gserviceaccount.com";
    let (_dir, path) = written("key.json", &key_of(other));
    let said = refusal(service_key(SIGNED_IN, Some(&path), &by_key(&typed())));
    assert!(said.contains(other), "{said}");
    assert!(
        said.contains("--credential-file \"$GOOGLE_APPLICATION_CREDENTIALS\""),
        "{said}"
    );
}

#[test]
fn a_logins_credentials_are_not_a_service_accounts_key() {
    let login = r#"{"type":"authorized_user","client_id":"x","refresh_token":"y"}"#;
    let (_dir, path) = written("adc.json", login);
    let said = refusal(service_key(SIGNED_IN, Some(&path), &by_key(&typed())));
    assert!(said.contains("not its key"), "{said}");
}

#[test]
fn a_missing_or_broken_file_is_refused() {
    let (dir, broken) = written("broken.json", "not json");
    for path in [broken, dir.join("missing.json")] {
        let said = refusal(service_key(SIGNED_IN, Some(&path), &by_key(&typed())));
        assert!(said.contains("isn't its key"), "{said}");
        assert!(said.contains("--credential-file key.json"), "{said}");
    }
}

#[test]
fn a_refused_credential_file_names_the_flag_and_the_file() {
    let (dir, note) = written("notes.txt", "this is a note, not a key\n");
    let (_other, unknown) = written("unknown.json", r#"{"type":"something_else"}"#);
    for path in [note, unknown, dir.join("missing.json")] {
        let said = refusal(given_credential_file(&path));
        assert!(said.contains("--credential-file"), "{said}");
        assert!(said.contains(&path.display().to_string()), "{said}");
    }
}

#[test]
fn a_service_account_file_with_no_private_key_is_refused() {
    let (_dir, path) = written(
        "no-private-key.json",
        r#"{"type":"service_account","project_id":"p","client_email":"test@p.iam.gserviceaccount.com"}"#,
    );
    let said = refusal(given_credential_file(&path));
    assert!(said.contains("--credential-file"), "{said}");
    assert!(said.contains(&path.display().to_string()), "{said}");
    assert!(said.contains("private_key"), "{said}");
}
