//! A key reaching only one bucket against Google Cloud's IAM as it is: a
//! service account it has just made isn't known to the key calls for a
//! moment, and one deleted already is refused, not "not found".

use super::*;

const BUCKET: &str = "lnk-bucket-n3wn3wn3wn3w";

/// A stand-in gcloud for [`BUCKET`]'s key: its service account made, the
/// first key call refused as IAM refuses an account it doesn't know yet
/// (`unknown`), and, deleted already, its account refused as IAM refuses
/// a deleted one, listed when `listed`.
fn iam(dir: &Path, unknown: &str, listed: bool) -> PathBuf {
    let path = dir.join("gcloud");
    let here = dir.display();
    let listed = match listed {
        true => r#"[{"email": "lnk-n3wn3wn3wn3w@my-project.iam.gserviceaccount.com"}]"#,
        false => "[]",
    };
    link_test_kit::write_program(
        &path,
        format!(
            r#"#!/bin/sh
echo "$*" >> {here}/gcloud.log
case "$*" in
  "iam service-accounts create lnk-n3wn3wn3wn3w "*) ;;
  "storage buckets add-iam-policy-binding gs://{BUCKET} "*) ;;
  "iam service-accounts keys list "*|"iam service-accounts keys create "*)
    if [ ! -f {here}/known ]; then
      touch {here}/known
      echo "ERROR: (gcloud.iam.service-accounts.keys.${{4}}) {unknown}" >&2; exit 1
    fi
    case "$4" in
      list) echo '[]' ;;
      create) printf '{{"type": "service_account", "private_key": "k"}}\n' > "$5" ;;
    esac ;;
  "storage buckets remove-iam-policy-binding gs://{BUCKET} "*) ;;
  "iam service-accounts delete "*)
    echo "ERROR: (gcloud.iam.service-accounts.delete) PERMISSION_DENIED: Permission 'iam.serviceAccounts.delete' denied on resource (or it may not exist)." >&2; exit 1 ;;
  "iam service-accounts list --filter=email=lnk-n3wn3wn3wn3w@my-project.iam.gserviceaccount.com --format=json") echo '{listed}' ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#
        ),
    )
    .unwrap();
    path
}

fn account() -> serde_json::Value {
    serde_json::json!({
        "name": "gcp", "kind": "gcp", "place": "us-central1-a", "project": "my-project",
        "env": {"CLOUDSDK_CORE_ACCOUNT": "me@example.com"}
    })
}

/// `lnk-gcp <command>` for [`BUCKET`]: whether it succeeded, and what it
/// said on stderr.
fn ask(dir: &Path, gcloud: &Path, command: &str) -> (bool, String) {
    let mut child = lnk_gcp(dir, gcloud)
        .arg(command)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let request = serde_json::json!({"account": account(), "bucket": BUCKET});
    child
        .stdin
        .take()
        .unwrap()
        .write_all(request.to_string().as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// The key a move makes for a box, right after its service account is
/// made: IAM's key calls don't know the account for a moment, as either
/// error, and the key is made once they do.
#[test]
fn a_new_buckets_key_waits_for_its_service_account_to_be_known() {
    for unknown in [
        "NOT_FOUND: Unknown service account.",
        "PERMISSION_DENIED: Permission 'iam.serviceAccountKeys.list' denied on resource (or it may not exist).",
    ] {
        let dir = TempDir::new("adapter-new-key");
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let gcloud = iam(&dir, unknown, false);
        let (made, said) = ask(&dir, &gcloud, "bucket-credential");
        assert!(made, "{unknown}: {said}");
    }
}

/// A key revoked already (its agent moved home) is gone, though IAM
/// refuses to delete a deleted account rather than say it isn't there;
/// an account still listed is a refusal, said.
#[test]
fn a_buckets_key_revoked_already_is_gone() {
    let dir = TempDir::new("adapter-revoked");
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let gcloud = iam(&dir, "", false);
    let (revoked, said) = ask(&dir, &gcloud, "revoke-key");
    assert!(revoked, "{said}");

    let dir = TempDir::new("adapter-refused");
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let gcloud = iam(&dir, "", true);
    let (revoked, said) = ask(&dir, &gcloud, "revoke-key");
    assert!(!revoked);
    assert!(said.contains("iam.serviceAccounts.delete"), "{said}");
}
