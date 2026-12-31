//! The programs a sandbox runs, judged against a spec's `[commands]`
//! and found by `lnk sandbox learn`: the parts that read no kernel's
//! report, used on Linux (`execs`) and macOS (`reports`) alike.

use std::collections::BTreeSet;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// The folders any user can write, where no program a spec lists may be:
/// `/tmp`, `/var/tmp`, `/dev/shm` and this user's temp folder, resolved.
/// On Linux each is the sandbox's own, empty ([`crate::linux::bwrap`]);
/// on macOS only the sandbox's own names in `/tmp` are open.
pub fn temp_folders() -> Vec<PathBuf> {
    let shared = link_sandbox_contract::toolchains::temporary();
    shared.iter().map(|folder| crate::resolve(folder)).collect()
}

/// Whether `program` (absolute, resolved) is one of `programs`: that
/// file, or in that folder.
pub fn listed(programs: &[PathBuf], program: &Path) -> bool {
    programs
        .iter()
        .any(|p| program == p || (p.is_dir() && program.starts_with(p)))
}

/// Whether `programs` (files, or folders of them) lets `file` run, as
/// Landlock judges it: that file, any link to it, or a file in a folder.
pub fn allows(programs: &[PathBuf], file: &Path) -> bool {
    if crate::programs::listed(programs, file) {
        return true;
    }
    let Ok(meta) = std::fs::metadata(file) else {
        return false;
    };
    programs.iter().any(|p| {
        std::fs::metadata(p)
            .is_ok_and(|m| m.is_file() && m.dev() == meta.dev() && m.ino() == meta.ino())
    })
}

/// What lets a program a sandbox makes run, for one it can't.
pub const BUILD_INSTEAD: &str = "what's built there runs once the toolchain that compiles it is \
     granted (--commands.toolchains c, go or rust), and never from a temporary folder";

/// The fix a refusal of `file`, asked for as `given`, names: one in a
/// folder the sandbox writes (`written`), or a temp folder, is one the run
/// could replace, and no `[commands] allow` entry there is taken: a script
/// runs by the interpreter it names, where that may run, and the toolchain
/// that compiles any other lets it run, but in a temp folder, where nothing
/// does. One a toolchain lets run, by
/// either name, names that toolchain's grant first, then `[commands]
/// allow`; any other, `[commands] allow` alone. Where `programs`, what the
/// sandbox may run, has another file of its name, only its path adds it.
pub fn fix(file: &Path, given: &Path, written: &[PathBuf], programs: &[PathBuf]) -> String {
    let its_own = written
        .iter()
        .filter(|folder| link_sandbox_contract::toolchains::runs_whole(folder))
        .any(|folder| file.starts_with(folder));
    let temporary = !its_own
        && written
            .iter()
            .chain(&temp_folders())
            .any(|folder| file.starts_with(folder));
    if (its_own || temporary)
        && let Some(line) = shebang_line(file)
        && let Some(interpreter) = interpreter_of(&line)
        && allows(programs, &crate::resolve(&interpreter))
    {
        return format!(
            "it's a script in a folder the sandbox writes: start it by its interpreter, {} {}",
            link_format::clean(&line),
            file.display()
        );
    }
    if temporary {
        return "it's in a temporary folder, where nothing runs: move it to a folder the sandbox \
                writes"
            .to_string();
    }
    if its_own {
        return format!("it's in a folder the sandbox writes: {BUILD_INSTEAD}");
    }
    let name = |path: &Path| {
        path.file_name()
            .and_then(|n| n.to_str())
            .map(str::to_string)
    };
    let same = |program: &&PathBuf| {
        let named = name(program);
        named.is_some() && (named == name(given) || named == name(file)) && program.is_file()
    };
    if let Some(other) = programs.iter().find(same) {
        return format!(
            "{} is another file of its name, which it may run. Add {} to [commands] allow, or, \
             while something is installed, take the other off PATH",
            other.display(),
            file.display()
        );
    }
    let toolchain = [name(given), name(file)]
        .into_iter()
        .flatten()
        .find_map(|program| link_sandbox_contract::toolchains::providing(&program));
    match toolchain {
        Some((_, word)) => format!(
            "grant its toolchain, {word} (--commands.toolchains {word}), or add it to [commands] allow"
        ),
        None => "add it to [commands] allow".to_string(),
    }
}

/// What `file`'s `#!` line starts it with, if it has one: the
/// interpreter, and its argument.
fn shebang_line(file: &Path) -> Option<String> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    // Never waiting: a program may have put a FIFO where the file was
    // (read without blocking, and only a regular file), or a link.
    let mut opened = std::fs::File::options()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(file)
        .ok()?;
    if !opened.metadata().ok()?.is_file() {
        return None;
    }
    let mut head = [0u8; HEAD];
    let n = opened.read(&mut head).ok()?;
    let line = head[..n].strip_prefix(b"#!")?;
    let line = &line[..line.iter().position(|&b| b == b'\n').unwrap_or(line.len())];
    Some(String::from_utf8_lossy(line).trim().to_string())
}

/// The interpreter a `#!` line names, by its absolute path.
fn interpreter_of(line: &str) -> Option<PathBuf> {
    let interpreter = line.split_whitespace().next()?;
    interpreter
        .starts_with('/')
        .then(|| PathBuf::from(interpreter))
}

/// How much of a file the kernel reads to tell a script (`BINPRM_BUF_SIZE`).
pub const HEAD: usize = 256;

/// The interpreter a file that starts with `head`, its first [`HEAD`]
/// bytes, names, if it's a script: read as the kernel reads it, the name
/// ending at a space, a tab, a NUL or the line's end alone, and none where
/// `head` ends first.
pub fn interpreter_named(head: &[u8]) -> Option<&[u8]> {
    let line = head.strip_prefix(b"#!")?;
    let blank = |b: &u8| matches!(b, b' ' | b'\t');
    let line = &line[line.iter().position(|b| !blank(b))?..];
    let end = line.iter().position(|b| blank(b) || matches!(b, b'\n' | 0));
    let name = match end {
        Some(end) => &line[..end],
        None if head.len() < HEAD => line,
        None => return None,
    };
    (!name.is_empty()).then_some(name)
}

/// What `lnk sandbox learn` found a run started.
#[derive(Debug, Default, PartialEq)]
pub struct Learned {
    /// The entries to add to `[commands] allow`, in the order they first
    /// ran, each with whether it's an interpreter (it runs any code).
    pub add: Vec<(String, bool)>,
    /// Programs it ran from where the sandbox may write, or a temp
    /// folder: never offered, since it could replace them.
    pub writable: Vec<PathBuf>,
    /// How many programs it ran, all told.
    pub ran: usize,
}

/// The programs `lines` (as [`Watch::Learn`] writes them) started that
/// `listed` (the spec's programs; None, any) doesn't allow, but for
/// `always` (Link's own, the loaders), as `[commands] allow` entries: a
/// name where `path` (the run's `PATH`) finds that file by it, else its
/// path. None in `write` (the folders the sandbox may write), a temp
/// folder, `/dev` or `/proc` is offered.
pub fn learned(
    lines: &str,
    listed: Option<&[PathBuf]>,
    always: &[PathBuf],
    write: &[PathBuf],
    path: &std::ffi::OsStr,
) -> Learned {
    let mut out = Learned::default();
    let mut seen = BTreeSet::new();
    let mut unsafe_places: Vec<PathBuf> = write.iter().map(|w| crate::resolve(w)).collect();
    unsafe_places.extend(crate::programs::temp_folders());
    unsafe_places.extend([
        PathBuf::from("/tmp"),
        "/var/tmp".into(),
        "/dev".into(),
        "/proc".into(),
    ]);
    let always: Vec<PathBuf> = always.iter().map(|p| crate::resolve(p)).collect();
    for line in lines.lines() {
        let Some((given, file)) = line.split_once('\t') else {
            continue;
        };
        let (given, file) = (PathBuf::from(given), PathBuf::from(file));
        if !seen.insert(file.clone()) {
            continue;
        }
        out.ran += 1;
        if allows(&always, &file) || listed.is_none_or(|listed| allows(listed, &file)) {
            continue;
        }
        if unsafe_places
            .iter()
            .any(|place| file.starts_with(place) || given.starts_with(place))
        {
            out.writable.push(given);
            continue;
        }
        let name = given.file_name().map(|n| n.to_string_lossy().into_owned());
        let by_name = name.as_ref().filter(|name| {
            link_files::find_program(name, path).is_some_and(|found| crate::resolve(&found) == file)
        });
        let entry = match by_name {
            Some(name) => name.clone(),
            None => given.display().to_string(),
        };
        if !out.add.iter().any(|(e, _)| *e == entry) {
            out.add
                .push((entry, interpreter(&given) || interpreter(&file)));
        }
    }
    out
}

/// Whether `program` is an interpreter, which runs any code it's given,
/// by its name: a shell, `node`, `python3.12`, `perl`, `awk`.
pub fn interpreter(program: &Path) -> bool {
    let Some(name) = program
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
    else {
        return false;
    };
    let base = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '-');
    [
        "sh",
        "bash",
        "dash",
        "zsh",
        "ksh",
        "mksh",
        "fish",
        "csh",
        "tcsh",
        "busybox",
        "node",
        "nodejs",
        "deno",
        "bun",
        "python",
        "pypy",
        "ruby",
        "perl",
        "php",
        "lua",
        "luajit",
        "tclsh",
        "wish",
        "Rscript",
        "java",
        "awk",
        "gawk",
        "mawk",
        "nawk",
        "osascript",
        "pwsh",
        "julia",
        "guile",
        "racket",
        "elixir",
        "erl",
        "ash",
        "rbash",
        "toybox",
        "nu",
        "elvish",
        "R",
        "php-cgi",
        "jshell",
        "qjs",
    ]
    .contains(&base)
}

#[cfg(test)]
mod toolchain_tests {
    use std::path::Path;

    /// A refused program a toolchain lets run names that toolchain's
    /// grant first, by its flag, as a person adds it: one word, not
    /// the program's path. One no toolchain names keeps `[commands] allow`.
    #[test]
    fn a_refused_toolchain_program_names_its_toolchain() {
        let python = super::fix(
            Path::new("/usr/bin/python3"),
            Path::new("/usr/bin/python3"),
            &[],
            &[],
        );
        assert_eq!(
            python,
            "grant its toolchain, python (--commands.toolchains python), or add it to [commands] allow"
        );
        // The program as it was asked for, when the file is a version's.
        let cargo = super::fix(
            Path::new("/home/u/.rustup/toolchains/stable/bin/cargo-1.90"),
            Path::new("/home/u/.cargo/bin/cargo"),
            &[],
            &[],
        );
        assert!(cargo.contains("--commands.toolchains rust"), "{cargo}");
        let own = super::fix(
            Path::new("/opt/tools/convert"),
            Path::new("/opt/tools/convert"),
            &[],
            &[],
        );
        assert_eq!(own, "add it to [commands] allow");
        // Its name is granted already, by another file: its path adds it.
        let temp = link_test_kit::TempDir::new("programs-fix");
        let front = temp.join("curl");
        std::fs::write(&front, "").unwrap();
        let real = Path::new("/opt/real/curl");
        let behind = super::fix(real, real, &[], std::slice::from_ref(&front));
        assert!(
            behind.contains("Add /opt/real/curl to [commands]"),
            "{behind}"
        );
        assert!(!behind.contains("toolchain"), "{behind}");
    }

    /// The kernel's own reading: another would judge one file while it
    /// starts the next.
    #[test]
    fn an_interpreter_is_read_as_the_kernel_reads_it() {
        let named = |head: &[u8]| crate::programs::interpreter_named(head).map(<[u8]>::to_vec);
        for (head, name) in [
            (&b"#!/bin/sh\n"[..], &b"/bin/sh"[..]),
            (b"#! \t/bin/sh -e\necho", b"/bin/sh"),
            (b"#!/w/x\r\n", b"/w/x\r"),
            (b"#!/w/x\x0by\n", b"/w/x\x0by"),
            (b"#!/w/x\xff\n", b"/w/x\xff"),
            ("#!/w/x\u{a0}y\n".as_bytes(), "/w/x\u{a0}y".as_bytes()),
            (b"#!/w/x\0y\n", b"/w/x"),
            (b"#!x\n", b"x"),
            (b"#!/bin/sh", b"/bin/sh"),
        ] {
            assert_eq!(named(head).as_deref(), Some(name), "{head:?}");
        }
        for none in [
            &b"\x7fELF"[..],
            b"#!",
            b"#!\n/bin/sh",
            b"#! \t",
            b" #!/bin/sh\n",
        ] {
            assert_eq!(named(none), None, "{none:?}");
        }
        // Cut where the kernel stops reading: no name it would run.
        let mut long = b"#!/".to_vec();
        long.resize(crate::programs::HEAD, b'a');
        assert_eq!(named(&long), None);
    }
}
