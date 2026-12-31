//! An open chat: each line answered, and one that goes on after a restart.

use super::answers::chat_on;
use super::*;

/// A conversation: what was held shows first, each line typed is
/// answered after a prompt, and the end of the lines ends it.
#[test]
fn a_conversation_answers_each_line() {
    let fake = Fake::new("chat-converse", serde_json::json!([]));
    crate::chat::Held::at(&fake.dir.join("held.jsonl"))
        .keep("chat:mainmainmain", "Stretch!")
        .unwrap();
    let mut chat = chat_on(&fake, "chat:mainmainmain");
    let (typed, mut lines) = tokio::sync::mpsc::channel(4);
    let (_interrupt, mut interrupts) = tokio::sync::mpsc::channel(1);
    typed.try_send("Hello".to_string()).unwrap();
    typed.try_send("  ".to_string()).unwrap();
    typed.try_send("Again".to_string()).unwrap();
    drop(typed);
    let mut out = Vec::new();
    fake.runtime
        .block_on(crate::chat::converse(
            &mut chat,
            None,
            &mut lines,
            &mut interrupts,
            &mut crate::chat::Plain,
            &mut out,
        ))
        .unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "While you were away:\nStretch!\n\n> On Hello\n> > On Again\n> \n"
    );
    let asked: Vec<String> = fake
        .asked
        .lock()
        .unwrap()
        .iter()
        .map(|a| a.0.clone())
        .collect();
    assert_eq!(asked, ["chat:mainmainmain", "chat:mainmainmain"]);
}

/// A line editor writes its own prompt: the chat writes no `> ` and asks
/// it once for each line it reads, so arrow keys edit the line and never
/// print `^[[A`.
#[test]
fn a_line_editor_writes_its_own_prompt() {
    struct Editor(usize);
    impl crate::chat::Prompting for Editor {
        fn ask(&mut self) -> bool {
            self.0 += 1;
            true
        }
        fn above(&mut self, _text: &str) -> bool {
            true
        }
    }
    let fake = Fake::new("chat-edited", serde_json::json!([]));
    let mut chat = chat_on(&fake, "link:main");
    let (typed, mut lines) = tokio::sync::mpsc::channel(4);
    let (_interrupt, mut interrupts) = tokio::sync::mpsc::channel(1);
    typed.try_send("Hello".to_string()).unwrap();
    drop(typed);
    let mut out = Vec::new();
    let mut editor = Editor(0);
    fake.runtime
        .block_on(crate::chat::converse(
            &mut chat,
            None,
            &mut lines,
            &mut interrupts,
            &mut editor,
            &mut out,
        ))
        .unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "On Hello\n\n");
    assert_eq!(editor.0, 2);
}

/// A conversation opened with a first message shows it after the first
/// prompt, as though typed, and answers it before any line typed.
#[test]
fn a_conversation_opens_with_its_first_message() {
    let fake = Fake::new("chat-seeded", serde_json::json!([]));
    let mut chat = chat_on(&fake, "chat:mainmainmain");
    let (typed, mut lines) = tokio::sync::mpsc::channel(4);
    let (_interrupt, mut interrupts) = tokio::sync::mpsc::channel(1);
    typed.try_send("Again".to_string()).unwrap();
    drop(typed);
    let mut out = Vec::new();
    fake.runtime
        .block_on(crate::chat::converse(
            &mut chat,
            Some("What can you do?".to_string()),
            &mut lines,
            &mut interrupts,
            &mut crate::chat::Plain,
            &mut out,
        ))
        .unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "> What can you do?\nOn What can you do?\n> On Again\n> \n"
    );
}

/// An open chat goes on after its agent was started again: each start gives
/// the harness a new key and may move its port, and the chat reads both anew.
#[test]
fn an_open_chat_goes_on_after_a_restart() {
    let before = Fake::new("chat-restarted", serde_json::json!([]));
    let after = Fake::new("chat-restarted-again", serde_json::json!([]));
    let (first, next) = (before.endpoint.clone(), after.endpoint.clone());
    let answered = before.asked.clone();
    // Started again once the first message was answered.
    let mut chat = chat_on(&before, "chat:mainmainmain").following(move || {
        let restarted = !answered.lock().unwrap().is_empty();
        Ok(crate::bridge::Plan {
            endpoint: if restarted { &next } else { &first }.clone(),
            key: if restarted { "new" } else { "" }.to_string().into(),
            ..Default::default()
        })
    });
    let (typed, mut lines) = tokio::sync::mpsc::channel(4);
    let (_interrupt, mut interrupts) = tokio::sync::mpsc::channel(1);
    typed.try_send("Hello".to_string()).unwrap();
    typed.try_send("Again".to_string()).unwrap();
    drop(typed);
    let mut out = Vec::new();
    before
        .runtime
        .block_on(crate::chat::converse(
            &mut chat,
            None,
            &mut lines,
            &mut interrupts,
            &mut crate::chat::Plain,
            &mut out,
        ))
        .unwrap();
    let said = String::from_utf8(out).unwrap();
    assert!(
        said.contains("On Hello") && said.contains("On Again"),
        "{said}"
    );
    assert_eq!(before.asked.lock().unwrap().len(), 1);
    assert_eq!(after.asked.lock().unwrap().len(), 1);
}
