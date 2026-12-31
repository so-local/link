//! `lnk-aws` with a fake `aws`: what reaches the CLI, and what comes back.

use std::io::Write;
use std::path::Path;
use std::process::Stdio;

use link_test_kit::TempDir;

use crate::common;

mod buckets;
mod finding;
mod launching;
mod making;
mod shared;
mod spot;

use common::{fake, lnk_aws};

#[test]
fn a_key_is_checked_and_described_never_on_a_command_line() {
    let dir = TempDir::new("adapter-connect");
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let aws = fake(
        &dir,
        r#"echo '{"Account": "123456789012", "Arn": "arn:aws:iam::123456789012:user/me"}'"#,
    );
    // No terminal to ask on: the secret comes from its variable, and
    // stdout is only the account.
    let output = lnk_aws(&dir, &aws)
        .args([
            "connect",
            "--name",
            "work",
            "--key-id",
            "AKIAEXAMPLEKEY12",
            "--region",
            "eu-west-1",
        ])
        .env("AWS_SECRET_ACCESS_KEY", "the-secret")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let account: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(account["name"], "work");
    assert_eq!(account["kind"], "aws");
    assert_eq!(account["place"], "eu-west-1");
    assert_eq!(
        account["identity"],
        "AWS account 123456789012 (arn:aws:iam::123456789012:user/me)"
    );
    assert_eq!(account["login"], "access key AKIA…EY12");
    assert_eq!(account["env"]["AWS_SECRET_ACCESS_KEY"], "the-secret");

    let log = std::fs::read_to_string(dir.join("aws.log")).unwrap();
    assert!(log.contains("sts get-caller-identity"), "{log}");
    assert!(log.contains("AWS_ACCESS_KEY_ID=AKIAEXAMPLEKEY12"), "{log}");
    assert!(log.contains("AWS_SECRET_ACCESS_KEY=the-secret"), "{log}");
    assert!(!log.contains("someone-else"), "{log}");
    assert!(!log.lines().next().unwrap().contains("the-secret"), "{log}");

    // A key AWS refuses is an error, not an account.
    let refusing = fake(&dir, "echo 'InvalidClientTokenId' >&2; exit 254");
    let output = lnk_aws(&dir, &refusing)
        .args(["connect", "--key-id", "AKIABADKEY000000"])
        .env("AWS_SECRET_ACCESS_KEY", "rejected-secret-canary")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("InvalidClientTokenId"), "{error}");
    assert!(!error.contains("rejected-secret-canary"));
}

/// A question no one is there to answer names `lnk cloud connect aws` with
/// what was given, never the adapter's own command: that one, run by
/// itself, is refused before it asks for a key, and prints none.
#[test]
fn a_key_is_given_to_lnk_cloud_alone() {
    let dir = TempDir::new("adapter-connect-alone");
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let aws = fake(&dir, r#"echo '{"Account": "1", "Arn": "a"}'"#);
    let run = |alone: bool, more: &[&str]| {
        let mut command = lnk_aws(&dir, &aws);
        if alone {
            command.env_remove(link_cloud_contract::CONNECTING);
        }
        let given = ["connect", "--name", "work", "--region", "eu-west-1"];
        let output = command
            .env_remove("AWS_PROFILE")
            .args(given)
            .args(more)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&output.stderr).into_owned();
        (output.status.success(), output.stdout, said)
    };
    let again = "lnk cloud connect aws --name work --region eu-west-1";
    let (connected, _, said) = run(false, &[]);
    assert!(!connected, "{said}");
    assert!(
        said.contains(&format!("{again} --key-id <answer>")),
        "{said}"
    );
    let (connected, printed, said) = run(true, &["--key-id", "AKIAEXAMPLEKEY12"]);
    assert!(!connected && printed.is_empty(), "{said}");
    assert!(
        said.contains(&format!("{again} --key-id AKIAEXAMPLEKEY12")),
        "{said}"
    );
    assert!(!dir.join("aws.log").exists());
}

/// Answers each call the way EC2 would, from a fixed script: an
/// instance is terminated once it's asked to be.
const EC2: &str = r#"case "$*" in
  "ec2 describe-instances --instance-ids "*) if [ -f "$(dirname "$0")/terminated" ]; then echo '{"Reservations": [{"Instances": [{"State": {"Name": "terminated"}}]}]}'; exit 0; fi ;;
esac
case "$*" in
  "sts get-caller-identity"*) echo '{"Account": "111122223333", "Arn": "arn:aws:iam::111122223333:user/me"}' ;;
  "ssm get-parameter --name "*) echo '{"Parameter": {"Value": "ami-123"}}' ;;
  "ec2 describe-images --image-ids ami-123") echo '{"Images": [{"RootDeviceName": "/dev/sda1", "BlockDeviceMappings": [{"DeviceName": "/dev/sda1", "Ebs": {"VolumeSize": 8}}]}]}' ;;
  "ec2 describe-key-pairs --filters "*) echo '{"KeyPairs": [{"KeyName": "lnk-box-3f2a9c"}, {"KeyName": "lnk-box-older1"}, {"KeyName": "theirs"}]}' ;;
  "ec2 describe-key-pairs "*) exit 254 ;;
  "ec2 import-key-pair "*) echo '{}' ;;
  "ec2 describe-vpcs "*) echo '{"Vpcs": [{"VpcId": "vpc-1"}]}' ;;
  "ec2 describe-security-groups "*)
    # Each kept in a file of its name, and given where the filter names it.
    names=$(printf '%s\n' "$@" | sed -n 's/^Name=group-name,Values=//p' | tr , ' ')
    printf '{"SecurityGroups": ['; comma=; set -f
    for group in $(ls "$(dirname "$0")/groups" 2>/dev/null); do
      for name in $names; do
        case "$group" in $name) printf %s "$comma"; cat "$(dirname "$0")/groups/$group"; comma=,; break ;; esac
      done
    done
    echo ']}' ;;
  "ec2 create-security-group "*)
    groups="$(dirname "$0")/groups"; mkdir -p "$groups"
    [ -e "$groups/$4" ] && { echo 'An error occurred (InvalidGroup.Duplicate)' >&2; exit 254; }
    id="sg-$(($(ls "$groups" | wc -l) + 1))"
    echo '{"GroupId": "'"$id"'", "GroupName": "'"$4"'", "Tags": [{"Key": "lnk-shared", "Value": "boxes"}]}' > "$groups/$4"
    echo '{"GroupId": "'"$id"'"}' ;;
  "ec2 authorize-security-group-ingress "*) echo '{}' ;;
  "ec2 create-tags "*) echo '{}' ;;
  "ec2 run-instances "*) echo '{"Instances": [{"InstanceId": "i-1"}]}' ;;
  "ec2 describe-instances --instance-ids i-gone") echo 'An error occurred (InvalidInstanceID.NotFound)' >&2; exit 254 ;;
  "ec2 describe-instances --filters "*) echo '{"Reservations": []}' ;;
  "ec2 describe-instances "*) echo '{"Reservations": [{"Instances": [{"PublicIpAddress": "203.0.113.5", "State": {"Name": "running"}}]}]}' ;;
  "ec2 get-console-output --instance-id i-1 --latest") echo 'not supported for this instance type' >&2; exit 1 ;;
  "ec2 get-console-output --instance-id i-1") printf '%s\n' '{"Output": "-----BEGIN SSH HOST KEY KEYS-----\necdsa-sha2-nistp256 AAAAC3NzaC1lZDI1NTE5AAAAIGx1pZlbXq0WyU1b4v5r0Ke+ZtrQ2mX5d9J8lJk3aB7c root@ip\n-----END SSH HOST KEY KEYS-----\n"}' ;;
  "ec2 describe-spot-instance-requests --filters Name=tag:"*|"ec2 describe-spot-instance-requests --filters Name=instance-id,"*|"ec2 describe-spot-instance-requests --filters Name=state,"*)
    # Each kept as `<id> <state> <the machine it has now> <lnk-machine> <lnk-box>`,
    # `-` for a tag it hasn't, and given where every filter has it.
    requests="$(dirname "$0")/requests"
    [ -e "$requests" ] || { echo '{}'; exit 0; }
    printf '{"SpotInstanceRequests": ['; comma=
    while read -r id state machine own box; do
      given=yes
      for filter in "$@"; do
        case "$filter" in
          Name=instance-id,Values=*) [ "$machine" = "${filter##*=}" ] || given= ;;
          Name=tag:lnk-machine,Values=*) [ "$own" = "${filter##*=}" ] || given= ;;
          Name=tag-key,Values=lnk-box) [ "$box" != - ] || given= ;;
          Name=state,Values=*) case ",${filter##*=}," in *",$state,"*) ;; *) given= ;; esac ;;
          Name=*) echo "no filter $filter" >&2; exit 1 ;;
        esac
      done
      [ -n "$given" ] || continue
      printf '%s{"SpotInstanceRequestId": "%s", "State": "%s", "InstanceId": "%s"}' "$comma" "$id" "$state" "$machine"
      comma=,
    done < "$requests"
    echo ']}' ;;
  "ec2 describe-spot-instance-requests "*) echo '{"SpotInstanceRequests": [{"SpotInstanceRequestId": "sir-gone", "InstanceId": "i-gone"}, {"SpotInstanceRequestId": "sir-open"}]}' ;;
  "ec2 cancel-spot-instance-requests "*) echo '{}' ;;
  "ec2 terminate-instances "*) touch "$(dirname "$0")/terminated"; echo '{}' ;;
  "ec2 delete-security-group "*|"ec2 delete-key-pair "*) echo '{}' ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac"#;

/// Security group `name` there is, with ID `id`: Link's own where `links`,
/// letting TCP in at `ports`.
fn keeps_group(dir: &Path, name: &str, id: &str, links: bool, ports: &[u16]) {
    let tags = match links {
        true => serde_json::json!([{"Key": "lnk-shared", "Value": "boxes"}]),
        false => serde_json::json!([]),
    };
    let lets_in: Vec<_> = ports
        .iter()
        .map(|port| serde_json::json!({"IpProtocol": "tcp", "FromPort": port, "ToPort": port}))
        .collect();
    let group = serde_json::json!({
        "GroupId": id, "GroupName": name, "Tags": tags, "IpPermissions": lets_in,
    });
    std::fs::create_dir_all(dir.join("groups")).unwrap();
    std::fs::write(dir.join("groups").join(name), group.to_string()).unwrap();
}

/// Runs the adapter's `command` with `request`, to its end.
fn output_of(
    dir: &Path,
    aws: &Path,
    command: &str,
    request: serde_json::Value,
) -> std::process::Output {
    let mut child = lnk_aws(dir, aws)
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
    child.wait_with_output().unwrap()
}

fn call(dir: &Path, aws: &Path, command: &str, request: serde_json::Value) -> serde_json::Value {
    let output = output_of(dir, aws, command, request);
    assert!(
        output.status.success(),
        "{command}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

/// Runs `command` with `request`, which must fail; what it said on stderr.
fn call_fails(dir: &Path, aws: &Path, command: &str, request: serde_json::Value) -> String {
    let output = output_of(dir, aws, command, request);
    assert!(!output.status.success(), "{command} succeeded");
    String::from_utf8_lossy(&output.stderr).into_owned()
}
