//! A cloud's buckets deleted, and the keys made for them revoked first.

use super::*;

/// The key [`crate::owners::keys`] made for bucket `bucket`, and what
/// its cloud made to hold it, gone, through `lnk cloud` account `cloud`.
/// Done when there is none: a bucket never given a key revokes cleanly.
/// Only the cloud's own account the key was made in (`made_in`, when it's
/// known) can say so: another one never had it. What it says ends the key's
/// line ([`crate::made_keys`]), whoever asked. Why it stays names no
/// command: what asked says the one that fits.
pub fn revoke_key(cloud: &str, bucket: &str, made_in: Option<&str>) -> anyhow::Result<()> {
    let account = cloud_env(cloud)?.ok_or_else(|| {
        link_format::refused(anyhow!("no cloud account is connected as {cloud} now"))
    })?;
    let request = serde_json::json!({"bucket": bucket});
    let reply = call_account(account, "revoke-key", &request)?;
    match (made_in, reply.cloud_account.as_deref()) {
        (Some(made_in), now) if now != Some(made_in) => Err(link_format::refused(anyhow!(
            "it was made in the account {}, and {cloud} is {} now",
            link_format::clean(made_in),
            now.map_or("another".into(), link_format::clean),
        ))),
        (_, answered) => crate::made_keys::gone(cloud, bucket, answered)
            .within("its key is gone, which couldn't be noted"),
    }
}

/// What revokes the key made for a bucket: given what [`revoke_key`] is.
pub type Revoke<'a> = dyn FnMut(&str, &str, Option<&str>) -> anyhow::Result<()> + 'a;

/// Deletes each of `account`'s buckets with `delete`, first revoking with
/// `revoke` (given what [`revoke_key`] is)
/// any key made for it, so nothing made for a bucket outlives it. A
/// cloud with no `lnk cloud` account never made one. Stops at the first
/// that fails, a bucket whose key is still there kept.
pub fn delete_buckets(
    account: &Account,
    revoke: &mut Revoke,
    delete: &mut dyn FnMut(&Cloud) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    for (folder, bucket) in &account.buckets {
        let Some(cloud) = account.recorded(folder) else {
            continue;
        };
        if let Some(keys) = &account.account {
            revoke(keys, &cloud.bucket, bucket.cloud_account.as_deref()).map_err(|err| {
                link_format::refused(anyhow!(
                    "couldn't revoke the key made for {}, so it wasn't deleted: {err:#}. Connect \
                     its account again with lnk cloud connect <cloud> --name {keys}, then try again",
                    cloud.bucket
                ))
            })?;
        }
        delete(&cloud).within(format!("couldn't delete {}", cloud.bucket))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cloud of `kind` with a bucket for your files and one for an
    /// owner's, signing in as `lnk cloud` account `keys` when it has one.
    fn two_buckets(kind: Kind, keys: Option<&str>) -> Account {
        let bucket = |id: &str, name: &str| Bucket {
            id: id.into(),
            name: name.into(),
            encrypted: false,
            cloud_account: None,
        };
        Account {
            name: "test".into(),
            kind,
            region: None,
            path: None,
            drive: None,
            backend: None,
            buckets: [
                (PERSONAL.into(), bucket("a1b2c3d4e5f6", "lnk-bucket-mine")),
                (
                    "job:k3v9q2x7m1ab".into(),
                    bucket("b1c2d3e4f5a6", "lnk-bucket-owned"),
                ),
            ]
            .into(),
            account: keys.map(str::to_string),
            only_for: None,
        }
    }

    /// What deleting `account`'s buckets did, in turn, with `revoke`
    /// answering each revoke.
    fn deleting(
        account: &Account,
        revoke: impl Fn(&str) -> anyhow::Result<()>,
    ) -> (anyhow::Result<()>, Vec<String>) {
        let calls = std::cell::RefCell::new(Vec::new());
        let result = delete_buckets(
            account,
            &mut |cloud, bucket, _| {
                calls.borrow_mut().push(format!("revoke {cloud} {bucket}"));
                revoke(bucket)
            },
            &mut |cloud| {
                calls.borrow_mut().push(format!("delete {}", cloud.bucket));
                Ok(())
            },
        );
        (result, calls.into_inner())
    }

    /// Each bucket's key, made through its `lnk cloud` account, is revoked
    /// before the bucket is deleted, so no key or identity outlives it; one
    /// never given a key (its adapter answers done) deletes all the same.
    #[test]
    fn a_buckets_key_is_revoked_before_it_is_deleted() {
        for kind in [Kind::Gcp, Kind::Aws] {
            let (result, calls) = deleting(&two_buckets(kind, Some("test-cloud")), |_| Ok(()));
            result.unwrap();
            assert_eq!(
                calls,
                [
                    "revoke test-cloud lnk-bucket-owned",
                    "delete lnk-bucket-owned",
                    "revoke test-cloud lnk-bucket-mine",
                    "delete lnk-bucket-mine",
                ]
            );
        }
    }

    /// A key that couldn't be revoked keeps its bucket, so it can be tried
    /// again; a cloud with no `lnk cloud` account made no key, so nothing
    /// is revoked.
    #[test]
    fn a_bucket_whose_key_stays_is_kept() {
        let account = two_buckets(Kind::Gcp, Some("test-cloud"));
        let (result, calls) = deleting(&account, |bucket| match bucket {
            "lnk-bucket-mine" => anyhow::bail!("PERMISSION_DENIED"),
            _ => Ok(()),
        });
        let said = format!("{:#}", result.unwrap_err());
        assert!(
            said.contains("lnk-bucket-mine, so it wasn't deleted"),
            "{said}"
        );
        assert_eq!(
            calls,
            [
                "revoke test-cloud lnk-bucket-owned",
                "delete lnk-bucket-owned",
                "revoke test-cloud lnk-bucket-mine",
            ]
        );
        let (result, calls) = deleting(&two_buckets(Kind::S3, None), |_| unreachable!());
        result.unwrap();
        assert_eq!(calls, ["delete lnk-bucket-owned", "delete lnk-bucket-mine"]);
    }
}
