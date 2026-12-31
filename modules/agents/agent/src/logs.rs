//! `lnk agent log show`: an agent's log, whole or as it grows.

use std::time::Duration;

use link_agent::settings::Settings;
use link_format::{Done, Out, Path, Report, Text, WithinExt, cmd, prose, sentence};

/// `lnk agent log show`: every line of the log, every run's, each with
/// its local time, its level's mark and its IDs, the same line in a row
/// shown once with how many times; with `--json`, each record. A person
/// cuts it with `tail`.
#[expect(clippy::disallowed_methods, reason = "follows a log as it grows")]
pub(crate) fn logs(out: &mut Out, settings: &Settings, follow: bool) -> Result<Done, Report> {
    use link_format::log::{Entry, Split};
    use std::io::{Read, Seek, SeekFrom};

    let path = settings.log_path(settings.harness());
    let Ok(mut file) = std::fs::File::open(&path) else {
        return Err(Report::error(sentence!("There is no log yet."))
            .next(cmd!("lnk agent start"), "start your agent"));
    };
    let own = settings.agent_id();
    let len = file.metadata().within("reading its log")?.len();
    let shown = whole(out, (&mut file).take(len), own).within("reading its log")?;
    // Nothing written yet: said, not an empty screen.
    if shown == 0 {
        out.block(Text(prose!(
            "Nothing in its log yet, in {}.",
            Path::new(&path)
        )));
    }
    if !follow {
        return Ok(Done::shown());
    }
    // New lines as they come; a partial line waits for its end. Each
    // read takes at most 4 MiB, and a burst is read on without waiting.
    let mut pos = len;
    let mut split = Split::default();
    let mut behind = false;
    loop {
        if !behind {
            std::thread::sleep(Duration::from_millis(500));
        }
        let now = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if now < pos {
            pos = 0; // started again, or cleared
            split = Split::default();
        }
        behind = false;
        if now == pos {
            continue;
        }
        let mut file = std::fs::File::open(&path).within("reading its log")?;
        file.seek(SeekFrom::Start(pos)).within("reading its log")?;
        let mut bytes = Vec::new();
        let read = (&mut file)
            .take((now - pos).min(4 << 20))
            .read_to_end(&mut bytes)
            .within("reading its log")?;
        pos += read as u64;
        behind = read > 0 && pos < now;
        let entries = split
            .push(&bytes)
            .iter()
            .map(|line| Entry::read(line))
            .collect();
        show(out, entries, own);
    }
}

/// Every line `log` holds shown, read 4 MiB at a time so a long log
/// never sits whole in memory; how many lines it held.
fn whole(out: &mut Out, mut log: impl std::io::Read, own: Option<&str>) -> std::io::Result<usize> {
    use link_format::log::{Entry, Split};
    let mut split = Split::default();
    let mut chunk = vec![0; 4 << 20];
    let mut count = 0;
    loop {
        let read = log.read(&mut chunk)?;
        let lines = match read {
            0 => split.rest().into_iter().collect(),
            read => split.push(&chunk[..read]),
        };
        count += lines.len();
        show(
            out,
            lines.iter().map(|line| Entry::read(line)).collect(),
            own,
        );
        if read == 0 {
            return Ok(count);
        }
    }
}

/// `entries` of agent `own`'s log shown: each run of the same line once,
/// with how many times, for a person; every one with `--json`.
fn show(out: &mut Out, entries: Vec<link_format::log::Entry>, own: Option<&str>) {
    let shown = match out.is_json() {
        true => entries
            .into_iter()
            .map(|entry| link_format::log::Shown { entry, times: 1 })
            .collect(),
        false => link_format::log::collapse(entries),
    };
    for line in &shown {
        out.live().log(line, own);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `lnk agent log show` shows every line, every run's: past 200 and
    /// before its last start, so why a run before ended is there to read,
    /// a crash's among them.
    #[test]
    fn a_log_shows_every_line_of_every_run() {
        let mut log = String::new();
        for run in 0..3 {
            log += &format!("{{\"text\":\"Link Harness answering on run {run}\"}}\n");
            for line in 0..150 {
                log += &format!("{{\"text\":\"run {run} line {line}\"}}\n");
            }
        }
        let (mut out, said) = Out::capture(false, &["lnk", "agent", "log", "show"]);
        let shown = whole(&mut out, log.as_bytes(), None).unwrap();
        out.finish(Ok(Done::shown()));
        assert_eq!(shown, 453);
        let printed = said.stdout();
        assert!(printed.contains("answering on run 0"), "{printed}");
        assert!(printed.contains("run 0 line 0"), "{printed}");
        assert!(printed.contains("run 2 line 149"), "{printed}");
        assert_eq!(
            printed.lines().filter(|l| l.contains(" line ")).count(),
            450
        );
    }
}
