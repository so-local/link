//! What a launch says besides the machine it made: whether one that failed
//! may have made one, and whether this computer's clock is the cloud's.

use super::*;

/// `lnk-gcp launch` of box `name`: its exit code, and what it said.
fn launch(dir: &Path, name: &str, deadline: Option<&str>) -> (Option<i32>, String) {
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let gcloud = fake(dir);
    let mut spec = serde_json::json!({"name": name, "size": "e2-small", "user_data": ""});
    if let Some(deadline) = deadline {
        spec["deadline"] = deadline.into();
    }
    let request = serde_json::json!({
        "account": {"name": "gcp", "kind": "gcp", "place": "us-central1-a",
            "project": "my-project", "settings": {"CLOUDSDK_CORE_PROJECT": "my-project"}},
        "spec": spec
    });
    let mut child = lnk_gcp(dir, &gcloud)
        .arg("launch")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(request.to_string().as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    (output.status.code(), said)
}

/// Google refusing a launch made nothing, which the exit code says; one
/// whose answer was lost may have made a machine.
#[test]
fn a_refused_launch_is_told_from_a_lost_one() {
    let dir = TempDir::new("gcp-launch-lost");
    for refused in ["refused", "unsized", "denied"] {
        let (code, said) = launch(&dir, refused, None);
        assert_eq!(code, Some(2), "{said}");
    }
    let (code, said) = launch(&dir, "lost", None);
    assert_eq!(code, Some(1), "{said}");
}

/// A deadline is a time this computer's clock gave: one that isn't the
/// cloud's is said, since the box ends that much too soon or late.
#[test]
fn a_clock_that_is_off_is_said_for_a_box_with_a_deadline() {
    let dir = TempDir::new("gcp-clock");
    let dated = |at: &str| std::fs::write(dir.join("dated"), at).unwrap();
    dated("2001-02-03T04:05:06.000-08:00");
    let (code, said) = launch(&dir, "dated", Some("4h"));
    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains("clock"), "{said}");
    let (_, said) = launch(&dir, "dated", None);
    assert!(!said.contains("clock"), "{said}");
    dated(&link_format::time::rfc3339(std::time::SystemTime::now()));
    let (_, said) = launch(&dir, "dated", Some("4h"));
    assert!(!said.contains("clock"), "{said}");
}
