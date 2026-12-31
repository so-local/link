//! What a conversation copies and pastes.

use super::*;

/// Pages that copy without end, one in a frame of another site, never
/// change what another conversation pastes: its own words, or none.
#[test]
fn a_page_copying_on_is_never_pasted_in_another() {
    let dir = TempDir::new("browser-copying");
    let Some((mut browser, [site, _], _)) = started(&dir) else {
        return;
    };
    let mut call = |thread: &str, standing: &str, name: &str, arguments: Value| {
        text(&call_as(&mut browser, thread, standing, name, arguments))
    };
    let key = |key: &str| json!({"key": key});
    for (thread, path) in [("t:a", "loops"), ("t:b", "framed")] {
        let read = call(
            thread,
            "owner",
            "open",
            json!({"url": format!("{site}{path}")}),
        );
        if path == "loops" {
            let part = json!({"part": number(&read, "button \"Copy on\"")});
            call(thread, "owner", "click", part);
        } else {
            // Into the frame, to its button.
            let part = json!({"part": number(&read, "button \"Before\"")});
            call(thread, "owner", "click", part);
            for name in ["Tab", "Enter"] {
                call(thread, "owner", "key", key(name));
            }
        }
        let page = json!({"url": format!("{site}copies")});
        let read = call("w:1", "member", "open", page);
        let field = json!({"part": number(&read, "\"Field\"")});
        call("w:1", "member", "click", field.clone());
        let pasted = call("w:1", "member", "key", key("Control+v"));
        let theirs = call("w:1", "member", "read", json!({}));
        assert!(!theirs.contains("synthetic-secret"), "{path}: {theirs}");
        assert!(pasted.contains("Nothing was pasted"), "{path}: {pasted}");
        call(
            "w:1",
            "member",
            "type",
            json!({"part": number(&theirs, "\"Field\""), "text": "own words"}),
        );
        for name in ["Control+a", "Control+x"] {
            call("w:1", "member", "key", key(name));
        }
        call("w:1", "member", "key", key("Control+v"));
        let theirs = call("w:1", "member", "read", json!({}));
        assert!(theirs.contains("own words"), "{path}: {theirs}");
        assert!(!theirs.contains("synthetic-secret"), "{path}: {theirs}");
        let copying = call(thread, "owner", "read", json!({}));
        assert!(count_after(&copying, "copied") > 0, "{path}: {copying}");
        call("w:1", "member", "close", json!({}));
    }
    browser.quit();
}

/// What a page copies in each way a page can is what its conversation
/// pastes, as text, in a field or where the page takes a paste itself,
/// and it's still there after another conversation used the browser. What
/// can't be pasted is said.
#[test]
fn each_way_a_page_copies_is_pasted() {
    let dir = TempDir::new("browser-copies");
    let Some((mut browser, [site, _], _)) = started(&dir) else {
        return;
    };
    let mut call = |thread: &str, name: &str, arguments: Value| {
        text(&call_as(&mut browser, thread, "owner", name, arguments))
    };
    let page = json!({"url": format!("{site}copies")});
    let read = call("t:a", "open", page.clone());
    let part = |name: &str| json!({"part": number(&read, &format!("\"{name}\""))});
    let paste = json!({"key": "Control+v"});
    let other = call("t:b", "open", page);
    let elsewhere = json!({"part": number(&other, "\"Writes\"")});
    for (button, copied) in [
        ("Writes", "by writing"),
        ("Item", "by item"),
        ("Selects", "by selecting"),
        ("Sets", "by event"),
    ] {
        let said = call("t:a", "click", part(button));
        let count = format!("Copied {} characters", copied.len());
        assert!(said.contains(&count), "{button}: {said}");
        call("t:b", "click", elsewhere.clone());
        call("t:a", "click", part("Editor"));
        call("t:a", "key", paste.clone());
        let read = call("t:a", "read", json!({}));
        assert!(
            read.contains(&format!("Took editor {copied}")),
            "{button}: {read}"
        );
        call(
            "t:a",
            "type",
            json!({"part": part("Field")["part"], "text": "in "}),
        );
        call("t:a", "key", paste.clone());
        let read = call("t:a", "read", json!({}));
        assert!(read.contains(&format!("in {copied}")), "{button}: {read}");
    }
    for (button, why) in [("Picture", "no text in it"), ("Much", "too many to keep")] {
        let said = call("t:a", "click", part(button));
        assert!(said.contains(why), "{button}: {said}");
        let pasted = call("t:a", "key", paste.clone());
        assert!(pasted.contains("Nothing was pasted"), "{button}: {pasted}");
    }
    let said = call("t:a", "key", json!({"key": "Control+c"}));
    assert!(said.contains("Copied nothing"), "{said}");
    call("t:a", "click", part("Reads"));
    let read = call("t:a", "read", json!({}));
    assert!(read.contains("Took refused"), "{read}");
    browser.quit();
}

/// A copy whose click also opens a tab or another page is kept, and one
/// whose text can't be had is said, never what was copied before pasted in
/// its place. A click that copies nothing and goes elsewhere leaves what
/// was copied.
#[test]
fn a_copy_then_another_page_is_pasted() {
    let dir = TempDir::new("browser-copy-leave");
    let Some((mut browser, [site, _], _)) = started(&dir) else {
        return;
    };
    let mut call = |name: &str, arguments: Value| {
        text(&call_as(&mut browser, "t:a", "owner", name, arguments))
    };
    for (button, pasted) in [
        ("Opens", Some("then a tab")),
        ("Moves", Some("then a page")),
        ("Follows", Some("before")),
        ("Slow", None),
        ("Slow and moves", None),
    ] {
        let page = json!({"url": format!("{site}leaving")});
        let read = call("open", page.clone());
        let part = |name: &str| json!({"part": number(&read, &format!("\"{name}\""))});
        call("click", part("Before"));
        let said = call("click", part(button));
        let read = call("open", page);
        let field = json!({"part": number(&read, "\"Field\"")});
        call("click", field);
        let key = call("key", json!({"key": "Control+v"}));
        let read = call("read", json!({}));
        match pasted {
            Some(text) => assert!(
                read.contains(&format!("\"Field\" = \"{text}\"")),
                "{button}: {said}\n{key}\n{read}"
            ),
            None => {
                assert!(said.contains("couldn't be had"), "{button}: {said}");
                assert!(key.contains("Nothing was pasted"), "{button}: {key}");
            }
        }
    }
    browser.quit();
}

/// A page can't answer for the watch past its limit, keep the watch's
/// functions where the watch fails, or give a password it selects.
#[test]
fn a_page_works_against_the_watch_in_vain() {
    let dir = TempDir::new("browser-copy-against");
    let Some((mut browser, [site, _], _)) = started(&dir) else {
        return;
    };
    let mut click = |page: &str, button: &str| {
        let mut call = |name: &str, arguments: Value| {
            text(&call_as(&mut browser, "t:a", "owner", name, arguments))
        };
        let read = call("open", json!({"url": format!("{site}{page}")}));
        let part = json!({"part": number(&read, &format!("\"{button}\""))});
        let said = call("click", part);
        (said, call("read", json!({})))
    };
    let (said, _) = click("chooses", "Copies");
    assert!(
        said.contains("Copied 1 characters") || said.contains("too many to keep"),
        "{said}"
    );
    let (_, read) = click("frozen", "Looks");
    assert!(read.contains("It is its own"), "{read}");
    let (said, _) = click("leaving", "Secret");
    assert!(!said.contains(" characters, as plain text"), "{said}");
    browser.quit();
}

/// A paste is said only where it went: typed in another site's frame that
/// has the focus, and nowhere with no field focused.
#[test]
fn a_paste_goes_where_the_focus_is() {
    let dir = TempDir::new("browser-paste-focus");
    let Some((mut browser, [site, _], _)) = started(&dir) else {
        return;
    };
    let mut call = |name: &str, arguments: Value| {
        text(&call_as(&mut browser, "t:a", "owner", name, arguments))
    };
    let read = call("open", json!({"url": format!("{site}around")}));
    let copies = json!({"part": number(&read, "\"Copies\"")});
    call("click", copies);
    let paste = json!({"key": "Control+v"});
    let nowhere = call("key", paste.clone());
    assert!(nowhere.contains("Nothing was pasted"), "{nowhere}");
    call("key", json!({"key": "Tab"}));
    let said = call("key", paste);
    assert!(said.contains("another site's frame"), "{said}");
    link_test_kit::wait::eventually("the frame's words", WAIT, || {
        call("read", json!({})).contains("Frame took into a frame")
    });
    browser.quit();
}

/// A frame of the same site at another address, which the page can't
/// reach, can't say the page copied something as a click leaves it.
#[test]
fn a_frame_cant_say_what_its_page_copied() {
    let dir = TempDir::new("browser-copy-forged");
    let Some((mut browser, [site, second], _)) = started(&dir) else {
        return;
    };
    let mut call = |name: &str, arguments: Value| {
        text(&call_as(&mut browser, "t:a", "owner", name, arguments))
    };
    let page = json!({"url": format!("{site}near#{second}forges")});
    let read = call("open", page);
    let said = call("click", json!({"part": number(&read, "\"Leaves\"")}));
    assert!(!said.contains("Copied"), "{said}");
    let read = call("read", json!({}));
    assert!(read.contains("/planted"), "{read}");
    browser.quit();
}

/// A watch the page never heard the end of puts the page back itself.
#[test]
fn a_watch_undoes_itself_in_time() {
    let dir = TempDir::new("browser-copy-watched");
    let Some((mut browser, [site, _], _)) = started(&dir) else {
        return;
    };
    let page = json!({"url": format!("{site}watched")});
    call(&mut browser, "open", page);
    link_test_kit::wait::eventually("the page put back", WAIT, || {
        text(&call(&mut browser, "read", json!({}))).contains("Watched false then true")
    });
    browser.quit();
}
