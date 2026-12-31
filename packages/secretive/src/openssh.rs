//! An OpenSSH private key held as a [`Secret`], whatever its line breaks:
//! a variable often holds one on a single line, its breaks lost as spaces
//! or not at all, and `ssh-keygen` reads only OpenSSH's own form. [`Key`]
//! puts it back in that form, says its public half, and writes it to a
//! file only its owner reads, removed when the [`Written`] is dropped,
//! for the one program that must read a file.
//!
//! Nothing it refuses says anything of the key.

use std::path::{Path, PathBuf};

use anyhow::{Context, ensure};
use base64::Engine;

use crate::Secret;

const BEGIN: &str = "-----BEGIN OPENSSH PRIVATE KEY-----";
const END: &str = "-----END OPENSSH PRIVATE KEY-----";
/// The width OpenSSH wraps a key's body at.
const WIDTH: usize = 70;
/// What a key's body starts with once decoded.
const MAGIC: &[u8] = b"openssh-key-v1\0";

/// An OpenSSH private key, in OpenSSH's own form; its `Debug` says
/// nothing of it, as its `Secret`'s doesn't.
#[derive(Debug)]
pub struct Key(Secret);

impl Key {
    /// `text`, an OpenSSH private key with its line breaks as they came:
    /// kept, lost as spaces, or lost altogether. Refused, saying nothing
    /// of it, when it isn't one.
    pub fn read(text: &Secret) -> anyhow::Result<Key> {
        let text = text.expose().trim();
        ensure!(!text.is_empty(), "the signing secret is empty");
        ensure!(
            !text.starts_with("ssh-"),
            "the signing secret is a public line: give the secret, the file without .pub"
        );
        let start = text.find(BEGIN).context(
            "the signing secret isn't an OpenSSH secret: it has no BEGIN OPENSSH PRIVATE KEY line",
        )?;
        ensure!(
            text[..start].trim().is_empty(),
            "the signing secret has something before its BEGIN OPENSSH PRIVATE KEY line"
        );
        let after = &text[start + BEGIN.len()..];
        let end = after
            .find(END)
            .context("the signing secret has no END OPENSSH PRIVATE KEY line: copy all of it")?;
        ensure!(
            after[end + END.len()..].trim().is_empty(),
            "the signing secret has something after its END OPENSSH PRIVATE KEY line"
        );
        let body: Secret = Secret::new(
            after[..end]
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect(),
        );
        ensure!(
            !body.is_empty()
                && body
                    .expose()
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b)),
            "the signing secret's body isn't base64"
        );
        let mut form = Secret::new(String::with_capacity(body.expose().len() + 128));
        let held = form.expose_mut();
        held.push_str(BEGIN);
        held.push('\n');
        for line in body.expose().as_bytes().chunks(WIDTH) {
            held.push_str(std::str::from_utf8(line).expect("base64 is ASCII"));
            held.push('\n');
        }
        held.push_str(END);
        held.push('\n');
        let key = Key(form);
        key.public().map(drop)?;
        Ok(key)
    }

    /// Its public half as OpenSSH writes it, `<type> <base64>`, read from
    /// the key's own unencrypted public part.
    pub fn public(&self) -> anyhow::Result<String> {
        let body: Secret = Secret::new(
            self.0
                .expose()
                .lines()
                .filter(|l| !l.starts_with("-----"))
                .collect(),
        );
        let bytes = Secret::new(
            base64::engine::general_purpose::STANDARD
                .decode(body.expose())
                .ok()
                .context("the signing secret's body isn't base64")?,
        );
        let bytes = bytes.expose().as_slice();
        let rest = bytes
            .strip_prefix(MAGIC)
            .context("the signing secret isn't an OpenSSH key")?;
        let mut reader = Reader(rest);
        // The cipher, its key derivation and that's options.
        for _ in 0..3 {
            reader.string()?;
        }
        ensure!(
            reader.number()? == 1,
            "the signing secret holds other than one key"
        );
        let blob = reader.string()?;
        let kind = std::str::from_utf8(Reader(blob).string()?)
            .ok()
            .filter(|kind| kind.starts_with("ssh-") || kind.starts_with("ecdsa-"))
            .context("the signing secret's public half names no key type")?;
        Ok(format!(
            "{kind} {}",
            base64::engine::general_purpose::STANDARD.encode(blob)
        ))
    }

    /// The key in OpenSSH's form, one line per line, ending in a line
    /// break.
    pub fn text(&self) -> &Secret {
        &self.0
    }

    /// The key written in OpenSSH's form to a file only its owner reads,
    /// in a folder of its own, both removed by [`Written::remove`], or when
    /// what's returned is dropped: on success, on failure and on a panic
    /// that unwinds.
    pub fn write(&self) -> anyhow::Result<Written> {
        let dir = private_dir()?;
        let path = dir.join("secret");
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = match options.open(&path) {
            Ok(file) => file,
            Err(err) => {
                let removed = std::fs::remove_dir(&dir);
                return Err(err).context(match removed {
                    Ok(()) => "writing the signing secret to a private file".to_string(),
                    Err(also) => format!(
                        "writing the signing secret to a private file, and removing its \
                         empty folder {} failed: {also}",
                        dir.display()
                    ),
                });
            }
        };
        let mut written = Written {
            dir,
            path,
            file: Some(file),
        };
        if let Some(file) = &mut written.file {
            std::io::Write::write_all(file, self.0.expose().as_bytes())
                .context("writing the signing secret to a private file")?;
        }
        Ok(written)
    }
}

/// A key's file, removed with its folder by [`Written::remove`], or when
/// dropped.
pub struct Written {
    dir: PathBuf,
    path: PathBuf,
    /// The key's file, open since it was written: emptied through it
    /// before anything is removed, so the key is gone from the disk even
    /// where its file or folder can't be removed. None once removed.
    file: Option<std::fs::File>,
}

impl Written {
    /// The key's file, for the program that reads it.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Empties the key's file and removes it with its folder, saying what
    /// failed: the way to remove it where a failure can be said.
    pub fn remove(mut self) -> std::io::Result<()> {
        self.removed()
    }

    /// Empties the key's file, through the handle that wrote it, then
    /// removes its folder; each step is tried whatever the one before did,
    /// and the first failure is returned, with the folder's path.
    fn removed(&mut self) -> std::io::Result<()> {
        let Some(file) = self.file.take() else {
            return Ok(());
        };
        let emptied = file.set_len(0).and_then(|()| file.sync_all());
        drop(file);
        let removed = std::fs::remove_dir_all(&self.dir);
        let at = |what: &str, err: std::io::Error| {
            std::io::Error::new(
                err.kind(),
                format!("{what} the signing secret's {}: {err}", self.dir.display()),
            )
        };
        emptied.map_err(|err| at("emptying", err))?;
        removed.map_err(|err| at("removing", err))
    }
}

impl Drop for Written {
    fn drop(&mut self) {
        // Nothing below link-format may print, and a drop returns nothing,
        // so a failure here can't be said: the key is emptied through the
        // handle that wrote it first, which fails only where the disk
        // does, so a folder left behind holds no secret. A caller that can
        // say a failure removes it with `remove`.
        if let Err(err) = self.removed() {
            drop(err);
        }
    }
}

/// A new folder in the system's temporary folder only its owner opens.
fn private_dir() -> anyhow::Result<PathBuf> {
    loop {
        let mut token = [0u8; 12];
        aws_lc_rs::rand::SecureRandom::fill(&aws_lc_rs::rand::SystemRandom::new(), &mut token)
            .ok()
            .context("reading the system's randomness")?;
        let name: String = token.iter().map(|b| format!("{b:02x}")).collect();
        let dir = std::env::temp_dir().join(format!("lnk-signing-{name}"));
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        match builder.create(&dir) {
            Ok(()) => return Ok(dir),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err).context("making a private folder for the signing secret"),
        }
    }
}

/// OpenSSH's wire format: big-endian lengths before each string.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn number(&mut self) -> anyhow::Result<u32> {
        ensure!(self.0.len() >= 4, "the signing secret is cut short");
        let (head, rest) = self.0.split_at(4);
        self.0 = rest;
        Ok(u32::from_be_bytes(head.try_into().expect("four bytes")))
    }

    fn string(&mut self) -> anyhow::Result<&'a [u8]> {
        let len = self.number()? as usize;
        ensure!(self.0.len() >= len, "the signing secret is cut short");
        let (head, rest) = self.0.split_at(len);
        self.0 = rest;
        Ok(head)
    }
}

#[cfg(test)]
mod tests;
