//! What a box's first boot holds, read by any program on the machine.

use super::*;

/// A cloud's metadata can be read by programs on the machine, so a
/// first boot holds nothing secret, whether or not it trusts an
/// authority: no private key, password or token, and apt's retries
/// are a count of at least one.
#[test]
fn the_first_boot_holds_nothing_secret_and_retries_apt() {
    let kind = Kind::Box {
        os: link_cloud_contract::Os::Ubuntu2204,
        arch: link_cloud_contract::Arch::Arm64,
    };
    let trust = Trust {
        authority: "ssh-ed25519 AAAAca lnk-ca abc dana".into(),
        principal: "lnk-box-k3v9q2x7m1ab".into(),
    };
    for init in [
        cloud_init(kind, None, Some(4096)).unwrap(),
        cloud_init(kind, Some(&trust), Some(4096)).unwrap(),
    ] {
        let lower = init.to_lowercase();
        for word in [
            "private",
            "password",
            "passwd",
            "token",
            "secret",
            "api_key",
            "api-key",
            "begin openssh",
            "begin rsa",
        ] {
            assert!(!lower.contains(word), "first boot mentions {word}: {init}");
        }
        let retries = init
            .lines()
            .find_map(|l| l.trim().strip_prefix("Acquire::Retries \""))
            .and_then(|rest| rest.split('"').next())
            .and_then(|n| n.parse::<u32>().ok())
            .unwrap_or(0);
        assert!(retries >= 1, "apt retries {retries}: {init}");
    }
}
