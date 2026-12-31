//! What an upgrade changes in the files Link writes, after the person's
//! yes: every file of state converted to its format's current schema,
//! and every transfer run, a record moving into the file of the owner
//! that now holds it. History is never rewritten.
//!
//! Each program of a release registers the formats it owns
//! ([`Saved`]), and `lnk upgrade` asks it in three stages
//! ([`Stage`]): what it will change, before anything is installed; then,
//! once the release is in place, its transfers; then its conversions. A
//! transfer runs before any conversion, so it takes records from the
//! source in the schema they were written in, and the source's next
//! schema then refuses each path it gave up. Each program is asked
//! stating the asker's protocol version, and each answer is written in
//! that version or the program's own where it's older ([`respond`]);
//! each request after the first carries what it was given, written in
//! the version the program answered in ([`Request`]).

use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Instant;

use anyhow::{Context, bail, ensure};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use toml_edit::DocumentMut;

use crate::layout::map::Roots;
use crate::schema::{Encoding, Format, Holds, Specification, Transfer};

mod constants;
pub(crate) use constants::LOCK_RETRY;
pub use constants::{LOCKS_WAIT, STATE_BYTES};
mod files;
use files::{at, found, locked, replace, text};
mod journal;

/// The upgrade protocol, which each request and answer states.
pub static PROTOCOL: LazyLock<link_version::Protocol> = LazyLock::new(|| {
    link_version::Protocol::shipped_upgrade(include_str!("upgrade/protocol.toml"))
});

/// The variable the core asking a program states its [`PROTOCOL`]
/// version in ([`asking`]), which the program answers in ([`asked`]).
pub const PROTOCOL_VARIABLE: &str = "LNK_UPGRADE_PROTOCOL";

/// A format a program owns, with what reads and writes its files as its
/// owner's type, so a conversion never writes what its owner can't read.
#[derive(Clone, Copy)]
pub struct Saved {
    pub format: &'static Format,
    convert: fn(&Format, Encoding, &str) -> anyhow::Result<String>,
    check: fn(&Format, &str) -> anyhow::Result<()>,
}

impl Saved {
    pub fn of<T: Specification>() -> Saved {
        Saved::shipped::<T>(T::format())
    }

    /// A `Format::shipped` format, whose value `T` is another crate's
    /// type, so it can't name its format as a [`Specification`] does.
    pub fn shipped<T: DeserializeOwned + Serialize>(format: &'static Format) -> Saved {
        Saved {
            format,
            convert: convert::<T>,
            check: |format, text| format.read_saved::<T>(text).map(drop),
        }
    }

    /// The map, which core owns.
    pub fn map() -> Saved {
        Saved::of::<crate::layout::map::Map>()
    }

    /// The upgrade's own journal, which core owns.
    pub fn journal() -> Saved {
        Saved::of::<journal::Journal>()
    }

    /// Home's marker, which core owns (`lnk location create`).
    pub fn marker() -> Saved {
        Saved::of::<crate::layout::Marker>()
    }

    /// When Link last swept its folders, which core owns
    /// (`lnk location check`).
    pub fn maintenance() -> Saved {
        Saved::of::<crate::maintenance::State>()
    }
}

/// `text`, a file of `format` written as `encoding`, in the current
/// schema, read back as `T`. A TOML file keeps its comments, key order
/// and line endings; JSON is written as its owner writes it.
fn convert<T: DeserializeOwned + Serialize>(
    format: &Format,
    encoding: Encoding,
    text: &str,
) -> anyhow::Result<String> {
    match encoding {
        Encoding::Toml => {
            let (doc, _) = format.document(text)?;
            let mut converted = doc.to_string();
            if text.contains("\r\n") {
                converted = converted.replace("\r\n", "\n").replace('\n', "\r\n");
            }
            format.read_saved::<T>(&converted)?;
            Ok(converted)
        }
        Encoding::Json => {
            let value: T = format.read_json(text.as_bytes())?.spec;
            Ok(String::from_utf8(format.print_json(&value)?)?)
        }
        Encoding::Lines => {
            let mut converted = String::new();
            for line in text.lines().filter(|line| !line.trim().is_empty()) {
                let value: T = format.read_json(line.as_bytes())?.spec;
                converted.push_str(std::str::from_utf8(&format.print_json(&value)?)?);
                converted.push('\n');
            }
            Ok(converted)
        }
    }
}

/// What a program is asked, as `--link-upgrade <stage>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// What it will change, changing nothing.
    Plan,
    /// Its transfers.
    Transfer,
    /// Its conversions.
    Convert,
}

impl Stage {
    pub const ALL: [Stage; 3] = [Stage::Plan, Stage::Transfer, Stage::Convert];

    /// Its word on the command line.
    pub fn word(self) -> &'static str {
        match self {
            Stage::Plan => "plan",
            Stage::Transfer => "transfer",
            Stage::Convert => "convert",
        }
    }

    pub fn parse(word: &str) -> Option<Stage> {
        Stage::ALL.into_iter().find(|stage| stage.word() == word)
    }

    /// Whether it writes files, which only `lnk upgrade` asks for.
    pub fn writes(self) -> bool {
        self != Stage::Plan
    }
}

/// One change an upgrade makes, as a program answers it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "lowercase", deny_unknown_fields)]
pub enum Change {
    /// A file Link writes, converted from its schema to the current one.
    Convert {
        file: PathBuf,
        kind: String,
        from: u32,
        to: u32,
    },
    /// A file Link writes kept in its schema, since a step of the
    /// current one refuses what it holds: `why` says what to do, as
    /// installing the module that now owns a record it holds.
    Kept {
        file: PathBuf,
        kind: String,
        from: u32,
        to: u32,
        why: String,
    },
    /// A file Link writes that this release can't read or convert (torn,
    /// not its kind's shape, or written by a newer release): kept as it
    /// is and named, `why` saying what's wrong, while the other files go
    /// on, so one file never stops an upgrade.
    Unread {
        file: PathBuf,
        kind: String,
        why: String,
    },
    /// A spec you wrote, behind its kind's schema: offered, never
    /// rewritten, for `lnk spec convert` to convert.
    Offer {
        file: PathBuf,
        kind: String,
        from: u32,
        to: u32,
    },
    /// Records moving from `source`, of kind `from`, into `into`, of
    /// kind `kind`: the source's dotted paths taken.
    Transfer {
        source: PathBuf,
        from: String,
        into: PathBuf,
        kind: String,
        paths: Vec<String>,
    },
}

/// A program's answer: the protocol version it's written in and its
/// changes.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    pub protocol: u32,
    pub changes: Vec<Change>,
}

impl Answer {
    /// `changes`, written in `asked`, the version the asker stated, by a
    /// program speaking `protocol`: its current one where the asker
    /// stated none or a newer one. An older core reads a newer program's
    /// answer this way, and a version that changes the shape keeps a
    /// writer for each it still accepts.
    pub fn stating(
        changes: Vec<Change>,
        asked: Option<link_version::Accepted>,
        protocol: &link_version::Protocol,
    ) -> Answer {
        Answer {
            protocol: protocol.answering(asked),
            changes,
        }
    }

    /// The answer `program` gave in `bytes`, its version read before its
    /// shape and refused when it's one this release doesn't read. Its
    /// `protocol` is the version the program speaks to this core, which
    /// each later [`Request`] to it is written in.
    pub fn parse(program: &str, bytes: &[u8]) -> anyhow::Result<Answer> {
        let didnt = || format!("{program} didn't answer what it will change");
        let stated: Stated = serde_json::from_slice(bytes).with_context(didnt)?;
        PROTOCOL.read(program, stated.protocol)?;
        serde_json::from_slice(bytes).with_context(didnt)
    }
}

/// The version a request or answer states, read before its shape.
#[derive(Deserialize)]
struct Stated {
    protocol: u32,
}

/// What `lnk upgrade` gives a program on its standard input with a
/// stage: for the plan, the transfers the release's programs will run,
/// so each conversion is tried on what they leave; for a stage that
/// writes, the plan the person agreed to, the only changes it makes. The
/// first plan a core asks gives none, as it doesn't yet know the
/// program's version: the answer states it, and each later request is
/// written in it ([`Request::stating`]).
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub protocol: u32,
    pub changes: Vec<Change>,
}

impl Request {
    /// `changes`, written in `spoken`, the version the program's answer
    /// stated ([`Answer::parse`] has read it, so this release writes
    /// it). A version that changes the shape keeps a writer for each it
    /// still accepts.
    pub fn stating(changes: Vec<Change>, spoken: u32) -> Request {
        Request {
            protocol: spoken,
            changes,
        }
    }
}

/// `command`, which asks a program of a release for a stage, stating
/// this release's [`PROTOCOL`] version.
pub fn asking(command: &mut std::process::Command) -> &mut std::process::Command {
    command.env(PROTOCOL_VARIABLE, PROTOCOL.current.to_string())
}

/// The version the core asking this program stated, none when a person
/// asks by hand.
pub fn asked() -> anyhow::Result<Option<u32>> {
    std::env::var(PROTOCOL_VARIABLE)
        .ok()
        .map(|stated| {
            stated.parse().map_err(|_| {
                anyhow::anyhow!("{PROTOCOL_VARIABLE} is {stated:?}, not a protocol version")
            })
        })
        .transpose()
}

/// Do `stage` for `saved` in the folders of `roots`, as the asker
/// stating `asked` sent `request`, answered in its version. A stage that
/// writes is `lnk upgrade`'s alone, so it's refused unless the asker
/// states a version this release accepts; a plan asked by hand, or the
/// first plan a core asks, which gives nothing, is answered as though no
/// transfer ran. A request states its own version, read before its shape
/// and refused when it's one this release doesn't read: the core writes
/// it in the version this program's answer stated.
pub fn respond(
    stage: Stage,
    saved: &[Saved],
    roots: &Roots,
    asked: Option<u32>,
    request: &[u8],
) -> anyhow::Result<Answer> {
    let refused = || {
        format!(
            "only lnk upgrade asks a program to {} its files: run lnk upgrade",
            stage.word()
        )
    };
    let (accepted, given) = match asked {
        None => {
            ensure!(!stage.writes(), refused());
            (None, Vec::new())
        }
        Some(version) => {
            let accepted = PROTOCOL.accept("the lnk upgrading", version)?;
            let given = match request.iter().all(u8::is_ascii_whitespace) {
                true => {
                    ensure!(!stage.writes(), refused());
                    Vec::new()
                }
                false => {
                    let reading = "reading what lnk upgrade gave";
                    let stated: Stated = serde_json::from_slice(request).context(reading)?;
                    PROTOCOL.read("the lnk upgrading", stated.protocol)?;
                    serde_json::from_slice::<Request>(request)
                        .context(reading)?
                        .changes
                }
            };
            (Some(accepted), given)
        }
    };
    Ok(Answer::stating(
        run(stage, saved, roots, &given)?,
        accepted,
        &PROTOCOL,
    ))
}

/// Whether an earlier upgrade left a transfer under way in `roots`: then
/// a rerun has the release's programs do their stages though it plans no
/// change, finishing each, or dropping one whose records are gone. The
/// person agreed to it when it started.
pub fn under_way(roots: &Roots) -> anyhow::Result<bool> {
    journal::under_way(roots)
}

/// Where the transfers' journal is in `roots`, which an upgrade keeps
/// with the files its transfers write, to put back if a step fails.
pub fn journal(roots: &Roots) -> anyhow::Result<PathBuf> {
    journal::kept(roots)
}

/// The roots of this user's map: their home folder and `~/.lnk`.
pub fn roots() -> anyhow::Result<Roots> {
    Ok(Roots {
        user_home: crate::try_home_dir()?,
        hidden: crate::try_installation_dir()?,
    })
}

/// Do `stage` for `saved`, the formats a program owns, in the folders of
/// `roots`, given `given`: for the plan, the transfers the release will
/// run; for a stage that writes, the agreed plan. What it changes, or
/// would.
pub fn run(
    stage: Stage,
    saved: &[Saved],
    roots: &Roots,
    given: &[Change],
) -> anyhow::Result<Vec<Change>> {
    let until = Instant::now() + LOCKS_WAIT;
    let mut changes: Vec<Change> = Vec::new();
    for owned in saved {
        let made = match stage {
            Stage::Plan => {
                let mut planned = transfers(owned, roots, None, until)?;
                planned.extend(conversions(owned, roots, given, None)?);
                planned
            }
            Stage::Transfer => transfers(owned, roots, Some(given), until)?,
            Stage::Convert => conversions(owned, roots, given, Some(until))?,
        };
        for change in made {
            if !changes.contains(&change) {
                changes.push(change);
            }
        }
    }
    Ok(changes)
}

/// The oldest schema a file of `format` written as `encoding` holds.
fn schema_of(format: &Format, encoding: Encoding, text: &str) -> anyhow::Result<u32> {
    /// A JSON file's schema alone: the rest is passed over as it's read,
    /// never held, since a value takes many times its text.
    #[derive(Deserialize)]
    struct Named {
        schema: Option<u64>,
    }
    let number = |schema: Option<u64>| -> anyhow::Result<u32> {
        match schema {
            None => Ok(format.current),
            Some(schema) => u32::try_from(schema)
                .ok()
                .filter(|schema| *schema > 0)
                .context("schema must be a positive integer"),
        }
    };
    let from = match encoding {
        // Its number alone: a step may refuse what a transfer takes first.
        // An error names the line, never what's there.
        Encoding::Toml => {
            number(crate::fs::from_toml::<Named>(text, Path::new("the file"))?.schema)?
        }
        Encoding::Json => number(serde_json::from_str::<Named>(text)?.schema)?,
        Encoding::Lines => {
            let mut oldest = format.current;
            for line in text.lines().filter(|line| !line.trim().is_empty()) {
                let named: Named = serde_json::from_str(line)?;
                oldest = oldest.min(number(named.schema)?);
            }
            oldest
        }
    };
    ensure!(
        from >= format.oldest,
        "{} schema {from} is no longer read: this lnk reads schema {} to {}",
        format.kind,
        format.oldest,
        format.current
    );
    format.check_not_newer(from)?;
    Ok(from)
}

/// `text`, a TOML file, without the paths each of `given`'s transfers
/// from `file` takes: what the transfers leave it holding.
fn left(file: &Path, text: &str, given: &[Change]) -> anyhow::Result<String> {
    let taken: Vec<&String> = given
        .iter()
        .filter_map(|change| match change {
            Change::Transfer { source, paths, .. } if source == file => Some(paths),
            _ => None,
        })
        .flatten()
        .collect();
    if taken.is_empty() {
        return Ok(text.to_string());
    }
    let mut doc: DocumentMut = text.parse()?;
    for path in taken {
        crate::schema::take(doc.as_table_mut(), path);
    }
    Ok(doc.to_string())
}

/// What a step of the current schema refuses in `err`, if that's why a
/// conversion failed.
fn refused(err: &anyhow::Error) -> Option<&crate::schema::Refused> {
    err.chain().find_map(|cause| cause.downcast_ref())
}

/// Each file of `owned` behind its current schema, converted in memory:
/// written, when `apply` says until when to wait for its lock and
/// `given`, the agreed plan, names it, else only named. For the plan,
/// each is tried as `given`'s transfers leave it, so one that won't
/// convert is named before the yes. A file a step refuses is kept and
/// named, as is one this release can't read or convert, and the rest go
/// on. A spec, which a person writes, is only ever offered.
fn conversions(
    owned: &Saved,
    roots: &Roots,
    given: &[Change],
    apply: Option<Instant>,
) -> anyhow::Result<Vec<Change>> {
    let format = owned.format;
    if format.holds == Holds::History {
        return Ok(Vec::new());
    }
    let mut changes = Vec::new();
    for place in &format.files {
        let found = found(place, roots)?;
        let mut unread = found.unread;
        for (file, _) in found.files {
            match conversion(owned, place.encoding, &file, given, apply) {
                Ok(change) => changes.extend(change),
                // A write that fails in a safe is the machine's fault, a
                // full disk's as a rule: nothing after it would do better.
                Err(Failed::Writing(err)) if crate::in_a_safe(&file) => return Err(err),
                Err(Failed::Writing(err) | Failed::Unread(err)) => unread.push((file, err)),
            }
        }
        // A spec this release can't read is its commands' to say.
        if !format.named {
            changes.extend(
                unread
                    .into_iter()
                    .map(|(file, err)| unread_as(&format.kind, file, &err)),
            );
        }
    }
    Ok(changes)
}

fn unread_as(kind: &str, file: PathBuf, err: &anyhow::Error) -> Change {
    Change::Unread {
        file,
        kind: kind.to_string(),
        why: format!("{err:#}"),
    }
}

/// Why a file wasn't converted.
enum Failed {
    /// It can't be read or converted, or isn't as it was.
    Unread(anyhow::Error),
    /// It converts, and couldn't be written.
    Writing(anyhow::Error),
}

impl From<anyhow::Error> for Failed {
    fn from(err: anyhow::Error) -> Failed {
        Failed::Unread(err)
    }
}

/// [`conversions`] of one file, written as `encoding`: none when it's
/// current.
fn conversion(
    owned: &Saved,
    encoding: Encoding,
    file: &Path,
    given: &[Change],
    apply: Option<Instant>,
) -> Result<Option<Change>, Failed> {
    let format = owned.format;
    // Read under its writers' lock, and held until it's written.
    let _lock = apply
        .filter(|_| !format.named)
        .map(|until| locked(file, until))
        .transpose()?;
    let Some(original) = text(file, encoding)? else {
        return Ok(None);
    };
    let from = schema_of(format, encoding, &original)?;
    if from == format.current {
        return Ok(None);
    }
    if original.len() as u64 > constants::DATA_JSON_BYTES && !crate::in_a_safe(file) {
        return Err(Failed::Unread(anyhow::anyhow!(
            "it's too long to convert: more than {} MiB",
            constants::DATA_JSON_BYTES >> 20
        )));
    }
    let (file, kind, to) = (file.to_path_buf(), format.kind.clone(), format.current);
    if format.named {
        return Ok(Some(Change::Offer {
            file,
            kind,
            from,
            to,
        }));
    }
    let tried = match apply.is_some() || encoding != Encoding::Toml {
        true => original.clone(),
        false => left(&file, &original, given)?,
    };
    let converted = match (owned.convert)(format, encoding, &tried) {
        Ok(converted) => converted,
        Err(err) => {
            return match refused(&err) {
                Some(refused) => Ok(Some(Change::Kept {
                    file,
                    kind,
                    from,
                    to,
                    why: refused.to_string(),
                })),
                None => Err(err.into()),
            };
        }
    };
    let change = Change::Convert {
        file: file.clone(),
        kind,
        from,
        to,
    };
    if apply.is_none() {
        return Ok(Some(change));
    }
    // Read through its steps until the next upgrade converts it.
    if !given.contains(&change) || text(&file, encoding)?.as_deref() != Some(original.as_str()) {
        return Err(Failed::Unread(crate::refused(anyhow::anyhow!(
            "it isn't as it was when you agreed to the upgrade: run lnk upgrade again"
        ))));
    }
    replace(&file, &converted).map_err(Failed::Writing)?;
    Ok(Some(change))
}

/// What a transfer makes of one source file: the destination's text with
/// the records taken, and the source paths it took.
struct Taken {
    destination: String,
    paths: Vec<String>,
}

/// The records `transfer` takes from `source`, as `into` (the
/// destination file's text, or none) holds them: none when it's taken
/// them already. A record the destination holds otherwise is refused,
/// never overwritten.
fn take(
    owned: &Saved,
    transfer: &Transfer,
    source: &str,
    into: Option<&str>,
) -> anyhow::Result<Option<Taken>> {
    let format = owned.format;
    let mut source: DocumentMut = source.parse()?;
    let schema = source
        .get("schema")
        .with_context(|| {
            format!(
                "this {} file names no schema, and every file Link saves names the one it was \
                 written in: it isn't one Link wrote",
                transfer.from
            )
        })?
        .as_integer()
        .and_then(|n| u32::try_from(n).ok())
        .context("schema must be a positive integer")?;
    if schema > transfer.schema {
        return Ok(None);
    }
    ensure!(
        schema == transfer.schema,
        "{} schema {schema} gives its records to {} at schema {}: upgrade through the release \
         that converts it first",
        transfer.from,
        format.kind,
        transfer.schema
    );
    let mut destination = match into {
        Some(text) => format.document(text)?.0,
        None => format.empty(),
    };
    let mut paths = Vec::new();
    let mut taken = crate::schema::Body::new();
    for (old, new) in &transfer.take {
        let Some(item) = crate::schema::take(source.as_table_mut(), old) else {
            continue;
        };
        paths.push(old.clone());
        if transfer.migration.is_some() {
            let value = crate::schema::plain(&item.1).context("reading a taken record")?;
            insert_json(&mut taken, new, serde_json::to_value(value)?);
            continue;
        }
        match crate::schema::lookup(destination.as_table(), new) {
            Some(held) if crate::schema::plain(held) == crate::schema::plain(&item.1) => {}
            Some(_) => {
                return Err(crate::refused(anyhow::anyhow!(
                    "{} holds {new} already, which {} would give it from {old}: keep one and run \
                 lnk upgrade again",
                    format.kind,
                    transfer.from
                )));
            }
            None => crate::schema::put(destination.as_table_mut(), new, item)?,
        }
    }
    if paths.is_empty() {
        return Ok(None);
    }
    if let Some(named) = &transfer.migration {
        let made = format.run_transfer(named, taken)?;
        let made = toml::Value::try_from(serde_json::Value::Object(made))?;
        let toml::Value::Table(made) = made else {
            bail!("{named} made no table");
        };
        add(destination.as_table_mut(), &made, &format.kind, "")?;
    }
    let destination = destination.to_string();
    (owned.check)(format, &destination).with_context(|| {
        format!(
            "{} with the records of {} isn't one this release reads",
            format.kind, transfer.from
        )
    })?;
    Ok(Some(Taken { destination, paths }))
}

/// `value` put at dotted `path` in `body`.
fn insert_json(body: &mut crate::schema::Body, path: &str, value: serde_json::Value) {
    match crate::schema::path::split_first(path) {
        None => {}
        Some((leaf, None)) => {
            body.insert(leaf.to_string(), value);
        }
        Some((head, Some(rest))) => {
            let inner = body
                .entry(head.to_string())
                .or_insert_with(|| serde_json::Value::Object(Default::default()));
            if !inner.is_object() {
                *inner = serde_json::Value::Object(Default::default());
            }
            if let Some(inner) = inner.as_object_mut() {
                insert_json(inner, rest, value);
            }
        }
    }
}

/// Every key of `made` added to `table`, a value it holds already
/// otherwise refused.
fn add(
    table: &mut dyn toml_edit::TableLike,
    made: &toml::Table,
    kind: &str,
    at: &str,
) -> anyhow::Result<()> {
    for (key, value) in made {
        let path = if at.is_empty() {
            key.clone()
        } else {
            format!("{at}.{key}")
        };
        if let (Some(inner), toml::Value::Table(next)) = (
            table
                .get_mut(key)
                .and_then(toml_edit::Item::as_table_like_mut),
            value,
        ) {
            add(inner, next, kind, &path)?;
            continue;
        }
        match table.get(key) {
            Some(held) if crate::schema::plain(held).as_ref() == Some(value) => {}
            Some(_) => {
                return Err(crate::refused(anyhow::anyhow!(
                    "{kind} holds {path} already: keep one and run lnk upgrade again"
                )));
            }
            None => {
                table.insert(key, crate::schema::item(key, value)?);
            }
        }
    }
    Ok(())
}

/// Each transfer of `owned` with records left in its source: run, when
/// given `agreed`, the agreed plan, waiting `until` then for its files'
/// locks, else only named. One into a file outside a safe, where an agent
/// may write, is named when it can't be made, its source keeping its
/// records; one in a safe stops the upgrade.
fn transfers(
    owned: &Saved,
    roots: &Roots,
    agreed: Option<&[Change]>,
    until: Instant,
) -> anyhow::Result<Vec<Change>> {
    let format = owned.format;
    let mut changes = Vec::new();
    for transfer in &format.transfers {
        let place = format
            .files
            .first()
            .context("a format that takes records lists its file")?;
        let found = found(&transfer.source, roots)?;
        changes.extend(
            found
                .unread
                .into_iter()
                .map(|(file, err)| unread_as(&transfer.from, file, &err)),
        );
        for (source, names) in found.files {
            let into = at(place, roots, &names)?;
            ensure!(
                source != into,
                "{} takes from {} in its own file, {}: the map puts both at one path",
                format.kind,
                transfer.from,
                into.display()
            );
            let taken = match agreed {
                Some(agreed) => journal::run(owned, transfer, &names, roots, agreed, until),
                None => planned(owned, transfer, &source, &into)
                    .with_context(|| format!("taking from {}", source.display())),
            };
            let paths = match taken {
                Ok(paths) => paths,
                Err(err) if !crate::in_a_safe(&into) => {
                    changes.push(unread_as(&format.kind, into, &err));
                    continue;
                }
                Err(err) => return Err(err),
            };
            if paths.is_empty() {
                continue;
            }
            changes.push(Change::Transfer {
                source,
                from: transfer.from.clone(),
                into,
                kind: format.kind.clone(),
                paths,
            });
        }
    }
    Ok(changes)
}

/// The source paths `transfer` would take from `source` into `into`.
fn planned(
    owned: &Saved,
    transfer: &Transfer,
    source: &Path,
    into: &Path,
) -> anyhow::Result<Vec<String>> {
    let Some(original) = text(source, Encoding::Toml)? else {
        return Ok(Vec::new());
    };
    let held = text(into, Encoding::Toml)?;
    Ok(take(owned, transfer, &original, held.as_deref())?
        .map(|taken| taken.paths)
        .unwrap_or_default())
}

#[cfg(test)]
mod tests;
