use super::*;

#[test]
fn system_settings_do_not_expose_etc_or_private_keys() {
    let profile = profile(&Common::default(), &Macos::default());
    assert!(!profile.contains("(allow ipc-posix"));
    assert!(!profile.contains("(subpath \"/private/etc\")"));
    assert!(profile.contains("(subpath \"/private/etc/hosts\")"));
    assert!(profile.contains("(subpath \"/private/etc/ssl\")"));
    assert!(profile.contains("^/private/etc/(.*/)?private(/|$)"));
    for secret in [
        "shadow",
        "master.passwd",
        "ssh_host_rsa_key",
        "environment",
        "machine-id",
    ] {
        assert!(
            !profile.contains(&format!("/private/etc/{secret}\"")),
            "{secret}"
        );
    }
    let grant = PathBuf::from("/private/etc/explicit-settings");
    let profile = profile_with_read(grant);
    let deny = profile.find("^/private/etc/(.*/)?private").unwrap();
    let explicit = profile
        .find("(subpath \"/private/etc/explicit-settings\")")
        .unwrap();
    assert!(deny < explicit);
}

fn profile_with_read(path: PathBuf) -> String {
    profile(
        &Common {
            read: vec![path],
            ..Default::default()
        },
        &Macos::default(),
    )
}
