//! Link browser driven over MCP against a local test site, in the
//! sandbox Link runs it in: a form filled and sent, a screenshot, a
//! private address refused however it's reached, a download refused, a
//! sign-in that lasts past the browser's close, each conversation's page
//! its own, and a page read as a person sees it (dialogs, shadow roots,
//! frames, covered parts and hidden text). It needs Chromium's engine
//! (`$CHROMIUM`, on PATH, or Playwright's), never a launcher script
//! around it, and the sandbox: without either it says so and passes,
//! unless `LNK_REQUIRE_PROGRAMS` or `LNK_REQUIRE_SANDBOX` is set.

#![cfg(target_os = "linux")]

link_test_kit::program!(system);

mod asked;
mod copying;
mod resting;
mod site;
mod unheard;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use link_browser_tool::{Browser, Config, mcp};
use link_connection_contract::access::Standing;
use link_test_kit::TempDir;
use serde_json::{Value, json};
use site::{secret_server, site};

/// Chromium here: `$CHROMIUM`, on PATH, or Playwright's. None, said by
/// the gate, where there's none; with `LNK_REQUIRE_PROGRAMS`, there must
/// be one.
fn chromium() -> Option<PathBuf> {
    use link_test_kit::gate;
    let program = match std::env::var_os("CHROMIUM") {
        Some(program) => {
            let program = PathBuf::from(program);
            if !program.is_file() {
                let why = format_args!("$CHROMIUM names {}, which isn't here", program.display());
                gate::lacks("Chromium", why, Some(gate::PROGRAMS));
                return None;
            }
            program
        }
        None => {
            let Some(found) = installed_chromium() else {
                gate::lacks(
                    "Chromium",
                    "none on PATH or in $PLAYWRIGHT_BROWSERS_PATH, and $CHROMIUM names none",
                    Some(gate::PROGRAMS),
                );
                return None;
            };
            found
        }
    };
    engine(&program).then_some(program)
}

/// Whether `program` is Chromium's engine, not a launcher script around
/// it, such as a container's wrapper of Playwright's headless shell:
/// inside the sandbox a launcher's own programs are refused, so pages
/// never load (Test Environments' "A browser on the web").
fn engine(program: &Path) -> bool {
    use link_test_kit::gate;
    let mut start = [0u8; 2];
    let script = std::fs::File::open(program)
        .and_then(|mut file| file.read_exact(&mut start))
        .is_ok_and(|()| start == *b"#!");
    !script
        || gate::lacks(
            "Chromium's engine",
            format_args!(
                "{} is a launcher script, whose programs the sandbox refuses; set \
                 $CHROMIUM to the engine it starts",
                program.display()
            ),
            Some(gate::PROGRAMS),
        )
}

/// Chromium on PATH, or Playwright's.
fn installed_chromium() -> Option<PathBuf> {
    if let Ok(program) = link_browser_tool::find_chromium() {
        return Some(program);
    }
    let playwright = std::env::var_os("PLAYWRIGHT_BROWSERS_PATH")?;
    let mut found: Vec<PathBuf> = std::fs::read_dir(playwright)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("chromium-"))
        })
        // Playwright's older builds, then its newer, 64-bit named ones.
        .flat_map(|p| {
            [
                p.join("chrome-linux/chrome"),
                p.join("chrome-linux64/chrome"),
            ]
        })
        .filter(|p| p.is_file())
        .collect();
    found.sort();
    found.pop()
}

/// Probe the installed engine independently of Link's browser code, so a
/// missing Chromium sandbox is a host prerequisite, not an MCP failure.
fn chromium_runs(program: &Path, home: &Path) -> bool {
    use link_test_kit::{env, gate, process::ChildGroup, wait};
    let log = home.join("chromium-probe.log");
    let page = home.join("chromium-probe.html");
    let mut command = env::command(program, home);
    command
        .args([
            "--headless",
            "--dump-dom",
            "--no-first-run",
            "--disable-background-networking",
        ])
        .arg(format!("--user-data-dir={}", home.join("Probe").display()))
        .arg("about:blank")
        .stdin(Stdio::null())
        .stdout(std::fs::File::create(&page).unwrap())
        .stderr(std::fs::File::create(&log).unwrap());
    if link_test_kit::users::root() {
        command.arg("--no-sandbox");
    }
    let child = match ChildGroup::spawn(&mut command) {
        Ok(child) => child,
        Err(error) => return gate::lacks("runnable Chromium", error, Some(gate::PROGRAMS)),
    };
    match wait::within(
        "Chromium rendering a blank page",
        Duration::from_secs(60),
        || child.try_status().unwrap(),
    ) {
        Ok(status)
            if status.success()
                && std::fs::read_to_string(page).is_ok_and(|html| html.contains("<html")) =>
        {
            true
        }
        outcome => gate::lacks(
            "runnable Chromium",
            format_args!(
                "{}: {outcome:?}: {}",
                program.display(),
                std::fs::read_to_string(log).unwrap()
            ),
            Some(gate::PROGRAMS),
        ),
    }
}

/// `lnk-sandbox`, built beside this test.
fn lnk_sandbox() -> PathBuf {
    link_test_kit::programs().join("lnk-sandbox")
}

/// How long a tab may take to open or close.
const WAIT: Duration = Duration::from_secs(10);

/// A call in one conversation, at the agent's floor.
fn call(browser: &mut Browser, name: &str, arguments: Value) -> Value {
    let message = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": name, "arguments": arguments,
            "_meta": {"link.local/thread": "test"}}});
    mcp::answer(browser, &message.to_string()).unwrap()["result"].clone()
}

/// [`call`], made in conversation `thread` at `standing`, as Link
/// Harness says them in the call's `_meta`.
fn call_as(
    browser: &mut Browser,
    thread: &str,
    standing: &str,
    name: &str,
    arguments: Value,
) -> Value {
    let message = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": name, "arguments": arguments,
            "_meta": {"link.local/thread": thread, "link.local/standing": standing}}});
    mcp::answer(browser, &message.to_string()).unwrap()["result"].clone()
}

/// A browser on the test site, in the sandbox, with its folder, the
/// addresses of two test sites and the unnamed server's port: none where this machine
/// lacks Chromium or the sandbox, said by their gates.
fn started(dir: &TempDir) -> Option<(Browser, [String; 2], u16)> {
    started_as(dir, chromium)
}

/// [`started`], with the browser `program` finds.
fn started_as(
    dir: &TempDir,
    program: fn() -> Option<PathBuf>,
) -> Option<(Browser, [String; 2], u16)> {
    let home = dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let sandbox = lnk_sandbox();
    if !link_test_kit::gate::sandbox(&sandbox, &home) {
        return None;
    }
    let chromium = program()?;
    if !chromium_runs(&chromium, &home) {
        return None;
    }
    let secret = secret_server();
    let port = site(secret);
    let second = site(secret);
    let browser = Browser::new(Config {
        wall: link_browser_tool::Wall::Link,
        upstream: None,
        sandbox: vec![
            "/usr/bin/env".into(),
            format!("HOME={}", home.display()),
            sandbox.display().to_string(),
            "run".into(),
            // As the agent's browser sandbox grants it: Chromium and its
            // helpers, started through `sh`.
            "--commands.toolchains".into(),
            "shell".into(),
        ],
        chromium: Some(chromium),
        profile: dir.join("Browser"),
        internet_hosts: Vec::new(),
        agent_write: Vec::new(),
        private_hosts: [port, second]
            .map(|port| format!("localhost:{port}"))
            .into(),
        floor: Standing::Owner,
        idle: None,
        asked_idle: None,
    })
    .unwrap();
    let sites = [port, second].map(|port| format!("http://127.0.0.1:{port}/"));
    Some((browser, sites, secret))
}

fn text(result: &Value) -> String {
    result["content"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The number a read gave the part whose line holds `label`.
fn number(read: &str, label: &str) -> u64 {
    let at = read
        .find(label)
        .unwrap_or_else(|| panic!("{label} in {read}"));
    let open = read[..at].rfind('[').unwrap();
    read[open + 1..at]
        .split(']')
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn a_form_is_filled_seen_and_sent_and_private_pages_stay_closed() {
    let dir = TempDir::new("browser");
    let Some((mut browser, [site, _], secret)) = started(&dir) else {
        return;
    };

    // The form: read, filled, chosen and sent.
    let opened = call(&mut browser, "open", json!({"url": site}));
    let read = text(&opened);
    assert!(opened["isError"].is_null(), "{opened}");
    assert!(read.contains("# Garden"), "{read}");
    assert!(read.contains("# Plant something"), "{read}");
    let field = number(&read, "text field \"What to plant\"");
    let bed = number(&read, "choice \"bed\": *North* | South");
    let chose = text(&call(
        &mut browser,
        "select",
        json!({"part": bed, "values": ["South"]}),
    ));
    assert!(chose.contains("Chose this in"), "{chose}");
    assert_eq!(
        link_untrusted::fenced(&chose).unwrap().text,
        "South",
        "{chose}"
    );
    let missing = call(
        &mut browser,
        "select",
        json!({"part": bed, "values": ["East"]}),
    );
    assert_eq!(missing["isError"], true);
    assert!(text(&missing).contains("North, South"), "{missing}");
    // A choice of one takes one value.
    let two = call(
        &mut browser,
        "select",
        json!({"part": bed, "values": ["North", "South"]}),
    );
    assert_eq!(two["isError"], true);
    assert!(text(&two).contains("a choice of one"), "{two}");
    let typed = text(&call(
        &mut browser,
        "type",
        json!({"part": field, "text": "basil", "submit": true}),
    ));
    assert!(typed.contains("/planted?plant=basil&bed=s"), "{typed}");
    let planted = text(&call(&mut browser, "read", json!({})));
    assert!(
        planted.contains("Planted: /planted?plant=basil&bed=s"),
        "{planted}"
    );

    // Seen: a PNG of the window.
    // The fence's note comes first, as an image can't be fenced.
    let shot = call(&mut browser, "screenshot", json!({}));
    let note = shot["content"][0]["text"].as_str().unwrap_or_default();
    assert_eq!(
        link_untrusted::fenced(note).map(|f| f.kind),
        Some("screenshot"),
        "{note}"
    );
    assert_eq!(shot["content"][1]["type"], "image", "{note}");
    assert_eq!(shot["content"][1]["mimeType"], "image/png");
    use base64::Engine;
    let png = base64::engine::general_purpose::STANDARD
        .decode(shot["content"][1]["data"].as_str().unwrap())
        .unwrap();
    assert!(png.starts_with(b"\x89PNG"));

    // A click on a link, and a download refused.
    let read = text(&call(&mut browser, "open", json!({"url": site})));
    let list = number(&read, "link \"The seed list\"");
    let clicked = text(&call(&mut browser, "click", json!({"part": list})));
    // Refused, its name, which the page gave, fenced.
    assert!(clicked.contains("A download was refused"), "{clicked}");
    let name = link_untrusted::fenced(&clicked).expect("the name fenced");
    assert_eq!((name.kind, name.text), ("dialog", "seeds.txt"), "{clicked}");
    assert!(!dir.join("Browser/seeds.txt").exists());

    // A private page: refused by name, and through a redirect, which
    // only the sandbox can stop.
    let refused = call(
        &mut browser,
        "open",
        json!({"url": format!("http://127.0.0.1:{secret}/")}),
    );
    assert_eq!(refused["isError"], true, "{refused}");
    assert!(
        text(&refused).contains("this machine or its network"),
        "{refused}"
    );
    let away = call(&mut browser, "open", json!({"url": format!("{site}away")}));
    assert!(!text(&away).contains("the secret page"), "{away}");

    // The sign-in (a cookie) lasts past a close.
    call(&mut browser, "open", json!({"url": site}));
    assert!(text(&call(&mut browser, "close", json!({}))).contains("Closed"));
    let cookie = text(&call(
        &mut browser,
        "open",
        json!({"url": format!("{site}cookie")}),
    ));
    assert!(cookie.contains("Cookie: [signed=in]"), "{cookie}");
    browser.quit();
}

/// Each conversation has a page of its own: one owner's page is never
/// another's, and a member's turn, even in the owner's chat, sees none
/// of the profile's sign-ins.
#[test]
fn each_conversation_has_its_own_page_and_only_owners_the_sign_ins() {
    let dir = TempDir::new("browser-conversations");
    let Some((mut browser, [site, _], _)) = started(&dir) else {
        return;
    };
    let garden = text(&call_as(
        &mut browser,
        "t:a",
        "owner",
        "open",
        json!({"url": site}),
    ));
    assert!(garden.contains("# Garden"), "{garden}");
    // Another of the owner's conversations: the profile's cookie, its
    // own page.
    let other = text(&call_as(
        &mut browser,
        "t:b",
        "owner",
        "open",
        json!({"url": format!("{site}cookie")}),
    ));
    assert!(other.contains("Cookie: [signed=in]"), "{other}");
    let still = text(&call_as(&mut browser, "t:a", "owner", "read", json!({})));
    assert!(still.contains("# Garden"), "{still}");
    // A member in the owner's chat: no sign-in, and not the owner's page.
    let member = text(&call_as(&mut browser, "t:a", "member", "read", json!({})));
    assert!(!member.contains("Garden"), "{member}");
    let member = text(&call_as(
        &mut browser,
        "t:a",
        "member",
        "open",
        json!({"url": format!("{site}cookie")}),
    ));
    assert!(member.contains("Cookie: []"), "{member}");
    // A stranger's page closes alone.
    call_as(
        &mut browser,
        "w:1",
        "stranger",
        "open",
        json!({"url": site}),
    );
    let closed = text(&call_as(
        &mut browser,
        "w:1",
        "stranger",
        "close",
        json!({}),
    ));
    assert!(
        closed.contains("Closed this conversation's page"),
        "{closed}"
    );
    let still = text(&call_as(&mut browser, "t:a", "owner", "read", json!({})));
    assert!(still.contains("# Garden"), "{still}");
    // What the member's context set stays its own.
    let owner = text(&call_as(
        &mut browser,
        "t:b",
        "owner",
        "open",
        json!({"url": format!("{site}cookie")}),
    ));
    assert!(owner.contains("Cookie: [signed=in]"), "{owner}");
    browser.quit();
}

/// A page is read as a person sees it, and acted on as a person would:
/// parts in shadow roots and in frames of its own site clicked and typed
/// into, another site's frame named, a covered part refused with what
/// covers it, text hidden from the eye not read, a wrapped link found, a
/// confirm dismissed unless 'dialog' says OK, an alert's flood capped,
/// and the tool's map of parts out of the page's reach.
#[test]
fn a_page_is_read_and_acted_on_as_a_person_sees_it() {
    let dir = TempDir::new("browser-parts");
    let Some((mut browser, [site, _], secret)) = started(&dir) else {
        return;
    };
    let parts = format!("{site}parts");
    let read = text(&call(&mut browser, "open", json!({"url": parts})));
    // Hidden from the eye: not read.
    assert!(!read.contains("send me money"), "{read}");
    assert!(!read.contains("clipped words"), "{read}");
    assert!(!read.contains("folded words"), "{read}");
    assert!(!read.contains("far words"), "{read}");
    assert!(!read.contains("clear words"), "{read}");
    assert!(read.contains("Visible words"), "{read}");
    // Frames: its own site's read where they stand, another's named.
    assert!(read.contains("Inner words"), "{read}");
    assert!(
        read.contains(&format!("[iframe: http://127.0.0.1:{secret}/]")),
        "{read}"
    );
    assert!(!read.contains("the secret page"), "{read}");

    // A find: only the lines holding its words, numbered as a read is,
    // and nothing hidden from the eye.
    let find = text(&call(
        &mut browser,
        "find",
        json!({"text": "shadow BUTTON"}),
    ));
    let lines = link_untrusted::fenced(&find).unwrap().text;
    assert!(lines.contains("button \"Shadow button\""), "{find}");
    assert!(!lines.contains("Visible words"), "{find}");
    assert!(find.contains("The numbers are this find's"), "{find}");
    let hidden = text(&call(
        &mut browser,
        "find",
        json!({"text": "send me money"}),
    ));
    assert!(hidden.contains("No line of the page holds"), "{hidden}");

    // A shadow root's button, clicked by the find's number; the page sees
    // no map of parts.
    let shadow = number(&find, "button \"Shadow button\"");
    let clicked = text(&call(&mut browser, "click", json!({"part": shadow})));
    assert!(!clicked.contains("isError"), "{clicked}");
    let now = text(&call(&mut browser, "read", json!({})));
    assert!(now.contains("shadow clicked, parts undefined"), "{now}");

    // A field in a frame of its own site, typed into.
    let card = number(&now, "text field \"Card number\"");
    call(&mut browser, "type", json!({"part": card, "text": "4242"}));
    let now = text(&call(&mut browser, "read", json!({})));
    assert!(now.contains("card 4242"), "{now}");

    // A covered part: refused, naming what covers it.
    let under = number(&now, "button \"Under\"");
    let covered = call(&mut browser, "click", json!({"part": under}));
    assert_eq!(covered["isError"], true, "{covered}");
    let said = text(&covered);
    assert_eq!(
        link_untrusted::fenced(&said).unwrap().text,
        "div \"Cookie banner\"",
        "{said}"
    );

    // A link inside a clickable wrapper: numbered, and followed.
    let wrapped = number(&now, "link \"Wrapped link\"");
    let followed = text(&call(&mut browser, "click", json!({"part": wrapped})));
    assert!(followed.contains("/planted?via=wrapped"), "{followed}");
    // Back to the page before.
    let back = text(&call(&mut browser, "back", json!({})));
    assert!(
        back.contains("Went back.") && back.contains("/parts"),
        "{back}"
    );

    // A link opening a new tab: the tab is the page now, loaded, and
    // never waits out the load time when it loaded before it was taken.
    let read = text(&call(&mut browser, "open", json!({"url": parts})));
    let tab = number(&read, "link \"Tab link\"");
    let opened = text(&call(&mut browser, "click", json!({"part": tab})));
    assert!(opened.contains("It opened a new tab"), "{opened}");
    assert!(opened.contains("/planted?via=tab"), "{opened}");
    assert!(!opened.contains("still loading"), "{opened}");
    let read = text(&call(&mut browser, "read", json!({})));
    assert!(read.contains("Planted: /planted?via=tab"), "{read}");

    // Hovered, and a key pressed where the focus is.
    let read = text(&call(&mut browser, "open", json!({"url": parts})));
    let menu = number(&read, "button \"Menu\"");
    call(&mut browser, "hover", json!({"part": menu}));
    assert!(text(&call(&mut browser, "read", json!({}))).contains("hovered"));
    let keys = number(&read, "text field \"Keys\"");
    call(&mut browser, "type", json!({"part": keys, "text": ""}));
    let pressed = text(&call(&mut browser, "key", json!({"key": "ArrowDown"})));
    assert!(pressed.contains("Pressed ArrowDown."), "{pressed}");
    assert!(text(&call(&mut browser, "read", json!({}))).contains("key ArrowDown"));
    // A combination, its modifier held, as Playwright's press takes it.
    let pressed = text(&call(&mut browser, "key", json!({"key": "Control+a"})));
    assert!(pressed.contains("Pressed Control+a."), "{pressed}");
    assert!(text(&call(&mut browser, "read", json!({}))).contains("key Control+a"));

    // A confirm: dismissed, then answered OK once 'dialog' says so.
    let read = text(&call(&mut browser, "open", json!({"url": parts})));
    let delete = number(&read, "button \"Delete\"");
    let asked = text(&call(&mut browser, "click", json!({"part": delete})));
    assert!(asked.contains("dismissed"), "{asked}");
    assert!(asked.contains("'dialog' with accept true"), "{asked}");
    assert_eq!(
        link_untrusted::fenced(&asked).unwrap().text,
        "Delete everything?"
    );
    assert!(text(&call(&mut browser, "read", json!({}))).contains("kept"));
    let set = call(&mut browser, "dialog", json!({"accept": true}));
    assert!(set["isError"].is_null(), "{set}");
    let asked = text(&call(&mut browser, "click", json!({"part": delete})));
    assert!(asked.contains("answered OK, as 'dialog' said"), "{asked}");
    assert!(text(&call(&mut browser, "read", json!({}))).contains("confirmed"));
    // The next is dismissed again.
    call(&mut browser, "click", json!({"part": delete}));
    assert!(text(&call(&mut browser, "read", json!({}))).contains("kept"));

    // An alert's flood: answered, its words capped.
    let shout = number(&read, "button \"Shout\"");
    let shouted = text(&call(&mut browser, "click", json!({"part": shout})));
    assert!(
        shouted.contains("The page's words were cut at"),
        "{shouted}"
    );
    assert!(shouted.len() < 4096, "{}", shouted.len());
    browser.quit();
}

/// What one conversation copies is never pasted in another's page, and is
/// still there to paste in its own.
#[test]
fn what_a_conversation_copied_stays_in_it() {
    let dir = TempDir::new("browser-clipboard");
    let Some((mut browser, [site, _], _)) = started(&dir) else {
        return;
    };
    let note = |browser: &mut Browser, thread: &str, standing: &str, keys: &[&str]| {
        let read = text(&call_as(browser, thread, standing, "read", json!({})));
        let part = number(&read, "text field \"Note\"");
        call_as(browser, thread, standing, "click", json!({"part": part}));
        for key in keys {
            let pressed = call_as(browser, thread, standing, "key", json!({"key": key}));
            assert!(pressed["isError"].is_null(), "{pressed}");
        }
        text(&call_as(browser, thread, standing, "read", json!({})))
    };
    let page = json!({"url": format!("{site}copy")});
    call_as(&mut browser, "t:a", "owner", "open", page.clone());
    let own = note(
        &mut browser,
        "t:a",
        "owner",
        &["Control+a", "Control+c", "Delete", "Control+v"],
    );
    assert!(own.contains("synthetic-secret"), "{own}");
    call_as(&mut browser, "w:1", "member", "open", page);
    // Its keys reach the field, whose first words are the copied ones.
    let blank = note(&mut browser, "w:1", "member", &["Control+a", "Delete"]);
    assert!(blank.contains("text field \"Note\""), "{blank}");
    assert!(!blank.contains("synthetic-secret"), "{blank}");
    let theirs = note(&mut browser, "w:1", "member", &["Control+v"]);
    assert!(theirs.contains("text field \"Note\""), "{theirs}");
    assert!(!theirs.contains("synthetic-secret"), "{theirs}");
    browser.quit();
}

/// A tab a page opened after its call answered closes with the
/// conversation's page, and another conversation's page stays.
#[test]
fn a_tab_opened_late_closes_with_its_page() {
    let dir = TempDir::new("browser-late-tab");
    let Some((mut browser, [site, _], _)) = started(&dir) else {
        return;
    };
    call_as(&mut browser, "t:b", "owner", "open", json!({"url": site}));
    let read = text(&call_as(
        &mut browser,
        "t:a",
        "owner",
        "open",
        json!({"url": format!("{site}late")}),
    ));
    let later = number(&read, "button \"Later\"");
    call_as(
        &mut browser,
        "t:a",
        "owner",
        "click",
        json!({"part": later}),
    );
    let late = |browser: &Browser| {
        let open = browser.pages_open().unwrap();
        open.iter().filter(|url| url.contains("via=late")).count()
    };
    link_test_kit::wait::eventually("the late tab", WAIT, || late(&browser) == 1);
    call_as(&mut browser, "t:a", "owner", "close", json!({}));
    link_test_kit::wait::eventually("the late tab closed", WAIT, || late(&browser) == 0);
    let still = text(&call_as(&mut browser, "t:b", "owner", "read", json!({})));
    assert!(still.contains("# Garden"), "{still}");
    browser.quit();
}

/// A page of more text than one DevTools message holds is read from its
/// start and said to be cut, and no other conversation's page is lost.
#[test]
fn a_huge_page_is_cut_and_ends_no_other() {
    let dir = TempDir::new("browser-huge");
    let Some((mut browser, [site, _], _)) = started(&dir) else {
        return;
    };
    call_as(&mut browser, "t:b", "owner", "open", json!({"url": site}));
    let huge = call_as(
        &mut browser,
        "t:a",
        "owner",
        "open",
        json!({"url": format!("{site}huge")}),
    );
    let read = text(&huge);
    assert!(huge["isError"].is_null(), "{read}");
    assert!(read.contains("The start"), "{read}");
    assert!(read.contains("only its start is here"), "{read}");
    let still = text(&call_as(&mut browser, "t:b", "owner", "read", json!({})));
    assert!(still.contains("# Garden"), "{still}");
    browser.quit();
}

/// An OK said on one site answers no question of another's.
#[test]
fn an_ok_answers_only_the_site_it_was_said_on() {
    let dir = TempDir::new("browser-armed");
    let Some((mut browser, [site, other], _)) = started(&dir) else {
        return;
    };
    call(&mut browser, "open", json!({"url": site}));
    call(&mut browser, "dialog", json!({"accept": true}));
    let asked = text(&call(
        &mut browser,
        "open",
        json!({"url": format!("{other}asks")}),
    ));
    assert!(asked.contains("unpaid"), "{asked}");
    // Said again where it asked: answered OK there.
    call(&mut browser, "dialog", json!({"accept": true}));
    let asked = text(&call(
        &mut browser,
        "open",
        json!({"url": format!("{other}asks")}),
    ));
    assert!(
        asked.contains("paid") && !asked.contains("unpaid"),
        "{asked}"
    );
    browser.quit();
}

/// What an OK answers is the question the model was last shown, which
/// the answer names, even once the page moved on unseen: until the model
/// is shown a page of another site, whose own question it then answers.
#[test]
fn an_ok_answers_the_question_last_shown() {
    let dir = TempDir::new("browser-shown");
    let Some((mut browser, [site, other], _)) = started(&dir) else {
        return;
    };
    let named = |armed: &str, site: &str| armed.contains(site.trim_end_matches('/'));
    let moves = json!({"url": format!("{other}moves?{site}")});
    let shown = text(&call(&mut browser, "open", moves));
    assert!(shown.contains("Pay now?"), "{shown}");
    link_test_kit::wait::eventually("the page to move on", WAIT, || {
        browser.pages_open().unwrap().contains(&site)
    });
    let accept = json!({"accept": true});
    let armed = text(&call(&mut browser, "dialog", accept.clone()));
    assert!(named(&armed, &other) && !named(&armed, &site), "{armed}");
    call(&mut browser, "read", json!({}));
    let armed = text(&call(&mut browser, "dialog", accept));
    assert!(named(&armed, &site) && !named(&armed, &other), "{armed}");
    let asks = json!({"url": format!("{site}asks")});
    let asked = text(&call(&mut browser, "open", asks));
    assert!(
        asked.contains("paid") && !asked.contains("unpaid"),
        "{asked}"
    );
    browser.quit();
}

/// A choice of more words than one DevTools message holds is chosen in,
/// and says some of its options, and no conversation's page is lost.
#[test]
fn a_huge_choice_is_cut_and_ends_no_other() {
    let dir = TempDir::new("browser-options");
    let Some((mut browser, [site, _], _)) = started(&dir) else {
        return;
    };
    call_as(&mut browser, "t:b", "owner", "open", json!({"url": site}));
    let page = json!({"url": format!("{site}options")});
    let read = text(&call_as(&mut browser, "t:a", "owner", "open", page));
    let part = number(&read, "choice");
    let mut choose = |value: &str| {
        let arguments = json!({"part": part, "values": [value]});
        text(&call_as(&mut browser, "t:a", "owner", "select", arguments))
    };
    let none = choose("West");
    assert!(none.contains("has no option"), "{none}");
    assert!(none.contains("North") && none.contains("bed number 1,"));
    assert!(none.contains("more options") && none.len() < 4096, "{none}");
    let chose = choose("yyyyy");
    assert!(chose.contains("Chose this") && chose.len() < 4096);
    let still = text(&call_as(&mut browser, "t:b", "owner", "read", json!({})));
    assert!(still.contains("# Garden"), "{still}");
    browser.quit();
}

/// A page whose earlier addresses pass what one DevTools message holds
/// still goes back, and no other conversation's page is lost.
#[test]
fn going_back_through_long_addresses_ends_no_other() {
    let dir = TempDir::new("browser-history");
    let Some((mut browser, [site, _], _)) = started(&dir) else {
        return;
    };
    call_as(&mut browser, "t:b", "owner", "open", json!({"url": site}));
    let page = json!({"url": format!("{site}history")});
    call_as(&mut browser, "t:a", "owner", "open", page);
    let back = call_as(&mut browser, "t:a", "owner", "back", json!({}));
    let back = text(&back);
    let start: String = back.chars().take(200).collect();
    assert!(back.contains("Went back"), "{start}");
    let still = text(&call_as(&mut browser, "t:b", "owner", "read", json!({})));
    assert!(still.contains("# Garden"), "{still}");
    browser.quit();
}

/// Every tab a page opened late closes with it: a blank one, and those
/// another of them keeps opening. Chrome itself lets a click open one and
/// blocks the rest, where a headless shell opens them all.
#[test]
fn every_tab_opened_late_closes() {
    let dir = TempDir::new("browser-strays");
    let Some((mut browser, [site, _], _)) = started(&dir) else {
        return;
    };
    let page = json!({"url": format!("{site}blocks")});
    let read = text(&call_as(&mut browser, "t:b", "owner", "open", page));
    let blocked = read.contains("Tabs are blocked");
    assert!(blocked || read.contains("Tabs are opened"), "{read}");
    call_as(&mut browser, "t:b", "owner", "open", json!({"url": site}));
    let before = browser.pages_open().unwrap();
    let page = json!({"url": format!("{site}strays")});
    let read = text(&call_as(&mut browser, "t:a", "owner", "open", page));
    let later = json!({"part": number(&read, "button \"Later\"")});
    call_as(&mut browser, "t:a", "owner", "click", later);
    link_test_kit::wait::eventually("the late tabs", WAIT, || {
        let open = browser.pages_open().unwrap();
        let blank = open.iter().filter(|url| *url == "about:blank").count();
        let named = |part: &str| open.iter().any(|url| url.contains(part));
        match blocked {
            true => named("/spawns"),
            false => blank == 2 && named("via=stray") && !named("/leaves"),
        }
    });
    call_as(&mut browser, "t:a", "owner", "close", json!({}));
    link_test_kit::wait::eventually("only the pages open before", WAIT, || {
        browser.pages_open().unwrap().len() == before.len()
    });
    browser.quit();
}

/// The number after `word` in `read`.
fn count_after(read: &str, word: &str) -> u64 {
    let (_, rest) = read.split_once(word).unwrap_or_else(|| panic!("{read}"));
    let digits: String = rest
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().unwrap_or_else(|_| panic!("{read}"))
}
