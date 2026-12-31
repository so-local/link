//! The browser unused, and what's left as it ends.

use std::io::{BufRead, BufReader, Write};
use std::time::Instant;

use super::*;

/// The processes naming `dir`, each of a browser of its profile, the
/// server and the sandbox between them: their numbers.
fn running(dir: &Path) -> Vec<i32> {
    let named = dir.display().to_string();
    std::fs::read_dir("/proc")
        .unwrap()
        .flatten()
        .filter_map(|entry| {
            let line = std::fs::read(entry.path().join("cmdline")).ok()?;
            let ours = String::from_utf8_lossy(&line).contains(&named);
            ours.then(|| entry.file_name().to_string_lossy().parse().ok())?
        })
        .collect()
}

/// Unused for its time, the browser closes, and the next call finds each
/// conversation's page at its address, signed in still, though its
/// cookies ended with the browser: the owner's, and a member's in a
/// context of its own. What was typed is gone, and it says so.
#[test]
fn an_unused_browser_closes_and_comes_back_as_it_was() {
    let dir = TempDir::new("browser-rest");
    let Some((mut browser, [site, _], _)) = started(&dir) else {
        return;
    };
    let visit = json!({"url": format!("{site}visit")});
    for standing in ["owner", "member"] {
        let opened = text(&call_as(&mut browser, "t", standing, "open", visit.clone()));
        assert!(opened.contains("# Visit"), "{opened}");
    }
    let now = Instant::now();
    let wait = browser.rests_in(now).unwrap();
    assert!(wait <= Duration::from_secs(90) && wait > Duration::from_secs(60));
    browser.rest(now + Duration::from_secs(30));
    assert!(browser.rests_in(now).is_some(), "it closed before its time");
    browser.rest(now + Duration::from_secs(91));
    assert_eq!(browser.rests_in(now), None, "it still runs");
    assert_eq!(running(&dir.join("Browser")), [0i32; 0]);
    // A number of the page before is no part of the one that came back.
    let clicked = text(&call_as(
        &mut browser,
        "t",
        "owner",
        "click",
        json!({"part": 1}),
    ));
    assert!(clicked.contains("'read' it again"), "{clicked}");
    for standing in ["owner", "member"] {
        let read = text(&call_as(&mut browser, "t", standing, "read", json!({})));
        assert!(read.contains("closed while nobody used it"), "{read}");
        assert!(read.contains("# Visit"), "{read}");
        let again = text(&call_as(&mut browser, "t", standing, "read", json!({})));
        assert!(!again.contains("closed while"), "said once: {again}");
        let cookie = json!({"url": format!("{site}cookie")});
        let sent = text(&call_as(&mut browser, "t", standing, "open", cookie));
        assert!(sent.contains("Cookie: [visit=now]"), "{standing}: {sent}");
    }
    browser.quit();
}

/// The number of the part of the page `who` is on that `named` tells.
fn part(browser: &mut Browser, named: &str) -> u64 {
    let read = text(&call_as(browser, "t", "owner", "read", json!({})));
    let line = read.lines().find(|line| line.contains(named));
    let line = line.unwrap_or_else(|| panic!("no {named} in {read}"));
    let from = &line[..line.find(named).unwrap()];
    let number = from.rsplit_once('[').unwrap().1;
    number.split(']').next().unwrap().parse().unwrap()
}

/// A page typed on stays while its agent waits for an answer in chat, and
/// so does a sent form's; one a link led to since is as one only read, but
/// is never opened again by itself.
#[test]
fn a_page_worked_on_stays_longer() {
    let dir = TempDir::new("browser-touched");
    let Some((mut browser, [site, _], _)) = started(&dir) else {
        return;
    };
    let after = |secs| Instant::now() + Duration::from_secs(secs);
    let call = |browser: &mut Browser, name: &str, with: Value| {
        text(&call_as(browser, "t", "owner", name, with))
    };
    call(&mut browser, "open", json!({"url": site}));
    let field = part(&mut browser, "What to plant");
    call(
        &mut browser,
        "type",
        json!({"part": field, "text": "marigolds"}),
    );
    browser.rest(after(1700));
    let read = call(&mut browser, "read", json!({}));
    assert!(read.contains("marigolds"), "{read}");
    // What a form's answer says may not be in its address.
    let send = part(&mut browser, "Plant it");
    let sent = call(&mut browser, "click", json!({"part": send}));
    assert!(sent.contains("planted"), "{sent}");
    browser.rest(after(1700));
    assert!(browser.rests_in(Instant::now()).is_some(), "it closed");
    browser.rest(after(1801));
    assert_eq!(browser.rests_in(Instant::now()), None, "it still runs");
    let read = call(&mut browser, "read", json!({}));
    assert!(read.contains("[tool.browser] idle"), "{read}");
    assert!(
        read.contains("/planted?plant=marigolds") && read.contains("about:blank"),
        "{read}"
    );
    assert!(!read.contains("kind=\"dialog\""), "{read}");
    // A page a script moved to on a click: nothing done on it yet.
    call(
        &mut browser,
        "open",
        json!({"url": format!("{site}leaving")}),
    );
    let moves = part(&mut browser, "Moves");
    let moved = call(&mut browser, "click", json!({"part": moves}));
    assert!(moved.contains("planted"), "{moved}");
    browser.rest(after(91));
    assert_eq!(browser.rests_in(Instant::now()), None, "it still runs");
    browser.quit();
}

/// `lnk-browser-tool serve`, its browser unused for `idle_ms` at most, a
/// page open: none where this machine can't run one.
fn served(dir: &TempDir, idle_ms: u64) -> Option<link_test_kit::ChildGroup> {
    let home = dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let sandbox = lnk_sandbox();
    if !link_test_kit::gate::sandbox(&sandbox, &home) {
        return None;
    }
    let chromium = chromium()?;
    if !chromium_runs(&chromium, &home) {
        return None;
    }
    let mut command = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-browser-tool"), &home);
    command
        .args(["serve", "--floor", "owner", "--profile"])
        .arg(dir.join("Browser"))
        .arg("--chromium")
        .arg(chromium)
        .args(["--idle-ms", &idle_ms.to_string(), "--", "/usr/bin/env"])
        .arg(format!("HOME={}", home.display()))
        .arg(sandbox)
        .args(["run", "--commands.toolchains", "shell"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    Some(link_test_kit::ChildGroup::spawn(&mut command).unwrap())
}

/// A blank page read over `input` and `output`.
fn read_over(input: &mut impl Write, output: &mut impl BufRead) {
    let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
        "name": "read", "arguments": {}, "_meta": {"link.local/thread": "t"}}});
    writeln!(input, "{call}").unwrap();
    let mut answer = String::new();
    output.read_line(&mut answer).unwrap();
    assert!(answer.contains("about:blank"), "{answer}");
}

/// The server closes an unused browser by itself, with no call to wake
/// it, and its next call starts it again.
#[test]
fn a_server_closes_its_unused_browser_by_itself() {
    let dir = TempDir::new("browser-alone");
    let Some(mut server) = served(&dir, 1000) else {
        return;
    };
    let mut input = server.take_stdin().unwrap();
    let mut output = BufReader::new(server.take_stdout().unwrap());
    let profile = format!("--user-data-dir={}", dir.join("Browser").display());
    for _ in 0..2 {
        read_over(&mut input, &mut output);
        link_test_kit::eventually("the browser closing", WAIT, || {
            running(Path::new(&profile)).is_empty()
        });
    }
    assert!(server.try_status().unwrap().is_none(), "the server ended");
}

/// A server killed outright leaves no browser, even one that hangs and so
/// never sees its DevTools close: its sandbox kills it `RUN_ENDS` after
/// it's asked to stop, which this waits for.
#[test]
fn a_killed_server_leaves_no_hung_browser() {
    let dir = TempDir::new("browser-killed");
    let Some(mut server) = served(&dir, 600_000) else {
        return;
    };
    let mut input = server.take_stdin().unwrap();
    let mut output = BufReader::new(server.take_stdout().unwrap());
    read_over(&mut input, &mut output);
    let profile = format!("--user-data-dir={}", dir.join("Browser").display());
    let id = server.id() as i32;
    // The browser alone: none of what's around it.
    let hung: Vec<i32> = running(Path::new(&profile))
        .into_iter()
        .filter(|pid| {
            let exe = std::fs::read_link(format!("/proc/{pid}/exe"));
            exe.is_ok_and(|exe| exe.to_string_lossy().contains("chrom"))
        })
        .collect();
    assert!(!hung.is_empty(), "no browser runs");
    for pid in hung {
        // SAFETY: a browser this test started.
        assert_eq!(unsafe { libc::kill(pid, libc::SIGSTOP) }, 0);
    }
    // SAFETY: the server this test started, alone of its group.
    assert_eq!(unsafe { libc::kill(id, libc::SIGKILL) }, 0);
    link_test_kit::eventually("the hung browser ending", Duration::from_secs(50), || {
        running(&dir.join("Browser")).is_empty()
    });
}
