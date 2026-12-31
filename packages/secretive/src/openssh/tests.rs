use base64::Engine;

use super::*;

/// OpenSSH's wire string: its length, then its bytes.
fn string(bytes: &[u8]) -> Vec<u8> {
    let mut out = (bytes.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(bytes);
    out
}

/// An unencrypted OpenSSH key's file around the public half `public`
/// (32 bytes), in OpenSSH's form: what `ssh-keygen` would write, its
/// private part filler, since only the public half is read here.
fn made(public: &[u8; 32]) -> (String, String) {
    let blob = [string(b"ssh-ed25519"), string(public)].concat();
    let body = [
        MAGIC.to_vec(),
        string(b"none"),
        string(b"none"),
        string(b""),
        1u32.to_be_bytes().to_vec(),
        string(&blob),
        string(&[7u8; 64]),
    ]
    .concat();
    let encoded = base64::engine::general_purpose::STANDARD.encode(&body);
    let lines: Vec<&str> = encoded
        .as_bytes()
        .chunks(WIDTH)
        .map(|l| std::str::from_utf8(l).unwrap())
        .collect();
    (
        format!("{BEGIN}\n{}\n{END}\n", lines.join("\n")),
        format!(
            "ssh-ed25519 {}",
            base64::engine::general_purpose::STANDARD.encode(&blob)
        ),
    )
}

fn secret(text: &str) -> Secret {
    Secret::new(text.to_string())
}

/// A key on one line, its breaks lost as spaces or not at all, is put
/// back in OpenSSH's own form, the same as the file it came from, and
/// says the public half its own public part holds.
#[test]
fn a_key_on_one_line_is_put_back_in_openssh_form() {
    let (file, public) = made(&[3u8; 32]);
    let spaced = file.replace('\n', " ");
    let joined = format!(
        "{BEGIN}{}{END}",
        file.lines()
            .filter(|l| !l.starts_with("-----"))
            .collect::<String>()
    );
    for given in [file.as_str(), spaced.as_str(), joined.as_str(), file.trim()] {
        let key = Key::read(&secret(given)).unwrap();
        assert_eq!(key.text().expose(), &file);
        assert_eq!(key.public().unwrap(), public);
    }
    assert!(
        file.lines()
            .all(|l| l.len() <= WIDTH || l.starts_with("-----"))
    );
}

/// What isn't an OpenSSH key is refused by what's wrong with it, and
/// none of it is said.
#[test]
fn what_isnt_a_key_is_refused_saying_none_of_it() {
    let (file, public) = made(&[5u8; 32]);
    let body = file.lines().nth(1).unwrap().to_string();
    let refused = |text: &str| {
        let err = Key::read(&secret(text)).expect_err("refused").to_string();
        assert!(!err.contains(&body[..20]), "{err}");
        err
    };
    assert!(refused("").contains("empty"));
    assert!(refused(&public).contains("public line"));
    assert!(refused(&body).contains("no BEGIN"));
    assert!(refused(&file.replace(END, "")).contains("no END"));
    assert!(refused(&format!("junk {file}")).contains("before"));
    assert!(refused(&format!("{file} junk")).contains("after"));
    assert!(refused(&file.replace(&body[4..10], "!!!!!!")).contains("base64"));
    let other = format!("{BEGIN}\nAAAA\n{END}\n");
    assert!(refused(&other).contains("isn't an OpenSSH key"));
}

/// A written key is a file its owner alone reads, holding the key in
/// OpenSSH's form, gone with its folder once dropped.
#[test]
fn a_written_key_is_private_and_gone_once_dropped() {
    let (file, _) = made(&[9u8; 32]);
    let key = Key::read(&secret(&file.replace('\n', " "))).unwrap();
    let written = key.write().unwrap();
    let path = written.path().to_path_buf();
    let folder = path.parent().unwrap().to_path_buf();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), file);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(&folder), 0o700);
    }
    drop(written);
    assert!(!folder.exists());
    // Removed on a failure as well: what's returned is dropped with it.
    let mut seen = None;
    let failed = (|| -> anyhow::Result<()> {
        let written = key.write()?;
        seen = Some(written.path().to_path_buf());
        anyhow::bail!("signing failed")
    })();
    assert!(failed.is_err());
    assert!(!seen.unwrap().parent().unwrap().exists());
}

/// Removing a written key says what failed: its folder gone from under
/// it is a failure named by the folder, and the key it held is emptied
/// through the file still open, so no copy of it is left either way.
#[test]
fn a_written_keys_removal_says_what_failed() {
    let (file, _) = made(&[9u8; 32]);
    let key = Key::read(&secret(&file.replace('\n', " "))).unwrap();
    let written = key.write().unwrap();
    let folder = written.path().parent().unwrap().to_path_buf();
    written.remove().unwrap();
    assert!(!folder.exists());

    let written = key.write().unwrap();
    let path = written.path().to_path_buf();
    let folder = path.parent().unwrap().to_path_buf();
    let copy = folder.with_extension("kept");
    std::fs::hard_link(&path, &copy).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    let err = written.remove().unwrap_err();
    assert!(
        err.to_string().contains(&folder.display().to_string()),
        "{err}"
    );
    assert_eq!(std::fs::read(&copy).unwrap(), b"");
    std::fs::remove_file(&copy).unwrap();
}

/// A key `ssh-keygen` made, given on one line as a variable holds it,
/// signs once written, and says the public half `ssh-keygen` says.
#[test]
fn a_generated_key_on_one_line_signs() {
    if !link_test_kit::gate::program("sh", &["-c", "command -v ssh-keygen"]) {
        return;
    }
    let dir = link_test_kit::TempDir::new("openssh-key");
    let file = dir.join("key");
    let run = |args: &[&str]| {
        let output = link_test_kit::env::command("ssh-keygen", &dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    run(&[
        "-q",
        "-t",
        "ed25519",
        "-N",
        "",
        "-C",
        "test",
        "-f",
        file.to_str().unwrap(),
    ]);
    let one_line = std::fs::read_to_string(&file).unwrap().replace('\n', " ");
    let key = Key::read(&secret(&one_line)).unwrap();
    let public = run(&["-y", "-f", file.to_str().unwrap()]);
    assert!(public.starts_with(&key.public().unwrap()), "{public}");
    let written = key.write().unwrap();
    let message = dir.join("message");
    std::fs::write(&message, "signed\n").unwrap();
    run(&[
        "-q",
        "-Y",
        "sign",
        "-n",
        "test",
        "-f",
        written.path().to_str().unwrap(),
        message.to_str().unwrap(),
    ]);
    assert!(dir.join("message.sig").is_file());
}
