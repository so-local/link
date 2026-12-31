//! The second engine: an owned folder a cloud account keeps, behind
//! that cloud's own key. `lnk storage push` and `pull` for it are the
//! module's that answers [`HOME`] (the one that keeps its owner), through
//! that account: never rclone, and never a key here.

use anyhow::{anyhow, bail};
use link_format::{WithinExt, refused};

use crate::clouds::Only;
use crate::files::Folder;

use link_storage_contract::{HOME, Home, Owned};
pub use link_storage_contract::{Moved, Way};

/// How a hosted folder is pushed or pulled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct How {
    /// Replace files at the other end that differ, which else are kept.
    pub replace: bool,
    /// Say what would go, and change nothing.
    pub dry_run: bool,
}

impl How {
    /// How `folder` goes, as asked with `replace`, only `to` some clouds
    /// and with `flags` for rclone: refused where that names another cloud
    /// than its account, or asks what only rclone does.
    pub fn of(folder: &Folder, replace: bool, to: &Only, flags: &[String]) -> anyhow::Result<Self> {
        let account = folder.hosted.as_deref().within("not a hosted folder")?;
        let label = folder.label();
        if !to.is_empty() && !to.clouds.iter().any(|cloud| cloud == account) {
            return Err(refused(anyhow!(
                "{label} are kept on {account}, and in none of your buckets: leave out --cloud and \
                 --remote for them"
            )));
        }
        let Some(dry_run) = crate::keeping::only_dry(flags) else {
            return Err(refused(anyhow!(
                "{label} are kept on {account}, which rclone doesn't reach: of its flags, only \
                 --dry-run works there"
            )));
        };
        Ok(Self { replace, dry_run })
    }
}

/// Pushes `paths` of hosted `folder` (relative to its folder here, `""`
/// for all of it) to the account that keeps it: only what's new or
/// changed goes.
pub fn push(folder: &Folder, paths: &[String], how: How) -> anyhow::Result<Moved> {
    home(Way::Push, folder, paths, how)
}

/// Pulls hosted `folder` from the account that keeps it into its folder
/// here, what `patterns` match (none: all of it).
pub fn pull(folder: &Folder, patterns: &[String], how: How) -> anyhow::Result<Moved> {
    home(Way::Pull, folder, patterns, how)
}

/// [`HOME`] asked for `folder` and `paths`, of the one module that
/// answers it: what moved. What it says on stderr is shown as it comes.
fn home(way: Way, folder: &Folder, paths: &[String], how: How) -> anyhow::Result<Moved> {
    let account = folder.hosted.as_deref().within("not a hosted folder")?;
    let owner = folder.owner.as_ref().within("not an owner's folder")?;
    let asked = Home {
        way,
        owned: Owned {
            owner: owner.id.clone(),
            name: owner.name.clone(),
            root: folder.root.clone(),
            running: None,
            account: Some(account.to_string()),
        },
        paths: paths.to_vec(),
        replace: how.replace,
        dry_run: how.dry_run,
    };
    let Some(answerer) = HOME.answerers().into_iter().next() else {
        bail!(
            "no module here reaches {}'s folder on {account}",
            owner.name
        );
    };
    answerer.reply(&HOME, &asked, std::process::Stdio::inherit())
}
