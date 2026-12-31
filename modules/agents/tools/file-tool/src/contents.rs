//! What a call reads and writes: a file's text, bytes or media, its lines
//! from one on, and a change's diff.

use super::*;
use std::fs::File;
use std::io::{BufReader, Seek, SeekFrom};

/// How much of a file past `file_max` is held at once while it's read.
const CHUNK: usize = 64 << 10;

/// Which of a file's lines a `read` gives: from line `offset` (from 1),
/// at most `limit` of them (as many as fit, left out), as Read's
/// `offset` and `limit` say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Span {
    pub(crate) offset: usize,
    pub(crate) limit: Option<usize>,
}

impl Span {
    /// From line `offset`, as many as fit.
    #[cfg(test)]
    pub(crate) fn from(offset: usize) -> Self {
        Self {
            offset,
            limit: None,
        }
    }
}

/// A `read`'s [`Span`], from its `offset` and `limit`: the first line,
/// and as many as fit, where each is left out.
pub(crate) fn span_of(arguments: &Value) -> anyhow::Result<Span> {
    let number = |key: &str| -> anyhow::Result<Option<usize>> {
        match arguments.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(n) => Ok(Some(
                n.as_u64()
                    .filter(|n| *n >= 1)
                    .with_context(|| format!("'{key}' is a number of lines, from 1"))?
                    as usize,
            )),
        }
    };
    Ok(Span {
        offset: number("offset")?.unwrap_or(1),
        limit: number("limit")?,
    })
}

/// The text of file `name` in `dir` (`path` to the model), as
/// [`bytes_of`] reads it.
pub(super) fn text_of(dir: &Dir, name: &OsStr, path: &str) -> anyhow::Result<String> {
    String::from_utf8(bytes_of(dir, name, path)?)
        .with_context(|| format!("{path} isn't text (UTF-8)"))
}

/// File `name` in `dir` (`path` to the model), opened on its own handle:
/// never through a link, and a pipe refused, never waited on.
fn open_in(dir: &Dir, name: &OsStr, path: &str) -> anyhow::Result<File> {
    match dir.open_file(name, libc::O_RDONLY, 0) {
        Ok(opened) => Ok(opened),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => bail!("no file {path}"),
        Err(e) if e.kind() == std::io::ErrorKind::InvalidData => bail!("{path} isn't a file"),
        Err(e) => Err(e).with_context(|| format!("reading {path}")),
    }
}

/// The bytes of file `name` in `dir` (`path` to the model), held whole,
/// so at most `file_max` ([`Limits`]).
fn bytes_of(dir: &Dir, name: &OsStr, path: &str) -> anyhow::Result<Vec<u8>> {
    bytes_in(open_in(dir, name, path)?, path)
}

/// [`bytes_of`] an opened file.
fn bytes_in(mut opened: File, path: &str) -> anyhow::Result<Vec<u8>> {
    let over = || {
        format!(
            "{path} is over {} MiB, more than a file changed whole: read its lines with \
             the read tool, and change it with a command",
            limits().file_max >> 20
        )
    };
    ensure!(opened.metadata()?.len() <= limits().file_max, over());
    let mut bytes = Vec::new();
    (&mut opened)
        .take(limits().file_max + 1)
        .read_to_end(&mut bytes)
        .with_context(|| format!("reading {path}"))?;
    ensure!(bytes.len() as u64 <= limits().file_max, over());
    Ok(bytes)
}

/// The media type of `bytes` when they're an image or a PDF, which
/// `read` gives whole, as they are: known by their first bytes.
pub(super) fn media_of(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else if bytes.starts_with(b"%PDF-") {
        Some("application/pdf")
    } else {
        None
    }
}

/// `read`'s answer of file `path`, `bytes`: an image or a PDF whole, its
/// media type and its bytes in base64 (`data`); else its lines in
/// `span` ([`lines`]).
pub(super) fn given(bytes: Vec<u8>, path: &str, span: Span) -> anyhow::Result<Value> {
    use base64::Engine;
    if let Some(media) = media_of(&bytes) {
        media_fits(media, bytes.len() as u64, path)?;
        return Ok(json!({"path": path, "media": media, "bytes": bytes.len(),
            "data": base64::engine::general_purpose::STANDARD.encode(&bytes)}));
    }
    let (text, decoded) = text_or_refused(bytes, path)?;
    lines_of(&text, path, span, decoded)
}

/// An error where an image or a PDF of `bytes` bytes is past `media_max`.
fn media_fits(media: &str, bytes: u64, path: &str) -> anyhow::Result<()> {
    ensure!(
        bytes <= limits().media_max,
        "{path} is {media} of {bytes} bytes, past the {} MiB file reads of an image or a PDF, \
         which a model's provider may refuse",
        limits().media_max >> 20
    );
    Ok(())
}

/// Whether byte `b` is a control no text file holds: NUL and the controls
/// but tab, the line ends, form feed and escape.
fn binary(b: u8) -> bool {
    b < 0x20 && !matches!(b, b'\t' | b'\n' | 0x0b | 0x0c | b'\r' | 0x1b)
}

/// `bytes` as text: UTF-8 as it is; else, where no byte is a control
/// character a text file doesn't hold, decoded from windows-1252, the
/// encoding most text was written in before UTF-8 (and what ISO 8859-1
/// is read as on the web), with `true`. None for bytes that aren't text.
pub(crate) fn decoded(bytes: Vec<u8>) -> Option<(String, bool)> {
    let bytes = match String::from_utf8(bytes) {
        Ok(text) => return Some((text, false)),
        Err(err) => err.into_bytes(),
    };
    if bytes.iter().any(|b| binary(*b)) {
        return None;
    }
    let (text, _, _) = encoding_rs::WINDOWS_1252.decode(&bytes);
    Some((text.into_owned(), true))
}

/// [`decoded`], or an error that file `path` isn't text.
pub(super) fn text_or_refused(bytes: Vec<u8>, path: &str) -> anyhow::Result<(String, bool)> {
    decoded(bytes).with_context(|| not_text(path))
}

fn not_text(path: &str) -> String {
    format!("{path} isn't text: it holds bytes no text file does, neither UTF-8 nor windows-1252")
}

/// Writes `content` to file `name` in `dir` whole: beside it first, on
/// disk before it's moved in place, so a reader (or a crash) never sees
/// half of it; its mode kept, but never setuid, setgid or sticky.
/// Through the folder's handle: a link there is replaced, never followed.
pub(super) fn put(dir: &Dir, name: &OsStr, content: &str) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    ensure!(
        content.len() as u64 <= limits().file_max,
        "a file written is at most {} MiB",
        limits().file_max >> 20
    );
    let shown = name.to_string_lossy();
    let aside = link_files::layout::temporary_name();
    // Drawn at random and made new, never an existing file replaced: a
    // name another session is writing is never removed or written here.
    let aside = OsStr::new(&aside);
    let mode = dir
        .stat(name)
        .ok()
        .filter(|stat| stat.kind == Kind::File)
        .map(|stat| stat.mode & 0o777);
    let written = (|| -> anyhow::Result<()> {
        let mut file = dir.create_new(aside, 0o666)?;
        if let Some(mode) = mode {
            file.set_permissions(std::fs::Permissions::from_mode(mode))?;
        }
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        dir.rename(aside, name)?;
        Ok(())
    })();
    written
        .inspect_err(|_| {
            let _ = dir.remove_file(aside);
        })
        .with_context(|| format!("writing {shown}"))
}

/// `read`: file `path`'s lines in `span`, at most `read_max` ([`Limits`]). Its
/// lines are counted, and the first found, by scanning for their ends,
/// never kept in a list of every line. Its answer names the file's
/// version (`version`, its SHA-256), which `serve` keeps.
pub(super) fn read(files: &Files, path: &str, span: Span) -> anyhow::Result<Value> {
    let place = inside(files, path)?;
    let opened = place.parent(false).and_then(|(dir, name)| {
        let file = open_in(&dir, name, path)?;
        Ok((dir, name, file))
    });
    let (dir, name, file) = match opened {
        Ok(opened) => opened,
        Err(err) => return Err(elsewhere(files, path, err)),
    };
    let (mut answer, version) = match file.metadata()?.len() > limits().file_max {
        true => large(file, path, span)?,
        false => {
            let bytes = bytes_in(file, path)?;
            let version = link_digest::sha256(&bytes);
            (given(bytes, path, span)?, version)
        }
    };
    answer[VERSION] = version.into();
    answer[FILE] = file_of(&dir, name).into();
    Ok(answer)
}

/// `err`, a read of `path` that found no file, with where one of its name
/// is, as `read` takes it: in the files folder itself or a folder of it.
/// A note kept in `work/` and asked for by its name alone is found.
fn elsewhere(files: &Files, path: &str, err: anyhow::Error) -> anyhow::Error {
    let Some(name) = Path::new(path).file_name().and_then(OsStr::to_str) else {
        return err;
    };
    // Only a file that isn't there: one refused or not a file says why.
    let missing = std::fs::symlink_metadata(files.folder.home.join(path))
        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    if name.starts_with('.') || !missing {
        return err;
    }
    // Best said, never needed: a folder that can't be read offers none.
    let Ok(top) = Dir::open_passing(&files.folder.home).and_then(|top| top.readable()) else {
        return err;
    };
    let is_file = |dir: &Dir, name: &str| matches!(dir.kind(OsStr::new(name)), Ok(Kind::File));
    let mut at = Vec::new();
    if is_file(&top, name) {
        at.push(name.to_string());
    }
    let mut folders = top.names().unwrap_or_default();
    folders.sort();
    for folder in folders.into_iter().take(limits().files_max) {
        let Some(shown) = folder.to_str().filter(|f| !f.starts_with('.')) else {
            continue;
        };
        if top.folder(&folder).is_ok_and(|inner| is_file(&inner, name)) {
            at.push(format!("{shown}/{name}"));
        }
    }
    at.retain(|other| other != path);
    match at.is_empty() {
        true => err,
        // Over the error, which stays what it was.
        false => err.context(format!("A file of that name is at {}", at.join(", "))),
    }
}

/// An error unless file `name` in `dir` (`path` to the model) is the
/// version `expect` names (its SHA-256): changed or removed since.
pub(super) fn unchanged(dir: &Dir, name: &OsStr, path: &str, expect: &str) -> anyhow::Result<()> {
    // A file that's gone or can't be read isn't the one that was.
    let now = open_in(dir, name, path)
        .and_then(|file| Ok(link_digest::sha256_of(file)?))
        .ok();
    ensure!(
        now.as_deref() == Some(expect),
        "{path} changed since it was read: read it again, then write"
    );
    Ok(())
}

/// Lines `span` of file `path`, `content`, each after its number
/// ([`numbered`]), at most `read_max` ([`Limits`]) whole lines, a single
/// line past it clipped. Where it isn't the whole file, a first line says
/// which lines these are and where `offset` reads on. Its receipt names
/// the numbered text, so it's checked against what the model was given;
/// the source it names is the file as it is, which the stale check reads.
pub(super) fn lines(content: &str, path: &str, span: Span) -> anyhow::Result<Value> {
    lines_of(content, path, span, false)
}

/// [`lines`] of `content`, `decoded` from windows-1252 where it's true
/// ([`decoded`]): a first line says so, and its receipt names the text
/// as not the file's own bytes.
pub(super) fn lines_of(
    content: &str,
    path: &str,
    span: Span,
    decoded: bool,
) -> anyhow::Result<Value> {
    // A last line without its end counts.
    let total =
        newlines(content.as_bytes()) + usize::from(!content.is_empty() && !content.ends_with('\n'));
    within(path, span, total)?;
    let start = line_start(content.as_bytes(), span.offset);
    let window = Window {
        text: &content[start..],
        start: start as u64,
        total,
        source: link_files::reading::ContentDigest::of(content.as_bytes()),
    };
    render(&window, path, span, decoded)
}

fn within(path: &str, span: Span, total: usize) -> anyhow::Result<()> {
    ensure!(
        span.offset <= total.max(1),
        "{path} has {total} lines; 'offset' is past them"
    );
    Ok(())
}

/// What a `read` answers from: a file's text from line `offset` on (all
/// of it, or at least more than an answer holds), where that starts, its
/// lines, and the whole text's digest.
struct Window<'a> {
    text: &'a str,
    start: u64,
    total: usize,
    source: link_files::reading::ContentDigest,
}

fn render(window: &Window, path: &str, span: Span, decoded: bool) -> anyhow::Result<Value> {
    let (from, total) = (span.offset, window.total);
    let start = window.start as usize;
    let mut text = String::new();
    let mut end = start;
    let mut to = from - 1;
    let mut clipped = false;
    for line in window.text.split_inclusive('\n') {
        if span.limit.is_some_and(|limit| to + 1 - from >= limit) {
            break;
        }
        let shown = numbered(to + 1, line);
        if !text.is_empty() && text.len() + shown.len() > limits().read_max {
            break;
        }
        // A single line past the most: its start, its number with it.
        let shown = match shown.len() > limits().read_max {
            true => {
                clipped = true;
                let room = limits().read_max - (shown.len() - line.len());
                let kept = &line[..line.floor_char_boundary(room)];
                end += kept.len();
                numbered(to + 1, kept)
            }
            false => {
                end += line.len();
                shown
            }
        };
        text.push_str(&shown);
        to += 1;
    }
    let lines = total;
    let selected = link_files::reading::ContentDigest::of(text.as_bytes());
    let whole = start == 0 && end as u64 == window.source.bytes;
    if !whole {
        let clipped = if clipped {
            format!("; line {to} is clipped")
        } else {
            String::new()
        };
        let next = if to < lines {
            format!("; 'offset' {} reads on", to + 1)
        } else {
            String::new()
        };
        text = format!("[{path}: lines {from} to {to} of {lines}{clipped}{next}]\n{text}");
    }
    let mut transformations = vec![link_files::reading::TextTransform::Numbered];
    if decoded {
        text = format!("[{path} isn't UTF-8: read as windows-1252]\n{text}");
        transformations.push(link_files::reading::TextTransform::LossyUtf8);
    }
    let receipt = link_files::reading::ReadReceipt {
        path: path.into(),
        source: link_files::reading::ReadSnapshot::Whole {
            content: window.source.clone(),
        },
        span: link_files::reading::ByteSpan {
            start: start as u64,
            end: end as u64,
        },
        text_prefix_bytes: text.len() as u64 - selected.bytes,
        text: selected,
        transformations,
    };
    receipt.validate(&text)?;
    Ok(
        json!({"path": path, "text": text, "from": from, "to": to, "lines": lines,
        "cut": !whole, "read": receipt}),
    )
}

/// [`read`] of a file past `file_max`, never held whole: one pass for
/// what it is, its lines and its version, then only the lines asked for.
/// Its answer and its version.
fn large(mut file: File, path: &str, span: Span) -> anyhow::Result<(Value, String)> {
    let scanned = scanned(&mut file, path)?;
    let answer = window(&mut file, &scanned, path, span)?;
    Ok((answer, scanned.version))
}

/// What the first pass of [`large`] found. A later pass reads no further.
struct Scanned {
    /// How many bytes of the file it read.
    bytes: u64,
    decoded: bool,
    total: usize,
    version: String,
}

fn scanned(file: &mut File, path: &str) -> anyhow::Result<Scanned> {
    let reading = || format!("reading {path}");
    let mut head = Vec::new();
    (&mut *file).take(12).read_to_end(&mut head)?;
    if let Some(media) = media_of(&head) {
        // Past `media_max`, as any file this large is.
        media_fits(media, file.metadata()?.len(), path)?;
    }
    // Only as far as it goes now, so a file written without end finishes.
    let seen = file.metadata()?.len();
    file.seek(SeekFrom::Start(0))?;
    let mut scan = Scan::new((&mut *file).take(seen));
    let version = link_digest::sha256_of(&mut scan).with_context(reading)?;
    let (bytes, decoded) = (scan.bytes, !scan.utf8 || !scan.carry.is_empty());
    ensure!(!(decoded && scan.binary), not_text(path));
    let total = scan.newlines + usize::from(scan.last.is_some_and(|b| b != b'\n'));
    Ok(Scanned {
        bytes,
        decoded,
        total,
        version,
    })
}

/// [`large`]'s answer: the lines asked, of the file as it was scanned.
fn window(file: &mut File, scanned: &Scanned, path: &str, span: Span) -> anyhow::Result<Value> {
    let reading = || format!("reading {path}");
    let &Scanned {
        bytes,
        decoded,
        total,
        ref version,
    } = scanned;
    within(path, span, total)?;

    // To line `offset`, counting what the bytes before it are as text.
    file.seek(SeekFrom::Start(0))?;
    // Never past what was scanned: a log may have grown since.
    let mut from = BufReader::with_capacity(CHUNK, (&mut *file).take(bytes));
    let (mut skip, mut start) = (span.offset - 1, 0u64);
    while skip > 0 {
        let chunk = from.fill_buf().with_context(reading)?;
        if chunk.is_empty() {
            break;
        }
        let ends = newlines(chunk);
        let used = match ends < skip {
            true => chunk.len(),
            false => line_start(chunk, skip + 1),
        };
        skip -= ends.min(skip);
        start += as_text(&chunk[..used], decoded).len() as u64;
        from.consume(used);
    }
    // More than an answer holds, so what's cut off is never given.
    let mut raw = Vec::new();
    from.take(2 * limits().read_max as u64 + 4)
        .read_to_end(&mut raw)
        .with_context(reading)?;
    let text = match decoded {
        true => encoding_rs::WINDOWS_1252.decode(&raw).0,
        // Cut inside a character at its end, at most.
        false => match std::str::from_utf8(&raw) {
            Ok(text) => text.into(),
            Err(err) => String::from_utf8_lossy(&raw[..err.valid_up_to()]),
        },
    };
    let source = match decoded {
        false => link_files::reading::ContentDigest {
            sha256: version.clone(),
            bytes,
        },
        true => {
            file.seek(SeekFrom::Start(0))?;
            let mut as_utf8 = Decoding::new((&mut *file).take(bytes));
            let sha256 = link_digest::sha256_of(&mut as_utf8).with_context(reading)?;
            link_files::reading::ContentDigest {
                sha256,
                bytes: as_utf8.bytes,
            }
        }
    };
    let window = Window {
        text: &text,
        start,
        total,
        source,
    };
    render(&window, path, span, decoded)
}

/// `bytes` as the file's text holds them: as they are, or decoded from
/// windows-1252, which takes each byte by itself.
fn as_text(bytes: &[u8], decoded: bool) -> std::borrow::Cow<'_, [u8]> {
    match decoded {
        false => bytes.into(),
        true => match encoding_rs::WINDOWS_1252.decode(bytes).0 {
            std::borrow::Cow::Borrowed(text) => text.as_bytes().into(),
            std::borrow::Cow::Owned(text) => text.into_bytes().into(),
        },
    }
}

/// A file as it's read through: its length, lines and whether it's text.
struct Scan<R> {
    inner: R,
    bytes: u64,
    newlines: usize,
    last: Option<u8>,
    utf8: bool,
    /// The start of a character a read ended inside.
    carry: Vec<u8>,
    binary: bool,
}

impl<R> Scan<R> {
    fn new(inner: R) -> Self {
        Self {
            inner,
            bytes: 0,
            newlines: 0,
            last: None,
            utf8: true,
            carry: Vec::new(),
            binary: false,
        }
    }
}

impl<R: Read> Read for Scan<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buffer)?;
        let read = &buffer[..n];
        self.bytes += n as u64;
        self.newlines += newlines(read);
        self.last = read.last().copied().or(self.last);
        self.binary = self.binary || read.iter().any(|b| binary(*b));
        if self.utf8 && n > 0 {
            let joined;
            let check = match self.carry.is_empty() {
                true => read,
                false => {
                    joined = [self.carry.as_slice(), read].concat();
                    &joined
                }
            };
            self.carry = match std::str::from_utf8(check) {
                Ok(_) => Vec::new(),
                Err(err) if err.error_len().is_none() => check[err.valid_up_to()..].to_vec(),
                Err(_) => {
                    self.utf8 = false;
                    Vec::new()
                }
            };
        }
        Ok(n)
    }
}

/// A windows-1252 file read as UTF-8, counting what it gives.
struct Decoding<R> {
    inner: R,
    ready: Vec<u8>,
    given: usize,
    bytes: u64,
}

impl<R> Decoding<R> {
    fn new(inner: R) -> Self {
        Self {
            inner,
            ready: Vec::new(),
            given: 0,
            bytes: 0,
        }
    }
}

impl<R: Read> Read for Decoding<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.given == self.ready.len() {
            let mut raw = [0; 4096];
            let n = self.inner.read(&mut raw)?;
            self.ready = as_text(&raw[..n], true).into_owned();
            self.given = 0;
        }
        let n = buffer.len().min(self.ready.len() - self.given);
        buffer[..n].copy_from_slice(&self.ready[self.given..self.given + n]);
        self.given += n;
        self.bytes += n as u64;
        Ok(n)
    }
}

/// Line `number`, `line`, as `read` gives it: its number right-aligned
/// in `number_width` columns, `number_mark`, then the line, as Claude
/// Code's Read gives it.
fn numbered(number: usize, line: &str) -> String {
    let width = limits().number_width;
    format!("{number:>width$}{}{line}", limits().number_mark)
}

/// How many line ends `bytes` holds, counted 255 bytes at a time in a
/// byte, which the compiler counts many at once.
fn newlines(bytes: &[u8]) -> usize {
    bytes
        .chunks(255)
        .map(|block| block.iter().fold(0u8, |n, b| n + u8::from(*b == b'\n')) as usize)
        .sum()
}

/// Where line `from` (from 1) of `bytes` starts: past the line ends
/// before it, skipped a block at a time; the end if there are fewer.
fn line_start(bytes: &[u8], from: usize) -> usize {
    let mut skip = from - 1;
    let mut at = 0;
    for block in bytes.chunks(255) {
        let ends = newlines(block);
        if ends < skip {
            skip -= ends;
            at += block.len();
            continue;
        }
        if skip == 0 {
            return at;
        }
        for (n, b) in block.iter().enumerate() {
            if *b == b'\n' {
                skip -= 1;
                if skip == 0 {
                    return at + n + 1;
                }
            }
        }
    }
    bytes.len()
}

/// `answer`, a `write`'s or `edit`'s, with the change it made: its
/// `diff`, or where there's none to give (past `diff_max` ([`Limits`]), or what the
/// file held wasn't text), `diff_cut` and `after`'s SHA-256.
pub(super) fn with_change(mut answer: Value, diff: Option<String>, after: &str) -> Value {
    match diff.filter(|diff| diff.len() <= limits().diff_max) {
        Some(diff) => answer["diff"] = diff.into(),
        None => {
            answer["diff_cut"] = true.into();
            answer["sha256"] = link_digest::sha256(after.as_bytes()).into();
        }
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A log written to while it's read answers with the file as it was
    /// scanned, to its end, UTF-8 or not.
    #[test]
    fn a_file_that_grows_while_read_answers_as_it_was() {
        let dir = link_test_kit::TempDir::new("file-read-grows");
        for (name, first) in [("utf8", &b"one\ntwo\n"[..]), ("latin", b"caf\xe9\ntwo\n")] {
            let path = dir.join(name);
            std::fs::write(&path, first).unwrap();
            let mut file = File::open(&path).unwrap();
            let found = scanned(&mut file, name).unwrap();
            let mut log = std::fs::OpenOptions::new()
                .append(true)
                .open(&path)
                .unwrap();
            std::io::Write::write_all(&mut log, b"three\nfour\n").unwrap();
            let got = window(&mut file, &found, name, Span::from(2)).unwrap();
            let text = got["text"].as_str().unwrap();
            assert!(text.contains("two") && !text.contains("three"), "{text}");
        }
    }

    /// `read` finds its lines by scanning for their ends, as splitting
    /// the file into every line would give them.
    #[test]
    fn read_scans_to_its_lines() {
        let dir = link_test_kit::TempDir::new("file-read-scans");
        std::fs::create_dir_all(dir.join("work")).unwrap();
        let files = Files {
            folder: link_agent_contract::folder::Folder::without_data(
                dir.to_path_buf(),
                dir.join("agent"),
            ),
            write: vec![],
            teams: vec![],
            yours: vec![],
        };
        let long = format!("{}\n", "x".repeat(limits().read_max + 10));
        let many: String = (1..=3000).map(|n| format!("line {n}\n")).collect();
        for content in [
            "",
            "one",
            "one\n",
            "one\ntwo",
            "one\ntwo\n",
            "\n\n\n",
            "é\nü\n",
            &long,
            &many,
            &format!("{many}tail"),
        ] {
            std::fs::write(dir.join("work/f.md"), content).unwrap();
            let lines: Vec<&str> = content.split_inclusive('\n').collect();
            let last = lines.len().max(1);
            for from in (1..=last).filter(|n| *n <= 5 || n % 97 == 0 || n + 2 >= last) {
                let got = read(&files, "work/f.md", Span::from(from)).unwrap();
                assert_eq!(got["lines"], lines.len(), "{content:?} from {from}");
                let to = got["to"].as_u64().unwrap() as usize;
                let text = got["text"].as_str().unwrap();
                let receipt: link_files::reading::ReadReceipt =
                    serde_json::from_value(got["read"].clone()).unwrap();
                receipt.validate(text).unwrap();
                let body = &text[receipt.text_prefix_bytes as usize..];
                let want: String = lines[from - 1..to]
                    .iter()
                    .zip(from..)
                    .map(|(l, n)| numbered(n, l))
                    .map(|l| l[..l.floor_char_boundary(limits().read_max)].to_string())
                    .collect();
                assert_eq!(body, want, "{content:?} from {from}");
                assert!(body.len() <= limits().read_max, "{content:?} from {from}");
                assert!(to >= from || lines.is_empty(), "{content:?} from {from}");
            }
            let past = read(&files, "work/f.md", Span::from(last + 1));
            assert!(past.is_err(), "{content:?}");
        }
        assert_eq!(line_start(b"a\nb\nc", 3), 4);
        assert_eq!(line_start(b"a\nb\n", 3), 4);
        assert_eq!(line_start(b"a", 1), 0);
    }

    /// A file of any size is read by its lines, each answer as one that
    /// fits memory would be, and written over once read.
    #[test]
    fn a_file_past_the_most_is_read_in_part() {
        let dir = link_test_kit::TempDir::new("file-read-large");
        std::fs::create_dir_all(dir.join("work")).unwrap();
        let files = Files {
            folder: link_agent_contract::folder::Folder::without_data(
                dir.to_path_buf(),
                dir.join("agent"),
            ),
            write: vec![],
            teams: vec![],
            yours: vec![],
        };
        let line = format!("{}é\n", "x".repeat(90));
        let many = limits().file_max as usize / line.len() + 500;
        let mut utf8: String = line.repeat(many);
        utf8.push_str("the end");
        let mut latin = line.replace('é', "e").repeat(many).into_bytes();
        latin.extend(b"caf\xe9\nthe end\n");
        for (content, last) in [(utf8.into_bytes(), many + 1), (latin, many + 2)] {
            std::fs::write(dir.join("work/big.log"), &content).unwrap();
            let (whole, decoded) = decoded(content.clone()).unwrap();
            for from in [1, 2, many - 1, last] {
                let got = read(&files, "work/big.log", Span::from(from)).unwrap();
                let mut want = lines_of(&whole, "work/big.log", Span::from(from), decoded).unwrap();
                want[VERSION] = link_digest::sha256(&content).into();
                want[FILE] = got[FILE].clone();
                assert_eq!(got, want, "from {from}");
            }
            assert!(read(&files, "work/big.log", Span::from(last + 1)).is_err());
            let (folder, version) = (
                Dir::open(&dir.join("work")).unwrap(),
                link_digest::sha256(&content),
            );
            unchanged(&folder, OsStr::new("big.log"), "work/big.log", &version).unwrap();
        }
        // One line longer than any answer is clipped, never held whole.
        std::fs::write(
            dir.join("work/big.log"),
            "y".repeat(limits().file_max as usize + 1),
        )
        .unwrap();
        let got = read(&files, "work/big.log", Span::from(1)).unwrap();
        assert!(got["text"].as_str().unwrap().contains("line 1 is clipped"));
        let mut binary = vec![0xff; limits().file_max as usize + 1];
        binary[7] = 0;
        std::fs::write(dir.join("work/big.log"), binary).unwrap();
        let why = read(&files, "work/big.log", Span::from(1)).unwrap_err();
        assert!(why.to_string().contains("isn't text"), "{why}");
    }

    /// Writers sharing one folder each get their own file whole, and a
    /// file another writer has beside it, by a temporary name, is left
    /// alone: names are drawn at random and made new.
    #[test]
    fn writers_in_one_folder_never_meet() {
        let dir = link_test_kit::TempDir::new("file-writers-meet");
        let other = link_files::layout::temporary_name();
        std::fs::write(dir.join(&other), "theirs").unwrap();
        std::thread::scope(|scope| {
            for n in 0..16 {
                let path = dir.to_path_buf();
                scope.spawn(move || {
                    let folder = Dir::open(&path).unwrap();
                    for round in 0..20 {
                        let content = format!("writer {n} round {round}\n");
                        put(&folder, OsStr::new(&format!("f{n}.md")), &content).unwrap();
                        let read = std::fs::read_to_string(path.join(format!("f{n}.md"))).unwrap();
                        assert_eq!(read, content);
                    }
                });
            }
        });
        assert_eq!(std::fs::read_to_string(dir.join(&other)).unwrap(), "theirs");
        let left: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| link_files::layout::is_temporary(name) && *name != other)
            .collect();
        assert!(left.is_empty(), "{left:?}");
    }

    #[test]
    fn a_clipped_single_line_never_claims_a_whole_read() {
        let source = "é".repeat(limits().read_max);
        let answer = lines(&source, "skills/example/SKILL.md", Span::from(1)).unwrap();
        let receipt: link_files::reading::ReadReceipt =
            serde_json::from_value(answer["read"].clone()).unwrap();
        receipt.validate(answer["text"].as_str().unwrap()).unwrap();
        assert_eq!(answer["to"], answer["lines"]);
        assert_eq!(answer["cut"], true);
        assert!(
            answer["text"]
                .as_str()
                .unwrap()
                .contains("line 1 is clipped")
        );
        assert!(!receipt.covers_source());
        // Its number takes room in the most a read gives.
        let room = limits().read_max - (numbered(1, "").len());
        assert_eq!(receipt.span.end, source.floor_char_boundary(room) as u64);
        let changed = lines("changed", "skills/example/SKILL.md", Span::from(1)).unwrap();
        assert_ne!(answer["read"]["source"], changed["read"]["source"]);
    }

    /// `limit` gives at most that many lines from `offset`, its answer
    /// saying where it stopped and that `offset` reads on; past the end,
    /// it gives the rest; a limit or offset that isn't a number from 1 is
    /// refused.
    #[test]
    fn a_read_gives_its_limit_of_lines_from_its_offset() {
        let content = "one\ntwo\nthree\nfour\n";
        let span = |offset, limit| Span {
            offset,
            limit: Some(limit),
        };
        let two = lines(content, "f.md", span(2, 2)).unwrap();
        assert_eq!(
            (two["from"].clone(), two["to"].clone()),
            (json!(2), json!(3))
        );
        let text = two["text"].as_str().unwrap();
        assert!(text.ends_with("     2→two\n     3→three\n"), "{text}");
        assert!(text.contains("'offset' 4 reads on"), "{text}");
        let rest = lines(content, "f.md", span(3, 10)).unwrap();
        assert_eq!(rest["to"], 4);
        assert!(
            !rest["text"].as_str().unwrap().contains("reads on"),
            "{rest}"
        );
        let whole = lines(content, "f.md", span(1, 4)).unwrap();
        assert_eq!(
            whole["text"],
            "     1→one\n     2→two\n     3→three\n     4→four\n"
        );
        assert_eq!(whole["cut"], false);
        assert_eq!(
            span_of(&json!({"offset": 3, "limit": 5})).unwrap(),
            span(3, 5)
        );
        assert_eq!(span_of(&json!({})).unwrap(), Span::from(1));
        for bad in [json!({"limit": 0}), json!({"offset": "2"})] {
            assert!(span_of(&bad).is_err(), "{bad}");
        }
    }

    /// A file written keeps its mode but never setuid, setgid or sticky.
    #[test]
    fn a_write_drops_setuid() {
        use std::os::unix::fs::PermissionsExt;
        let dir = link_test_kit::TempDir::new("file-setuid");
        let path = dir.join("run.sh");
        std::fs::write(&path, "old").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o6755)).unwrap();
        put(&Dir::open(dir.path()).unwrap(), OsStr::new("run.sh"), "new").unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o7777, 0o755);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
    }

    /// An image or a PDF past `media_max` ([`Limits`]) is refused, never given to a
    /// provider that may refuse it.
    #[test]
    fn media_past_its_most_is_refused() {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.resize(limits().media_max as usize, 0);
        assert!(given(png.clone(), "a.png", Span::from(1)).is_ok());
        png.push(0);
        let why = given(png, "a.png", Span::from(1)).unwrap_err().to_string();
        assert!(why.contains("past the 2 MiB"), "{why}");
    }
}
