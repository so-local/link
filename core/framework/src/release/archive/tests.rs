use super::*;
use link_test_kit::temp::TempDir;

/// A program-like file: a run of bytes that repeats, so it compresses.
fn program(dir: &Path, name: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    let body: Vec<u8> = (0..64 * 1024).map(|n| (n % 251) as u8).collect();
    link_test_kit::write_program(&path, body).unwrap();
    path
}

/// `tar` compressed as `packing` packs it.
fn compressed(tar: Vec<u8>, packing: Packing) -> Vec<u8> {
    match packing {
        Packing::Gzip => {
            let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            gz.write_all(&tar).unwrap();
            gz.finish().unwrap()
        }
        Packing::Zstd => zstd::encode_all(tar.as_slice(), 1).unwrap(),
    }
}

/// A tar holding one entry of `kind` whose raw name is `name`, written
/// into the header as is, past the checks `tar::Header::set_path` makes.
fn raw(name: &[u8], kind: tar::EntryType, link: Option<&str>, body: &[u8]) -> Vec<u8> {
    let mut header = tar::Header::new_gnu();
    header.as_old_mut().name[..name.len()].copy_from_slice(name);
    header.set_entry_type(kind);
    header.set_mode(0o644);
    header.set_size(body.len() as u64);
    if let Some(link) = link {
        header.set_link_name(link).unwrap();
    }
    header.set_cksum();
    let mut tar = tar::Builder::new(Vec::new());
    tar.append(&header, body).unwrap();
    tar.into_inner().unwrap()
}

#[test]
fn a_module_round_trips_through_zstd() {
    let dir = TempDir::new("zstd-round-trip");
    let built = program(dir.path(), "lnk-example");
    let to = dir.path().join("lnk-example-x.tar.zst");
    pack(&built, Packing::Zstd, &to).unwrap();
    let packed = std::fs::read(&to).unwrap();
    // zstd's magic number: the file is zstd's, not gzip's.
    assert_eq!(packed[..4], [0x28, 0xb5, 0x2f, 0xfd]);
    assert!(packed.len() < 4096, "{} bytes", packed.len());
    assert_eq!(list(&packed, Packing::Zstd).unwrap(), ["lnk-example"]);
    let into = dir.path().join("into");
    std::fs::create_dir(&into).unwrap();
    unpack(&packed, Packing::Zstd, &into).unwrap();
    let out = into.join("lnk-example");
    assert_eq!(std::fs::read(&out).unwrap(), std::fs::read(&built).unwrap());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&out).unwrap().permissions().mode();
        assert_eq!(mode & 0o111, 0o111, "{mode:o} isn't executable");
    }
}

#[cfg(unix)]
#[test]
fn a_link_packs_the_program_it_names() {
    let dir = TempDir::new("pack-link");
    let built = program(dir.path(), "built");
    let linked = dir.path().join("lnk-example");
    std::os::unix::fs::symlink(&built, &linked).unwrap();
    let to = dir.path().join("a.tar.zst");
    pack(&linked, Packing::Zstd, &to).unwrap();
    let into = dir.path().join("into");
    std::fs::create_dir(&into).unwrap();
    unpack(&std::fs::read(&to).unwrap(), Packing::Zstd, &into).unwrap();
    let out = into.join("lnk-example");
    assert!(std::fs::symlink_metadata(&out).unwrap().is_file());
    assert_eq!(std::fs::read(out).unwrap(), std::fs::read(built).unwrap());
}

#[test]
fn a_hard_linked_program_packs_whole() {
    let dir = TempDir::new("pack-hard-link");
    let built = program(dir.path(), "built");
    let linked = dir.path().join("lnk");
    std::fs::hard_link(&built, &linked).unwrap();
    let to = dir.path().join("a.tar.gz");
    pack(&linked, Packing::Gzip, &to).unwrap();
    let into = dir.path().join("into");
    std::fs::create_dir(&into).unwrap();
    unpack(&std::fs::read(&to).unwrap(), Packing::Gzip, &into).unwrap();
    assert_eq!(
        std::fs::read(into.join("lnk")).unwrap(),
        std::fs::read(built).unwrap()
    );
}

#[test]
fn a_program_with_holes_packs_as_a_plain_file() {
    let dir = TempDir::new("pack-holes");
    let built = dir.path().join("lnk-example");
    // Bytes, a hole of a megabyte, then bytes: a sparse file where the
    // file system keeps holes.
    let mut file = std::fs::File::create(&built).unwrap();
    file.write_all(b"start").unwrap();
    file.set_len(1024 * 1024).unwrap();
    std::io::Seek::seek(&mut file, std::io::SeekFrom::End(0)).unwrap();
    file.write_all(b"end").unwrap();
    drop(file);
    let to = dir.path().join("a.tar.zst");
    pack(&built, Packing::Zstd, &to).unwrap();
    let packed = std::fs::read(&to).unwrap();
    let tar = zstd::decode_all(packed.as_slice()).unwrap();
    assert_eq!(tar[156], b'0', "a plain file's entry type");
    let into = dir.path().join("into");
    std::fs::create_dir(&into).unwrap();
    unpack(&packed, Packing::Zstd, &into).unwrap();
    assert_eq!(
        std::fs::read(into.join("lnk-example")).unwrap(),
        std::fs::read(&built).unwrap()
    );
}

#[test]
fn core_is_still_gzip_and_unpacks() {
    let dir = TempDir::new("gzip-round-trip");
    let built = program(dir.path(), "lnk");
    let to = dir.path().join(asset(CORE, "x"));
    pack(&built, Packing::of(CORE), &to).unwrap();
    let packed = std::fs::read(&to).unwrap();
    assert_eq!(packed[..2], [0x1f, 0x8b], "gzip's magic number");
    let into = dir.path().join("into");
    std::fs::create_dir(&into).unwrap();
    unpack(
        &packed,
        Packing::of_asset(&asset(CORE, "x")).unwrap(),
        &into,
    )
    .unwrap();
    assert_eq!(
        std::fs::read(into.join("lnk")).unwrap(),
        std::fs::read(&built).unwrap()
    );
}

#[test]
fn the_same_program_packs_to_the_same_bytes() {
    let dir = TempDir::new("deterministic");
    let built = program(dir.path(), "lnk-example");
    let (a, b) = (dir.path().join("a"), dir.path().join("b"));
    pack(&built, Packing::Zstd, &a).unwrap();
    std::fs::write(&built, std::fs::read(&built).unwrap()).unwrap();
    pack(&built, Packing::Zstd, &b).unwrap();
    assert_eq!(std::fs::read(a).unwrap(), std::fs::read(b).unwrap());
}

#[test]
fn assets_are_named_by_how_they_are_packed() {
    let t = "x86_64-unknown-linux-musl";
    assert_eq!(
        asset("core", t),
        "lnk-core-x86_64-unknown-linux-musl.tar.gz"
    );
    assert_eq!(
        asset("agent", t),
        "lnk-agent-x86_64-unknown-linux-musl.tar.zst"
    );
    assert_eq!(
        Packing::of_asset(&asset("agent", t)).unwrap(),
        Packing::Zstd
    );
    assert_eq!(Packing::of_asset(&asset("core", t)).unwrap(), Packing::Gzip);
    assert!(Packing::of_asset("lnk-agent-x.zip").is_err());
}

#[test]
fn a_path_leaving_the_folder_is_refused_and_nothing_is_written() {
    let dir = TempDir::new("escape");
    let into = dir.path().join("into");
    std::fs::create_dir(&into).unwrap();
    for packing in [Packing::Zstd, Packing::Gzip] {
        for name in [&b"../evil"[..], b"/evil", b"a/../../evil"] {
            let archive = compressed(raw(name, tar::EntryType::Regular, None, b"x"), packing);
            let err = unpack(&archive, packing, &into).unwrap_err();
            assert!(format!("{err:#}").contains("leaves its folder"), "{err:#}");
        }
    }
    assert!(!dir.path().join("evil").exists());
    assert_eq!(std::fs::read_dir(&into).unwrap().count(), 0);
}

#[test]
fn a_link_is_refused_before_anything_is_written() {
    let dir = TempDir::new("link");
    let into = dir.path().join("into");
    std::fs::create_dir(&into).unwrap();
    for kind in [tar::EntryType::Symlink, tar::EntryType::Link] {
        // A file first, then the link: the file isn't written either.
        let mut tar = raw(b"first", tar::EntryType::Regular, None, b"x");
        // Its two end-of-archive blocks come off, so the link follows.
        tar.truncate(tar.len() - 1024);
        tar.extend(raw(b"lnk", kind, Some("/bin/sh"), b""));
        let err = unpack(&compressed(tar, Packing::Zstd), Packing::Zstd, &into).unwrap_err();
        assert!(
            format!("{err:#}").contains("not a file or a folder"),
            "{err:#}"
        );
    }
    assert_eq!(std::fs::read_dir(&into).unwrap().count(), 0);
}

#[test]
fn a_damaged_archive_is_refused() {
    let dir = TempDir::new("damaged");
    let built = program(dir.path(), "lnk-example");
    let to = dir.path().join("a.tar.zst");
    pack(&built, Packing::Zstd, &to).unwrap();
    let mut packed = std::fs::read(&to).unwrap();
    let middle = packed.len() / 2;
    packed[middle] ^= 0xff;
    assert!(unpack(&packed, Packing::Zstd, dir.path()).is_err());
    // A zstd archive read as gzip is refused, not guessed at.
    let whole = std::fs::read(&to).unwrap();
    assert!(unpack(&whole, Packing::Gzip, dir.path()).is_err());
}
