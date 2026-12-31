//! A push to a bucket that answers for little, by the real rclone where
//! one is on the `PATH`: a copy there is replaced only when it's asked.

use super::*;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What a [`Bucket`] holds, and each request it was sent.
#[derive(Default)]
struct Held {
    objects: BTreeMap<String, Vec<u8>>,
    asked: Vec<String>,
    /// When each was written here, in seconds: now for one not said.
    written: BTreeMap<String, u64>,
    /// Those in an archive tier, which can't be read.
    archived: Vec<String>,
}

/// An S3 server of one bucket, which answers `head` when it's asked for
/// one object's details, unless that's 200.
struct Bucket {
    held: Arc<Mutex<Held>>,
    address: std::net::SocketAddr,
}

impl Bucket {
    fn new(head: u16) -> Self {
        let listener = link_test_kit::net::Held::loopback().listener();
        let address = listener.local_addr().unwrap();
        let held = Arc::new(Mutex::new(Held::default()));
        let of = held.clone();
        // It ends with the test's process.
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let (stream, of) = (stream.unwrap(), of.clone());
                std::thread::spawn(move || answer(stream, &of, head));
            }
        });
        Self { held, address }
    }

    fn put(&self, name: &str, text: &str) {
        let mut held = self.held.lock().unwrap();
        held.objects.insert(name.into(), text.into());
        held.written.insert(name.into(), now());
    }

    fn holds(&self, name: &str) -> String {
        let held = self.held.lock().unwrap();
        said(held.objects.get(name).map_or(&[], Vec::as_slice))
    }

    fn asked(&self) -> Vec<String> {
        self.held.lock().unwrap().asked.clone()
    }
}

/// The MD5 of what these tests send, as S3 names each object's.
fn sum(bytes: &[u8]) -> &'static str {
    match bytes {
        b"theirs" => "ce97a90ef59e9c768263754682f68bd6",
        b"mine!!" => "0946075c0aa5ada13c455bee7e0405a5",
        b"new" => "22af645d1859cb5ca6da0c484f1f37ea",
        b"planted" => "08297c071792bd9856adcc8299be428e",
        // Encrypted, or Link's own: a sum of no kind, as S3 gives one sent
        // in parts.
        _ => "of-parts-1",
    }
}

/// The time, in seconds since 1970.
fn now() -> u64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.unwrap().as_secs()
}

/// Reads one request whole from `stream`, answers it and hangs up.
fn answer(stream: std::net::TcpStream, held: &Mutex<Held>, head: u16) {
    let mut reader = BufReader::new(&stream);
    let mut lines = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        match line.trim() {
            "" => break,
            line => lines.push(line.to_string()),
        }
    }
    let length = lines
        .iter()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .map_or(0, |(_, value)| value.trim().parse().unwrap());
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let mut words = lines[0].split(' ');
    let (method, target) = (words.next().unwrap(), words.next().unwrap());
    let path = target.split('?').next().unwrap();
    let name = path.trim_start_matches('/').split_once('/');
    let name = name.map_or("", |(_, name)| name).to_string();
    let mut held = held.lock().unwrap();
    held.asked.push(format!("{method} {target}"));
    let (status, tag, body) = match (method, name.as_str()) {
        ("HEAD", "") => (200, None, Vec::new()),
        ("HEAD", _) if head != 200 => (head, None, Vec::new()),
        ("PUT", _) => {
            let tag = sum(&body);
            held.written.insert(name.clone(), now());
            held.objects.insert(name, body);
            (200, Some(tag), Vec::new())
        }
        ("GET", "") => {
            let query = target.split_once('?').map_or("", |(_, query)| query);
            let of = |key: &str| {
                let mut pairs = query.split('&').filter_map(|pair| pair.split_once('='));
                let value = pairs.find(|(name, _)| *name == key);
                value.map_or(String::new(), |(_, value)| value.replace("%2F", "/"))
            };
            let (prefix, split) = (of("prefix"), !of("delimiter").is_empty());
            let mut all = std::collections::BTreeSet::new();
            for (name, bytes) in &held.objects {
                let Some(rest) = name.strip_prefix(&prefix) else {
                    continue;
                };
                all.insert(match rest.split_once('/').filter(|_| split) {
                    Some((folder, _)) => format!(
                        "<CommonPrefixes><Prefix>{prefix}{folder}/</Prefix></CommonPrefixes>"
                    ),
                    None => format!(
                        "<Contents><Key>{name}</Key><LastModified>{}</LastModified>\
                         <ETag>\"{}\"</ETag><Size>{}</Size></Contents>",
                        link_format::time::rfc3339(
                            std::time::UNIX_EPOCH + Duration::from_secs(held.written[name])
                        ),
                        sum(bytes),
                        bytes.len()
                    ),
                });
            }
            let all = all.into_iter().collect::<String>();
            let text = format!(
                "<ListBucketResult><IsTruncated>false</IsTruncated>{all}</ListBucketResult>"
            );
            (200, None, text.into_bytes())
        }
        ("DELETE", _) => {
            held.objects.remove(&name);
            (204, None, Vec::new())
        }
        ("GET", _) if held.archived.contains(&name) => {
            let why = "<Error><Code>InvalidObjectState</Code><Message>The operation is not \
                       valid for the object's storage class</Message></Error>";
            (403, None, why.as_bytes().to_vec())
        }
        _ => match held.objects.get(&name) {
            Some(bytes) => (200, Some(sum(bytes)), bytes.clone()),
            None => (404, None, Vec::new()),
        },
    };
    drop(held);
    let tag = tag.map_or(String::new(), |tag| format!("ETag: \"{tag}\"\r\n"));
    let mut said = format!(
        "HTTP/1.1 {status} Said\r\nConnection: close\r\nContent-Length: {}\r\n{tag}\
         Last-Modified: Wed, 23 Dec 2026 00:00:00 GMT\r\n\r\n",
        body.len()
    )
    .into_bytes();
    if method != "HEAD" {
        said.extend(body);
    }
    if let Err(err) = (&stream).write_all(&said) {
        println!("a client hung up before its answer: {err}");
    }
}

/// Your files' bucket at [`Bucket`], and the real rclone.
struct Pushing {
    home: TempDir,
    rclone: PathBuf,
    bucket: Bucket,
}

impl Pushing {
    /// `a/x` is `mine!!` here, last written long ago, and `theirs` there.
    fn new(head: u16) -> Option<Self> {
        let home = TempDir::new("storage-refused");
        let Some(rclone) = real_rclone() else {
            link_test_kit::gate::lacks("rclone", "none is on the PATH", None);
            return None;
        };
        let safe = home.join(".lnk/safe/storage");
        std::fs::create_dir_all(&safe).unwrap();
        std::fs::create_dir_all(home.join("Link/Drive/a")).unwrap();
        let file = home.join("Link/Drive/a/x");
        std::fs::write(&file, "mine!!").unwrap();
        let file = std::fs::File::options().write(true).open(&file).unwrap();
        file.set_modified(std::time::SystemTime::UNIX_EPOCH)
            .unwrap();
        let bucket = Bucket::new(head);
        bucket.put("a/x", "theirs");
        std::fs::write(
            safe.join("clouds.toml"),
            "schema = 1\n[[cloud]]\nname = \"far\"\nkind = \"s3\"\n[cloud.buckets.personal]\n\
             id = \"a1b2c3d4e5f6\"\nname = \"lnk-bucket-test\"\nencrypted = false\n",
        )
        .unwrap();
        std::fs::write(
            safe.join("rclone.conf"),
            format!(
                "[far]\ntype = s3\nprovider = Other\naccess_key_id = synthetic\n\
                 secret_access_key = synthetic\nendpoint = http://{}\n",
                bucket.address
            ),
        )
        .unwrap();
        Some(Self {
            home,
            rclone,
            bucket,
        })
    }

    fn run(&self, args: &[&str]) -> (bool, String) {
        let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
        let done = env::command(program, &self.home)
            .env("LNK_RCLONE", &self.rclone)
            .args(args)
            .output()
            .unwrap();
        let says = format!("{}{}", said(&done.stdout), said(&done.stderr));
        (done.status.success(), says)
    }
}

/// The `rclone` on the `PATH`.
fn real_rclone() -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|folder| folder.join("rclone"))
        .find(|program| program.is_file())
}

/// A copy that differs stays without `--replace`, whether or not the
/// bucket says it's there when it's asked for by name.
#[test]
fn a_copy_that_differs_stays_when_the_bucket_wont_say_its_there() {
    for head in [403, 200] {
        let Some(far) = Pushing::new(head) else {
            return;
        };
        // One the bucket lacks still goes.
        std::fs::write(far.home.join("Link/Drive/a/new"), "new").unwrap();
        let (worked, says) = far.run(&["push", "a"]);
        assert_eq!(far.bucket.holds("a/x"), "theirs", "{head}: {says}");
        assert_eq!(far.bucket.holds("a/new"), "new", "{head}: {says}");
        assert!(!worked, "{head}: {says}");
        let (worked, says) = far.run(&["push", "a", "--", "--no-traverse"]);
        assert!(!worked && says.contains("pass --replace"), "{head}: {says}");
        assert_eq!(far.bucket.holds("a/x"), "theirs", "{head}: {says}");
    }
}

/// A copy the bucket no longer has is sent again, and one another machine
/// replaced is named: neither is taken for the one that was checked.
#[test]
fn a_copy_gone_or_replaced_since_its_check_isnt_skipped() {
    let Some(far) = Pushing::new(200) else {
        return;
    };
    // Written now: one with no time isn't skipped anyway.
    std::fs::write(far.home.join("Link/Drive/a/x"), "mine!!").unwrap();
    let (worked, says) = far.run(&["push", "a", "--replace"]);
    assert!(worked && far.bucket.holds("a/x") == "mine!!", "{says}");
    far.bucket.held.lock().unwrap().objects.clear();
    let (worked, says) = far.run(&["push", "a"]);
    assert!(worked, "{says}");
    assert_eq!(far.bucket.holds("a/x"), "mine!!", "{says}");
    let (worked, says) = far.run(&["push", "a"]);
    assert!(worked && says.contains("1 unchanged"), "{says}");
    far.bucket.put("a/x", "theirs");
    let (worked, says) = far.run(&["push", "a"]);
    assert!(!worked && says.contains("1 differs"), "{says}");
    assert_eq!(far.bucket.holds("a/x"), "theirs", "{says}");
}

/// Archived files can't be read to try a password on: the right one, which
/// names them, connects and says so, and another doesn't.
#[test]
fn a_password_is_taken_by_the_names_of_archived_files() {
    let Some(far) = Pushing::new(200) else {
        return;
    };
    far.bucket.held.lock().unwrap().objects.clear();
    let connect = |typed: &str| {
        let mut terminal = link_test_kit::terminal::Terminal::open().unwrap();
        let endpoint = format!("--endpoint=http://{}", far.bucket.address);
        let mut command = env::command(env!("CARGO_BIN_EXE_lnk-storage"), &far.home);
        command
            .env("LNK_RCLONE", &far.rclone)
            .args([
                "connect",
                "s3",
                "--name",
                "again",
                "--bucket",
                "lnk-bucket-test",
            ])
            .args(["--encrypt", &endpoint])
            .stdin(terminal.stdio().unwrap())
            .stdout(terminal.stdio().unwrap())
            .stderr(terminal.stdio().unwrap());
        let child = link_test_kit::process::ChildGroup::spawn(&mut command).unwrap();
        drop(command);
        terminal.types(&["synthetic", "synthetic", typed]).unwrap();
        let limit = std::time::Duration::from_secs(20);
        let says = terminal.said(limit);
        let ended = link_test_kit::wait::eventually("connect ending", limit, || {
            child.try_status().unwrap().ok_or("running")
        });
        (ended.success(), says)
    };
    let safe = far.home.join(".lnk/safe/storage");
    let clouds = std::fs::read_to_string(safe.join("clouds.toml")).unwrap();
    let encrypted = clouds.replace("encrypted = false", "encrypted = true");
    std::fs::write(safe.join("clouds.toml"), encrypted).unwrap();
    let obscured = env::command(&far.rclone, &far.home)
        .args(["obscure", "right"])
        .output()
        .unwrap();
    let config = std::fs::read_to_string(safe.join("rclone.conf")).unwrap();
    let crypt = format!(
        "{config}\n[far-personal-crypt]\ntype = crypt\nremote = far:lnk-bucket-test\n\
         password = {}\nfilename_encryption = standard\ndirectory_name_encryption = true\n",
        said(&obscured.stdout).trim()
    );
    std::fs::write(safe.join("rclone.conf"), crypt).unwrap();
    let (pushed, says) = far.run(&["push", "a"]);
    assert!(pushed, "{says}");
    let (forgotten, says) = far.run(&["disconnect", "far", "--yes"]);
    assert!(forgotten, "{says}");
    {
        let mut held = far.bucket.held.lock().unwrap();
        held.archived = held.objects.keys().cloned().collect();
        assert_eq!(held.archived.len(), 1);
    }
    let (connected, says) = connect("wrong");
    assert!(
        !connected && says.contains("doesn't open the files"),
        "{says}"
    );
    let (connected, says) = connect("right");
    assert!(connected && says.contains("are archived"), "{says}");
    // One name alone, which a wrong password may name too, proves none.
    let (forgotten, says) = far.run(&["disconnect", "again", "--yes"]);
    assert!(forgotten, "{says}");
    {
        let mut held = far.bucket.held.lock().unwrap();
        let path = held.archived.pop().unwrap();
        let held_as = held.objects.remove(&path).unwrap();
        let name = path.rsplit('/').next().unwrap().to_string();
        let written = held.written.remove(&path).unwrap();
        held.written.insert(name.clone(), written);
        held.archived = vec![name.clone()];
        held.objects.insert(name, held_as);
    }
    let (connected, says) = connect("right");
    assert!(!connected && says.contains("holds one file"), "{says}");
}

/// A copy rclone's own flags keep isn't sent again as one it took for the
/// same, and is replaced once none of them is given.
#[test]
fn a_replace_leaves_the_copies_rclones_flags_keep() {
    let Some(far) = Pushing::new(200) else {
        return;
    };
    for flags in [
        &["-u"][..],
        &["-Pu"],
        &["--update"],
        &["--size-only"],
        &["--ignore-existing"],
    ] {
        let args = [&["push", "a", "--replace", "--"][..], flags].concat();
        let (worked, says) = far.run(&args);
        assert_eq!(far.bucket.holds("a/x"), "theirs", "{flags:?}: {says}");
        assert!(!worked, "{flags:?}: {says}");
    }
    let (worked, says) = far.run(&["push", "a", "--replace"]);
    assert!(worked && far.bucket.holds("a/x") == "mine!!", "{says}");
}

/// The same where the drive is encrypted, and shows rclone no checksum.
#[test]
fn a_replace_leaves_an_encrypted_copy_rclones_flags_keep() {
    let Some(shared) = super::linked::Shared::new("storage-kept-encrypted", true) else {
        return;
    };
    let (pushed, says) = shared.run(&["push", "a"]);
    assert!(pushed, "{says}");
    let file = shared.home.join("Link/Drive/a/IMG1");
    std::fs::write(&file, "an older").unwrap();
    let here = std::fs::File::options().write(true).open(&file).unwrap();
    here.set_modified(std::time::SystemTime::UNIX_EPOCH)
        .unwrap();
    let (worked, says) = shared.run(&["push", "a", "--replace", "--", "-u"]);
    assert!(!worked && says.contains("1 differs"), "{says}");
    let (worked, says) = shared.run(&["push", "a", "--replace"]);
    assert!(worked, "{says}");
}

/// A flag can't have files go to another server than the cloud's, or come
/// from one: nothing is asked of either.
#[test]
fn no_flag_names_another_server() {
    let Some(far) = Pushing::new(200) else {
        return;
    };
    let other = Bucket::new(200);
    other.put("a/x", "planted");
    let elsewhere = format!("--s3-endpoint=http://{}", other.address);
    for args in [["push", "a", "--replace"], ["pull", "a", "--replace"]] {
        let (worked, says) = far.run(&[&args[..], &["--", &elsewhere]].concat());
        assert!(!worked && says.contains("--s3-endpoint"), "{says}");
        let here = std::fs::read_to_string(far.home.join("Link/Drive/a/x")).unwrap();
        assert_eq!((here.as_str(), other.asked().len()), ("mine!!", 0));
        assert_eq!(other.holds("a/x"), "planted");
    }
    let (worked, says) = far.run(&["push", "a", "--replace", "--", "--s3-chunk-size=8M"]);
    assert!(worked && far.bucket.holds("a/x") == "mine!!", "{says}");
}

/// Every flag of a kind of storage in the engine is one Link knows for
/// that, so that none it doesn't take gets past.
#[test]
fn every_kind_of_storages_flags_are_known() {
    let Some(rclone) = real_rclone() else {
        link_test_kit::gate::lacks("rclone", "none is on the PATH", None);
        return;
    };
    let home = TempDir::new("storage-kinds");
    let listed = env::command(rclone, &home)
        .args(["help", "flags", "--group", "Backend"])
        .output()
        .unwrap();
    let text = said(&listed.stdout);
    let flags: Vec<&str> = text
        .lines()
        .filter(|line| line.starts_with("  "))
        .filter_map(|line| line.split_whitespace().find(|word| word.starts_with("--")))
        // The disk's here, which have no kind in their names.
        .filter(|flag| {
            !["--copy-links", "--links", "--one-file-system"].contains(flag)
                && !flag.starts_with("--skip-")
        })
        .collect();
    assert!(flags.len() > 100, "{text}");
    for flag in flags {
        let kind = flag[2..].split('-').next().unwrap();
        assert!(
            link_storage::keeping::KINDS.contains(&kind),
            "{flag} is of a kind of storage that KINDS lacks"
        );
    }
}

/// An unchanged push of a folder looks for its copies in a listing, with
/// no request for each, and still finds one gone and one replaced by
/// another of its size.
#[test]
fn an_unchanged_push_asks_for_no_copy_by_name() {
    let Some(pushing) = Pushing::new(200) else {
        return;
    };
    let folder = pushing.home.join("Link/Drive/many");
    std::fs::create_dir_all(&folder).unwrap();
    for n in 0..100 {
        std::fs::write(folder.join(format!("{n}")), "mine!!").unwrap();
    }
    let (sent, says) = pushing.run(&["push", "many"]);
    assert!(sent, "{says}");
    let before = pushing.bucket.asked().len();
    let (sent, says) = pushing.run(&["push", "many"]);
    assert!(sent && says.contains("100 unchanged"), "{says}");
    let asked = pushing.bucket.asked().split_off(before);
    let named = asked.iter().filter(|one| one.contains("/many/")).count();
    assert_eq!(named, 0, "{asked:?}");
    {
        let mut held = pushing.bucket.held.lock().unwrap();
        held.objects.remove("many/7");
        held.objects.insert("many/8".into(), "theirs".into());
        held.written.insert("many/8".into(), now() + 1);
    }
    let (sent, says) = pushing.run(&["push", "many"]);
    assert!(!sent && says.contains("98 unchanged"), "{says}");
    assert_eq!(pushing.bucket.holds("many/7"), "mine!!", "{says}");
    assert_eq!(pushing.bucket.holds("many/8"), "theirs", "{says}");
}
