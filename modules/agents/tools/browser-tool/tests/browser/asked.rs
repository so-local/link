//! A click or typing its owner is asked about first.

use super::*;

/// What a click or typing would do is said by its part's name, quoted, and
/// its site, and once allowed it's done only to that very part: one put in
/// its place since, named the same, isn't clicked.
#[test]
fn a_click_is_what_was_asked_about_or_nothing() {
    let dir = TempDir::new("browser-asked");
    let Some((mut browser, [site, _], _)) = started(&dir) else {
        return;
    };
    let ask = |browser: &mut Browser, method: &str, name: &str, arguments: Value, asked: Value| {
        let message = json!({"jsonrpc": "2.0", "id": 1, "method": method,
            "params": {"name": name, "arguments": arguments,
                "_meta": {"link.local/thread": "t:a", "link.local/standing": "owner",
                    "link.local/asked": asked}}});
        mcp::answer(browser, &message.to_string()).unwrap()
    };
    let describe = "link.local/describe";
    let page = json!({"url": format!("{site}swaps")});
    let read = text(&call_as(&mut browser, "t:a", "owner", "open", page));
    let delete = json!({"part": number(&read, "button \"Delete")});
    let said = ask(&mut browser, describe, "click", delete.clone(), Value::Null);
    let origin = site.trim_end_matches('/');
    assert_eq!(
        said["result"]["words"],
        format!("On {origin}, click the button the page calls \"Delete \\\"all\\\"\"."),
        "{said}"
    );
    let first = said["result"]["asked"].clone();
    let done = ask(
        &mut browser,
        "tools/call",
        "click",
        delete.clone(),
        first.clone(),
    );
    assert!(done["result"]["isError"].is_null(), "{done}");
    let read = text(&call_as(&mut browser, "t:a", "owner", "read", json!({})));
    assert!(read.contains("Did first"), "{read}");
    let field = json!({"part": number(&read, "\"Card\""), "text": "1", "submit": true});
    let said = ask(&mut browser, describe, "type", field, Value::Null);
    let words = said["result"]["words"].as_str().unwrap();
    assert!(
        words.ends_with(", type into the text field the page calls \"Card\", then press Enter."),
        "{words}"
    );
    let swap = json!({"part": number(&read, "\"Swap\"")});
    call_as(&mut browser, "t:a", "owner", "click", swap);
    let gone = ask(&mut browser, describe, "click", delete.clone(), Value::Null);
    assert!(
        gone["error"]["message"]
            .as_str()
            .unwrap()
            .contains("there's no"),
        "{gone}"
    );
    let read = text(&call_as(&mut browser, "t:a", "owner", "read", json!({})));
    assert_eq!(json!({"part": number(&read, "button \"Delete")}), delete);
    let done = ask(&mut browser, "tools/call", "click", delete, first);
    assert_eq!(done["result"]["isError"], true, "{done}");
    assert!(
        text(&done["result"]).contains("changed since your owner was asked"),
        "{done}"
    );
    let read = text(&call_as(&mut browser, "t:a", "owner", "read", json!({})));
    assert!(read.contains("Did first"), "{read}");
    browser.quit();
}

/// A click lands on the part it names, never on one inside it, another
/// site's frame there, or what comes under the pointer: at another point
/// of the part where there's one, and else not at all.
#[test]
fn a_click_lands_on_its_part_or_nothing() {
    let dir = TempDir::new("browser-nested");
    let Some((mut browser, [site, _], _)) = started(&dir) else {
        return;
    };
    let page = json!({"url": format!("{site}nested")});
    for (name, did, why) in [
        ("Middle", "open", ""),
        ("Whole", "nothing", "] button \"Delete all\""),
        ("Frame", "open", ""),
        ("Framed", "nothing", "another site"),
        ("Comes", "nothing", "] button \"Delete late\""),
        ("I agree", "agreed", ""),
    ] {
        let read = text(&call(&mut browser, "open", page.clone()));
        let part = number(&read, name);
        let clicked = call(&mut browser, "click", json!({"part": part}));
        let said = text(&clicked);
        assert_eq!(
            clicked["isError"] == true,
            !why.is_empty(),
            "{name}: {said}"
        );
        assert!(said.contains(why), "{name}: {said}");
        // A frame's word of a click comes a moment after it.
        call(&mut browser, "scroll", json!({}));
        let read = text(&call(&mut browser, "read", json!({})));
        assert!(
            read.contains(&format!("Did {did}")),
            "{name}: {said}\n{read}"
        );
    }
    browser.quit();
}

/// A click is the part's however it's laid out: over two lines, in a label
/// or a row, in a frame that's scaled or padded, or far down a page that
/// scrolls slowly. What a closed shadow root hides is found, and what's
/// refused names a part that can be clicked.
#[test]
fn a_click_finds_its_part_however_its_laid_out() {
    let dir = TempDir::new("browser-placed");
    let Some((mut browser, [site, _], _)) = started(&dir) else {
        return;
    };
    let page = json!({"url": format!("{site}placed")});
    let mut wrong = Vec::new();
    for (part, did, why) in [
        ("link \"set terms", "terms", ""),
        ("checkbox Ticks", "ticked", ""),
        ("link \"how gardens", "wraps", ""),
        ("button \"Row\"", "row", ""),
        ("button \"Read scaled\"", "read scaled", ""),
        ("button \"Delete scaled\"", "delete scaled", ""),
        ("button \"Read padded\"", "read padded", ""),
        ("button \"Delete padded\"", "delete padded", ""),
        ("button \"Far\"", "far", ""),
        ("button \"Closed\"", "nothing", "] button \"hidden\""),
        ("button \"Foreign\"", "nothing", "another site"),
        ("button \"Component\"", "component", ""),
        ("button \"one\"", "one", ""),
        ("button \"two\"", "two", ""),
        ("button \"Labels\"", "nothing", "] checkbox Keeps"),
        ("link \"Through\"", "nothing", "takes no click"),
        ("link \"Image\"", "image", ""),
        ("checkbox Unseen", "unseen", ""),
        ("checkbox Away", "nothing", "] button \"Elsewhere\""),
    ] {
        let read = text(&call(&mut browser, "open", page.clone()));
        if !read.contains(part) {
            wrong.push(format!("{part}: not in {read}"));
            continue;
        }
        let clicked = call(&mut browser, "click", json!({"part": number(&read, part)}));
        let said = text(&clicked);
        // A frame's word of a click comes a moment after it.
        call(&mut browser, "scroll", json!({}));
        let read = text(&call(&mut browser, "read", json!({})));
        let done = read
            .split("Did ")
            .nth(1)
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .trim();
        // A row's own handler hears a click inside it too.
        let done = done.trim_end_matches(", row").trim_start_matches("outer, ");
        if done != did || (clicked["isError"] == true) == why.is_empty() || !said.contains(why) {
            wrong.push(format!("{part}: did {done}, not {did}; said {said}"));
        }
        // What a refusal names can be clicked as it says.
        if why.starts_with(']') && said.contains(why) {
            let read = text(&call(&mut browser, "open", page.clone()));
            let refused = call(&mut browser, "click", json!({"part": number(&read, part)}));
            let named = json!({"part": number(&text(&refused), &why[2..])});
            let clicked = call(&mut browser, "click", named);
            if clicked["isError"] == true {
                wrong.push(format!("{part}: then {}", text(&clicked)));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    browser.quit();
}

/// A click presses the part it names as it's named, wherever the page puts
/// another under it: renamed as it scrolls or the pointer comes, or holding
/// what a script alone listens to, a slot draws or an image map marks. What
/// a refusal names is clicked by its number.
#[test]
fn a_click_presses_only_what_it_named() {
    let dir = TempDir::new("browser-clicks");
    let Some((mut browser, [site, _], _)) = started(&dir) else {
        return;
    };
    let mut wrong = Vec::new();
    // What's clicked, what that does, and, where it's refused, why and what
    // clicking the part the refusal names does.
    for (part, did, why, then) in [
        (
            "button \"Delete item 19\"",
            "nothing",
            "button \"Delete item",
            "",
        ),
        (
            "button \"Following\"",
            "nothing",
            "button \"Unfollow\"",
            "Unfollow",
        ),
        ("button \"Report", "report", "", ""),
        ("link \"Open\"", "nothing", "] button", "drawn, open"),
        (
            "button \"Read\"",
            "nothing",
            "] button \"Delete\"",
            "deleted",
        ),
        ("button \"Shut\"", "nothing", "hidden in a component", ""),
        (
            "button \"Worded\"",
            "nothing",
            "] button \"Delete\"",
            "deleted",
        ),
        ("button \"Save\"", "nothing", "] button", "deleted"),
        ("link \"Map\"", "map", "", ""),
        ("link \"Harbour\"", "harbour", "", ""),
        ("checkbox Terms", "terms", "", ""),
        ("checkbox News", "news", "", ""),
        ("button \"Choose\"", "chosen", "", ""),
        ("#dialog button \"Following\"", "nothing", "dialog", ""),
        ("button \"Under form\"", "nothing", "Veil", ""),
        (
            "button \"Cancel\"",
            "nothing",
            "button \"Delete everything\"",
            "",
        ),
        ("button \"Hold\"", "kept", "", ""),
        ("button \"Press\"", "pressed", "", ""),
        (
            "button \"Around\"",
            "nothing",
            "] link",
            "around, drawn link",
        ),
        ("button \"Passed\"", "nothing", "hidden in a component", ""),
        ("button \"Send\"", "nothing", "Curtain", ""),
        ("button \"In form\"", "in form", "", ""),
        ("button \"Deep\"", "nothing", "hidden in a component", ""),
        ("button \"Heard\"", "nothing", "] button", "drawn"),
        ("button \"Rooted\"", "rooted", "", ""),
        ("button \"Nested\"", "nothing", "] button", "inner"),
    ] {
        let (hash, label) = match part.strip_prefix("#dialog ") {
            Some(label) => ("#dialog", label),
            None => ("", part),
        };
        // Another page first: one with only a new hash isn't loaded anew.
        call(&mut browser, "open", json!({"url": format!("{site}named")}));
        let page = json!({"url": format!("{site}clicks{hash}")});
        let read = text(&call(&mut browser, "open", page));
        if !read.contains(label) {
            wrong.push(format!("{part}: not in {read}"));
            continue;
        }
        let done = |browser: &mut Browser| {
            let read = text(&call(browser, "read", json!({})));
            let done = read.split("Did ").nth(1).and_then(|did| did.lines().next());
            done.map_or(read.clone(), |did| did.trim().to_string())
        };
        let n = number(&read, label);
        let clicked = call(&mut browser, "click", json!({"part": n}));
        let said = text(&clicked);
        let named = said
            .split("] ")
            .next()
            .and_then(|_| said.rsplit_once(why.trim_start_matches(']')))
            .and_then(|(before, _)| before.rsplit_once('['))
            .and_then(|(_, n)| n.trim().trim_end_matches(']').parse::<u64>().ok());
        let refused = clicked["isError"] == true;
        if !then.is_empty() && refused {
            // Its number is this read's, so it's clicked before another.
            let again = json!({"part": named.unwrap_or(n)});
            let again = call(&mut browser, "click", again);
            let did = done(&mut browser);
            if did != then {
                wrong.push(format!("{part}: {said}\nthen did {did}, {}", text(&again)));
            }
            continue;
        }
        let was = done(&mut browser);
        if was != did || refused == why.is_empty() || !said.contains(why) {
            wrong.push(format!("{part}: did {was}, not {did}; said {said}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    browser.quit();
}

/// A choice and a text box are asked about by their labels, or by what
/// the page calls them in its form.
#[test]
fn a_labelled_part_is_asked_about_by_its_label() {
    let dir = TempDir::new("browser-named");
    let Some((mut browser, [site, _], _)) = started(&dir) else {
        return;
    };
    let page = json!({"url": format!("{site}named")});
    call(&mut browser, "open", page);
    for (part, name) in [(1, "Plant"), (2, "Notes here"), (3, "bed")] {
        let message = json!({"jsonrpc": "2.0", "id": 1, "method": "link.local/describe",
            "params": {"name": "click", "arguments": {"part": part},
                "_meta": {"link.local/thread": "test"}}});
        let said = mcp::answer(&mut browser, &message.to_string()).unwrap();
        let words = said["result"]["words"].as_str().unwrap();
        assert!(words.ends_with(&format!("calls \"{name}\".")), "{words}");
    }
    browser.quit();
}
