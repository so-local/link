use super::*;

fn kept(import: Import, lacking: Result<&[Collection], String>) -> Vec<String> {
    let mut agent = Settings::new("work");
    agent.id = Some(crate::settings::ids::workload("a1b2c3d4e5f6").unwrap());
    let at = PathBuf::from("/archive/work-2026-11-10.tar.gz");
    Preserved::Archive {
        at,
        stays: false,
        import,
        notes: Vec::new(),
        elsewhere: lacking.map(|lacking| Elsewhere {
            kept: (!lacking.is_empty())
                .then(|| (BUCKET.into(), lacking.iter().copied().collect()))
                .into_iter()
                .collect(),
            bucket: false,
        }),
    }
    .said(&agent, &[])
}

/// What an agent kept in its bucket isn't said to be in its archive, and
/// the command that brings it back from there is.
#[test]
fn a_deletion_names_what_stayed_in_the_bucket() {
    let said = kept(
        Import::Takes,
        Ok(&[Collection::Memory, Collection::Conversations]),
    );
    let [archive, bucket] = &said[..] else {
        panic!("{said:?}");
    };
    assert!(archive.starts_with("Its settings and files are in"));
    assert!(
        bucket.starts_with("Any memory and chats it kept in bucket stay there"),
        "{bucket}"
    );
    assert!(
        bucket.contains("lnk agent restore work --id a1b2c3d4e5f6"),
        "{bucket}"
    );
    assert_eq!(kept(Import::Takes, Ok(&[])).len(), 1);
    let unread = kept(Import::Takes, Err("torn".into()));
    assert!(unread[1].contains("torn"), "{unread:?}");
}

/// Only an archive an import takes is said to come back by one.
#[test]
fn a_deletion_says_what_an_import_of_its_archive_does() {
    let said = |import| kept(import, Ok(&[])).remove(0);
    assert!(said(Import::Takes).contains("brings it back as a new agent"));
    for refused in [
        Import::Harness("hermes".into()),
        Import::Refuses("its spec is torn".into()),
    ] {
        let said = said(refused);
        assert!(said.contains("doesn't take it"), "{said}");
        assert!(
            said.contains("tar -xzf /archive/work-2026-11-10.tar.gz"),
            "{said}"
        );
        assert!(!said.contains("brings it back"), "{said}");
    }
}

/// Files are said to be kept in a folder only when they are.
#[test]
fn a_deletion_names_a_folder_only_when_there_is_one() {
    let agent = Settings::new("work");
    let kept = Preserved::Folder("a link is in it".into());
    let none = kept.said(&agent, &[]).remove(0);
    assert!(!none.contains("folder"), "{none}");
    let one = kept.said(&agent, &["/kept/work".into()]).remove(0);
    assert!(one.contains("kept as a folder instead"), "{one}");
}
