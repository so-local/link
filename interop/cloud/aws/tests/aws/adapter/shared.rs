//! What boxes share, and an object read: a group is Link's by its tag,
//! and used by what it lets in.

use super::*;

fn request() -> serde_json::Value {
    serde_json::json!({
        "account": {"name": "aws", "kind": "aws", "place": "eu-west-1", "env": {}},
        "spec": {"name": "a", "size": "t3.small", "user_data": "", "public_key": "ssh-ed25519 AAAA"}
    })
}

fn world(name: &str, ec2: &str) -> (TempDir, std::path::PathBuf) {
    let dir = TempDir::new(name);
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let aws = fake(&dir, ec2);
    (dir, aws)
}

/// The calls made since this was last asked.
fn calls(dir: &Path) -> String {
    let log = dir.join("aws.log");
    let made = std::fs::read_to_string(&log).unwrap();
    std::fs::remove_file(&log).unwrap();
    made
}

/// A box launched: what was said, and the calls it took.
fn launched(dir: &Path, aws: &Path, request: serde_json::Value) -> (String, String) {
    let output = output_of(dir, aws, "launch", request);
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.success(), "{said}");
    (said, calls(dir))
}

/// A group you made under the name Link's has is used while SSH alone
/// gets in, and stays when the last box goes.
#[test]
fn a_group_of_yours_is_used_and_kept() {
    let (dir, aws) = world("adapter-your-group", EC2);
    keeps_group(&dir, "lnk-box", "sg-1", false, &[22]);
    let (_, log) = launched(&dir, &aws, request());
    assert!(log.contains("--security-group-ids sg-1"), "{log}");
    assert!(!log.contains("create-security-group"), "{log}");
    call(&dir, &aws, "cleanup", request());
    let log = calls(&dir);
    assert!(!log.contains("delete-security-group"), "{log}");
}

/// A group that lets in more, since you serve a site from a box, say, is
/// left as it is: the next box gets a clean one beside it, which is said,
/// and the boxes after it share that. Link's or yours, reached by SSH or
/// only through the tunnel.
#[test]
fn an_opened_group_is_left_and_the_next_box_gets_a_clean_one() {
    for (name, links, tunnel) in [
        ("lnk-box", true, false),
        ("lnk-box", false, false),
        ("lnk-box-tunnel", true, true),
    ] {
        let (dir, aws) = world("adapter-opened-group", EC2);
        keeps_group(&dir, name, "sg-1", links, &[22, 80, 443]);
        let mut request = request();
        if tunnel {
            request["spec"]["tunnel"] = true.into();
        }
        let second = format!("{name}-2");
        for made in [true, false] {
            let (said, log) = launched(&dir, &aws, request.clone());
            assert!(log.contains("--security-group-ids sg-2"), "{log}");
            assert_eq!(
                log.contains(&format!("create-security-group --group-name {second} ")),
                made,
                "{log}"
            );
            assert!(!log.contains("--group-id sg-1"), "{log}");
            assert_eq!(log.contains("--group-id sg-2"), !tunnel, "{log}");
            assert!(said.contains("sg-1") && said.contains(&second), "{said}");
        }
        // That one opened too: one more, and the first two stay.
        keeps_group(&dir, &second, "sg-2", true, &[22, 8080]);
        let (said, log) = launched(&dir, &aws, request);
        assert!(log.contains("--security-group-ids sg-3"), "{log}");
        assert!(said.contains(&format!("{name}-3")), "{said}");
    }
}

/// Every group Link made goes with the last box, however many there are,
/// and none before: one that can't go keeps no other. Yours stay, and so
/// does one whose name isn't a group of Link's.
#[test]
fn every_group_of_links_goes_with_the_last_box() {
    let groups = |dir: &Path| {
        keeps_group(dir, "lnk-box", "sg-1", true, &[22, 80]);
        keeps_group(dir, "lnk-box-2", "sg-2", true, &[22]);
        keeps_group(dir, "lnk-box-3", "sg-3", false, &[22]);
        keeps_group(dir, "lnk-box-tunnel-2", "sg-4", true, &[]);
        keeps_group(dir, "lnk-box-web", "sg-5", true, &[80]);
    };
    let deleted = |log: &str| -> Vec<String> {
        log.lines()
            .filter_map(|l| l.split("delete-security-group --group-id ").nth(1))
            .map(|rest| rest.split(' ').next().unwrap().to_string())
            .collect()
    };
    let none = r#""ec2 describe-instances --filters "*) echo '{"Reservations": []}'"#;
    let one = r#""ec2 describe-instances --filters "*) echo '{"Reservations": [{"Instances": [{"InstanceId": "i-2"}]}]}'"#;
    assert!(EC2.contains(none));
    let (dir, aws) = world("adapter-groups-used", &EC2.replace(none, one));
    groups(&dir);
    call(&dir, &aws, "cleanup", request());
    assert_eq!(deleted(&calls(&dir)), [""; 0]);

    let (dir, aws) = world("adapter-groups-last", EC2);
    groups(&dir);
    call(&dir, &aws, "cleanup", request());
    assert_eq!(deleted(&calls(&dir)), ["sg-1", "sg-2", "sg-4"]);

    // A machine of yours uses the first: AWS keeps that, and it's said.
    let used = r#"case "$*" in
  "ec2 delete-security-group --group-id sg-1"*) echo 'An error occurred (DependencyViolation)' >&2; exit 254 ;;
esac
"#;
    let (dir, aws) = world("adapter-groups-theirs", &format!("{used}{EC2}"));
    groups(&dir);
    let said = call_fails(&dir, &aws, "cleanup", request());
    assert!(said.contains("DependencyViolation"), "{said}");
    assert_eq!(deleted(&calls(&dir)), ["sg-1", "sg-2", "sg-4"]);
}

/// A group of Link's left without its rule gets it: its boxes couldn't
/// be reached.
#[test]
fn a_group_left_without_its_rule_gets_it() {
    let (dir, aws) = world("adapter-empty-group", EC2);
    keeps_group(&dir, "lnk-box", "sg-1", true, &[]);
    let (_, log) = launched(&dir, &aws, request());
    assert!(
        log.contains("ec2 authorize-security-group-ingress --group-id sg-1"),
        "{log}"
    );
}

/// The rule taken off a group Link opened stays off, and the next box's
/// create says what lets it in. Link's mark that it opened one is put on
/// a group that hasn't it yet, once.
#[test]
fn a_rule_taken_off_links_group_stays_off() {
    let (dir, aws) = world("adapter-closed-group", EC2);
    let marks = |log: &str| log.contains("ec2 create-tags --resources sg-1 --tags Key=lnk-ssh");
    // An older Link's, with its rule and no mark.
    keeps_group(&dir, "lnk-box", "sg-1", true, &[22]);
    let (_, log) = launched(&dir, &aws, request());
    assert!(marks(&log), "{log}");
    let kept = dir.join("groups/lnk-box");
    let marked = std::fs::read_to_string(&kept).unwrap().replace(
        r#""Tags":["#,
        r#""Tags":[{"Key":"lnk-ssh","Value":"opened"},"#,
    );
    std::fs::write(&kept, &marked).unwrap();
    let (said, log) = launched(&dir, &aws, request());
    assert!(!marks(&log) && !said.contains("sg-1"), "{log}{said}");

    // Its rule gone since.
    let mut closed: serde_json::Value = serde_json::from_str(&marked).unwrap();
    closed["IpPermissions"] = serde_json::json!([]);
    std::fs::write(&kept, closed.to_string()).unwrap();
    let (said, log) = launched(&dir, &aws, request());
    assert!(log.contains("--security-group-ids sg-1"), "{log}");
    assert!(!log.contains("authorize-security-group-ingress"), "{log}");
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        said.contains(
            "aws ec2 authorize-security-group-ingress --region eu-west-1 --group-id sg-1"
        ),
        "{said}"
    );
}

/// The last box's cleanup, on another computer, deletes the group a
/// launch has just chosen: the launch makes another and goes on.
#[test]
fn a_launch_whose_group_was_deleted_makes_another() {
    let raced = r#"case "$*" in
  "ec2 run-instances "*"--security-group-ids sg-1"*)
    rm -f "$(dirname "$0")/groups/lnk-box"
    echo 'An error occurred (InvalidGroup.NotFound) when calling the RunInstances operation' >&2; exit 254 ;;
  "ec2 create-security-group "*)
    echo '{"GroupId": "sg-7", "GroupName": "lnk-box", "Tags": [{"Key": "lnk-shared", "Value": "boxes"}]}' > "$(dirname "$0")/groups/lnk-box"
    echo '{"GroupId": "sg-7"}'; exit 0 ;;
esac
"#;
    let (dir, aws) = world("adapter-group-raced", &format!("{raced}{EC2}"));
    keeps_group(&dir, "lnk-box", "sg-1", true, &[22]);
    let (_, log) = launched(&dir, &aws, request());
    assert!(log.contains("--security-group-ids sg-7"), "{log}");
    assert!(log.contains("ingress --group-id sg-7"), "{log}");
}

/// An object is read up to a limit: past it, it's refused by name, and
/// never held whole.
#[test]
fn an_object_past_the_limit_is_refused() {
    let dir = TempDir::new("adapter-object-limit");
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let limit = link_cloud_contract::upload::READ_LIMIT;
    let aws = fake(
        &dir,
        &format!(
            r#"for file; do :; done
case "$*" in
  "s3api get-object --bucket results --key job/small.json --range bytes=0-{limit} "*) printf '{{"exit": 0}}' > "$file" ;;
  "s3api get-object --bucket results --key job/empty.json "*) echo 'An error occurred (InvalidRange) when calling the GetObject operation' >&2; exit 254 ;;
  "s3api get-object --bucket results --key job/none.json "*) echo 'An error occurred (NoSuchKey) when calling the GetObject operation' >&2; exit 254 ;;
  "s3api get-object --bucket results --key job/large.json "*) head -c {over} /dev/zero > "$file" ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac"#,
            over = limit + 1
        ),
    );
    let object = |name: &str| {
        serde_json::json!({
            "account": {"name": "aws", "kind": "aws", "place": "eu-west-1", "env": {}},
            "bucket": "results", "object": format!("job/{name}.json")
        })
    };
    let read = |name: &str| call(&dir, &aws, "object-read", object(name))["contents"].clone();
    assert_eq!(read("small"), "{\"exit\": 0}");
    assert_eq!(read("empty"), "");
    assert_eq!(read("none"), serde_json::Value::Null);
    let said = call_fails(&dir, &aws, "object-read", object("large"));
    assert!(said.contains("job/large.json"), "{said}");
}
