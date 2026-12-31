//! Keys reaching only an owner's buckets, made and revoked through `lnk
//! cloud`.

use link_format::{Prose, Report, Sentence, cmd, phrase};

use super::*;
use crate::made_keys::{self, Made};

/// A credential reaching only each of owner `owner`'s buckets, by cloud; a
/// cloud that can't make one (the account may not make users or service
/// accounts) is said on stderr and left out.
pub fn keys(owner: &Owner) -> anyhow::Result<BTreeMap<String, Credential>> {
    check_owner(owner)?;
    keys_of(of_owner(owner)?)
}

/// Keeps which of its cloud's own accounts each of the buckets `found` is
/// in, before a key is made for it there: the only one that can say later
/// that the key is gone.
fn keep_accounts(found: &[Found]) -> anyhow::Result<()> {
    let _lock = crate::files::config_lock()?;
    let mut clouds = Clouds::load()?;
    for one in found {
        for account in &mut clouds.clouds {
            if account.account.as_ref() == Some(&one.cloud)
                && let Some(bucket) = account.buckets.get_mut(one.owner.as_str())
                && bucket.name == one.bucket
            {
                bucket.cloud_account.clone_from(&one.cloud_account);
            }
        }
    }
    clouds.save()
}

/// [`keys`], for the buckets `found` (an owner's, as [`find`] gave them).
/// Each is noted ([`made_keys`]) before it's asked for, so one cut short is
/// still revoked.
pub fn keys_of(found: Vec<Found>) -> anyhow::Result<BTreeMap<String, Credential>> {
    keep_accounts(&found)?;
    let mut keys = BTreeMap::new();
    for found in found {
        made_keys::note(Made {
            owner: found.owner.to_string(),
            cloud: found.cloud.clone(),
            bucket: found.bucket.clone(),
            cloud_account: found.cloud_account.clone(),
        })?;
        let request = serde_json::json!({"bucket": found.bucket});
        match connect::call_cloud(&found.cloud, "bucket-credential", &request) {
            Ok(reply) => {
                let credential = Some(reply.credential)
                    .filter(|credential| !credential.is_empty())
                    .within("the adapter made no credential")?;
                keys.insert(
                    found.cloud.clone(),
                    Credential {
                        bucket: found.bucket,
                        credential,
                    },
                );
            }
            Err(err) => said::warn(
                sentence!(
                    "There is no credential for {} in {}.",
                    found.bucket.as_str(),
                    found.cloud.as_str()
                ),
                &err,
            ),
        }
    }
    Ok(keys)
}

/// The keys `keys` made for owner `owner`'s buckets, gone: each tried, and
/// an error naming each that may still work, with what ends it, so what
/// asked (a move, a box deleted) says so. Asked about are the buckets
/// labelled as the owner's, those recorded here, and each key made from
/// here that no cloud has said is gone ([`made_keys`]), though its bucket,
/// its record and its account may all have gone since. `gone` is a bucket
/// whose key you say is gone, asked about no more.
pub fn revoke(owner: &Owner, gone: Option<&str>) -> anyhow::Result<()> {
    check_owner(owner)?;
    if let Some(bucket) = gone {
        made_keys::said_gone(owner.as_str(), bucket)?;
    }
    let (found, unreachable) = of_owner_reporting(owner)?;
    let found = found.into_iter().map(|found| Keyed {
        cloud: found.cloud,
        bucket: found.bucket,
        made_in: found.cloud_account,
        record: None,
    });
    let recorded = Clouds::load()?.clouds.into_iter().filter_map(|account| {
        let bucket = account.buckets.get(owner.as_str())?;
        Some(Keyed {
            cloud: account.account?,
            bucket: bucket.name.clone(),
            made_in: bucket.cloud_account.clone(),
            record: Some(account.name),
        })
    });
    let made = made_keys::of(owner.as_str())?
        .into_iter()
        .map(|made| Keyed {
            cloud: made.cloud,
            bucket: made.bucket,
            made_in: made.cloud_account,
            record: None,
        });
    let known: Vec<Keyed> = recorded.chain(made).collect();
    // A cloud that couldn't be asked may hold a key this computer never
    // saw made. Where it made none for the owner and records no bucket of
    // its, that's said, and holds nothing up.
    let known_none = known.is_empty();
    let stay = revoke_each(one_ask_each(found.chain(known)), &unreachable, |keyed| {
        connect::revoke_key(&keyed.cloud, &keyed.bucket, keyed.made_in.as_deref())
    });
    for (keyed, _) in &stay {
        made_keys::note(Made {
            owner: owner.to_string(),
            cloud: keyed.cloud.clone(),
            bucket: keyed.bucket.clone(),
            cloud_account: keyed.made_in.clone(),
        })?;
    }
    let mut unasked: Vec<_> = unreachable
        .iter()
        .filter(|(cloud, _)| !stay.iter().any(|(keyed, _)| keyed.cloud == *cloud))
        .collect();
    if known_none && stay.is_empty() {
        for (cloud, err) in unasked.drain(..) {
            said::warn(
                sentence!(
                    "Couldn't ask {} for buckets of {}, and this computer knows of no key there.",
                    cloud.as_str(),
                    owner.as_str()
                ),
                err,
            );
        }
    }
    if stay.is_empty() && unasked.is_empty() {
        return Ok(());
    }
    Err(said::said(may_still_work(owner, &stay, &unasked)))
}

/// A bucket whose key is revoked: its `lnk cloud` account, the cloud's own
/// the key was made in, and the storage cloud that records the bucket here.
struct Keyed {
    cloud: String,
    bucket: String,
    made_in: Option<String>,
    record: Option<String>,
}

/// `all` with each key asked about once: one a cloud was asked for by an
/// earlier entry is dropped, which takes on the record it's in.
fn one_ask_each(all: impl Iterator<Item = Keyed>) -> Vec<Keyed> {
    let mut each: Vec<Keyed> = Vec::new();
    for next in all {
        let same = each.iter_mut().find(|had| {
            had.bucket == next.bucket
                && match &next.made_in {
                    Some(made_in) => had.made_in.as_ref() == Some(made_in),
                    None => had.cloud == next.cloud,
                }
        });
        match same {
            Some(had) => had.record = had.record.take().or(next.record),
            None => each.push(next),
        }
    }
    each
}

/// [`revoke`] of the buckets `keyed`, each with `revoke_key` but where its
/// cloud was `unreachable` just now: those that stay, and why.
fn revoke_each(
    keyed: Vec<Keyed>,
    unreachable: &[(String, anyhow::Error)],
    revoke_key: impl Fn(&Keyed) -> anyhow::Result<()>,
) -> Vec<(Keyed, String)> {
    let revoked = |keyed: Keyed| {
        let down = unreachable.iter().find(|(cloud, _)| *cloud == keyed.cloud);
        let why = match down {
            Some((_, err)) => format!("{err:#}"),
            None => format!("{:#}", revoke_key(&keyed).err()?),
        };
        Some((keyed, why))
    };
    keyed.into_iter().filter_map(revoked).collect()
}

/// What's said of `owner`'s keys that `stay`, and of the clouds `unasked`
/// that may hold one: each by name, and what ends it.
fn may_still_work(
    owner: &Owner,
    stay: &[(Keyed, String)],
    unasked: &[&(String, anyhow::Error)],
) -> Report {
    let mut why: Vec<String> = stay
        .iter()
        .map(|(keyed, why)| {
            let made_in = keyed.made_in.as_deref().map_or(String::new(), |made_in| {
                format!(" (account {})", link_format::clean(made_in))
            });
            format!(
                "The key for {} in {}{made_in} is still there: {why}.",
                link_format::clean(&keyed.bucket),
                link_format::clean(&keyed.cloud)
            )
        })
        .collect();
    why.extend(
        unasked
            .iter()
            .map(|(cloud, err)| format!("Couldn't ask {}: {err:#}.", link_format::clean(cloud))),
    );
    let mut report = Report::error(sentence!(
        "A key to the buckets of {} may still work.",
        owner.as_str()
    ))
    .why(Prose::from(Sentence::adopt(&why.join(" "))));
    let again = cmd!("lnk storage revoke --owner {}", owner.as_str());
    // One key at a time, since a report takes only a few commands: first
    // one whose bucket nothing here records, which nothing else asks after.
    let first = stay.iter().min_by_key(|(keyed, _)| keyed.record.is_some());
    if let Some((keyed, _)) = first {
        report = report.next(
            cmd!("lnk cloud connect <cloud> --name {}", keyed.cloud.as_str()),
            phrase!("connect that account again, then try again"),
        );
    }
    report = report.next(again, phrase!("try again"));
    // An account closed for good says nothing, ever: what ends its key's
    // line is your word, once no record here asks after it again.
    if let Some((keyed, _)) = first {
        if let Some(record) = &keyed.record {
            report = report.next(
                cmd!("lnk storage disconnect {}", record.as_str()),
                phrase!("first, if that account is closed for good"),
            );
        }
        report = report.next(
            cmd!(
                "lnk storage revoke --owner {} --gone {}",
                owner.as_str(),
                keyed.bucket.as_str()
            ),
            phrase!(
                "once that account is closed, or you deleted there the user or service account \
                 whose name ends as the bucket's does"
            ),
        );
    }
    for (cloud, _) in unasked {
        report = report.next(
            cmd!("lnk cloud disconnect {}", cloud.as_str()),
            phrase!("if that account is closed for good"),
        );
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(cloud: &str, made_in: Option<&str>) -> Keyed {
        Keyed {
            cloud: cloud.into(),
            bucket: format!("lnk-bucket-{cloud}"),
            made_in: made_in.map(str::to_string),
            record: None,
        }
    }

    /// Each key is tried, whatever became of the one before, but where its
    /// cloud couldn't be asked just now; those that stay are named with why.
    #[test]
    fn a_key_that_stays_is_named_and_the_rest_are_tried() {
        let tried = std::cell::RefCell::new(Vec::new());
        let down = [("away".to_string(), anyhow::anyhow!("no answer"))];
        let keyed = ["aws", "away", "gcp"].map(|cloud| found(cloud, None));
        let stay = revoke_each(keyed.into(), &down, |found| {
            tried.borrow_mut().push(found.cloud.clone());
            match found.cloud.as_str() {
                "aws" => anyhow::bail!("access denied"),
                _ => Ok(()),
            }
        });
        assert_eq!(*tried.borrow(), ["aws", "gcp"]);
        let stay: Vec<_> = stay
            .iter()
            .map(|(keyed, why)| (keyed.bucket.as_str(), why.as_str()))
            .collect();
        assert_eq!(
            stay,
            [
                ("lnk-bucket-aws", "access denied"),
                ("lnk-bucket-away", "no answer")
            ]
        );
    }

    /// A key is one ask by the account it was made in, under any name; one
    /// made in another account of the same name is another ask.
    #[test]
    fn a_key_is_asked_about_once() {
        let renamed = Keyed {
            cloud: "new".into(),
            ..found("aws", Some("1"))
        };
        let recorded = Keyed {
            record: Some("mine".into()),
            ..found("aws", Some("1"))
        };
        let all = [
            renamed,
            recorded,
            found("aws", Some("2")),
            found("aws", None),
        ];
        let each: Vec<_> = one_ask_each(all.into_iter())
            .into_iter()
            .map(|keyed| (keyed.cloud, keyed.made_in, keyed.record))
            .collect();
        assert_eq!(
            each,
            [
                ("new".into(), Some("1".into()), Some("mine".into())),
                ("aws".into(), Some("2".into()), None)
            ]
        );
    }
}
