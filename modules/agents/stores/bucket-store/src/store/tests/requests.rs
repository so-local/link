//! What a call asks of its cloud: counted by a stand-in as the pinned
//! rclone asks it, and, where a `rclone` is on the `PATH`, by that one
//! itself, against its own S3 server.

use super::*;
use link_test_kit::process::ChildGroup;

/// How many requests `call` made, by `requests.log`: one a line.
fn requests<T>(dir: &link_test_kit::TempDir, call: impl FnOnce() -> T) -> (T, usize) {
    let log = dir.join("requests.log");
    std::fs::write(&log, "").unwrap();
    let answer = call();
    let made = std::fs::read_to_string(&log).unwrap();
    (answer, made.lines().count())
}

/// No call asks about each event it doesn't need, or twice about one it
/// does, in a conversation of `events`, over a listing's 1,000 a page.
fn stays_few(dir: &link_test_kit::TempDir, here: &Here, events: u64) {
    // And one that asks whether the folder is an object itself.
    let listing = (events as usize).div_ceil(1000) + 1;
    let (none, asked) = requests(dir, || here.read(&agent(), "chat:none", 1).unwrap());
    assert!(none.is_empty() && asked == 2, "none there: {asked}");
    let (lease, asked) = requests(dir, || here.renew(&agent(), "chat:none", "me").unwrap());
    assert!(!lease && asked == 1, "one object that isn't there: {asked}");
    let (last, asked) = requests(dir, || here.last(&agent(), "chat:long").unwrap());
    assert_eq!((last, asked), (events, listing), "its last number");
    let (added, asked) = requests(dir, || {
        here.append(&agent(), "chat:long", &event(events + 1))
            .unwrap()
    });
    assert_eq!(added, store::Appended::Written);
    // The one before it, its own name, and the write of it, which looks
    // for the bucket and at what it wrote.
    assert!(asked <= 6, "an append: {asked}");
    let (read, asked) = requests(dir, || {
        here.read(&agent(), "chat:long", events - 99).unwrap()
    });
    assert_eq!(read.len(), 101);
    assert!(asked <= listing + 1 + 101, "a read of 101: {asked}");
    let (_, asked) = requests(dir, || here.remove(&agent(), "chat:long").unwrap());
    let most = 2 * (listing + 1) + events as usize + 1 + 3;
    assert!(asked <= most, "a removal: {asked} of {most}");
    assert!(here.threads(&agent()).unwrap().is_empty());
}

#[test]
fn a_call_asks_for_nothing_it_does_not_need() {
    let Some((dir, here)) = here() else { return };
    std::fs::write(dir.join("bucket"), "").unwrap();
    conversation(&dir, "chat:long", 2500);
    stays_few(&dir, &here, 2500);
}

/// The `rclone` on the `PATH`, logging in `requests.log` each request it
/// makes of a cloud, and of a drive, where it makes none, as it is: none
/// where there's none, which nothing requires.
fn real(dir: &link_test_kit::TempDir, kind: Kind) -> Option<std::path::PathBuf> {
    let there = link_test_kit::env::command("rclone", dir)
        .arg("version")
        .stdout(std::process::Stdio::null())
        .status();
    if !there.is_ok_and(|status| status.success()) {
        link_test_kit::gate::lacks("rclone", "none runs from the PATH", None);
        return None;
    }
    let path = std::env::var("PATH").unwrap();
    let program = dir.join("rclone-counting");
    if kind == Kind::Drive {
        // Held to the bucket's folder, it could keep no log beside it.
        let as_it_is = format!("#!/bin/sh\nPATH='{path}'\nexec rclone \"$@\"\n");
        link_test_kit::write_program(&program, as_it_is).unwrap();
        return Some(program);
    }
    link_test_kit::write_program(
        &program,
        format!(
            "#!/bin/sh\nPATH='{path}'\nsaid=$(mktemp '{dir}/said.XXXXXX')\n\
             rclone --dump headers -vv \"$@\" 2>\"$said\"\nended=$?\n\
             grep -aoE '(GET|HEAD|PUT|POST|DELETE) /[^ ]* HTTP' \"$said\" >> '{dir}/requests.log'\n\
             grep -aE 'ERROR|NOTICE|CRITICAL' \"$said\" | grep -av 'setting -vv' >&2\n\
             rm \"$said\"\nexit $ended\n",
            dir = dir.display()
        ),
    )
    .unwrap();
    Some(program)
}

/// An encrypted bucket of the real engine's: in an S3 server of its own,
/// stopped with what's returned, or on a drive.
fn kept(
    dir: &link_test_kit::TempDir,
    kind: Kind,
) -> Option<(Here, std::path::PathBuf, Option<ChildGroup>)> {
    let program = real(dir, kind)?;
    std::fs::create_dir_all(dir.join("cloud/bucket")).unwrap();
    std::fs::create_dir_all(dir.join("config")).unwrap();
    let (server, section) = match kind {
        Kind::Drive => (
            None,
            "type = alias\nremote = ".to_string() + &dir.join("cloud").display().to_string(),
        ),
        _ => {
            let mut serve = link_test_kit::env::command("rclone", dir);
            serve
                .args(["serve", "s3", "--addr", "127.0.0.1:0"])
                // It soon lists what's in its folder now, not what it was.
                .args(["--dir-cache-time", "100ms"])
                .args(["--auth-key", "accesskey,secretkey1"])
                .arg(dir.join("cloud"))
                .stderr(std::fs::File::create(dir.join("serving.log")).unwrap());
            let server = ChildGroup::spawn(&mut serve).unwrap();
            let address = link_test_kit::wait::eventually(
                "the S3 server",
                std::time::Duration::from_secs(20),
                || {
                    let said = std::fs::read_to_string(dir.join("serving.log")).ok()?;
                    let (_, rest) = said.split_once("server on [")?;
                    Some(rest.split_once("/]")?.0.to_string())
                },
            );
            let section = format!(
                "type = s3\nprovider = Other\naccess_key_id = accesskey\n\
                 secret_access_key = secretkey1\nendpoint = {address}"
            );
            (Some(server), section)
        }
    };
    let rclone = Rclone::with(program, &dir.join("config")).unwrap();
    let password = rclone.obscure("synthetic").unwrap();
    std::fs::write(
        link_storage::rclone::config_in(&dir.join("config")),
        format!(
            "[cloud]\n{section}\n\n[cloud-aaaaaaaaaaaa-crypt]\ntype = crypt\nremote = cloud:bucket\n\
             filename_encryption = standard\npassword = {password}\n"
        ),
    )
    .unwrap();
    let on = cloud((kind == Kind::Drive).then(|| dir.join("cloud")).as_deref());
    let bucket = Bucket {
        rclone: std::sync::Mutex::new(rclone),
        root: format!("cloud-aaaaaaaaaaaa-crypt:{ROOT}"),
        lock: dir.join("lock"),
        cloud: on,
    };
    let here = Here(store::objects::Objects::new(bucket, agent()));
    Some((here, dir.join("cloud/bucket"), server))
}

/// Conversation folder `folder` of `events` events, put there by the real
/// engine itself in one run.
fn copied(dir: &link_test_kit::TempDir, folder: &str, events: u64) {
    let from = dir.join("events");
    std::fs::create_dir_all(&from).unwrap();
    for seq in 1..=events {
        let line = serde_json::to_vec(&event(seq)).unwrap();
        std::fs::write(from.join(format!("{seq:020}")), line).unwrap();
    }
    let copied = link_test_kit::env::command("rclone", dir)
        .arg("--config")
        .arg(link_storage::rclone::config_in(&dir.join("config")))
        .args(["copy", "--transfers", "32"])
        .arg(&from)
        .arg(format!("cloud-aaaaaaaaaaaa-crypt:{ROOT}{folder}/events"))
        .status()
        .unwrap();
    assert!(copied.success());
}

/// The same of the real one, and that what it says of what is and isn't
/// there is what the store takes it for.
#[test]
fn the_real_engine_asks_as_little() {
    let dir = link_test_kit::TempDir::new("bucket-real-s3");
    let Some((here, _, _server)) = kept(&dir, Kind::S3) else {
        return;
    };
    let folder = format!("conversations/{}", store::objects::escape("chat:long"));
    copied(&dir, &folder, 1200);
    stays_few(&dir, &here, 1200);
    keeps_its_word(&here);
}

#[test]
fn the_real_engine_keeps_a_drive_as_it_does_a_bucket() {
    let dir = link_test_kit::TempDir::new("bucket-real-drive");
    let Some((here, _, _)) = kept(&dir, Kind::Drive) else {
        return;
    };
    keeps_its_word(&here);
}

/// The contract's conversations and files, on the real engine.
fn keeps_its_word(here: &Here) {
    store::check(here, &agent());
    store::check_files(here, &agent());
}

/// A write to a drive that's stopped midway leaves what was there, and
/// never half of what was coming.
#[test]
fn a_write_to_a_drive_is_whole_or_not_there() {
    let dir = link_test_kit::TempDir::new("bucket-real-stopped");
    let Some((here, bucket, _)) = kept(&dir, Kind::Drive) else {
        return;
    };
    here.append(&agent(), "chat:a", &event(1)).unwrap();
    // An engine that stops as it writes, half of it there.
    let whole = std::fs::read_to_string(dir.join("rclone-counting")).unwrap();
    let half = whole.replacen(
        "#!/bin/sh\n",
        &format!(
            "#!/bin/sh\ncase \"$*\" in *' rcat '*)\n\
             for last in \"$@\"; do :; done\n\
             head -c 5 | PATH='{}' rclone --config \"$2\" rcat \"$last\"\nexit 1 ;;\nesac\n",
            std::env::var("PATH").unwrap()
        ),
        1,
    );
    link_test_kit::write_program(&dir.join("rclone-counting"), half).unwrap();
    assert!(here.append(&agent(), "chat:a", &event(2)).is_err());
    assert_eq!(here.read(&agent(), "chat:a", 1).unwrap(), [event(1)]);
    assert_eq!(here.last(&agent(), "chat:a").unwrap(), 1);
    link_test_kit::write_program(&dir.join("rclone-counting"), whole).unwrap();
    let added = here.append(&agent(), "chat:a", &event(2)).unwrap();
    assert_eq!(added, store::Appended::Written);
    assert_eq!(here.read(&agent(), "chat:a", 1).unwrap().len(), 2);
    // Nothing written aside is left, that half included.
    let aside = std::fs::read_dir(&bucket)
        .unwrap()
        .flat_map(|top| std::fs::read_dir(top.unwrap().path()).unwrap())
        .map(|folder| std::fs::read_dir(folder.unwrap().path()).unwrap().count())
        .filter(|held| *held == 0)
        .count();
    assert_eq!(aside, 1);
}

/// A block of 256 events is read in place of them, for one request; one
/// that no longer decrypts is found, passed over and removed.
#[test]
fn the_real_engine_reads_a_block_and_finds_a_damaged_one() {
    let dir = link_test_kit::TempDir::new("bucket-real-blocks");
    let Some((here, cloud, _server)) = kept(&dir, Kind::S3) else {
        return;
    };
    let objects = &here.0;
    let folder = format!("conversations/{}", store::objects::escape("chat:long"));
    copied(&dir, &folder, 300);
    assert_eq!(objects.fold("chat:long").unwrap(), 1);
    let name = format!("{folder}/blocks/{:020}-{:020}", 1, 256);
    let read = || here.read(&agent(), "chat:long", 1).unwrap();
    let (events, asked) = requests(&dir, read);
    assert_eq!(events, (1..=300).map(event).collect::<Vec<_>>());
    // Two of listing, the block, and the events after it.
    assert!(asked <= 2 + 1 + 1 + 44, "{asked}");

    let mut files = vec![cloud];
    let mut largest = (0, std::path::PathBuf::new());
    while let Some(at) = files.pop() {
        if at.is_dir() {
            files.extend(std::fs::read_dir(&at).unwrap().map(|e| e.unwrap().path()));
        } else {
            largest = largest.max((at.metadata().unwrap().len(), at));
        }
    }
    let mut bytes = std::fs::read(&largest.1).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    std::fs::write(&largest.1, bytes).unwrap();
    assert_eq!(read(), events);
    assert!(objects.store().get(&name).unwrap().is_none());
    assert_eq!(read(), events);
}

/// The real engine's fold: each finished group in a block, which a read
/// then takes, and which a removal leaves none of. In a bucket copied
/// elsewhere, whose times are all others, a read removes them and the next
/// fold makes them again.
#[test]
fn the_real_engine_folds_a_conversation() {
    let dir = link_test_kit::TempDir::new("bucket-real-fold");
    let Some((here, cloud, _server)) = kept(&dir, Kind::S3) else {
        return;
    };
    let folder = format!("conversations/{}", store::objects::escape("chat:long"));
    copied(&dir, &folder, 600);
    let whole: Vec<_> = (1..=600).map(event).collect();
    let (wrote, _) = requests(&dir, || here.0.fold("chat:long").unwrap());
    assert_eq!(wrote, 2);
    let (events, asked) = requests(&dir, || here.read(&agent(), "chat:long", 1).unwrap());
    assert_eq!(events, whole);
    assert!(asked <= 2 + 1 + 2 + 88, "{asked}");
    assert_eq!(here.0.fold("chat:long").unwrap(), 0);
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(3600);
    let mut files = vec![cloud];
    while let Some(at) = files.pop() {
        if at.is_dir() {
            files.extend(std::fs::read_dir(&at).unwrap().map(|e| e.unwrap().path()));
        } else {
            let file = std::fs::File::options().write(true).open(&at).unwrap();
            file.set_modified(later).unwrap();
        }
    }
    let listed = || here.0.store().list(&format!("{folder}/events/")).unwrap();
    let within = std::time::Duration::from_secs(20);
    link_test_kit::wait::eventually("the later times listed", within, || {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let now = now.unwrap().as_nanos() as i64;
        listed()
            .iter()
            .all(|event| event.modified > now)
            .then_some(())
    });
    assert_eq!(here.read(&agent(), "chat:long", 1).unwrap(), whole);
    let blocks = here.0.store().list(&format!("{folder}/blocks/")).unwrap();
    assert!(blocks.is_empty(), "{blocks:?}");
    assert_eq!(here.0.fold("chat:long").unwrap(), 2);
    let (events, again) = requests(&dir, || here.read(&agent(), "chat:long", 1).unwrap());
    assert!(events == whole && again <= asked, "{again} of {asked}");
    here.append(&agent(), "chat:long", &event(601)).unwrap();
    here.remove(&agent(), "chat:long").unwrap();
    let left = here.0.store().list(&format!("{folder}/")).unwrap();
    assert!(left.is_empty(), "{left:?}");
}

/// Only a cloud whose listing costs requests, and that keeps one object of
/// a name, has blocks.
#[test]
fn a_drive_and_other_clouds_are_not_folded() {
    let Some((dir, _)) = here() else { return };
    for (kind, folds) in [
        (Kind::Aws, true),
        (Kind::Gcp, true),
        (Kind::S3, true),
        (Kind::Drive, false),
        (Kind::Rclone, false),
    ] {
        let bucket = Bucket {
            rclone: std::sync::Mutex::new(
                Rclone::with(dir.join("rclone"), &dir.join("config")).unwrap(),
            ),
            root: String::new(),
            lock: dir.join("lock"),
            cloud: Cloud {
                kind,
                ..cloud(None)
            },
        };
        assert_eq!(bucket.folds(), folds, "{kind:?}");
    }
}

/// One fold runs at a time, and another may once it ends, by an error or a
/// panic too.
#[test]
fn one_fold_runs_at_a_time() {
    let (said, hears) = std::sync::mpsc::channel();
    let (lets, waits) = std::sync::mpsc::channel::<()>();
    let first = said.clone();
    fold_aside(move || {
        first.send(1).unwrap();
        waits.recv()?;
        Ok(0)
    });
    let within = std::time::Duration::from_secs(20);
    assert_eq!(hears.recv_timeout(within).unwrap(), 1);
    assert!(!folded_within(std::time::Duration::ZERO));
    let second = said.clone();
    fold_aside(move || {
        second.send(2).unwrap();
        Ok(0)
    });
    // Its wait ends in an error.
    drop(lets);
    assert!(folded_within(within));
    fold_aside(move || {
        said.send(3).unwrap();
        panic!("a fold's own")
    });
    assert_eq!(hears.recv_timeout(within).unwrap(), 3);
    assert!(folded_within(within));
}
