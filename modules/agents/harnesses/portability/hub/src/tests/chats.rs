//! The chats a personal adapter lists, and going on with one.

use super::continuity::{history, personal};
use super::*;
use link_harness_contract::asp::forms::{By, Message};
use link_harness_contract::harness::continuation::PREAMBLE;

fn chats(dir: &std::path::Path) -> Chats {
    Chats::at(dir, "example", dir.join("sessions.json"), &dir.join("data")).unwrap()
}

async fn imported(hub: &Arc<Hub>, threads: &[&str]) {
    hub.import(asp::State {
        sessions: Some(threads.iter().map(|thread| history(thread)).collect()),
        ..Default::default()
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn a_carried_conversation_is_listed_as_a_chat_and_goes_on() {
    let dir = temp("hub-chats-carried");
    let asked = Asked::default();
    let hub = personal(&dir, &asked, "example");
    imported(&hub, &["native:openclaw:abc", "telegram:42"]).await;

    let listed = serde_json::to_value(chats(&dir).list().unwrap()).unwrap();
    let listed = listed["chats"].as_array().unwrap();
    assert_eq!(
        listed.len(),
        1,
        "a connection's thread is listed: {listed:?}"
    );
    let id = listed[0]["id"].as_str().unwrap().to_string();
    assert!(link_connection_contract::is_chat(&id), "{id}");
    assert_eq!(
        listed[0]["opening"],
        "Prepare the delivery. We decided on blue."
    );

    let at = served(hub.clone()).await;
    let (heard, ended) = say(&at, &id, "Go on", Said::default()).await;
    ended.unwrap();
    assert!(heard.sessions.iter().all(|s| *s == id), "{heard:?}");
    let prompts = asked.lock().unwrap().join("\n");
    assert!(prompts.contains("green replaces blue"), "{prompts}");

    let shown = serde_json::to_value(chats(&dir).history(&id).unwrap()).unwrap();
    let said: Vec<&str> = (shown["messages"].as_array().unwrap().iter())
        .map(|message| message["text"].as_str().unwrap())
        .collect();
    assert_eq!(said[0], "Prepare the delivery. We decided on blue.");
    assert_eq!(said[3], "Go on", "{said:?}");
    assert!(said[4].starts_with("echo: "), "{said:?}");
    assert!(chats(&dir).text(&id).unwrap().contains("You: Go on"));
    assert!(chats(&dir).text("telegram:42").unwrap().contains("blue"));
    // Stored under its own name, which an export carries.
    let state = exported_whole(&hub, vec![asp::Kind::Sessions])
        .await
        .unwrap()
        .state;
    let names: Vec<String> = (state.sessions.unwrap().iter())
        .map(|session| session.session_id.0.to_string())
        .collect();
    assert!(
        names.contains(&"native:openclaw:abc".to_string()),
        "{names:?}"
    );
    assert!(!names.contains(&id), "{names:?}");
}

#[tokio::test]
async fn a_created_chat_is_kept_and_takes_a_message() {
    let dir = temp("hub-chats-created");
    let asked = Asked::default();
    let hub = personal(&dir, &asked, "example");
    assert!(chats(&dir).create(Some("  ")).is_err());
    let created = chats(&dir).create(Some("Reading list")).unwrap();
    let id = created.id.to_string();
    let listed = serde_json::to_value(chats(&dir).list().unwrap()).unwrap();
    assert_eq!(listed["chats"][0]["id"], id.as_str());
    assert_eq!(listed["chats"][0]["title"], "Reading list");
    assert!(chats(&dir).history(&id).unwrap().messages.is_empty());

    let at = served(hub).await;
    say(&at, &id, "A novel", Said::default()).await.1.unwrap();
    let listed = serde_json::to_value(chats(&dir).list().unwrap()).unwrap();
    assert_eq!(listed["chats"].as_array().unwrap().len(), 1, "{listed}");
    assert_eq!(listed["chats"][0]["title"], "Reading list");
    assert_eq!(listed["chats"][0]["opening"], "A novel");
    assert!(chats(&dir).history("chat:aaaaaaaaaaaa").is_err());
}

/// Where a harness's sessions are bound, `thread` to `native`.
fn bound(dir: &std::path::Path, thread: &str, native: &str) -> std::path::PathBuf {
    let file = dir.join("threads.json");
    let kept = serde_json::json!({"threads": {thread: native}, "schema": 1});
    std::fs::write(&file, kept.to_string()).unwrap();
    file
}

/// The harness's own record of session `id`: what each side said.
fn native(id: &str, said: &[(By, &str)]) -> asp::State {
    let messages: Vec<Message> = said
        .iter()
        .map(|(by, text)| Message {
            by: *by,
            text: (*text).into(),
        })
        .collect();
    asp::State {
        sessions: Some(vec![asp::forms::Session::of_messages(
            id.to_string().into(),
            None,
            &messages,
        )]),
        ..Default::default()
    }
}

/// The session Link started to go on with a chat is that chat, however the
/// harness records it: the history Link gave it, and what the harness adds
/// with it, make no second one. What is said there outside Link joins it.
#[test]
fn a_session_link_seeded_is_its_chat_and_no_other() {
    let dir = temp("hub-seeded-session");
    let sessions = bound(&dir, "chat:mainmainmain", "native-1");
    let export = |said: &[(By, &str)]| {
        crate::export_personal(&dir, "example", sessions.clone(), native("native-1", said))
            .unwrap()
            .sessions
            .unwrap()
    };
    export(&[(By::User, "first thing"), (By::Agent, "a reply")]);

    let seed = format!("{PREAMBLE}[]\nfirst thing");
    let mut said = vec![(By::User, seed.as_str()), (By::Agent, "a reply")];
    let chats = export(&said);
    assert_eq!(chats.len(), 1, "{chats:?}");
    assert_eq!(&*chats[0].session_id.0, "chat:mainmainmain");
    assert_eq!(chats[0].messages().len(), 2);

    said.extend([(By::User, "said outside Link"), (By::Agent, "answered")]);
    let chats = export(&said);
    assert_eq!(chats.len(), 1, "{chats:?}");
    let texts: Vec<String> = chats[0].messages().into_iter().map(|m| m.text).collect();
    assert_eq!(
        texts,
        ["first thing", "a reply", "said outside Link", "answered"]
    );
    assert_eq!(export(&said)[0].messages().len(), 4, "added once");
}

/// What one chat holds once its harness's own session, begun with the
/// history Link gave it, is taken in twice: each chat's texts. A `|` parts
/// the pieces of one message.
fn after_a_switch(name: &str, kept: &[&str], native_said: &[&str]) -> Vec<Vec<String>> {
    fn turns<'a>(texts: &[&'a str]) -> Vec<(By, &'a str)> {
        let by = [By::User, By::Agent].into_iter().cycle();
        let said = by.zip(texts.iter().copied());
        said.flat_map(|(by, text)| text.split('|').map(move |piece| (by, piece)))
            .collect()
    }
    let dir = temp(name);
    let sessions = bound(&dir, "chat:mainmainmain", "native-1");
    let export = |said: &[(By, &str)]| -> Vec<Vec<String>> {
        crate::export_personal(&dir, "example", sessions.clone(), native("native-1", said))
            .unwrap()
            .sessions
            .unwrap()
            .iter()
            .map(|chat| chat.messages().into_iter().map(|m| m.text).collect())
            .collect()
    };
    export(&turns(kept));
    let first = export(&turns(native_said));
    assert_eq!(export(&turns(native_said)), first, "taken in once");
    first
}

pub(super) fn seeded(message: &str) -> String {
    format!(
        "{PREAMBLE}[]\n[0 of 0 updates omitted here; the complete archive is retained.]{message}"
    )
}

/// What was said in the harness's own session since is found by its place,
/// so words said before are no reason to leave a turn out.
#[test]
fn what_is_said_again_after_a_switch_is_kept() {
    let kept = ["first", "sure?", "yes", "done"];
    let seed = seeded("first");
    let since = ["delete the old one", "sure?", "yes", "deleted"];
    let native = [&[seed.as_str(), "sure?", "yes", "done"][..], &since].concat();
    let chats = after_a_switch("hub-said-again", &kept, &native);
    assert_eq!(chats, [[&kept[..], &since].concat()]);
}

/// An answer that never reached Link's history is taken from the harness's.
#[test]
fn an_answer_only_the_harness_kept_is_taken() {
    let seed = seeded("first");
    let chats = after_a_switch(
        "hub-answer-kept",
        &["first", "a reply", "and now?"],
        &[&seed, "a reply", "and now?", "it's done", "thanks", "sure"],
    );
    let whole = [
        "first",
        "a reply",
        "and now?",
        "it's done",
        "thanks",
        "sure",
    ];
    assert_eq!(chats, [whole]);
}

/// What the harness or Link puts in front of a message makes it no other,
/// nor does how its parts are joined.
#[test]
fn a_message_its_harness_kept_a_little_differently_is_the_same() {
    let kept = ["first\n", "a reply", "next thing", "ok", "and more", "fine"];
    let seed = format!("[12:00] {}", seeded("first"));
    let cut = "(from Link: a message before this one got no answer. Whether anything was done for \
               it is unknown. Check before doing it again.)";
    let after_a_cut = format!("{cut}and more");
    let native = [
        &seed,
        "a reply",
        "[12:00] next thing",
        "ok",
        &after_a_cut,
        "fine",
    ];
    let chats = after_a_switch("hub-kept-differently", &kept, &native);
    assert_eq!(chats, [kept]);
}

/// Link's own words come as pieces of their own, and what the agent
/// remembers comes again once it changed.
#[test]
fn what_link_gives_with_a_message_is_no_message() {
    let kept = ["first", "a reply", "next thing", "ok", "more", "fine"];
    let seed = seeded("|(from Link: Check before doing it again.)|first");
    let remembers = format!("{PREAMBLE}[]\n|next thing");
    let native = [
        &seed, "a reply", &remembers, "ok", "more", "fine", "new", "yes",
    ];
    let chats = after_a_switch("hub-given-with", &kept, &native);
    assert_eq!(chats, [[&kept[..], &["new", "yes"]].concat()]);
}

/// Where the two can't be lined up, the harness's session is a chat beside
/// it: no turn of either is lost.
#[test]
fn a_session_that_can_not_be_lined_up_is_a_chat_of_its_own() {
    let seed = seeded("first");
    let native = [&seed, "a reply", "said there", "heard", "next", "ok"];
    let kept = ["first", "a reply", "next", "ok"];
    let chats = after_a_switch("hub-not-lined-up", &kept, &native);
    assert_eq!(chats.len(), 2, "{chats:?}");
    assert!(chats.iter().any(|chat| chat == &kept));
    assert!(chats.iter().any(|chat| chat[2..] == native[2..]));
    // The same words answered otherwise are another turn.
    let native = [&seed, "a reply", "yes", "deleted", "yes", "done"];
    let kept = ["first", "a reply", "yes", "done"];
    let chats = after_a_switch("hub-answered-otherwise", &kept, &native);
    assert_eq!(chats.len(), 2, "{chats:?}");
}

/// An answer in the middle that only the harness kept goes in at its place,
/// with what was said since after it, and what ran for it once.
#[test]
fn an_answer_missing_in_the_middle_goes_in_at_its_place() {
    let seed = seeded("first");
    let kept = ["first", "one", "second", "", "third", "three"];
    let native = [
        &seed, "one", "second", "two", "third", "three", "new", "yes",
    ];
    let whole = [
        "first", "one", "second", "two", "third", "three", "new", "yes",
    ];
    let chats = after_a_switch("hub-missing-middle", &kept, &native);
    assert_eq!(chats, [&whole[..]]);
    let chats = after_a_switch("hub-missing-middle-only", &kept, &native[..6]);
    assert_eq!(chats, [&whole[..6]]);
    let kept = ["first", "one", "second|third", "three"];
    let chats = after_a_switch("hub-missing-between", &kept, &native);
    assert_eq!(chats, [&whole[..]]);
    // Not where what follows it isn't the same.
    let native = [
        &seed, "one", "second", "two", "other", "x", "third", "three",
    ];
    let chats = after_a_switch("hub-missing-parted", &kept, &native);
    assert_eq!(chats.len(), 2, "{chats:?}");
}

/// One begun with nothing given to it is lined up from its first message.
/// Where the harness let go of an answer, its version stays beside.
#[test]
fn a_session_begun_with_nothing_given_is_its_chat() {
    let kept = ["first\n", "one", "second", "two"];
    let native = ["first", "one", "second", "two", "new", "yes"];
    let chats = after_a_switch("hub-begun-bare", &kept, &native);
    assert_eq!(chats, [[&kept[..], &native[4..]].concat()]);
    // It went on elsewhere, and was given that with a later message.
    let given = seeded("second");
    let back = ["first\n", "one", "there", "ok", "second", "two"];
    let chats = after_a_switch("hub-begun-back", &back, &["first", "one", &given, "two"]);
    assert_eq!(chats, [back]);
    let native = ["first", "one", "new", "yes"];
    let chats = after_a_switch("hub-begun-compacted", &kept, &native);
    assert_eq!(chats.len(), 2, "{chats:?}");
    let native = ["other", "one", "second", "two"];
    let chats = after_a_switch("hub-begun-otherwise", &kept, &native);
    assert_eq!(chats.len(), 2, "{chats:?}");
}

/// Each of a harness's sessions that can't be lined up is one chat beside,
/// which grows in place, however often it's taken in.
#[test]
fn a_session_beside_a_chat_stays_one_chat() {
    let dir = temp("hub-one-beside");
    let seed = seeded("first");
    let export = |id: &str, said: &[&str]| {
        let sessions = bound(&dir, "chat:mainmainmain", id);
        let by = [By::User, By::Agent].into_iter().cycle();
        let said: Vec<_> = by.zip(said.iter().copied()).collect();
        crate::export_personal(&dir, "example", sessions, native(id, &said))
            .unwrap()
            .sessions
            .unwrap()
    };
    export("native-0", &["first", "a reply", "next", "ok"]);
    let mut parted = vec![&*seed, "a reply", "said there", "heard", "next", "ok"];
    for (id, chats) in [("native-1", 2), ("native-2", 3)] {
        parted[2] = id;
        let mut said = parted.clone();
        for more in ["more", "and more", "still more"] {
            assert_eq!(export(id, &said).len(), chats, "{id}, before {more}");
            said.extend([more, "fine"]);
        }
        let all = export(id, &said);
        assert_eq!(all.len(), chats, "{id}");
        assert!(all.iter().any(|chat| chat.messages().len() == said.len()));
    }
}
