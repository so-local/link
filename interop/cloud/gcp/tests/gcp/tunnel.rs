//! `lnk-gcp tunnel` to a box whose instance was deleted in Google
//! Cloud's console: what it says is one line of Link's, never gcloud's
//! traceback.

use std::path::Path;
use std::process::{Command, Stdio};

use link_test_kit::TempDir;

/// gcloud with no instance `lnk-gone`: its tunnel fails as Google Cloud's
/// does, a traceback ending in IAP's lookup error, and describing it
/// says it was not found.
const GCLOUD: &str = r#"#!/bin/sh
echo "$*" >> "$(dirname "$0")/gcloud.log"
case "$*" in
  "compute start-iap-tunnel lnk-gone "*)
    printf '%s\n' 'Traceback (most recent call last):' '  File "iap_tunnel.py", line 1, in _StartNewWebSocket' \
      "googlecloudsdk.api_lib.compute.iap_tunnel_websocket.ConnectionCreationError: Error while connecting [4047: 'Failed to lookup instance']." >&2
    exit 1 ;;
  "compute instances describe lnk-gone "*)
    echo "ERROR: (gcloud.compute.instances.describe) Could not fetch resource: The resource 'projects/my-project/zones/europe-west1-b/instances/lnk-gone' was not found" >&2
    exit 1 ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#;

fn lnk_gcp(dir: &Path) -> Command {
    let gcloud = dir.join("gcloud");
    link_test_kit::write_program(&gcloud, GCLOUD).unwrap();
    let lnk = dir.join("lnk");
    link_test_kit::write_program(
        &lnk,
        r#"#!/bin/sh
case "$*" in
  "cloud env gcp --json") echo '{"name": "gcp", "kind": "gcp", "place": "europe-west1-b", "project": "my-project", "env": {}}' ;;
  *) exit 1 ;;
esac
"#,
    )
    .unwrap();
    let mut command = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-gcp"), &dir.join("home"));
    command
        .env("HOME", dir.join("home"))
        .env_remove("XDG_CONFIG_HOME")
        .env("LNK_SERVICES", "off")
        .env("LNK_GCLOUD", &gcloud)
        .env("LNK_EXE", &lnk)
        .env("PATH", "/usr/bin:/bin");
    command
}

/// The box's instance is gone: the tunnel says so in one line of Link's,
/// naming the instance, and asks Google Cloud nothing more than whether
/// it's there.
#[test]
fn a_tunnel_to_a_deleted_instance_says_it_is_gone() {
    let dir = TempDir::new("adapter-tunnel-gone");
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let output = lnk_gcp(&dir)
        .args([
            "tunnel",
            "--cloud",
            "gcp",
            "--zone",
            "europe-west1-b",
            "--id",
            "lnk-gone",
        ])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{said}");
    assert!(!said.contains("Traceback"), "{said}");
    assert!(!said.contains("ConnectionCreationError"), "{said}");
    assert!(said.contains("lnk-gone"), "{said}");
    assert!(said.contains("no longer has"), "{said}");
}
