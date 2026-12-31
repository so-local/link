//! The profile's rules for the policy's layers.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::seatbelt::{folder, literal};
use crate::Common;
use crate::dotfiles::{Entry, Kind, seatbelt_regex};
use crate::layers::{Gets, Layer, layers};

/// Where every user's temporary files are, by its real path.
const TMP: &str = "/private/tmp";

/// A rule or two for each of the policy's layers, in their order
/// ([`crate::layers`]): the last rule that matches a path decides, which is
/// the one for the nearest layer above it. Each is refused by path whether
/// it's there or not, and what runs outside whatever the case of its
/// letters.
pub(super) fn rules(common: &Common, scratch: &[PathBuf]) -> String {
    let mut rules = String::from(
        "; What it may do with each path, the outermost first: a later rule wins, so the\n\
         ; nearest one above a path decides.\n",
    );
    for layer in layers(common, &[], scratch) {
        let all = all(&layer);
        match layer.gets {
            Gets::Read => rules += &format!("(allow file-read* file-map-executable {all})\n"),
            Gets::Written => {
                rules += &format!("(allow file-read* file-map-executable file-write* {all})\n");
                rules += &stays(&layer);
            }
            Gets::Pinned => rules += &stays(&layer),
            Gets::Kept => rules += &format!("(deny file-write* {all})\n"),
            Gets::Hidden => rules += &format!("(deny file-read* file-write* {all})\n"),
        }
    }
    rules
}

/// Of the names in `/tmp` that start with `prefix`, which are all the
/// program's to write ([`super::seatbelt::tmp_filter`]), each that a path of
/// the policy's is or is in: a folder it writes like any other, so what's in
/// it is held in place and closed as there.
pub(super) fn scratch(common: &Common, prefix: Option<&str>) -> Vec<PathBuf> {
    let Some(prefix) = prefix else {
        return Vec::new();
    };
    let own = |path: &Path| {
        let first = path.strip_prefix(TMP).ok()?.components().next()?; // not in it
        let name = first.as_os_str().to_str()?;
        let rest = name
            .strip_prefix('.')
            .unwrap_or(name)
            .strip_prefix(prefix)?;
        let its = rest.is_empty() || rest.starts_with(['-', '.', '_']);
        its.then(|| Path::new(TMP).join(name))
    };
    let outside = common.outside.iter().map(Entry::path);
    let links = outside.clone().filter_map(|path| path.canonicalize().ok()); // one that leads nowhere has none
    let lists = [
        &common.hide,
        &common.programs,
        &common.closed,
        &common.read,
        &common.write,
    ];
    let named = lists.into_iter().flatten().cloned();
    let found = named.chain(outside).chain(links);
    let found: BTreeSet<PathBuf> = found.filter_map(|path| own(&path)).collect();
    found.into_iter().collect()
}

/// Which Unix sockets it reaches and makes: those in what it writes, and in
/// nothing hidden there.
pub(super) fn sockets(common: &Common, scratch: &[PathBuf]) -> String {
    let layers = layers(common, &[], scratch);
    let written = |layer: &Layer<'_>| {
        layers
            .iter()
            .any(|above| above.gets == Gets::Written && layer.at.starts_with(&above.at))
    };
    let mut rules = String::new();
    for layer in &layers {
        let rule = match layer.gets {
            Gets::Written => "allow",
            Gets::Hidden if written(layer) || scratch.contains(&layer.at) => "deny",
            _ => continue,
        };
        rules += &socket(rule, &format!("(subpath {})", named(&layer.at)));
    }
    rules
}

/// `rule` for making and reaching the Unix sockets `filter` matches.
pub(super) fn socket(rule: &str, filter: &str) -> String {
    format!(
        "\n({rule} network-bind (local unix-socket {filter}))\n({rule} network-outbound (remote \
         unix-socket {filter}))"
    )
}

fn named(path: &Path) -> String {
    literal(&folder(path))
}

/// `layer` and all in it, as a filter: a file as itself.
fn all(layer: &Layer<'_>) -> String {
    match layer.entry.filter(|entry| entry.path() == layer.at) {
        Some(entry) => {
            let file = entry.kind == Kind::File && entry.exists;
            let regex = seatbelt_regex(&entry.folder, &entry.rel, file);
            format!("(regex #\"{regex}\")")
        }
        None if layer.at.is_file() => format!("(literal {})", named(&layer.at)),
        None => format!("(subpath {})", named(&layer.at)),
    }
}

/// `layer`'s own path stays what it is: never made anew, renamed, removed or
/// replaced, so its program can't leave a link there for whoever opens the
/// path next. What's in it is written as before, and so are its own
/// contents, mode and times. One that isn't there yet is its program's to
/// make and remove (a lock), though never as a link.
fn stays(layer: &Layer<'_>) -> String {
    let itself = match layer.entry {
        Some(entry) => format!(
            "(regex #\"{}\")",
            seatbelt_regex(&entry.folder, &entry.rel, true)
        ),
        None => format!("(literal {})", named(&layer.at)),
    };
    match layer.at.symlink_metadata() {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            format!("(deny file-write-create (require-all {itself} (vnode-type SYMLINK)))\n")
        }
        // One that can't be read is kept as it is too.
        _ => format!("(deny file-write-create file-write-unlink {itself})\n"),
    }
}
