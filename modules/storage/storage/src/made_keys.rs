//! The keys made for owners' buckets that no cloud has said are gone.
//! `~/.lnk/safe/storage/keys-made.toml` keeps a line for each, never the
//! key itself, apart from the buckets' record in `clouds.toml`: a cloud
//! disconnected takes that record, and leaves its key working. A line goes
//! once the account its key was made in answers that the key is gone
//! ([`gone`]), or you say it is ([`said_gone`]).

use std::path::PathBuf;

use link_format::WithinExt;

/// A key made for a bucket: whose bucket, and where.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Made {
    /// The bucket's owner, `<kind>:<id>`.
    pub owner: String,
    /// The `lnk cloud` account it was made through.
    pub cloud: String,
    pub bucket: String,
    /// The cloud's own account it was made in, where its adapter says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloud_account: Option<String>,
}

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Kept {
    #[serde(default, rename = "key", skip_serializing_if = "Vec::is_empty")]
    keys: Vec<Made>,
}

link_files::specification!(Kept, include_str!("made_keys.schema.toml"));

/// The keys made, which an upgrade converts.
pub fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Kept>()
}

fn path() -> anyhow::Result<PathBuf> {
    Ok(crate::files::config_dir()?.join("keys-made.toml"))
}

fn load() -> anyhow::Result<Kept> {
    let file = path()?;
    match std::fs::read_to_string(&file) {
        Ok(text) => link_files::saved::parse(&text).within(format!("reading {}", file.display())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Kept::default()),
        Err(err) => Err(err).within(format!("reading {}", file.display())),
    }
}

/// `change` on the lines, under their lock, written when it changed them.
fn with(change: impl FnOnce(&mut Vec<Made>)) -> anyhow::Result<()> {
    let file = path()?;
    link_files::create_private_dir(&crate::files::config_dir()?)?;
    let _lock = link_files::lock_of(&file)?;
    let mut kept = load()?;
    let before = kept.keys.clone();
    change(&mut kept.keys);
    if kept.keys != before {
        link_files::write_private(&file, link_files::saved::print(&kept)?.as_bytes())
            .within(format!("writing {}", file.display()))?;
    }
    Ok(())
}

/// The keys of `owner`'s that may still work.
pub fn of(owner: &str) -> anyhow::Result<Vec<Made>> {
    let mut keys = load()?.keys;
    keys.retain(|key| key.owner == owner);
    Ok(keys)
}

/// `made` may work from now on. One whose account isn't known adds nothing
/// to a line that says it.
pub fn note(made: Made) -> anyhow::Result<()> {
    with(|keys| {
        let known = keys.iter().any(|key| {
            let unsaid = made.cloud_account.is_none();
            (&key.owner, &key.cloud, &key.bucket) == (&made.owner, &made.cloud, &made.bucket)
                && (unsaid || key.cloud_account == made.cloud_account)
        });
        if !known {
            keys.push(made);
        }
    })
}

/// `lnk cloud` account `cloud`, the cloud's own `answered`, says it has no
/// key for `bucket`: the line of one made there goes. One made in another
/// account stays, whatever name either is connected under.
pub fn gone(cloud: &str, bucket: &str, answered: Option<&str>) -> anyhow::Result<()> {
    with(|keys| {
        keys.retain(|key| {
            key.bucket != bucket
                || match key.cloud_account.as_deref() {
                    Some(made_in) => Some(made_in) != answered,
                    None => key.cloud != cloud,
                }
        });
    })
}

/// You say the key for `owner`'s `bucket` is gone, its account having no
/// way to say so.
pub fn said_gone(owner: &str, bucket: &str) -> anyhow::Result<()> {
    with(|keys| keys.retain(|key| key.owner != owner || key.bucket != bucket))
}
