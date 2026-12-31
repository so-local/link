use super::super::route::tests::{asked, asking_tool_of, post};
use super::*;
use link_interactions::Standing::*;
use link_interactions::turns::Running;
use link_sandbox_binding::{Binding, Identity, Keyring};
use tokio::io::AsyncReadExt;

const ME: &str = "aaaaaaaaaaaa";
const HERS: &str = "telegram:42";

/// Agent [`ME`], started, with its key in a keyring of the test's own.
fn started(dir: &std::path::Path) -> (Keyring, Binding) {
    let keys = Keyring::at(&dir.join("keys"));
    let bound = again(&keys);
    (keys, bound)
}

fn again(keys: &Keyring) -> Binding {
    let identity = Identity {
        agent: ME.into(),
        owner: "someone@here".into(),
        ..Identity::default()
    };
    let key = link_files::random_token().unwrap();
    keys.bind(&identity, &key.into()).unwrap()
}

fn turn(thread: &str, standing: Standing) -> Turn {
    Turn {
        thread: thread.into(),
        standing,
        from: (standing != Owner).then(|| "member:telegram:7".into()),
        shared: false,
        hops: 2,
    }
}

fn begin(tools: &Tools, bound: &Binding, turn: &Turn) -> Running {
    let start = Start {
        agent: ME,
        key: &bound.key,
    };
    let store = crate::bridges::asks::approvals(&tools.dir).unwrap();
    Turns::at(&store).begin(start, turn).unwrap()
}

fn call(thread: Option<&str>, standing: Option<&str>) -> Value {
    let mut meta = json!({});
    if let Some(thread) = thread {
        meta[THREAD_META] = json!(thread);
    }
    if let Some(standing) = standing {
        meta[STANDING_META] = json!(standing);
    }
    json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call",
        "params": {"name": "lnk", "arguments": {"args": ["agent", "list"]}, "_meta": meta}})
}

fn asking(vouches: bool) -> Option<link_sandbox_client::routes::Asking> {
    Some(link_sandbox_client::routes::Asking {
        agent: "main".into(),
        id: ME.into(),
        wait_secs: 60,
        unbound: true,
        vouches,
    })
}

fn here(root: &std::path::Path, vouches: bool) -> (Tools, Binding) {
    let dir = link_files::layout::Hidden::Sandboxes.at(root);
    std::fs::create_dir_all(&dir).unwrap();
    let mut tools = Tools::new("t", dir, vec![]);
    let (keys, bound) = started(root);
    tools.keys = keys;
    tools.caller = Some(ME.into());
    tools.start = Some(name_of_start(&bound.key));
    tools.asking = asking(vouches);
    (tools, bound)
}

fn tool(ask: Ask) -> Tool {
    Tool::here("mcp-main", vec!["x".into()], &[], ask, vec![]).unwrap()
}

/// What a call made with `thread` and `standing` stands as, and whether it
/// asks, for a tool that asks as `ask` says.
fn held(tools: &Tools, ask: Ask, thread: Option<&str>, standing: Option<&str>) -> (Value, bool) {
    let mut message = call(thread, standing);
    let whose = hold(tools, &tool(ask), &mut message).unwrap();
    (
        message["params"]["_meta"][STANDING_META].clone(),
        whose.asks,
    )
}

/// While only the owner has had a turn, a call is as it came, and asks
/// nothing. Once someone else has, each says it's the owner's and is held to
/// the turn Link's side has: a member's at most, and nobody's outside one,
/// until the agent is started again.
#[test]
fn a_call_stands_no_higher_than_its_turn_once_someone_else_has_had_one() {
    let root = link_test_kit::TempDir::new("held-to-turn");
    let (mut tools, bound) = here(&root, false);
    let owners = begin(&tools, &bound, &turn(HERS, Owner));
    let own = |ask| held(&tools, ask, Some(HERS), Some("owner"));
    for ask in [Ask::None, Ask::Others, Ask::Owners] {
        assert_eq!(own(ask), (json!("owner"), false), "{ask:?}");
        assert_eq!(held(&tools, ask, None, None), (Value::Null, false));
    }

    let member = begin(&tools, &bound, &turn("telegram:-1", Member));
    // Asked about, it's the owner's own; otherwise a member's.
    assert_eq!(own(Ask::Others), (json!("owner"), true));
    assert_eq!(own(Ask::Owners), (json!("owner"), true));
    assert_eq!(own(Ask::None), (json!("member"), false));
    // The owner's, in a chat others write in: theirs too, once they say so.
    let group = Turn {
        shared: true,
        ..turn("telegram:-2", Owner)
    };
    let _group = begin(&tools, &bound, &group);
    for (ask, stands, asks) in [
        (Ask::Others, "owner", true),
        (Ask::Owners, "owner", true),
        (Ask::None, "member", false),
    ] {
        let said = held(&tools, ask, Some("telegram:-2"), Some("owner"));
        assert_eq!(said, (json!(stands), asks), "{ask:?}");
    }
    // A member's own, or one that says it's the owner's from there.
    let theirs = |ask| held(&tools, ask, Some("telegram:-1"), Some("owner"));
    assert_eq!(theirs(Ask::Others), (json!("member"), true));
    assert_eq!(theirs(Ask::Owners), (json!("member"), false));
    assert_eq!(theirs(Ask::None), (json!("member"), false));
    let stranger = held(&tools, Ask::None, Some(HERS), Some("stranger"));
    assert_eq!(stranger, (json!("stranger"), false), "never raised");

    // Each over: what's left running calls as nobody's.
    owners.ended().unwrap();
    member.ended().unwrap();
    for thread in [Some(HERS), Some("telegram:-1"), Some("telegram:9"), None] {
        let left = held(&tools, Ask::None, thread, Some("owner"));
        assert_eq!(left, (json!("stranger"), false), "{thread:?}");
        let mut message = call(thread, Some("owner"));
        let whose = hold(&tools, &tool(Ask::Others), &mut message).unwrap();
        assert!(whose.asks);
        let why = whose
            .check(&tools, "mcp-main", "lnk", &Value::Null)
            .unwrap_err();
        assert!(why.to_string().contains("a chat of your own"), "{why}");
    }

    // Started again: only its owner has had a turn.
    let bound = again(&tools.keys);
    let _owners = begin(&tools, &bound, &turn(HERS, Owner));
    tools.start = Some(name_of_start(&bound.key));
    let own = held(&tools, Ask::Others, Some(HERS), Some("owner"));
    assert_eq!(own, (json!("owner"), false));
}

/// A no is to one call as it was made. Another of the same tool in that turn
/// is asked about, and the same one isn't, until a new message.
#[test]
fn a_no_covers_the_very_call_for_its_turn_and_no_other() {
    let root = link_test_kit::TempDir::new("held-refused");
    let (tools, bound) = here(&root, false);
    let member = begin(&tools, &bound, &turn("telegram:-1", Member));
    let whose = || {
        let mut message = call(Some("telegram:-1"), Some("owner"));
        hold(&tools, &tool(Ask::Others), &mut message).unwrap()
    };
    let (delete, list) = (json!({"args": ["delete"]}), json!({"args": ["list"]}));
    whose().refuse(&tools, "mcp-main", "lnk", &delete);
    let check = |call: &str, arguments| whose().check(&tools, "mcp-main", call, arguments);
    let why = check("lnk", &delete).unwrap_err();
    assert!(why.to_string().contains("this very call"), "{why}");
    check("lnk", &list).unwrap();
    check("other", &delete).unwrap();
    member.ended().unwrap();
    let _next = begin(&tools, &bound, &turn("telegram:-1", Member));
    check("lnk", &delete).unwrap();
}

/// A call made before its agent stopped, or started again, is no later
/// start's: it's refused, whoever vouches for it, and never passed on unheld.
#[test]
fn a_call_from_a_start_thats_over_is_refused() {
    for vouches in [false, true] {
        let root = link_test_kit::TempDir::new("held-over");
        let (mut tools, bound) = here(&root, vouches);
        let _theirs = begin(&tools, &bound, &turn("telegram:-1", Member));
        let refused = |tools: &Tools| {
            let mut message = call(Some(HERS), Some("owner"));
            let harness = hold(tools, &tool(Ask::None), &mut message).unwrap_err();
            let mut message = call(Some(HERS), None);
            let program =
                hold_action(tools, Some(ME), &tool(Ask::None), &mut message, &None).unwrap_err();
            assert_eq!(harness.to_string(), program.to_string());
            harness.to_string()
        };
        let next = again(&tools.keys);
        let _owners = begin(&tools, &next, &turn(HERS, Owner));
        assert!(refused(&tools).contains("started again"));
        std::fs::remove_dir_all(root.join("keys")).unwrap();
        assert!(refused(&tools).contains("stopped"));
        tools.start = None;
        assert!(refused(&tools).contains("which start"));
    }
}

/// Two messages one turn answers stand as the lesser of them, and the sender
/// a call names is the turn's, never its own word.
#[test]
fn a_turn_someone_joined_is_theirs() {
    let root = link_test_kit::TempDir::new("held-joined");
    let (tools, bound) = here(&root, false);
    let _first = begin(&tools, &bound, &turn(HERS, Owner));
    let _joined = begin(&tools, &bound, &turn(HERS, Member));
    let mut message = call(Some(HERS), Some("owner"));
    message["params"]["_meta"][FROM] = json!("task:aaaaaaaaaaaa");
    let whose = hold(&tools, &tool(Ask::Others), &mut message).unwrap();
    assert!(whose.asks);
    assert_eq!(message["params"]["_meta"][STANDING_META], "member");
    assert_eq!(message["params"]["_meta"][FROM], "member:telegram:7");
}

/// What an earlier turn left running calls while the owner is answered in
/// the same chat: its question says so, never that it's from the owner's
/// turn, and keeps the sender it names, who the tool is told too. One the
/// owner isn't asked about names nobody the turn doesn't.
#[test]
fn a_call_an_earlier_turn_left_isnt_said_to_be_the_owners() {
    const MEMBER: &str = "member:telegram:7";
    for vouches in [false, true] {
        for shared in [false, true] {
            let root = link_test_kit::TempDir::new("held-left");
            let (tools, bound) = here(&root, vouches);
            let owners = Turn {
                shared,
                ..turn(HERS, Owner)
            };
            begin(&tools, &bound, &turn(HERS, Member)).ended().unwrap();
            let _owners = begin(&tools, &bound, &owners);
            let made = |ask, standing, from: Option<&str>| {
                let mut message = call(Some(HERS), standing);
                if let Some(from) = from {
                    message["params"]["_meta"][FROM] = json!(from);
                }
                let whose = hold(&tools, &tool(ask), &mut message).unwrap();
                let from = message["params"]["_meta"][FROM].clone();
                (whose.asks, whose.notes().concat(), from)
            };
            for (standing, from) in [
                (Some("member"), Some(MEMBER)),
                (Some("stranger"), Some(MEMBER)),
                (Some("stranger"), None),
                (Some("owner"), Some("schedule:nightly")),
            ] {
                let (asks, notes, kept) = made(Ask::Others, standing, from);
                let case = format!("{vouches} {shared} {standing:?} {from:?}: {notes}");
                assert!(asks || (vouches && standing == Some("owner")), "{case}");
                assert!(notes.contains("for someone other than"), "{case}");
                assert!(!notes.contains("a turn you started"), "{case}");
                assert_eq!(kept, json!(from), "{case}");
            }
            let (_, notes, from) = made(Ask::Others, Some("owner"), None);
            // A job left running may claim that too, unless only the harness
            // makes calls.
            let known = notes.contains("It's from a turn you started");
            let named = notes.contains("It names a turn you started");
            assert_eq!((known, named), (vouches, !vouches), "{notes}");
            assert_eq!(notes.contains("could name it too"), !vouches, "{notes}");
            assert_eq!(notes.contains("others write in"), shared, "{notes}");
            assert_eq!(from, Value::Null);
            if !vouches {
                let (asks, _, from) = made(Ask::None, Some("member"), Some(MEMBER));
                assert_eq!((asks, from), (false, Value::Null));
            }
        }
    }
}

/// The sender of any message the turn answers is the turn's own, and a call
/// that claims more than its turn is told the turn's sender.
#[test]
fn a_call_of_a_message_being_answered_isnt_left_over() {
    let root = link_test_kit::TempDir::new("held-joined-left");
    let (tools, bound) = here(&root, false);
    let _member = begin(&tools, &bound, &turn(HERS, Member));
    let stranger = Turn {
        from: Some("member:telegram:9".into()),
        ..turn(HERS, Stranger)
    };
    let _stranger = begin(&tools, &bound, &stranger);
    for (from, left) in [
        ("member:telegram:7", false),
        ("member:telegram:9", false),
        ("member:telegram:8", true),
    ] {
        let mut message = call(Some(HERS), Some("member"));
        message["params"]["_meta"][FROM] = json!(from);
        let whose = hold(&tools, &tool(Ask::Others), &mut message).unwrap();
        let notes = whose.notes().concat();
        assert_eq!(
            notes.contains("for someone other than"),
            left,
            "{from}: {notes}"
        );
        assert_eq!(message["params"]["_meta"][FROM], "member:telegram:9");
    }
}

/// What Link's side has of `message` once it's held, every claim of an
/// owner's own call in it.
fn told(tools: &Tools, thread: &str) -> Value {
    let mut message = call(Some(thread), Some("owner"));
    let meta = &mut message["params"]["_meta"];
    meta[HOPS] = json!(0);
    meta[ALL] = json!(true);
    meta["kept"] = json!(1);
    hold(tools, &tool(Ask::None), &mut message).unwrap();
    message["params"]["_meta"].take()
}

/// Once someone else has had a turn, a call names a conversation only while
/// that one is answered, and its hops are its turn's, or the most there are
/// when it's from none. It never asks for
/// every conversation's, whoever has had a turn and whoever vouches for it.
#[test]
fn a_call_names_only_a_conversation_being_answered() {
    for vouches in [false, true] {
        let root = link_test_kit::TempDir::new("held-names");
        let (tools, bound) = here(&root, vouches);
        let owners = begin(&tools, &bound, &turn(HERS, Owner));
        let own = json!({STANDING_META: "owner", THREAD_META: HERS, HOPS: 0, "kept": 1});
        assert_eq!(told(&tools, HERS), own);
        let _theirs = begin(&tools, &bound, &turn("telegram:-1", Member));
        if vouches {
            assert_eq!(told(&tools, HERS), own);
            continue;
        }
        let own = json!({STANDING_META: "member", THREAD_META: HERS, HOPS: 2, "kept": 1});
        assert_eq!(told(&tools, HERS), own);
        owners.ended().unwrap();
        let none = json!({STANDING_META: "stranger", LEFT_META: HERS, HOPS: u32::MAX, "kept": 1});
        assert_eq!(told(&tools, HERS), none);
    }
}

/// Two people's turns answered at once: each call is held to the one its
/// conversation has, whichever began first.
#[test]
fn turns_answered_at_once_each_hold_their_own_calls() {
    let root = link_test_kit::TempDir::new("held-at-once");
    let (tools, bound) = here(&root, false);
    let said = |thread: &str, standing, from: &str| Turn {
        from: Some(from.into()),
        ..turn(thread, standing)
    };
    let one = said("telegram:-1", Member, "member:telegram:7");
    let two = said("webhook:deploys", Stranger, "webhook:deploys");
    let _open = (begin(&tools, &bound, &one), begin(&tools, &bound, &two));
    for (turn, standing) in [(&one, "member"), (&two, "stranger")] {
        assert_eq!(
            told(&tools, &turn.thread),
            json!({STANDING_META: standing, THREAD_META: turn.thread, FROM: turn.from, HOPS: 2, "kept": 1})
        );
    }
}

/// A turn whose end nobody heard may still run: its calls stand as it did,
/// and name no conversation.
#[test]
fn a_turn_nobody_waits_for_names_no_conversation() {
    let root = link_test_kit::TempDir::new("held-unheard");
    let (tools, bound) = here(&root, false);
    let _theirs = begin(&tools, &bound, &turn("telegram:-1", Member));
    drop(begin(&tools, &bound, &turn(HERS, Owner)));
    let unheard = json!({STANDING_META: "member", LEFT_META: HERS, HOPS: 2, "kept": 1});
    assert_eq!(told(&tools, HERS), unheard);
    // Another there is waited for.
    let _next = begin(&tools, &bound, &turn(HERS, Owner));
    assert_eq!(told(&tools, HERS)[THREAD_META], HERS);
}

/// A harness that vouches for its calls is taken at its word: the owner's
/// asks nothing in a chat of their own, whoever else has had a turn, and
/// asks where others write, as anyone else's does.
#[test]
fn a_harness_that_vouches_asks_only_for_the_conversations_sake() {
    let root = link_test_kit::TempDir::new("held-vouched");
    let (tools, bound) = here(&root, true);
    let _owners = begin(&tools, &bound, &turn(HERS, Owner));
    let _member = begin(&tools, &bound, &turn("telegram:-1", Member));
    let shared = Turn {
        shared: true,
        ..turn("telegram:-2", Owner)
    };
    let _shared = begin(&tools, &bound, &shared);
    for (thread, standing, asks) in [
        (HERS, "owner", false),
        ("telegram:-1", "member", true),
        ("telegram:-2", "owner", true),
    ] {
        let said = held(&tools, Ask::Others, Some(thread), Some(standing));
        assert_eq!(said, (json!(standing), asks), "{thread}");
        let said = held(&tools, Ask::Owners, Some(thread), Some(standing));
        assert_eq!(said, (json!(standing), false), "{thread}");
    }
}

/// An action says nothing of whose it is. Beside a harness that vouches
/// for its calls only that harness posts one, so it stands as its turn
/// does, and as nobody's from none; beside any other, as its tools' calls
/// do.
#[test]
fn an_action_stands_as_its_turn_does() {
    for vouches in [true, false] {
        let root = link_test_kit::TempDir::new("held-action");
        let (tools, bound) = here(&root, vouches);
        let action = |ask, thread| {
            let mut message = call(Some(thread), None);
            let said = message["params"].get("_meta").cloned();
            // Held for another tool first, as a broadcast's is.
            let mut hold = |ask| hold_action(&tools, Some(ME), &tool(ask), &mut message, &said);
            hold(Ask::None).unwrap();
            let whose = hold(ask).unwrap();
            let meta = &message["params"]["_meta"];
            (
                meta[STANDING_META].clone(),
                meta.get(THREAD_META).is_some(),
                whose.asks,
            )
        };
        let _owners = begin(&tools, &bound, &turn(HERS, Owner));
        assert_eq!(action(Ask::None, HERS), (Value::Null, true, false));
        // With only the owner here too, it names no other chat of theirs.
        assert_eq!(action(Ask::None, "telegram:9"), (Value::Null, false, false));

        let _member = begin(&tools, &bound, &turn("telegram:-1", Member));
        let mine = if vouches { "owner" } else { "member" };
        assert_eq!(action(Ask::None, HERS), (json!(mine), true, false));
        assert_eq!(action(Ask::Others, HERS), (json!("owner"), true, !vouches));
        assert_eq!(action(Ask::Owners, HERS), (json!("owner"), true, !vouches));
        for (thread, standing, named) in [
            ("telegram:-1", "member", true),
            ("telegram:9", "stranger", false),
        ] {
            assert_eq!(
                action(Ask::None, thread),
                (json!(standing), named, false),
                "{thread}"
            );
            assert!(action(Ask::Others, thread).2, "{thread}");
        }
    }
}

/// What Link's side keeps of the turns can't be read: the call is refused,
/// never taken for the owner's.
#[test]
fn a_call_isnt_the_owners_for_want_of_a_record() {
    let root = link_test_kit::TempDir::new("held-unread");
    let (tools, _bound) = here(&root, false);
    let store = crate::bridges::asks::approvals(&tools.dir).unwrap();
    std::fs::create_dir_all(&store).unwrap();
    std::fs::write(store.join("turns"), "").unwrap();
    let mut message = call(Some(HERS), Some("owner"));
    assert!(hold(&tools, &tool(Ask::Others), &mut message).is_err());
}

/// The whole way: nothing asked while the owner is alone, the exact command
/// asked about once someone else has had a turn, a yes running it once, and
/// a no holding for the rest of the turn, told to the next one that asks.
#[tokio::test]
async fn a_command_asks_once_someone_else_has_had_a_turn() {
    let root = link_test_kit::TempDir::new("held-asks");
    let (keys, bound) = started(&root);
    let start = name_of_start(&bound.key);
    let name = "asks-for-others";
    let (tools, _root, session, _present) = asking_tool_of(
        name,
        Ask::Others,
        Box::new(|tools| {
            tools.keys = keys;
            tools.caller = Some(ME.into());
            tools.start = Some(start);
        }),
    )
    .await;
    let ran = || {
        std::fs::read_to_string(tools.dir.join("calls"))
            .unwrap_or_default()
            .lines()
            .count()
    };
    let made = || {
        post(
            tools,
            name,
            Some(&session),
            &call(Some(HERS), Some("owner")),
        )
    };
    let owners = begin(tools, &bound, &turn(HERS, Owner));
    let (mut client, serving) = made();
    let mut answer = String::new();
    client.read_to_string(&mut answer).await.unwrap();
    serving.await.unwrap().unwrap();
    assert_eq!(ran(), 1, "{answer}");

    let _member = begin(tools, &bound, &turn("telegram:-1", Member));
    for (yes, runs) in [(true, 2), (false, 2)] {
        let (mut client, serving) = made();
        let code = asked(&tools.dir).await;
        let waiting = crate::bridges::asks::waiting(&tools.dir).unwrap();
        let review = format!("{:?}", waiting[0]);
        assert!(
            review.contains("someone else") && review.contains("a turn you started"),
            "{review}"
        );
        assert!(review.contains(r#"[\"agent\",\"list\"]"#), "{review}");
        let said = crate::bridges::asks::answer(&tools.dir, &code, yes).unwrap();
        assert!(crate::bridges::asks::counts(&said));
        let mut answer = String::new();
        client.read_to_string(&mut answer).await.unwrap();
        assert_eq!(serving.await.unwrap().is_ok(), yes, "{answer}");
        assert_eq!(ran(), runs, "{answer}");
    }
    // Not asked again in this turn; asked anew in the next.
    let (mut client, serving) = made();
    let mut answer = String::new();
    client.read_to_string(&mut answer).await.unwrap();
    assert!(serving.await.unwrap().is_err());
    assert!(answer.contains("refused"), "{answer}");
    owners.ended().unwrap();
    let _next = begin(tools, &bound, &turn(HERS, Owner));
    let (client, _serving) = made();
    asked(&tools.dir).await;
    drop(client);
    assert_eq!(ran(), 2);
}
