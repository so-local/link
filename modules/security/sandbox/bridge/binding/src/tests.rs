use super::*;

struct Revoked(std::cell::RefCell<Vec<String>>);

impl Revoker for Revoked {
    fn unbind(&self, agent: &str, key: Option<&Secret>) {
        assert!(key.is_none());
        self.0.borrow_mut().push(agent.to_string());
    }
}

#[test]
fn unbinding_removes_the_credential_and_preserves_the_empty_coordination_inode() {
    use std::os::unix::fs::MetadataExt;
    let home = link_test_kit::TempDir::new("unbound-keyring");
    let dir = home.join(".lnk/safe/agents/credentials");
    let keyring = Keyring::at(&dir);
    let identity = Identity {
        agent: "agent-1".into(),
        service: String::new(),
        owner: "owner@machine".into(),
        teams: Vec::new(),
    };
    keyring.bind(&identity, &"k".repeat(32).into()).unwrap();
    assert!(keyring.bound(&identity.agent).is_some());
    let before = std::fs::symlink_metadata(dir.join(".lock")).unwrap();
    let revoked = Revoked(std::cell::RefCell::new(Vec::new()));
    keyring.unbind(&identity.agent, &revoked);
    assert_eq!(
        revoked.0.borrow().as_slice(),
        std::slice::from_ref(&identity.agent)
    );
    assert!(keyring.bound(&identity.agent).is_none());
    assert!(keyring.binds_no_one());
    let left: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left, [std::ffi::OsString::from(".lock")]);
    let after = std::fs::symlink_metadata(dir.join(".lock")).unwrap();
    assert!(after.is_file());
    assert_eq!(after.len(), 0);
    assert_eq!((after.dev(), after.ino()), (before.dev(), before.ino()));
}

/// A binding that couldn't be read isn't one that isn't there: looking it
/// up says so, and a run never takes it for unbound and binds in its place.
#[test]
fn a_binding_that_cant_be_read_isnt_taken_for_unbound() {
    let home = link_test_kit::TempDir::new("unread-keyring");
    let keyring = Keyring::at(&home.join("keys"));
    let identity = Identity {
        agent: "agent-1".into(),
        service: String::new(),
        owner: "owner@machine".into(),
        teams: Vec::new(),
    };
    let key: Secret = "k".repeat(32).into();
    assert!(keyring.look_up(&identity, None).unwrap().is_none());
    keyring.bind(&identity, &key).unwrap();
    assert_eq!(keyring.look_up(&identity, None).unwrap(), Some(key));
    // A folder in its place: opened, and never read, as root or not.
    let file = keyring.dir().join("agent-1.json");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    let refused = keyring.look_up(&identity, Some(501)).unwrap_err();
    let said = format!("{refused:#}");
    assert!(said.contains("agent-1.json"), "{said}");
    assert!(keyring.bound(&identity.agent).is_none());
    let other: Secret = "o".repeat(32).into();
    let held = keyring.hold(
        &identity,
        &other,
        Revoked(std::cell::RefCell::new(Vec::new())),
    );
    let said = format!("{:#}", held.err().expect("nothing was bound for a run"));
    assert!(said.contains("reading"), "{said}");
}
