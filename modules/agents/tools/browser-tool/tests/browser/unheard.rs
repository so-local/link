//! A browser that takes no pointer or key for a page, as Chromium does
//! while a dialog of its own is open over it: one no page can close and no
//! screenshot shows.

use super::*;

/// The Chromium that shows such dialogs: Playwright's whole one where it's
/// installed, as its headless shell shows none, else the one every test
/// uses.
fn whole_chromium() -> Option<PathBuf> {
    let whole = std::env::var_os("PLAYWRIGHT_BROWSERS_PATH")
        .into_iter()
        .filter_map(|folder| std::fs::read_dir(folder).ok())
        .flat_map(|folder| folder.flatten())
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("chromium-"))
        .flat_map(|entry| {
            // A container may keep the engine beside a launcher of its own.
            ["", "real/"].map(|at| entry.path().join(format!("{at}chrome-linux64/chrome")))
        })
        .find(|program| {
            let mut start = [0u8; 4];
            std::fs::File::open(program)
                .and_then(|mut file| file.read_exact(&mut start))
                .is_ok_and(|()| start == *b"\x7fELF")
        });
    whole.or_else(chromium)
}

/// Each click, typing, choice and key still does what a person's would, on
/// the page as it is and opened again, and what covers a part keeps its
/// click.
#[test]
fn a_dialog_of_the_browsers_own_keeps_no_click_from_a_page() {
    let dir = TempDir::new("browser-unheard");
    let Some((mut browser, [site, _], _)) = started_as(&dir, whole_chromium) else {
        return;
    };
    let page = json!({"url": format!("{site}deafens")});
    let read = text(&call(&mut browser, "open", page.clone()));
    let part = |label: &str| number(&read, label);
    let mut does = |name: &str, arguments: Value| text(&call(&mut browser, name, arguments));
    let did = |read: &str| {
        let at = read.find("Did ").unwrap();
        read[at..].lines().next().unwrap().to_string()
    };
    does("click", json!({"part": part("\"Opens a program\"")}));

    let clicked = does("click", json!({"part": part("\"Plain\"")}));
    assert!(clicked.starts_with("Clicked ["), "{clicked}");
    for label in ["\"Both\"", "checkbox Agree", "\"Asks\""] {
        let clicked = does("click", json!({"part": part(label)}));
        assert!(clicked.starts_with("Clicked ["), "{label}: {clicked}");
    }
    let under = does("click", json!({"part": part("\"Under\"")}));
    assert!(under.contains("is under another part"), "{under}");
    let keyed = does(
        "type",
        json!({"part": part("\"Enters\""), "text": "a", "submit": true}),
    );
    assert!(keyed.starts_with("Typed into ["), "{keyed}");
    let now = does("read", json!({}));
    assert_eq!(
        did(&now),
        "Did plain, down, up, agreed true, unsure, key Enter",
        "{now}"
    );
    let scrolled = does("scroll", json!({}));
    assert!(scrolled.contains("pixels down"), "{scrolled}");

    // Opened again, it takes them as ever.
    let again = does("open", page.clone());
    let plain = does("click", json!({"part": number(&again, "\"Plain\"")}));
    assert!(plain.starts_with("Clicked ["), "{plain}");
    assert!(!plain.contains("dialog of its own"), "{plain}");
    does(
        "click",
        json!({"part": number(&again, "\"Opens a program\"")}),
    );
    does(
        "select",
        json!({"part": number(&again, "choice \"bed\""), "values": ["South"]}),
    );
    let sent = does(
        "type",
        json!({"part": number(&again, "\"Plant\""), "text": "basil", "submit": true}),
    );
    assert!(sent.contains("/planted?plant=basil&bed=s"), "{sent}");
    browser.quit();
}

/// A click made from inside the page is held to what any click is: the
/// part it began on, named and on top as the press comes, wherever in the
/// page's own looks between a script changes that.
#[test]
fn a_click_from_inside_lands_on_what_was_asked_or_nothing() {
    let dir = TempDir::new("browser-unheard-inside");
    let Some((mut browser, [site, _], _)) = started_as(&dir, whole_chromium) else {
        return;
    };
    // Each time a click asks what listens to the part, in turn: the last,
    // on a page not known to hear nothing, is the seventh.
    let (mut renamed, mut covered) = (0, 0);
    for at in [1, 4, 7] {
        for (label, count) in [("\"Cancel\"", &mut renamed), ("\"Covers\"", &mut covered)] {
            // A tab of its own each time, with no dialog over it yet.
            call(&mut browser, "close", json!({}));
            let page = json!({"url": format!("{site}deafens?at={at}")});
            let read = text(&call(&mut browser, "open", page));
            let mut click = |label: &str| {
                let part = json!({"part": number(&read, label)});
                text(&call(&mut browser, "click", part))
            };
            click("\"Opens a program\"");
            let clicked = click(label);
            let now = text(&call(&mut browser, "read", json!({})));
            assert!(
                !now.contains("Did Pay") && !now.contains("Did under veil"),
                "{at}: {clicked} {now}"
            );
            if clicked.contains("changed as the pointer came")
                || clicked.contains("is under another part")
            {
                *count += 1;
            }
        }
    }
    assert_eq!((renamed, covered), (3, 3));
    let page = json!({"url": format!("{site}deafens")});
    let read = text(&call(&mut browser, "open", page));
    let mut does = |name: &str, label: &str| {
        let part = match name {
            "click" => json!({"part": number(&read, label)}),
            "key" => json!({"key": label}),
            _ => json!({"part": number(&read, label), "text": "x", "submit": true}),
        };
        text(&call(&mut browser, name, part))
    };
    does("click", "\"Opens a program\"");
    for label in ["\"Framed\"", "\"Harbour\""] {
        let clicked = does("click", label);
        assert!(clicked.starts_with("Clicked ["), "{label}: {clicked}");
    }
    let ended = does("click", "\"Ends\"");
    assert!(ended.contains("had put another part"), "{ended}");
    does("type", "\"First\"");
    does("type", "\"Only\"");
    for label in ["\"Delete\"", "\"Counts\""] {
        does("click", label);
        does("key", "Enter");
    }
    let now = text(&call(&mut browser, "read", json!({})));
    assert!(
        now.contains(
            "Did framed, harbour, one sent, sent by Delete, sent by Delete, counted, counted"
        ),
        "{now}"
    );
    browser.quit();
}

/// A key a frame inside a component heard is sent once, though no window
/// above the frame hears it or the pointer over it.
#[test]
fn a_component_that_is_all_a_frame_hears_enter_once() {
    let dir = TempDir::new("browser-unheard-component");
    let Some((mut browser, [site, _], _)) = started(&dir) else {
        return;
    };
    for mode in ["open", "closed"] {
        let page = json!({"url": format!("{site}component?{mode}")});
        call(&mut browser, "open", page);
        for key in ["Enter", "ArrowDown"] {
            let pressed = text(&call(&mut browser, "key", json!({"key": key})));
            assert!(pressed.starts_with("Pressed "), "{mode} {key}: {pressed}");
            assert!(
                !pressed.contains("dialog of the browser's own"),
                "{pressed}"
            );
        }
        let read = text(&call(&mut browser, "read", json!({})));
        assert!(read.contains("# Sent 1"), "{mode}: {read}");
    }
    browser.quit();
}
