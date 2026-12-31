use super::*;

/// What staging `archive` says, holding at most `most` bytes, with `free`
/// free, and the bytes it wrote.
fn staged(dir: &TempDir, archive: &Path, most: u64, free: u64) -> Result<(), String> {
    let staging = dir.join("staging");
    let limits = crate::limits::limits();
    let staged =
        crate::reading::stage_within(archive, &staging, most, limits, &|_| Ok(free)).map(drop);
    // Whether it's refused or not, nothing of it stays.
    assert_eq!(std::fs::read_dir(&staging).unwrap().count(), 0);
    staged.map_err(|err| format!("{err:#}"))
}

/// An archive's files may hold what the caller allows and no byte more.
#[test]
fn an_archive_holds_no_more_than_its_caller_allows() {
    let dir = TempDir::new("archive-most");
    // 1 byte and 17.
    let at = whole(Raw::new().manifest(MANIFEST)).write(&dir.join("a"));
    staged(&dir, &at, 18, 1000).unwrap();
    let said = staged(&dir, &at, 17, 1000).unwrap_err();
    assert!(
        said.contains("more than 17 bytes, the most it may hold here"),
        "{said}"
    );
    let said = format!("{:#}", stage(&at, &dir.join("real"), 17).unwrap_err());
    assert!(said.contains("more than 17 bytes"), "{said}");
    stage(&at, &dir.join("real"), 18).unwrap();
}

/// Nor than is free, which the refusal says instead.
#[test]
fn an_archive_holds_no_more_than_is_free() {
    let dir = TempDir::new("archive-free");
    let at = whole(Raw::new().manifest(MANIFEST)).write(&dir.join("a"));
    staged(&dir, &at, 1000, 18).unwrap();
    let said = staged(&dir, &at, 1000, 17).unwrap_err();
    assert!(said.contains("more than the 17 bytes free"), "{said}");
}

/// What's written counts, never what an entry says it holds: one that
/// says more than there is ends inside itself, and one with more behind it
/// stops at the limit.
#[test]
fn a_size_an_entry_makes_up_counts_for_nothing() {
    let dir = TempDir::new("archive-lies");
    let lying = |held: usize| {
        let mut raw = Raw::new().manifest(MANIFEST);
        let path = "Agents/coder/home/a";
        let mut header = tar::Header::new_old();
        header.as_old_mut().name[..path.len()].copy_from_slice(path.as_bytes());
        header.set_entry_type(tar::EntryType::Regular);
        header.set_mode(0o644);
        header.set_size(1 << 30);
        header.set_cksum();
        raw.builder.append(&header, &vec![b'x'; held][..]).unwrap();
        raw.write(&dir.join("a"))
    };
    let said = staged(&dir, &lying(10), 1 << 20, u64::MAX).unwrap_err();
    assert!(said.contains("ends inside Agents/coder/home/a"), "{said}");
    let said = staged(&dir, &lying(2 << 20), 1 << 20, u64::MAX).unwrap_err();
    assert!(said.contains("more than 1048576 bytes, the most"), "{said}");
}
