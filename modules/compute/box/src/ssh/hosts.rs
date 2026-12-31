//! Link's key and its known hosts: the key made once, each box's host
//! keys read, adopted under its alias, pinned and forgotten.

use super::*;

/// Link's SSH key for boxes, made the first time (ed25519, no
/// passphrase: it lives in Link's settings folder, 700). Its comment is
/// `lnk <installation id> <machine name>`, so a lost computer's key can be
/// found on a box and removed.
pub fn key() -> anyhow::Result<PathBuf> {
    let dir = dir()?;
    let key = dir.join("id_ed25519");
    // Another `lnk box create` may be making it right now.
    let _lock = crate::state::lock(&key)?;
    if !key.exists() {
        let keygen = find("ssh-keygen").ok_or_else(|| missing("ssh-keygen"))?;
        let comment = match link_machine::installation::installation() {
            Ok(me) => format!("lnk {} {}", me.id, me.name),
            Err(_) => "lnk-box".into(),
        };
        let status = link_secretive::process::command(keygen)
            .args(["-q", "-t", "ed25519", "-N", "", "-C", &comment, "-f"])
            .arg(&key)
            .stdin(Stdio::null())
            .status()
            .within("running ssh-keygen")?;
        ensure!(status.success(), "ssh-keygen couldn't make Link's key");
    }
    Ok(key)
}

pub fn public_key() -> anyhow::Result<String> {
    let path = key()?.with_extension("pub");
    Ok(std::fs::read_to_string(&path)
        .within(format!("reading {}", path.display()))?
        .trim()
        .to_string())
}

pub(super) fn known_hosts() -> anyhow::Result<PathBuf> {
    Ok(dir()?.join("known_hosts"))
}

/// The name box `machine`'s host keys are kept under, whatever its
/// address (ssh's `HostKeyAlias`): its cloud's kind and its id there. So
/// a box at a new address (restarted, or its address learned from the
/// cloud) is still checked against the keys it had.
pub fn alias(machine: &crate::state::Machine) -> Option<String> {
    let name = format!("lnk-{}-{}", machine.kind, machine.id);
    let plain = name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b));
    (!machine.id.is_empty() && plain).then_some(name)
}

/// The box Link last saw at `ip`, if any.
pub(super) fn at(ip: &str) -> Option<crate::state::Machine> {
    at_in(crate::state::Boxes::load().ok()?.boxes, ip)
}

/// Of `boxes`, the one Link last saw at `ip`: one its cloud still has
/// before one deleted there, whose last address the cloud hands the next
/// box.
fn at_in(boxes: Vec<crate::state::Machine>, ip: &str) -> Option<crate::state::Machine> {
    let (gone, live): (Vec<_>, Vec<_>) = boxes
        .into_iter()
        .filter(|m| m.ip.as_deref() == Some(ip))
        .partition(|m| m.state == link_cloud_contract::MachineState::Gone.as_str());
    live.into_iter().chain(gone).next()
}

/// The keys `file` holds for `host`, each `<type> <key>`: read here, as
/// `ssh-keygen -F` reads them, so no `ssh` started pays a program for it.
fn keys_for(file: &std::path::Path, host: &str) -> Vec<String> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with('@'))
        .filter_map(|l| l.split_once([' ', '\t']))
        .filter(|(hosts, _)| names(hosts, host))
        .map(|(_, key)| key.trim().to_string())
        .filter(|k| !k.is_empty())
        .collect()
}

/// Whether a known hosts line's `hosts` names `host`: one of its
/// comma-separated names, or, hashed (`|1|<salt>|<hash>`, ssh's
/// `HashKnownHosts`), its HMAC-SHA1 under the salt.
fn names(hosts: &str, host: &str) -> bool {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    if let Some(hashed) = hosts.strip_prefix("|1|") {
        let Some((salt, hash)) = hashed.split_once('|') else {
            return false;
        };
        let (Ok(salt), Ok(hash)) = (b64.decode(salt), b64.decode(hash)) else {
            return false;
        };
        let key = aws_lc_rs::hmac::Key::new(aws_lc_rs::hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, &salt);
        return aws_lc_rs::hmac::verify(&key, host.as_bytes(), &hash).is_ok();
    }
    hosts.split(',').any(|name| name.eq_ignore_ascii_case(host))
}

/// Where a first contact with `host` (a box's alias, or its address)
/// records the key it trusted: a file of its own beside Link's known
/// hosts, so `ssh` never writes Link's file, which only Link writes,
/// under its lock.
fn first_file(file: &std::path::Path, host: &str) -> PathBuf {
    file.with_file_name(format!("known_hosts.first-{host}"))
}

/// Whether a key is known for box `machine` at `ip`: pinned under its name
/// or, before it had one, its address, or trusted at a first contact.
pub fn pinned(machine: &crate::state::Machine, ip: &str) -> anyhow::Result<bool> {
    let file = known_hosts()?;
    Ok(alias(machine)
        .as_deref()
        .into_iter()
        .chain([ip])
        .any(|host| {
            !keys_for(&file, host).is_empty()
                || !keys_for(&first_file(&file, host), host).is_empty()
        }))
}

/// How ssh checks `host`'s key, and the file it reads it from: Link's
/// known hosts and `StrictHostKeyChecking=yes` once they hold its keys;
/// otherwise a first contact, trusted on first use (`accept-new`) into a
/// file of its own ([`first_file`]), whose key the next connection reads
/// back and pins under Link's lock.
pub(super) fn checking(host: &str) -> anyhow::Result<(PathBuf, &'static str)> {
    checking_in(&known_hosts()?, host)
}

/// [`checking`], with Link's known hosts at `file`.
fn checking_in(file: &std::path::Path, host: &str) -> anyhow::Result<(PathBuf, &'static str)> {
    let first = first_file(file, host);
    let _lock = crate::state::lock(file)?;
    if keys_for(file, host).is_empty() {
        let keys = keys_for(&first, host);
        if keys.is_empty() {
            return Ok((first, "accept-new"));
        }
        let mut text = std::fs::read_to_string(file).unwrap_or_default();
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        for key in keys {
            text.push_str(&format!("{host} {key}\n"));
        }
        link_files::write_private(file, text.as_bytes())
            .within(format!("writing {}", file.display()))?;
    }
    link_format::aside_unless_missing(&first, std::fs::remove_file(&first));
    Ok((file.to_path_buf(), "yes"))
}

/// A box's keys kept under its address before, kept under `alias` too:
/// what it trusted stays trusted, never asked again.
pub(super) fn adopt(ip: &str, alias: &str) -> anyhow::Result<()> {
    adopt_in(&known_hosts()?, ip, alias)
}

/// [`adopt`], in the known hosts file `file`.
fn adopt_in(file: &std::path::Path, ip: &str, alias: &str) -> anyhow::Result<()> {
    let _lock = crate::state::lock(file)?;
    if !file.exists() || !keys_for(file, alias).is_empty() {
        return Ok(());
    }
    let keys = keys_for(file, ip);
    if keys.is_empty() {
        return Ok(());
    }
    let mut text = std::fs::read_to_string(file).unwrap_or_default();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    for key in keys {
        text.push_str(&format!("{alias} {key}\n"));
    }
    link_files::write_private(file, text.as_bytes()).within(format!("writing {}", file.display()))
}

/// Pins `keys` (`<type> <key>`) as the host keys of `ip`, in place of
/// any it had: SSH there then refuses any other.
pub fn pin(ip: &str, keys: &[String]) -> anyhow::Result<()> {
    pin_in(&known_hosts()?, ip, keys)
}

/// [`pin`], in the known hosts file `file`, holding its lock: two `lnk
/// box create` at once each keep their box's keys.
fn pin_in(file: &std::path::Path, ip: &str, keys: &[String]) -> anyhow::Result<()> {
    ensure!(
        ip.parse::<std::net::IpAddr>().is_ok(),
        "{ip:?} isn't an address"
    );
    let keys: Vec<String> = keys
        .iter()
        .filter_map(|k| link_cloud_contract::host_key(k))
        .collect();
    ensure!(!keys.is_empty(), "no host keys to pin for {ip}");
    // Under the box's alias when Link knows the box there, so they hold
    // at any address it moves to.
    let host = at(ip).as_ref().and_then(alias).unwrap_or(ip.to_string());
    let _lock = crate::state::lock(file)?;
    forget_in(file, ip);
    let mut text = std::fs::read_to_string(file).unwrap_or_default();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    for key in keys {
        text.push_str(&format!("{host} {key}\n"));
    }
    link_files::write_private(file, text.as_bytes()).within(format!("writing {}", file.display()))
}

/// Forgets the host key of `ip` (a removed box's address can come back
/// as another's), and of the box Link knows there, under its alias.
pub fn forget(ip: &str) {
    let Ok(file) = known_hosts() else {
        return;
    };
    if let Ok(_lock) = crate::state::lock(&file) {
        forget_in(&file, ip);
    }
}

/// [`forget`], in `file`, its lock already held.
fn forget_in(file: &std::path::Path, ip: &str) {
    if !file.exists() {
        return;
    }
    let alias = at(ip).as_ref().and_then(alias);
    for host in std::iter::once(ip).chain(alias.as_deref()) {
        link_format::aside_unless_missing(
            AsRef::<std::path::Path>::as_ref(&first_file(file, host)),
            std::fs::remove_file(first_file(file, host)),
        );
    }
    if let Some(keygen) = find("ssh-keygen") {
        for host in std::iter::once(ip).chain(alias.as_deref()) {
            // Nothing to remove is an exit with nothing said.
            match link_secretive::process::command(&keygen)
                .args(["-q", "-R", host, "-f"])
                .arg(file)
                .stdout(Stdio::null())
                .output()
            {
                Ok(output) if output.status.success() || output.stderr.is_empty() => {}
                Ok(output) => link_format::aside_failed(
                    "forget the box's old host key",
                    &String::from_utf8_lossy(&output.stderr).trim().to_string(),
                ),
                Err(err) => link_format::aside_failed("forget the box's old host key", &err),
            }
        }
        link_format::aside_unless_missing(
            AsRef::<std::path::Path>::as_ref(&file.with_extension("old")),
            std::fs::remove_file(file.with_extension("old")),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box at `ip` in state `state`, as `boxes.toml` keeps it.
    fn machine(name: &str, id: &str, ip: &str, state: &str) -> crate::state::Machine {
        toml::from_str(&format!(
            "name = \"{name}\"\naccount = \"gcp\"\nkind = \"gcp\"\nplace = \"us-central1-a\"\n\
             id = \"{id}\"\nsize = \"e2-small\"\nip = \"{ip}\"\nstate = \"{state}\"\ncreated = 1\n"
        ))
        .unwrap()
    }

    /// A box deleted in its cloud keeps its last address in the list,
    /// which the cloud hands the next box: that new box is the one at
    /// the address, so its keys are pinned under its own alias, never
    /// the gone box's.
    #[test]
    fn the_box_at_a_reused_address_is_the_live_one_not_the_gone_one() {
        let ip = "192.0.2.9";
        let boxes = vec![
            machine(
                "gcp-1",
                "lnk-old",
                ip,
                link_cloud_contract::MachineState::Gone.as_str(),
            ),
            machine("img-b", "lnk-new", ip, "starting"),
        ];
        let found = at_in(boxes.clone(), ip).unwrap();
        assert_eq!(found.name, "img-b");
        assert_eq!(alias(&found).as_deref(), Some("lnk-gcp-lnk-new"));
        // Alone at its address, a gone box is still the one there, so
        // what's pinned for it is forgotten with it.
        assert_eq!(at_in(boxes[..1].to_vec(), ip).unwrap().name, "gcp-1");
    }

    /// A box's keys are read from the file as `ssh-keygen -F` reads
    /// them, plain or hashed, and adopted under its alias, with no
    /// program run.
    #[test]
    fn keys_are_read_plain_or_hashed() {
        let dir = link_test_kit::TempDir::new("known");
        let file = dir.join("known_hosts");
        let ed = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl";
        let rsa = "ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAABAQC7";
        let salt = "|1|AAECAwQFBgcICQoLDA0ODxAREhM=";
        std::fs::write(
            &file,
            format!(
                "# a comment\n\
                 {salt}|yYp6vR4fZnkno874WwkS7kckR7s= {ed}\n\
                 192.0.2.7,other {rsa}\n\
                 @revoked 10.0.0.5 {rsa}\n\
                 {salt}|AAAAAAAAAAAAAAAAAAAAAAAAAAA= {rsa}\n\
                 \n"
            ),
        )
        .unwrap();
        // 10.0.0.5, hashed with that salt; never a revoked line's key.
        assert_eq!(keys_for(&file, "10.0.0.5"), [ed]);
        assert_eq!(keys_for(&file, "192.0.2.7"), [rsa]);
        assert_eq!(keys_for(&file, "OTHER"), [rsa]);
        assert!(keys_for(&file, "192.0.2.70").is_empty());
        assert!(keys_for(&dir.join("none"), "10.0.0.5").is_empty());
        // Under the alias ssh hashes it by, too.
        assert!(names(
            "|1|AAECAwQFBgcICQoLDA0ODxAREhM=|SyXrk41OCYDW59hpXx8YNaQImow=",
            "lnk-aws-i-123"
        ));

        adopt_in(&file, "10.0.0.5", "lnk-aws-i-123").unwrap();
        assert_eq!(keys_for(&file, "lnk-aws-i-123"), [ed]);
    }

    /// A first contact trusts the box's key into a file of its own, and
    /// the next connection pins it in Link's known hosts, under Link's
    /// lock, and checks it strictly from then on.
    #[test]
    fn a_first_contacts_key_is_pinned_under_links_lock() {
        let dir = link_test_kit::TempDir::new("first");
        let file = dir.join("known_hosts");
        let host = "lnk-gcp-123";
        let (first, checks) = checking_in(&file, host).unwrap();
        assert_eq!(checks, "accept-new");
        assert_ne!(first, file, "ssh never writes Link's own file");
        // ssh's first contact, as it records it.
        let key =
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIGJBYzUtpWCyCaqTG3+K2UlSHvzBhzNjHfipRwL4XjMh";
        std::fs::write(&first, format!("{host} {key}\n")).unwrap();
        let (read, checks) = checking_in(&file, host).unwrap();
        assert_eq!((read.as_path(), checks), (file.as_path(), "yes"));
        assert_eq!(keys_for(&file, host), [key]);
        assert!(!first.exists());
        // Known already: strict, with nothing written.
        assert_eq!(checking_in(&file, host).unwrap().1, "yes");
        assert_eq!(keys_for(&file, host), [key]);
    }

    /// Boxes started at once each keep their pinned keys.
    #[test]
    fn pins_at_once_all_land() {
        let dir = link_test_kit::TempDir::new("pins");
        let file = dir.join("known_hosts");
        let key =
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIGJBYzUtpWCyCaqTG3+K2UlSHvzBhzNjHfipRwL4XjMh";
        let threads: Vec<_> = (1..=12)
            .map(|n| {
                let file = file.clone();
                std::thread::spawn(move || {
                    pin_in(&file, &format!("192.0.2.{n}"), &[key.to_string()]).unwrap();
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        let text = std::fs::read_to_string(&file).unwrap();
        for n in 1..=12 {
            assert!(
                text.contains(&format!("192.0.2.{n} ssh-ed25519 ")),
                "{n}: {text}"
            );
        }
    }
}
