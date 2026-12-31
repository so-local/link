//! Agent state through the hub: sessions out of a harness's own store and
//! into it, by their threads.

use super::*;

/// A harness's own store, in memory: its sessions by the harness's ids,
/// each import's sessions made `n1`, `n2`...
#[derive(Default)]
pub(super) struct Kept(pub(super) Mutex<Vec<asp::forms::Session>>);

/// [`Kept`], refusing the session it names.
pub(super) struct Refusing(pub(super) Kept, pub(super) &'static str);

/// The one a test's [`Refusing`] refuses.
pub(super) const REFUSED: &str = "telegram:2";

impl Store for Refusing {
    fn kinds(&self) -> asp::AgentState {
        self.0.kinds()
    }

    fn export(&self, kinds: &[asp::Kind]) -> anyhow::Result<asp::State> {
        self.0.export(kinds)
    }

    fn import(&self, mut state: asp::State) -> anyhow::Result<asp::methods::Imported> {
        if let Some(sessions) = &mut state.sessions {
            sessions.retain(|session| &*session.session_id.0 != self.1);
        }
        self.0.import(state)
    }
}

impl Store for Kept {
    fn kinds(&self) -> asp::AgentState {
        asp::AgentState {
            export: vec![asp::Kind::Sessions],
            import: vec![asp::Kind::Sessions],
        }
    }

    fn export(&self, _kinds: &[asp::Kind]) -> anyhow::Result<asp::State> {
        Ok(asp::State {
            sessions: Some(self.0.lock().unwrap().clone()),
            ..asp::State::default()
        })
    }

    fn import(&self, state: asp::State) -> anyhow::Result<asp::methods::Imported> {
        let mut kept = self.0.lock().unwrap();
        let mut imported = asp::methods::Imported::default();
        for mut session in state.sessions.unwrap_or_default() {
            let old = session.session_id.clone();
            session.session_id = SessionId::new(format!("n{}", kept.len() + 1));
            imported.sessions.insert(old, session.session_id.clone());
            kept.push(session);
        }
        Ok(imported)
    }
}

#[tokio::test]
async fn agent_state_names_each_session_by_its_thread_both_ways() {
    use asp::forms::{By, Message as Said_, Session};
    let dir = temp("hub-state");
    let asked = Asked::default();
    let said = |by, text: &str| Said_ {
        by,
        text: text.into(),
    };
    let conversation = [said(By::User, "Hi"), said(By::Agent, "Hello")];
    let kept = Arc::new(Kept::default());
    let (hub, _) = hub(&dir, &asked, 1);
    let mut hub = Arc::into_inner(hub).unwrap();
    hub.state = Some(kept.clone());
    let at = served(Arc::new(hub)).await;
    // `s1` is telegram:42's; `cli-7` was made in the harness's own way.
    say(&at, "telegram:42", "Hi", Said::default())
        .await
        .1
        .unwrap();
    for id in ["s1", "cli-7"] {
        let session = Session::of_messages(SessionId::new(id), None, &conversation);
        kept.0.lock().unwrap().push(session);
    }

    let (advertised, exported) = asking(&at, async |cx| {
        let up = cx
            .send_request(InitializeRequest::new(ProtocolVersion::V1))
            .block_task()
            .await?;
        let asked = asp::methods::Export {
            kinds: vec![asp::Kind::Sessions],
            cursor: None,
        };
        let exported = cx.send_request(asked).block_task().await?;
        Ok((asp::AgentState::of(&up.agent_capabilities), exported))
    })
    .await
    .unwrap();
    assert_eq!(advertised, Some(kept.kinds()));
    let sessions = exported.state.sessions.unwrap();
    let names: Vec<&str> = sessions.iter().map(|s| &*s.session_id.0).collect();
    assert_eq!(names, ["telegram:42", "cli-7"]);
    assert_eq!(sessions[0].messages(), conversation);

    // In again: each kept as its thread, telegram:42's chat following
    // the import over the session it had.
    let (imported, listed) = asking(&at, async |cx| {
        let asked = asp::methods::Import {
            state: asp::State {
                sessions: Some(sessions),
                ..asp::State::default()
            },
            more: false,
        };
        let imported = cx.send_request(asked).block_task().await?;
        let listed = cx
            .send_request(agent_client_protocol::schema::v1::ListSessionsRequest::new())
            .block_task()
            .await?;
        Ok((imported, listed))
    })
    .await
    .unwrap();
    let cli = &imported.sessions[&SessionId::new("cli-7")];
    assert_eq!(cli.0.as_ref(), "cli-7");
    let again = &imported.sessions[&SessionId::new("telegram:42")];
    assert_eq!(again.0.as_ref(), "telegram:42", "{imported:?}");
    let listed: Vec<String> = listed
        .sessions
        .iter()
        .map(|s| s.session_id.0.to_string())
        .collect();
    assert!(listed.contains(&"cli-7".to_string()), "{listed:?}");
    assert_eq!(hub_sessions(&dir)["cli-7"], "n4");
    assert_eq!(hub_sessions(&dir)[again.0.as_ref()], "n3");
}

/// A harness that gives two conversations one name has the first taken and
/// the second named, and the rest still comes, running or not.
#[tokio::test]
async fn a_conversation_given_twice_never_stops_the_rest() {
    let dir = temp("hub-given-twice");
    let said = |id: &str, text: &str| {
        let said = asp::forms::Message {
            by: asp::forms::By::User,
            text: text.into(),
        };
        asp::forms::Session::of_messages(id.to_string().into(), None, &[said])
    };
    let given = vec![
        said("cli-7", "one"),
        said("cli-8", "two"),
        said("cli-7", "three"),
        said("cli-8", "two"),
    ];
    let checked = |state: asp::State| {
        let mut texts: Vec<String> = state
            .sessions
            .iter()
            .flatten()
            .flat_map(asp::forms::Session::messages)
            .map(|message| message.text)
            .collect();
        texts.sort();
        assert_eq!(texts, ["one", "two"]);
        let [left] = &state.omissions[..] else {
            panic!("{:?}", state.omissions)
        };
        assert!(left.reason.contains("cli-7"), "{}", left.reason);
    };
    let running = super::continuity::personal(&dir, &Asked::default(), "example");
    let mut hub = Arc::into_inner(running).unwrap();
    hub.state = Some(Arc::new(Kept(Mutex::new(given.clone()))));
    let exported = exported_whole(&hub, vec![asp::Kind::Sessions])
        .await
        .unwrap();
    checked(exported.state);
    let state = asp::State {
        sessions: Some(given),
        ..Default::default()
    };
    let bindings = dir.join("elsewhere.json");
    checked(
        crate::export_personal(&temp("hub-twice-stopped"), "example", bindings, state).unwrap(),
    );
}

#[tokio::test]
async fn a_harness_that_lists_and_loads_its_sessions_has_them_exported() {
    let dir = temp("hub-replayed");
    let asked = Asked::default();
    let (hub, _) = hub(&dir, &asked, 1);
    let at = served(hub).await;
    say(&at, "telegram:42", "Hi", Said::default())
        .await
        .1
        .unwrap();
    let (advertised, exported, imported) = asking(&at, async |cx| {
        let up = cx
            .send_request(InitializeRequest::new(ProtocolVersion::V1))
            .block_task()
            .await?;
        let asked = asp::methods::Export {
            kinds: vec![asp::Kind::Sessions],
            cursor: None,
        };
        let exported = cx.send_request(asked).block_task().await?;
        let asked = asp::methods::Import {
            state: exported.state.clone(),
            more: false,
        };
        let imported = cx.send_request(asked).block_task().await?;
        Ok((
            asp::AgentState::of(&up.agent_capabilities),
            exported,
            imported,
        ))
    })
    .await
    .unwrap();
    let advertised = advertised.unwrap();
    assert_eq!(advertised.export, [asp::Kind::Sessions]);
    assert!(advertised.import.is_empty());
    let sessions = exported.state.sessions.unwrap();
    assert_eq!(&*sessions[0].session_id.0, "telegram:42");
    assert_eq!(sessions[0].messages()[0].text, "replayed s1");
    assert_eq!(imported.not_taken[0].kind, asp::Kind::Sessions);
    assert!(imported.sessions.is_empty());
}

/// A conversation its harness refuses is kept beside it and acknowledged:
/// the others come in, and it goes on from what was kept, tried again or not.
#[tokio::test]
async fn a_conversation_the_harness_refuses_is_kept_and_goes_on() {
    use super::continuity::{history, personal};
    let dir = temp("hub-refused");
    let asked = Asked::default();
    let mut hub = Arc::into_inner(personal(&dir, &asked, "example")).unwrap();
    hub.state = Some(Arc::new(Refusing(Kept::default(), "telegram:1")));
    let hub = Arc::new(hub);
    let state = asp::State {
        sessions: Some(vec![history("telegram:1"), history("telegram:2")]),
        ..asp::State::default()
    };
    for _ in 0..2 {
        let imported = hub.import(state.clone()).await.unwrap();
        let mut took: Vec<&str> = imported.sessions.keys().map(|id| &*id.0).collect();
        took.sort_unstable();
        assert_eq!(took, ["telegram:1", "telegram:2"]);
        let said: Vec<&str> = (imported.not_taken.iter()).map(|n| &*n.reason).collect();
        assert!(said.iter().any(|s| s.contains("telegram:1")), "{said:?}");
        assert!(!said.iter().any(|s| s.contains("telegram:2")), "{said:?}");
    }
    let out = exported_whole(&hub, vec![asp::Kind::Sessions])
        .await
        .unwrap()
        .state;
    let out = out.sessions.unwrap();
    let kept = out.iter().find(|s| &*s.session_id.0 == "telegram:1");
    assert_eq!(kept.unwrap().updates, history("telegram:1").updates);
    let at = served(hub).await;
    let said = say(&at, "telegram:1", "Go on", Said::default()).await.1;
    said.unwrap();
    let prompts = asked.lock().unwrap().join("\n");
    assert!(prompts.contains("green replaces blue"), "{prompts}");
}

/// One it refuses that parted from what's kept here is a chat beside it: the
/// others still come in.
#[tokio::test]
async fn a_refused_conversation_that_parted_is_kept_beside() {
    use super::continuity::{history, personal};
    let dir = temp("hub-refused-parted");
    let mut hub = Arc::into_inner(personal(&dir, &Asked::default(), "example")).unwrap();
    hub.state = Some(Arc::new(Refusing(Kept::default(), "telegram:1")));
    let hub = Arc::new(hub);
    let mut parted = history("telegram:1");
    parted.updates.remove(1);
    let versions = [history("telegram:1"), parted];
    for version in [&versions[0], &versions[1], &versions[1]] {
        let state = asp::State {
            sessions: Some(vec![version.clone(), history("telegram:2")]),
            ..asp::State::default()
        };
        let imported = hub.import(state).await.unwrap();
        assert_eq!(imported.sessions.len(), 2, "{imported:?}");
    }
    let out = exported_whole(&hub, vec![asp::Kind::Sessions])
        .await
        .unwrap()
        .state;
    let out = out.sessions.unwrap();
    assert_eq!(out.len(), 3, "{out:?}");
    for version in versions {
        assert!(out.iter().any(|chat| chat.updates == version.updates));
    }
}

/// A chat that went on in another harness and came back is one chat, however
/// often it did: the session it had here before is a start of it. Where that
/// one holds more, it's a chat beside it.
#[tokio::test]
async fn a_chat_that_comes_back_leaves_no_copy() {
    use super::continuity::personal;
    use asp::forms::{By, Message, Session};
    for talked in [true, false] {
        let dir = temp("hub-comes-back");
        let mut hub = Arc::into_inner(personal(&dir, &Asked::default(), "example")).unwrap();
        let store = Arc::new(Kept::default());
        hub.state = Some(store.clone());
        let hub = Arc::new(hub);
        let at = served(hub.clone()).await;
        let two = |n: usize| {
            [By::User, By::Agent].map(|by| Message {
                by,
                text: format!("{by:?} {n}"),
            })
        };
        let updates = |said: &[Message]| Session::of_messages("x".into(), None, said).updates;
        let mut chat = Session::of_messages("telegram:1".into(), None, &two(0));
        for n in 1..4 {
            chat.updates.extend(updates(&two(n)));
            let state = asp::State {
                sessions: Some(vec![chat]),
                ..asp::State::default()
            };
            hub.import(state).await.unwrap();
            if talked {
                let text = format!("here {n}");
                let said = say(&at, "telegram:1", &text, Said::default()).await.1;
                said.unwrap();
                // As the harness itself keeps it.
                let own = [
                    (By::User, text.clone()),
                    (By::Agent, format!("echo: {text}")),
                ];
                let own = own.map(|(by, text)| Message { by, text });
                let mut kept = store.0.lock().unwrap();
                kept.last_mut().unwrap().updates.extend(updates(&own));
            }
            let out = exported_whole(&hub, vec![asp::Kind::Sessions])
                .await
                .unwrap()
                .state;
            let mut out = out.sessions.unwrap();
            assert_eq!(out.len(), 1, "return {n}, talked: {talked}, {out:?}");
            chat = out.remove(0);
        }
        // Said in the first one since, outside Link.
        let more = updates(&two(9));
        store.0.lock().unwrap()[0].updates.extend(more);
        for _ in 0..2 {
            let out = exported_whole(&hub, vec![asp::Kind::Sessions])
                .await
                .unwrap()
                .state;
            assert_eq!(out.sessions.unwrap().len(), 2);
        }
    }
}

/// State waits for a running turn to end, rather than being refused.
#[tokio::test]
async fn state_waits_for_the_turn_running() {
    let dir = temp("hub-idle");
    let (hub, _) = hub(&dir, &Asked::default(), 1);
    let operation = hub.activity.enter("telegram:42").await;
    let mut capture = Box::pin(hub.activity.capture());
    assert!(futures_util::poll!(capture.as_mut()).is_pending());
    drop(operation);
    capture.await.unwrap();
}
