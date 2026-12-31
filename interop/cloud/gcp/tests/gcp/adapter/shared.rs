//! What boxes share in a project, and an object read: a firewall rule is
//! trusted by what it does, and another launch's identity left alone.

use super::*;

fn account() -> serde_json::Value {
    serde_json::json!({"name": "gcp", "kind": "gcp", "place": "us-central1-a", "project": "my-project", "env": {}})
}

fn launch(name: &str) -> serde_json::Value {
    serde_json::json!({"account": account(), "spec": {
        "name": name, "id": "k3v9q2x7m1ab", "size": "e2-small", "user_data": "", "public_key": "ssh-ed25519 AAAA"
    }})
}

/// `lnk-gcp <command>` with `request`, which must fail: what it said.
fn fails(dir: &Path, gcloud: &Path, command: &str, request: &serde_json::Value) -> String {
    let mut child = lnk_gcp(dir, gcloud)
        .arg(command)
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
    assert!(!output.status.success(), "{command} succeeded");
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// A rule of Link's name that is turned off, or guards another network,
/// guards no box: no box is made behind it.
#[test]
fn a_rule_that_doesnt_guard_boxes_is_refused() {
    let dir = TempDir::new("gcp-changed-rule");
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let gcloud = fake(&dir);
    call(&dir, &gcloud, "launch", launch("a"));
    let rule = dir.join("rule-lnk-box-deny");
    let made = std::fs::read_to_string(&rule).unwrap();
    for (was, is) in [
        (r#""disabled": false"#, r#""disabled": true"#),
        ("networks/default", "networks/other"),
        ("65000", "65534"),
        ("0.0.0.0/0", "10.0.0.0/8"),
    ] {
        let changed = made.replace(was, is);
        assert_ne!(changed, made);
        std::fs::write(&rule, changed).unwrap();
        std::fs::remove_file(dir.join("gcloud.log")).unwrap();
        let said = fails(&dir, &gcloud, "launch", &launch("a"));
        assert!(said.contains("lnk-box-deny"), "{said}");
        // What a port opened there serves stays up on the way it names.
        assert!(said.contains("a rule of its own first"), "{said}");
        let log = std::fs::read_to_string(dir.join("gcloud.log")).unwrap();
        assert!(!log.contains("compute instances create"), "{log}");
    }
    std::fs::write(&rule, made).unwrap();
    // SSH let in from fewer places is yours to choose.
    let ssh = dir.join("rule-lnk-box-ssh");
    let narrow = std::fs::read_to_string(&ssh)
        .unwrap()
        .replace("0.0.0.0/0", "203.0.113.0/24");
    std::fs::write(&ssh, narrow).unwrap();
    call(&dir, &gcloud, "launch", launch("a"));
}

/// An identity made moments ago may be another launch's, whose VM comes
/// next: only one an hour old with no VM is reclaimed.
#[test]
fn another_launchs_identity_is_left_until_its_an_hour_old() {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let reclaimed = |age: u64| {
        let dir = TempDir::new("gcp-identity-age");
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let listed = format!(
            r#"[{{"displayName": "lnk-job-p8r2c4n6w0zt", "email": "lnk-job-p8r2c4n6w0zt@my-project.iam.gserviceaccount.com", "description": "Link job box us-central1-a/lnk-p8r2c4n6w0zt made {}"}}]"#,
            now - age
        );
        let gcloud = fake(&dir);
        let script = std::fs::read_to_string(&gcloud).unwrap();
        let script = script
            .replace(
                r#"--filter=displayName:lnk-job- --format=json") echo '[]'"#,
                &format!(r#"--filter=displayName:lnk-job- --format=json") echo '{listed}'"#),
            )
            .replace(
                r#"  "compute instances describe lnk-gpu-1 "*"#,
                r#"  "compute instances describe lnk-p8r2c4n6w0zt "*) echo 'was not found' >&2; exit 1 ;;
  "projects remove-iam-policy-binding "*) ;;
  "compute instances describe lnk-gpu-1 "*"#,
            );
        link_test_kit::write_program(&gcloud, script).unwrap();
        let mut request = launch("job");
        request["spec"]["self_remove"] = true.into();
        request["spec"]["deadline"] = "4h".into();
        request["spec"]["user_data"] = "#cloud-config\nwrite_files:\nruncmd:\n".into();
        call(&dir, &gcloud, "launch", request);
        let log = std::fs::read_to_string(dir.join("gcloud.log")).unwrap();
        // Its own says when it was made.
        assert!(
            log.contains("--description=Link job box us-central1-a/lnk-k3v9q2x7m1ab made "),
            "{log}"
        );
        log.contains("iam service-accounts delete lnk-job-p8r2c4n6w0zt@")
    };
    assert!(!reclaimed(60));
    assert!(reclaimed(7200));
}

/// An object is read up to a limit: past it, it's refused by name, and
/// never held whole.
#[test]
fn an_object_past_the_limit_is_refused() {
    let dir = TempDir::new("gcp-object-limit");
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let limit = link_cloud_contract::upload::READ_LIMIT;
    let gcloud = dir.join("gcloud");
    link_test_kit::write_program(
        &gcloud,
        format!(
            r#"#!/bin/sh
case "$*" in
  "storage cat --range=0-{limit} gs://results/job/small.json") printf '{{"exit": 0}}' ;;
  "storage cat --range=0-{limit} gs://results/job/large.json") head -c {over} /dev/zero ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#,
            over = limit + 1
        ),
    )
    .unwrap();
    let object = |name: &str| serde_json::json!({"account": account(), "bucket": "results", "object": format!("job/{name}.json")});
    let read = call(&dir, &gcloud, "object-read", object("small"));
    assert_eq!(read["contents"], "{\"exit\": 0}");
    let said = fails(&dir, &gcloud, "object-read", &object("large"));
    assert!(said.contains("job/large.json"), "{said}");
}
