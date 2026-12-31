//! What a pull does with the files already here, as rclone's own flags for
//! it ask. rclone brings files to an empty folder of Link's
//! ([`crate::arriving`]), so it never sees what's here, and Link does what
//! these flags say as it puts each file in its place.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, ensure};
use link_format::{WithinExt, refused};

/// The flags that need what's here in a way Link has no part in: refused
/// before anything is fetched, never taken and left undone.
const REFUSED: &[&str] = &[
    "compare-dest",
    "copy-dest",
    "size-only",
    "refresh-times",
    "interactive",
];

/// The flags that pick files, or name them otherwise: a pull brings those
/// its paths name, each by its name, beside which rclone takes no filter.
const PICKING: &[&str] = &[
    "filter",
    "filter-from",
    "include",
    "include-from",
    "exclude",
    "exclude-from",
    "exclude-if-present",
    "files-from",
    "files-from-raw",
    "files-from0",
    "hash-filter",
    "max-age",
    "min-age",
    "max-size",
    "min-size",
    "max-depth",
    "metadata-filter",
    "metadata-filter-from",
    "metadata-include",
    "metadata-include-from",
    "metadata-exclude",
    "metadata-exclude-from",
    "name-transform",
];

/// The flags that have rclone stop before every file has come.
const STOPPING: &[&str] = &["max-transfer", "max-duration", "cutoff-mode"];

/// The kinds of storage rclone has, as the flags for each begin: a cloud's
/// own settings hold what those flags say.
pub const KINDS: &[&str] = &[
    "alias",
    "archive",
    "azureblob",
    "azurefiles",
    "b2",
    "box",
    "cache",
    "chunker",
    "cloudinary",
    "combine",
    "compress",
    "crypt",
    "doi",
    "drime",
    "drive",
    "dropbox",
    "fichier",
    "filefabric",
    "filelu",
    "filen",
    "filescom",
    "ftp",
    "gcs",
    "gofile",
    "gphotos",
    "hasher",
    "hdfs",
    "hidrive",
    "http",
    "huaweidrive",
    "iclouddrive",
    "imagekit",
    "internetarchive",
    "internxt",
    "jottacloud",
    "koofr",
    "linkbox",
    "local",
    "mailru",
    "mega",
    "memory",
    "netstorage",
    "onedrive",
    "oos",
    "opendrive",
    "pcloud",
    "pikpak",
    "pixeldrain",
    "premiumizeme",
    "protondrive",
    "putio",
    "qingstor",
    "quatrix",
    "s3",
    "seafile",
    "sftp",
    "shade",
    "sharefile",
    "sia",
    "smb",
    "storj",
    "sugarsync",
    "swift",
    "ulozto",
    "union",
    "webdav",
    "yandex",
    "zoho",
];

/// What a flag of one of [`KINDS`] may say, whichever kind it's of: how
/// files move, and what they're stored as, never where, as whom, by what
/// name or how they're read.
const KINDS_TAKE: &[&str] = &[
    "access-tier",
    "acknowledge-abuse",
    "batch-mode",
    "batch-size",
    "batch-timeout",
    "chunk-size",
    "close-timeout",
    "concurrency",
    "connections",
    "copy-concurrency",
    "copy-cutoff",
    "disable-checksum",
    "disable-concurrent-reads",
    "disable-concurrent-writes",
    "disable-http2",
    "idle-timeout",
    "leave-parts-on-error",
    "list-chunk",
    "max-upload-parts",
    "nextcloud-chunk-size",
    "no-check-bucket",
    "no-check-container",
    "no-check-updated",
    "no-clone",
    "no-head",
    "no-preallocate",
    "no-sparse",
    "pacer-burst",
    "pacer-min-sleep",
    "requester-pays",
    "server-side-encryption",
    "shut-timeout",
    "sse-kms-key-id",
    "stop-on-download-limit",
    "stop-on-upload-limit",
    "storage-class",
    "upload-concurrency",
    "upload-cutoff",
    "use-accelerate-endpoint",
    "use-dual-stack",
    "use-multipart-uploads",
    "user-project",
];

/// The flags that begin as one of [`KINDS`]' do, and are for any.
const OF_NO_KIND: &[&str] = &["cache-dir", "http-proxy"];

/// Whether flag `--name` would have rclone read other settings than those
/// Link checks with: files would go to, or come from, another place, or go
/// to an encrypted cloud as they are.
fn sets(name: &str) -> bool {
    let (kind, what) = name.split_once('-').unwrap_or((name, ""));
    let of_a_kind = KINDS.contains(&kind) && !what.is_empty() && !OF_NO_KIND.contains(&name);
    name == "config" || (of_a_kind && !KINDS_TAKE.contains(&what))
}

/// The flags, beside [`PICKING`] and [`STOPPING`], that have rclone leave
/// a copy as it is, though it differs from the file sent.
const LEAVING: &[&str] = &[
    "compare-dest",
    "copy-dest",
    "dry-run",
    "existing",
    "ignore-existing",
    "ignore-non-existing",
    "ignore-size",
    "immutable",
    "interactive",
    "size-only",
    "update",
];

/// Whether `flags`, a push's, may have rclone leave a copy that differs:
/// one still there is as they ask then.
pub fn leaves(flags: &[String]) -> bool {
    flags.iter().any(|flag| {
        let (word, value) = match flag.split_once('=') {
            Some((word, value)) => (word, Some(value)),
            None => (flag.as_str(), None),
        };
        match (word.strip_prefix("--"), word.strip_prefix('-')) {
            (Some(name), _) if LEAVING.contains(&name) => on(value),
            (Some(name), _) => PICKING.contains(&name) || STOPPING.contains(&name),
            // Of one letter each, so perhaps another flag's value: taken
            // for flags, which only leaves more as it is.
            (None, Some(letters)) => letters.contains(['f', 'i', 'n', 'u']),
            (None, None) => false,
        }
    })
}

/// An error where `flags`, a push's, hold one that [`sets`], names files
/// beside those Link names and records, or has a copy that differs
/// replaced, which only `--replace` (`replace`) does.
pub fn check_push(flags: &[String], replace: bool) -> anyhow::Result<()> {
    for flag in flags {
        let long = flag.strip_prefix("--").unwrap_or_default();
        let (name, value) = match long.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (long, None),
        };
        if sets(name) {
            return Err(settled(name));
        }
        if name.starts_with("files-from") {
            return Err(refused(anyhow!(
                "--{name} names files, and a push sends those its paths name: leave it out, and \
                 name the files or folders to push"
            )));
        }
        // Without a listing, rclone takes a copy its cloud won't answer
        // for as none.
        let replaces = match name {
            "no-traverse" => on(value),
            "immutable" => !on(value),
            _ => false,
        };
        if replaces && !replace {
            return Err(refused(anyhow!(
                "--{long} could replace a copy that differs: leave it out, and pass --replace \
                 before the -- for that"
            )));
        }
    }
    Ok(())
}

/// rclone's flags of one letter that take no value.
const LETTERS: &str = "cIiLlMnPquvx";

/// What a pull's flags say of the files here.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Keeping {
    /// Every file here stays (`--ignore-existing`, `--immutable`).
    pub all: bool,
    /// One here that's newer than its copy stays (`--update`).
    pub newer: bool,
    /// Only files here already are brought (`--existing`).
    pub only_here: bool,
    /// Nothing is brought (`--dry-run`).
    pub none: bool,
    /// The folder a file replaced goes to (`--backup-dir`), its path
    /// there the same: beside the new one when only `suffix` is given.
    pub folder: Option<PathBuf>,
    /// What a file replaced has at the end of its name (`--suffix`).
    pub suffix: String,
    /// The suffix goes before the extension (`--suffix-keep-extension`).
    pub before_extension: bool,
    /// A flag of [`STOPPING`], which only rclone can do.
    pub stopping: Option<&'static str>,
}

/// Whether a flag given as `--name`, `--name=true` or `--name=0` is on.
fn on(value: Option<&str>) -> bool {
    !value.is_some_and(|value| matches!(value, "0" | "f" | "F" | "false" | "False" | "FALSE"))
}

/// Whether `flags` ask for a dry run, where they ask for nothing else:
/// none where they do.
pub fn only_dry(flags: &[String]) -> Option<bool> {
    let mut dry = false;
    for flag in flags {
        let (name, value) = match flag.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (flag.as_str(), None),
        };
        if !matches!(name, "--dry-run" | "-n") {
            return None;
        }
        dry = on(value);
    }
    Some(dry)
}

impl Keeping {
    /// What `flags` say, and those left for rclone.
    pub fn of(flags: Vec<String>) -> anyhow::Result<(Self, Vec<String>)> {
        let mut keeping = Self::default();
        let mut rest = Vec::new();
        let mut flags = flags.into_iter();
        while let Some(flag) = flags.next() {
            let Some(long) = flag.strip_prefix("--") else {
                rest.extend(keeping.short(flag)?);
                continue;
            };
            let (name, value) = match long.split_once('=') {
                Some((name, value)) => (name, Some(value.to_string())),
                None => (long, None),
            };
            let is_on = on(value.as_deref());
            if REFUSED.contains(&name) {
                if is_on {
                    return Err(unmet(name));
                }
                continue;
            }
            if sets(name) {
                return Err(settled(name));
            }
            if PICKING.contains(&name) {
                return Err(picks(name));
            }
            if let Some(stopping) = STOPPING.iter().find(|stopping| **stopping == name) {
                keeping.stopping = Some(stopping);
            }
            match name {
                "ignore-existing" | "immutable" => keeping.all = is_on,
                "update" => keeping.newer = is_on,
                "existing" | "ignore-non-existing" => keeping.only_here = is_on,
                "suffix-keep-extension" => keeping.before_extension = is_on,
                // A file always arrives whole before it's put in its place.
                "inplace" => {}
                "dry-run" => {
                    keeping.none = is_on;
                    rest.push(flag);
                }
                "backup-dir" | "suffix" => {
                    let value = value.or_else(|| flags.next()).filter(|v| !v.is_empty());
                    let value = value
                        .within(format!("--{name} needs a value"))
                        .map_err(refused)?;
                    match name {
                        "suffix" => keeping.suffix = value,
                        _ => keeping.folder = Some(here(&value)?),
                    }
                }
                _ => rest.push(flag),
            }
        }
        if keeping.suffix.contains('/') {
            return Err(refused(anyhow!(
                "--suffix is the end of a file's name, so it can't hold a /: \
                 --backup-dir names another folder"
            )));
        }
        Ok((keeping, rest))
    }

    /// `flag`, which isn't a long one, without the letters Link answers to
    /// (`-u`, `-n`, `-i`): a value, such as `10M`, as it is. What follows a
    /// `=` is the last letter's, as rclone reads it.
    fn short(&mut self, flag: String) -> anyhow::Result<Option<String>> {
        let Some(word) = flag.strip_prefix('-') else {
            return Ok(Some(flag));
        };
        let (letters, value) = match word.split_once('=') {
            Some((letters, value)) => (letters, Some(value)),
            None => (word, None),
        };
        if letters.is_empty() {
            return Ok(Some(flag));
        }
        let known = letters.trim_start_matches(|letter| LETTERS.contains(letter));
        if known.starts_with('f') {
            return Err(picks("filter"));
        }
        if !known.is_empty() {
            // One that starts with no flag's letter is the value of the
            // flag before it. Any other may be either.
            return match known.len() == letters.len() {
                true => Ok(Some(flag)),
                false => Err(refused(anyhow!(
                    "{flag} may be flags of one letter or another flag's value: write each \
                     flag on its own, and a value after its flag's =, as in --header={flag}"
                ))),
            };
        }
        let mut left = String::from("-");
        let last = letters.len() - 1;
        for (at, letter) in letters.chars().enumerate() {
            let value = value.filter(|_| at == last);
            match letter {
                'u' => self.newer = on(value),
                'i' if on(value) => return Err(unmet("interactive")),
                'i' => {}
                _ => {
                    if letter == 'n' {
                        self.none = on(value);
                    }
                    left.push(letter);
                    left.extend(value.map(|value| format!("={value}")));
                }
            }
        }
        Ok((left != "-").then_some(left))
    }

    /// An error where the files replaced would go in `root`, the folder
    /// pulled to, or around it, as rclone refuses.
    pub fn check(&self, root: &Path) -> anyhow::Result<()> {
        // A dry run makes nothing.
        let Some(folder) = self.folder.as_ref().filter(|_| !self.none) else {
            return Ok(());
        };
        let real = |at: &Path| {
            std::fs::create_dir_all(at)
                .and_then(|()| at.canonicalize())
                .within(format!("making {}", at.display()))
        };
        let (folder, root) = (real(folder)?, real(root)?);
        if folder.starts_with(&root) || root.starts_with(&folder) {
            return Err(refused(anyhow!(
                "--backup-dir {} is in the folder pulled to, or around it: name one apart from {}",
                folder.display(),
                root.display()
            )));
        }
        Ok(())
    }

    /// Whether a file replaced is kept somewhere.
    pub fn aside(&self) -> bool {
        self.folder.is_some() || !self.suffix.is_empty()
    }

    /// What file `name` is called once it's replaced.
    pub fn named(&self, name: &str) -> String {
        let stem = match self.before_extension {
            // rclone keeps `.tar.gz` whole.
            true => name
                .rfind('.')
                .map(|at| name[..at].strip_suffix(".tar").map_or(at, str::len)),
            false => None,
        };
        let (stem, extension) = name.split_at(stem.unwrap_or(name.len()));
        format!("{stem}{}{extension}", self.suffix)
    }
}

/// The folder `value` names on this computer, from the current one.
fn here(value: &str) -> anyhow::Result<PathBuf> {
    let start = value.split('/').next().unwrap_or(value);
    ensure!(
        !start.contains(':'),
        refused(anyhow!(
            "--backup-dir {value} is on another remote, and what a pull replaces is here: \
             name a folder on this computer"
        ))
    );
    std::path::absolute(value).within(format!("reading --backup-dir {value}"))
}

/// That `--name` picks files, as the paths of a pull do.
fn picks(name: &str) -> anyhow::Error {
    refused(anyhow!(
        "--{name} picks files, and a pull brings those its paths name: leave it out, and name \
         the files or folders to pull"
    ))
}

/// That `--name` is for a cloud's own settings to say.
fn settled(name: &str) -> anyhow::Error {
    refused(anyhow!(
        "--{name} is for a cloud's own settings to say, as it could send files to another place, \
         get them from there, or not encrypt them: leave it out, and connect a place of its own \
         as another cloud"
    ))
}

/// That `--name` can't be met.
fn unmet(name: &str) -> anyhow::Error {
    refused(anyhow!(
        "a pull can't do what --{name} asks, since rclone brings the files to a folder apart \
         and doesn't see those here: leave it out"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A dry run is told alone, by its last word, and any other flag, or
    /// letters beside its own, isn't one.
    #[test]
    fn a_dry_run_is_all_a_kept_folder_takes() {
        for (flags, dry) in [
            ("", Some(false)),
            ("--dry-run", Some(true)),
            ("-n", Some(true)),
            ("--dry-run --dry-run=false", Some(false)),
            ("--dry-run --ignore-existing", None),
            ("--bwlimit 10M", None),
            ("-nv", None),
        ] {
            let given: Vec<String> = flags.split_whitespace().map(str::to_string).collect();
            assert_eq!(only_dry(&given), dry, "{flags}");
        }
    }

    fn of(flags: &str) -> anyhow::Result<(Keeping, String)> {
        let flags = flags.split(' ').map(str::to_string).collect();
        Keeping::of(flags).map(|(keeping, rest)| (keeping, rest.join(" ")))
    }

    /// Each flag about the files here is Link's, however it's written, and
    /// the rest go to rclone as they were.
    #[test]
    fn the_flags_about_files_here_are_links() {
        let (keeping, rest) = of("--bwlimit 10M -uP --update=false --ignore-existing").unwrap();
        assert!(keeping.all && !keeping.newer);
        assert_eq!(rest, "--bwlimit 10M -P");
        assert!(of("-u").unwrap().0.newer && of("--update").unwrap().0.newer);
        assert!(of("--immutable").unwrap().0.all && of("--existing").unwrap().0.only_here);
        let (keeping, rest) = of("-n --backup-dir=/old --suffix .bak").unwrap();
        assert!(keeping.none && keeping.aside());
        assert_eq!((keeping.folder, rest.as_str()), (Some("/old".into()), "-n"));
        for flags in [
            "--size-only",
            "--compare-dest /a",
            "-Pi",
            "--backup-dir s3:old",
        ] {
            let refused = of(flags).unwrap_err();
            assert!(refused.to_string().contains("--"), "{flags}: {refused}");
        }
        assert!(of("--suffix a/b").is_err() && of("--backup-dir").is_err());
    }

    /// A letter given a value is read as its long name is.
    #[test]
    fn a_letter_takes_a_value_as_its_long_name_does() {
        let (keeping, rest) = of("-Pn=true -u=1").unwrap();
        assert!(keeping.none && keeping.newer);
        assert_eq!(rest, "-Pn=true");
        let (keeping, rest) = of("-un=false -i=false").unwrap();
        assert!(!keeping.none && keeping.newer);
        assert_eq!(rest, "-n=false");
        assert!(of("-i=true").is_err());
    }

    /// Where files go, and whether they're encrypted there, is never a
    /// flag's to say.
    #[test]
    fn a_flag_for_other_settings_is_refused_both_ways() {
        for flag in [
            "--config=/x",
            "--config",
            "--crypt-no-data-encryption",
            "--s3-endpoint=http://other",
            "--s3-profile",
            "--webdav-url",
            "--sftp-host=other",
            "--alias-remote",
            "--drive-root-folder-id",
        ] {
            let pushed = check_push(&["-P".into(), flag.into()], true).unwrap_err();
            let pulled = of(&format!("-P {flag}")).unwrap_err();
            assert!(pushed.to_string().contains("leave it out"), "{pushed}");
            assert_eq!(pushed.to_string(), pulled.to_string());
        }
        for flag in [
            "--bwlimit",
            "--s3-chunk-size=64M",
            "--gcs-storage-class",
            "--http-proxy=x",
            "--cache-dir",
        ] {
            assert!(check_push(&[flag.into()], false).is_ok(), "{flag}");
            assert!(of(&format!("{flag} 1")).is_ok(), "{flag}");
        }
    }

    /// A push sends what its paths name, and replaces only when it's told.
    #[test]
    fn a_push_refuses_other_files_and_replacing_unasked() {
        for (flag, next) in [
            ("--files-from-raw", "name the files"),
            ("--files-from0=/x", "name the files"),
            ("--immutable=false", "pass --replace"),
            ("--no-traverse", "pass --replace"),
        ] {
            let refused = check_push(&[flag.into()], false).unwrap_err().to_string();
            assert!(refused.contains(next), "{flag}: {refused}");
        }
        assert!(check_push(&["--immutable".into()], false).is_ok());
        assert!(check_push(&["--no-traverse".into()], true).is_ok());
        assert!(of("--files-from0 /x").is_err());
    }

    /// A flag that has rclone leave a copy is told however it's written.
    #[test]
    fn the_flags_that_leave_a_copy_are_known() {
        let leaves = |flags: &str| {
            let flags: Vec<String> = flags.split(' ').map(str::to_string).collect();
            leaves(&flags)
        };
        for flags in [
            "-u",
            "-Pu=true",
            "-n",
            "--bwlimit 1M --update",
            "--size-only",
            "--max-transfer=1B",
            "--max-size 1k",
        ] {
            assert!(leaves(flags), "{flags}");
        }
        for flags in ["-P", "--update=false", "--bwlimit 10M", "--ignore-times"] {
            assert!(!leaves(flags), "{flags}");
        }
    }

    /// What picks files is refused by name, however it's written, and a
    /// value that only looks like letters is left as it is.
    #[test]
    fn a_flag_that_picks_files_is_refused_and_a_value_is_none() {
        for flags in [
            "-f -*.bin",
            "--exclude -i*",
            "--max-age=1d",
            "--max-size 1k",
        ] {
            let refused = of(flags).unwrap_err().to_string();
            assert!(refused.contains("picks files"), "{flags}: {refused}");
        }
        for flags in ["-nT", "--header -unused", "-Pn/x"] {
            let refused = of(flags).unwrap_err().to_string();
            assert!(refused.contains("after its flag's ="), "{flags}: {refused}");
        }
        assert!(of("-Pf=x").unwrap_err().to_string().contains("picks files"));
        let given = "--header=-unused --password-command -/x -";
        let (keeping, rest) = of(given).unwrap();
        assert_eq!((keeping, rest.as_str()), (Keeping::default(), given));
        let stopping = of("--max-transfer 1M").unwrap();
        assert_eq!(stopping.0.stopping, Some("max-transfer"));
        assert_eq!(stopping.1, "--max-transfer 1M");
    }

    #[test]
    fn a_file_replaced_is_named_as_rclone_names_it() {
        let mut keeping = of("--suffix -old").unwrap().0;
        assert_eq!(keeping.named("a.txt"), "a.txt-old");
        keeping.before_extension = true;
        let named = ["a.txt", "a.tar.gz", "plain"].map(|name| keeping.named(name));
        assert_eq!(named, ["a-old.txt", "a-old.tar.gz", "plain-old"]);
    }

    #[test]
    fn a_backup_folder_is_apart_from_the_one_pulled_to() {
        let here = link_test_kit::TempDir::new("keeping");
        let root = here.join("root");
        let to = |folder: PathBuf| Keeping {
            folder: Some(folder),
            ..Keeping::default()
        };
        assert!(to(here.join("old")).check(&root).is_ok());
        assert!(to(root.join("old")).check(&root).is_err());
        assert!(to(here.to_path_buf()).check(&root).is_err());
    }
}
