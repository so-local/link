//! A box's SSH host keys, read once its first boot published them: from
//! its guest attributes, which Google keeps apart for each key, before
//! its console, where other boot output can land inside the block.

use super::*;

/// `gcloud` that answers for box `lnk-spliced` as Google does: a console
/// whose host key block another boot line cut through, and the keys in
/// its guest attributes; every other call as [`fake`] answers it.
fn spliced(dir: &Path) -> PathBuf {
    let base = fake(dir);
    let path = dir.join("gcloud-spliced");
    link_test_kit::write_program(
        &path,
        format!(
            r#"#!/bin/sh
case "$*" in
  "compute instances get-serial-port-output lnk-spliced --zone us-central1-a")
    echo "$*" >> {log}
    printf '%s\n' 'booting' '-----BEGIN SSH HOST KE[   26.03] cloud-init[1119]: running modules:final' 'Y KEYS-----' 'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJUbE7k4+onQfjB6z3pPCBdUzY5ebIpZteXkIB79srjc root@lnk-spliced' '-----END SSH HOST KEY KEYS-----' ;;
  "compute instances get-guest-attributes lnk-spliced --zone us-central1-a --query-path hostkeys/ --format json")
    echo "$*" >> {log}
    echo '[{{"namespace": "hostkeys", "key": "ssh-ed25519", "value": "AAAAC3NzaC1lZDI1NTE5AAAAIJUbE7k4+onQfjB6z3pPCBdUzY5ebIpZteXkIB79srjc"}}, {{"namespace": "hostkeys", "key": "not-a-key-type", "value": "AAAAC3NzaC1lZDI1NTE5AAAAIJUb"}}]' ;;
  *) exec {base} "$@" ;;
esac
"#,
            log = dir.join("gcloud.log").display(),
            base = base.display(),
        ),
    )
    .unwrap();
    path
}

/// A console whose host key block was cut by another line of boot output
/// shows no keys, so a box's keys come from its guest attributes, each
/// key's type checked, and a box made asks Google's guest agent to
/// publish them.
#[test]
fn host_keys_come_from_guest_attributes_when_the_console_block_is_cut() {
    let dir = TempDir::new("gcp-hostkeys-spliced");
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let gcloud = spliced(&dir);
    let account = serde_json::json!({
        "name": "gcp", "kind": "gcp", "place": "us-central1-a", "project": "my-project",
        "env": {}
    });
    let keys = call(
        &dir,
        &gcloud,
        "hostkeys",
        serde_json::json!({"account": account, "id": "lnk-spliced"}),
    );
    assert_eq!(
        keys["host_keys"],
        serde_json::json!([
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJUbE7k4+onQfjB6z3pPCBdUzY5ebIpZteXkIB79srjc"
        ])
    );
    // A box whose guest attributes can't be read is read from its console.
    let console = call(
        &dir,
        &gcloud,
        "hostkeys",
        serde_json::json!({"account": account, "id": "lnk-work"}),
    );
    assert_eq!(
        console["host_keys"],
        serde_json::json!([
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIGx1pZlbXq0WyU1b4v5r0Ke+ZtrQ2mX5d9J8lJk3aB7c"
        ])
    );
}
