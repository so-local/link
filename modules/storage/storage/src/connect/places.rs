//! Where a cloud's files are, whatever it's called. One place connected
//! under two names would count as two copies of each file there, and the
//! only one could go as if there were another.

use std::path::Path;

use anyhow::anyhow;

use crate::clouds::{Account, Kind};
use crate::constants::DRIVE_FOLDER;
use crate::rclone::file_section;

/// rclone types whose bucket names are one list for everyone.
const NAMES_FOR_EVERYONE: &[&str] = &["b2", "google cloud storage"];

/// Parts of Amazon with a list of bucket names of their own, by how their
/// regions begin.
const AMAZON_APART: &[&str] = &["cn-", "us-gov-", "eusc-"];

/// The port each rclone type goes to when its settings name none.
const USUAL_PORTS: &[(&str, &str)] = &[("sftp", "22"), ("ftp", "21"), ("smb", "445")];

/// Refuses `buckets` (of `account`, whose settings rclone's `config` has)
/// that one of `taken`, the clouds connected, already is: the same drive,
/// or the same bucket or folder at the same address. With `whole`, the
/// address alone is enough: storage with folders, where each owner's
/// folder has the same name under any of its clouds' names.
pub(crate) fn check_new(
    config: &Path,
    taken: &[Account],
    account: &Account,
    buckets: &[&str],
    whole: bool,
) -> anyhow::Result<()> {
    let refused = |what: String, other: &str, more: &str| {
        link_format::refused(anyhow!(
            "{what} is already connected, as {other}, and under two names one copy there would \
             count as two: use {other}, or lnk storage disconnect {other} first{more}"
        ))
    };
    let others = || taken.iter().filter(|other| other.name != account.name);
    if let (Kind::Drive, Some(drive)) = (account.kind, &account.drive) {
        return match others().find(|other| other.drive.as_ref() == Some(drive)) {
            Some(other) => {
                let path = account.path.as_deref().unwrap_or("this drive");
                let copied = format!(
                    ". If {path} is another disk, copied from it, delete {DRIVE_FOLDER}/.lnk there \
                     and connect it again"
                );
                Err(refused(
                    format!("the drive at {path}"),
                    &other.name,
                    &copied,
                ))
            }
            None => Ok(()),
        };
    }
    let Some(place) = address(config, account)? else {
        return Ok(());
    };
    for other in others() {
        // One kept for an owner alone holds that owner's bucket and no other.
        if whole && other.only_for.is_none() && address(config, other)?.as_ref() == Some(&place) {
            return Err(refused(
                format!("the storage {} is on", account.name),
                &other.name,
                "",
            ));
        }
        let same = |bucket: &&&str| other.buckets.values().any(|held| held.name == ***bucket);
        if let Some(bucket) = buckets.iter().find(same)
            && address(config, other)?.as_ref() == Some(&place)
        {
            return Err(refused((*bucket).to_string(), &other.name, ""));
        }
    }
    Ok(())
}

/// The address of `account`'s storage, the same however it's signed in to:
/// none where its settings don't say (one signed in to in a browser).
fn address(config: &Path, account: &Account) -> anyhow::Result<Option<String>> {
    Ok(file_section(config, &account.name)?.and_then(|settings| address_of(&settings)))
}

fn address_of(settings: &[(String, String)]) -> Option<String> {
    let of = |key: &str| {
        let found = settings.iter().find(|(name, _)| name == key);
        found
            .map(|(_, value)| value.trim())
            .filter(|v| !v.is_empty())
    };
    let kind = of("type")?;
    if NAMES_FOR_EVERYONE.contains(&kind) {
        return Some(kind.to_string());
    }
    if kind == "s3" {
        let at = of("endpoint").map(host);
        // Amazon's: one list of names, whichever region is asked, but for
        // those it keeps apart.
        let amazon = match &at {
            Some(at) => at.ends_with(".amazonaws.com") || at.ends_with(".amazonaws.com.cn"),
            None => of("provider") == Some("AWS"),
        };
        if amazon {
            let asked = format!(
                "{} {}",
                of("region").unwrap_or_default(),
                at.unwrap_or_default()
            );
            let apart = AMAZON_APART.iter().find(|part| asked.contains(**part));
            return Some(format!("aws {}", apart.unwrap_or(&"")));
        }
        return at.map(|at| format!("s3 {at}"));
    }
    let at = of("host").or_else(|| of("url")).map(host)?;
    let usual = USUAL_PORTS.iter().find(|(of, _)| *of == kind);
    let port = of("port")
        .or(usual.map(|(_, port)| *port))
        .unwrap_or_default();
    // Signed in to with no name, a token says who: compared, never said.
    let user = ["user", "bearer_token", "bearer_token_command"]
        .into_iter()
        .find_map(of)
        .unwrap_or_default();
    // What tells two apart at one address.
    let part = ["library", "root_folder_id"].map(|key| of(key).unwrap_or_default());
    Some(format!("{kind} {user}@{at}:{port} {}", part.join(" ")))
}

/// `address` without what says the same another way: how it's reached, a
/// last slash, the port that goes without saying, and the case of its host.
fn host(address: &str) -> String {
    let (scheme, rest) = address.split_once("://").unwrap_or(("https", address));
    let usual = match scheme.eq_ignore_ascii_case("http") {
        true => ":80",
        false => ":443",
    };
    let rest = rest.trim_end_matches('/');
    let (host, path) = match rest.split_once('/') {
        Some((host, path)) => (host, format!("/{path}")),
        None => (rest, String::new()),
    };
    let host = host.to_lowercase();
    format!("{}{path}", host.strip_suffix(usual).unwrap_or(&host))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_place_has_one_address_and_two_places_two() {
        let address = |settings: &[(&str, &str)]| {
            let own = |(k, v): &(&str, &str)| (k.to_string(), v.to_string());
            address_of(&settings.iter().map(own).collect::<Vec<_>>())
        };
        let s3 = |endpoint| address(&[("type", "s3"), ("endpoint", endpoint)]);
        assert_eq!(s3("https://S3.example.com/"), s3("s3.example.com"));
        assert_ne!(
            s3("https://s3.example.com"),
            s3("https://other.example.com")
        );
        let aws = address(&[("type", "s3"), ("provider", "AWS"), ("region", "eu-west-1")]);
        assert!(aws.is_some());
        assert_eq!(aws, s3("https://s3.us-east-1.amazonaws.com"));
        let sftp = |user| address(&[("type", "sftp"), ("host", "nas"), ("user", user)]);
        assert!(sftp("a").is_some());
        assert_ne!(sftp("a"), sftp("b"));
        let of_nas = |more: (&str, &str)| address(&[("type", "sftp"), ("host", "nas"), more]);
        assert_eq!(of_nas(("port", "22")), of_nas(("port", "")));
        assert_ne!(of_nas(("port", "2222")), of_nas(("port", "")));
        // What tells two apart at one address, a token among it.
        let dav = |more: (&str, &str)| {
            address(&[
                ("type", "webdav"),
                ("url", "https://dav.example.com/files"),
                more,
            ])
        };
        for key in ["bearer_token", "library", "root_folder_id"] {
            assert_ne!(dav((key, "one")), dav((key, "two")), "{key}");
            assert_eq!(dav((key, "one")), dav((key, "one")), "{key}");
        }
        assert_eq!(
            address(&[
                ("type", "webdav"),
                ("url", "https://dav.example.com:443/files/")
            ]),
            dav(("vendor", "other"))
        );
        let china = [
            ("type", "s3"),
            ("provider", "AWS"),
            ("region", "cn-north-1"),
        ];
        assert_ne!(address(&china), aws);
        // Signed in to in a browser, and an S3 with no address: unknown.
        assert_eq!(address(&[("type", "drive"), ("token", "x")]), None);
        assert_eq!(address(&[("type", "s3"), ("provider", "Other")]), None);
    }
}
