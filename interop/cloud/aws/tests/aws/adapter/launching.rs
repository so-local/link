//! What a launch says besides the machine it made: whether one that failed
//! may have made one, and whether this computer's clock is the cloud's.

use super::*;

/// `lnk-aws launch` where `run-instances` runs `script`: its exit code,
/// and what it said.
fn launch(name: &str, script: &str, deadline: Option<&str>) -> (Option<i32>, String) {
    let dir = TempDir::new(name);
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let made = r#"echo '{"Instances": [{"InstanceId": "i-1"}]}' ;;"#;
    let run = format!(r#"  "ec2 run-instances "*) {made}"#);
    assert!(EC2.contains(&run));
    let aws = fake(
        &dir,
        &EC2.replace(&run, &format!(r#"  "ec2 run-instances "*) {script} ;;"#)),
    );
    let mut spec = serde_json::json!({"name": "a", "size": "t3.small", "user_data": ""});
    if let Some(deadline) = deadline {
        spec["deadline"] = deadline.into();
    }
    let request = serde_json::json!({
        "account": {"name": "aws", "kind": "aws", "place": "eu-west-1", "env": {}},
        "spec": spec
    });
    let mut child = lnk_aws(&dir, &aws)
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

/// AWS refusing a launch made nothing, which the exit code says; one it
/// failed at, or whose answer was lost, may have made a machine.
#[test]
fn a_refused_launch_is_told_from_a_lost_one() {
    let failing = |words: &str| format!("echo '{words}' >&2; exit 254");
    for refused in [
        "An error occurred (InsufficientInstanceCapacity) when calling the RunInstances operation",
        "An error occurred (VcpuLimitExceeded) when calling the RunInstances operation",
    ] {
        let (code, said) = launch("launch-refused", &failing(refused), None);
        assert_eq!(code, Some(2), "{said}");
    }
    for lost in [
        "An error occurred (InternalError) when calling the RunInstances operation",
        "An error occurred (RequestLimitExceeded) when calling the RunInstances operation (reached max retries: 2)",
        "An error occurred (Throttling) when calling the RunInstances operation",
        "An error occurred (Unavailable) when calling the RunInstances operation",
        "Connection was closed before we received a valid response",
    ] {
        let (code, said) = launch("launch-lost", &failing(lost), None);
        assert_eq!(code, Some(1), "{said}");
    }
}

/// A deadline is a time this computer's clock gave: one that isn't the
/// cloud's is said, since the box ends that much too soon or late.
#[test]
fn a_clock_that_is_off_is_said_for_a_box_with_a_deadline() {
    let made = |at: &str| {
        format!(r#"printf '{{"Instances": [{{"InstanceId": "i-1", "LaunchTime": "%s"}}]}}' "{at}""#)
    };
    let (code, said) = launch("clock-off", &made("2001-02-03T04:05:06+00:00"), Some("4h"));
    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains("clock"), "{said}");
    // No deadline, or a clock that's right: nothing to say.
    let (_, said) = launch("clock-none", &made("2001-02-03T04:05:06+00:00"), None);
    assert!(!said.contains("clock"), "{said}");
    let now = "$(date -u +%Y-%m-%dT%H:%M:%S.000Z)";
    let (_, said) = launch("clock-right", &made(now), Some("4h"));
    assert!(!said.contains("clock"), "{said}");
}

/// A spot box with a deadline is a one-time request, which AWS never
/// stops: `state` says so of it, and `defaults` before one is made.
#[test]
fn a_box_aws_never_stops_is_said_to_be_one() {
    let dir = TempDir::new("never-stops");
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let instance = |id: &str, more: &str| {
        format!(
            r#"  "ec2 describe-instances --instance-ids {id}") echo '{{"Reservations": [{{"OwnerId": "1", "Instances": [{{"InstanceId": "{id}", "State": {{"Name": "running"}}{more}}}]}}]}}' ;;"#
        )
    };
    let spot = r#", "InstanceLifecycle": "spot""#;
    let ends = r#", "Tags": [{"Key": "lnk-deadline", "Value": "99"}]"#;
    let aws = fake(
        &dir,
        &EC2.replacen(
            r#"  "ec2 describe-instances "*)"#,
            &format!(
                "{}\n{}\n{}\n{}",
                instance("i-a", &format!("{spot}{ends}")),
                instance("i-b", spot),
                instance("i-c", ends),
                r#"  "ec2 describe-instances "*)"#
            ),
            1,
        ),
    );
    let account =
        serde_json::json!({"name": "aws", "kind": "aws", "place": "eu-west-1", "env": {}});
    let state = |id: &str| {
        let asked = serde_json::json!({"account": account, "id": id});
        call(&dir, &aws, "state", asked)["stops"].clone()
    };
    assert_eq!(state("i-a"), false);
    assert_eq!(state("i-b"), serde_json::Value::Null);
    assert_eq!(state("i-c"), serde_json::Value::Null);
    let defaults = call(
        &dir,
        &aws,
        "defaults",
        serde_json::json!({"account": account}),
    );
    assert_eq!(defaults["stops"], false);
}
