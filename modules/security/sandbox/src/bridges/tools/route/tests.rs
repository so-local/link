use super::*;

mod asking;
mod fenced;
mod held;
mod leaving;
mod slow;
mod stopping;
use crate::bridges::tools::{Ask, load, save};
use tokio::io::AsyncReadExt;
#[cfg(target_os = "linux")]
use tokio::io::AsyncWriteExt;

#[test]
fn a_question_shows_no_escapes_and_the_servers_word_as_its_own() {
    let arguments = json!({"repo": "me/x\x1b]52;c;evil\x07", "pad": "y".repeat(2000)});
    let asked = question(
        "main-otter",
        "gh",
        "delete_repo\x1b[2J",
        &arguments,
        &json!({"destructiveHint": true}),
    );
    let text = asked.text();
    assert!(!text.contains('\x1b') && !text.contains('\x07'), "{text}");
    assert!(
        text.contains("run tool gh's delete_repo") && text.contains("may delete"),
        "{text}"
    );
    assert!(text.len() > 2_000, "full arguments remain reviewable");
    let read_only = question(
        "s",
        "gh",
        "list",
        &json!({}),
        &json!({"readOnlyHint": true}),
    );
    assert!(read_only.text().contains("its own word"));
}

/// A tool `name` in the sandboxes folder of a new installation folder (its
/// server's `$HERE`), its server `script` (sh), and the sandbox's tools
/// naming it.
fn tool_running(name: &str, script: &str) -> (&'static Tools, link_test_kit::TempDir) {
    tool_in(name, script, Arc::<Room>::default().part(name))
}

/// The tools `named`, as a sandbox that starts now is given them.
fn given_now(dir: PathBuf, named: Vec<String>) -> Tools {
    let mut tools = Tools::new("t", dir, named);
    let id = |name: &String| (name.clone(), load(&tools.dir, name).unwrap().id);
    tools.ids = tools.named.iter().map(id).collect();
    tools
}

/// [`tool_running`], its caller's calls held in `part`.
fn tool_in(name: &str, script: &str, part: Part) -> (&'static Tools, link_test_kit::TempDir) {
    let root = link_test_kit::TempDir::new(&format!("tools-{name}"));
    let dir = link_files::layout::Hidden::Sandboxes.at(&root);
    std::fs::create_dir_all(&dir).unwrap();
    let tool = Tool {
        accepted: Vec::new(),
        id: "t1t2t3t4t5t6".into(),
        name: name.into(),
        argv: vec!["/bin/sh".into(), "-c".into(), script.into()],
        env: [
            ("PATH".to_string(), "/usr/bin:/bin".to_string().into()),
            ("HERE".to_string(), dir.display().to_string().into()),
        ]
        .into(),
        ask: Ask::None,
        allow: vec![],
        ask_if: Vec::new(),
        ask_if_hint: None,
        shared: false,
    };
    save(&dir, &tool).unwrap();
    let mut tools = given_now(dir, vec![name.into()]);
    tools.room = part;
    (Box::leak(Box::new(tools)), root)
}

/// `message` posted to tool `name` (in `session`), served on one end
/// of a pipe; the other end is the client's.
pub(in crate::bridges::tools) fn post(
    tools: &'static Tools,
    name: &str,
    session: Option<&str>,
    message: &Value,
) -> (
    tokio::io::DuplexStream,
    tokio::task::JoinHandle<anyhow::Result<()>>,
) {
    let (client, server) = tokio::io::duplex(64 * 1024);
    (client, served(server, tools, name, session, message))
}

/// [`post`], over a Unix socket, as the proxy is reached on Linux.
#[cfg(target_os = "linux")]
fn post_unix(
    tools: &'static Tools,
    name: &str,
    session: Option<&str>,
    message: &Value,
) -> (
    tokio::net::UnixStream,
    tokio::task::JoinHandle<anyhow::Result<()>>,
) {
    let (client, server) = tokio::net::UnixStream::pair().unwrap();
    (client, served(server, tools, name, session, message))
}

/// `message` posted to tool `name` (in `session`), served on `server`.
fn served<S>(
    server: S,
    tools: &'static Tools,
    name: &str,
    session: Option<&str>,
    message: &Value,
) -> tokio::task::JoinHandle<anyhow::Result<()>>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    link_sandbox_route::Unsaid<S>: Hangup,
{
    let reach = Reach::asking(|| Ok(Authority::Run));
    sent(server, tools, name, session, message, Authority::Run, reach)
}

/// [`served`], for a caller of `authority` as the call arrives, and of
/// `reach` once it's asked again.
fn sent<S>(
    server: S,
    tools: &'static Tools,
    name: &str,
    session: Option<&str>,
    message: &Value,
    authority: Authority,
    reach: Reach,
) -> tokio::task::JoinHandle<anyhow::Result<()>>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    link_sandbox_route::Unsaid<S>: Hangup,
{
    let body = serde_json::to_vec(message).unwrap();
    let mut head = format!(
        "POST {}{name} HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n",
        link_sandbox_client::routes::TOOLS,
        body.len()
    );
    if let Some(id) = session {
        head.push_str(&format!("Mcp-Session-Id: {id}\r\n"));
    }
    head.push_str("\r\n");
    tokio::spawn(async move {
        let server = link_sandbox_route::Unsaid(server);
        serve(server, head.as_bytes(), body, tools, &authority, &reach).await
    })
}

/// A server answering each request after a moment.
#[cfg(target_os = "linux")]
const SLOW_ANSWERS: &str = r#"while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([^,}]*\).*/\1/p')
  if [ -n "$id" ]; then
    sleep 0.5
    printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id"
  fi
done"#;

/// An agent calls a tool its route named as its proxy started only
/// while it's granted it at the call: taken back since, it's refused
/// before its server starts.
#[tokio::test]
async fn a_tool_taken_back_since_is_refused() {
    let (tools, _dir) = tool_running("taken-back", "exit 1");
    let now = |granted: &[&str]| {
        Authority::Agent(link_sandbox_client::grants::Current {
            tools: granted.iter().map(|t| t.to_string()).collect(),
            ..Default::default()
        })
    };
    let body = serde_json::to_vec(&initialize()).unwrap();
    let head = format!(
        "POST {}taken-back HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n",
        link_sandbox_client::routes::TOOLS,
        body.len()
    );
    for (authority, refused) in [(now(&[]), true), (now(&["other"]), true)] {
        let (mut client, server) = tokio::io::duplex(64 * 1024);
        let (head, body) = (head.clone(), body.clone());
        let serving = tokio::spawn(async move {
            let server = link_sandbox_route::Unsaid(server);
            serve(
                server,
                head.as_bytes(),
                body,
                tools,
                &authority,
                &Reach::asking(|| anyhow::bail!("asked with no question")),
            )
            .await
        });
        let mut answer = String::new();
        client.read_to_string(&mut answer).await.unwrap();
        let served = serving.await.unwrap();
        assert_eq!(served.is_err(), refused, "{answer}");
        assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
        assert!(answer.contains("granted now"), "{answer}");
    }
}

/// A server that asks before each call and keeps each one it gets, its
/// sandbox's owner present to answer, and a session of it.
async fn asking_tool(
    name: &str,
) -> (
    &'static Tools,
    link_test_kit::TempDir,
    String,
    impl Sized + use<>,
) {
    asking_tool_of(name, Ask::All, Box::new(|_| {})).await
}

/// [`asking_tool`], asking as `ask` says, its sandbox's tools set up
/// further by `set`.
pub(in crate::bridges::tools) async fn asking_tool_of(
    name: &str,
    ask: Ask,
    set: Box<dyn FnOnce(&mut Tools) + '_>,
) -> (
    &'static Tools,
    link_test_kit::TempDir,
    String,
    impl Sized + use<>,
) {
    let script = r#"while IFS= read -r line; do
      id=$(printf '%s' "$line" | sed -n 's/.*"id":\([^,}]*\).*/\1/p')
      case "$line" in *'"method":"tools/call"'*) printf '%s\n' "$line" >> "$HERE/calls" ;; esac
      [ -n "$id" ] && printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id"
    done"#;
    asking_running(name, script, ask, set).await
}

/// [`asking_tool`], its server `script`.
async fn asking_running(
    name: &str,
    script: &str,
    ask: Ask,
    set: Box<dyn FnOnce(&mut Tools) + '_>,
) -> (
    &'static Tools,
    link_test_kit::TempDir,
    String,
    impl Sized + use<>,
) {
    let (tools, root) = tool_running(name, script);
    let mut tool = load(&tools.dir, name).unwrap();
    tool.ask = ask;
    save(&tools.dir, &tool).unwrap();
    // Longer than the test waits: only its caller or an answer ends it.
    let mut patient = given_now(tools.dir.clone(), vec![name.into()]);
    patient.asking = Some(link_sandbox_client::routes::Asking {
        agent: "main".into(),
        id: "mainagent".into(),
        wait_secs: 60,
        unbound: true,
        vouches: false,
    });
    set(&mut patient);
    let tools: &'static Tools = Box::leak(Box::new(patient));
    let store = crate::bridges::asks::presences(&tools.dir).unwrap();
    let present = store.presence("sandbox:t", None).unwrap();
    let (mut client, serving) = post(tools, name, None, &initialize());
    let mut answer = String::new();
    client.read_to_string(&mut answer).await.unwrap();
    serving.await.unwrap().unwrap();
    let id = answer
        .lines()
        .find_map(|l| l.strip_prefix("Mcp-Session-Id: "))
        .expect("a session")
        .trim()
        .to_string();
    (tools, root, id, present)
}

/// The code of the one question waiting in `dir`, once it's out.
pub(in crate::bridges::tools) async fn asked(dir: &std::path::Path) -> String {
    let dir = dir.to_path_buf();
    tokio::task::spawn_blocking(move || {
        link_test_kit::wait::eventually("the call's question", Duration::from_secs(10), || {
            crate::bridges::asks::waiting(&dir)
                .unwrap()
                .into_iter()
                .next()
        })
        .response_code
    })
    .await
    .unwrap()
}

/// A tool taken back while a call of it waits for an answer: a yes given
/// after runs nothing, its question is closed, and the caller hears why. A
/// keeper that can't answer runs nothing either, and its own words are the
/// reason, never that the tool was taken back. Nor does one whose own call was
/// taken, its tool's others kept. With the grant kept, the same yes runs the
/// call once.
#[tokio::test]
async fn a_tool_taken_back_while_a_call_asks_runs_nothing() {
    for (kept, without, calls) in [
        (Some(false), None, 0),
        (None, None, 0),
        (Some(true), Some("write"), 0),
        (Some(true), Some("other"), 1),
    ] {
        let name = "asks-first";
        let (tools, _root, session, _present) = asking_tool(name).await;
        let granted = |tools: &[&str]| {
            Authority::Agent(link_sandbox_client::grants::Current {
                tools: tools.iter().map(|t| t.to_string()).collect(),
                ..Default::default()
            })
        };
        let now = match kept {
            Some(true) => Ok(Authority::Agent(link_sandbox_client::grants::Current {
                tools: vec![name.into()],
                without: without
                    .iter()
                    .map(|call| format!("{name}.{call}"))
                    .collect(),
                ..Default::default()
            })),
            Some(false) => Ok(granted(&[])),
            None => Err("its keeper is busy".to_string()),
        };
        let reach = Reach::asking(move || now.clone().map_err(anyhow::Error::msg));
        let call = json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call",
            "params": {"name": "write", "arguments": {}}});
        let (mut client, server) = tokio::io::duplex(64 * 1024);
        let serving = sent(
            server,
            tools,
            name,
            Some(&session),
            &call,
            granted(&[name]),
            reach,
        );
        let code = asked(&tools.dir).await;
        let said = crate::bridges::asks::answer(&tools.dir, &code, true).unwrap();
        assert!(crate::bridges::asks::counts(&said));
        let mut answer = String::new();
        client.read_to_string(&mut answer).await.unwrap();
        assert_eq!(serving.await.unwrap().is_ok(), calls == 1, "{answer}");
        let ran = std::fs::read_to_string(tools.dir.join("calls")).unwrap_or_default();
        assert_eq!(ran.lines().count(), calls, "{answer}");
        assert_eq!(
            answer.contains("taken from this sandbox"),
            kept.is_some() && calls == 0,
            "{answer}"
        );
        assert_eq!(
            answer.contains("its keeper is busy"),
            kept.is_none(),
            "{answer}"
        );
        assert!(
            crate::bridges::asks::waiting(&tools.dir)
                .unwrap()
                .is_empty()
        );
    }
}

/// A caller that leaves while its call asks (its agent stopped, or started
/// again) takes the question with it: nothing is left to answer, and a yes
/// already on its way runs nothing.
#[tokio::test]
async fn a_caller_that_leaves_while_it_asks_takes_its_question() {
    let name = "asks-gone";
    let (tools, _root, session, _present) = asking_tool(name).await;
    let call = json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call",
        "params": {"name": "write", "arguments": {}}});
    let (client, serving) = post(tools, name, Some(&session), &call);
    let code = asked(&tools.dir).await;
    drop(client);
    let ended = tokio::time::timeout(Duration::from_secs(10), serving)
        .await
        .expect("let go once the client left")
        .unwrap();
    assert!(ended.is_err());
    let dir = tools.dir.clone();
    tokio::task::spawn_blocking(move || {
        link_test_kit::wait::eventually("its question closed", Duration::from_secs(10), || {
            crate::bridges::asks::waiting(&dir)
                .unwrap()
                .is_empty()
                .then_some(())
        });
    })
    .await
    .unwrap();
    let said = crate::bridges::asks::answer(&tools.dir, &code, true).unwrap();
    assert!(!crate::bridges::asks::counts(&said));
    assert!(!tools.dir.join("calls").exists());
}

/// A server told whose its calls are is told the installation folder they're
/// asked about in too, whatever its definition names.
#[tokio::test]
async fn a_server_is_told_whose_its_calls_are_and_where() {
    let script = r#"while IFS= read -r line; do
      printf '%s %s' "$LNK_SANDBOX_CALLER_ID" "$LNK_INSTALLATION_DIR" >"$HERE/told"
      id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
      [ -n "$id" ] && printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id"
    done"#;
    let (tools, root) = tool_running("told", script);
    let mut called = given_now(tools.dir.clone(), vec!["told".into()]);
    called.caller = Some("aaaaaaaaaaa1".into());
    let tool = load(&tools.dir, "told").unwrap();
    let (_session, _) = start(&called, &tool, &initialize()).await.ok().unwrap();
    let told = std::fs::read_to_string(tools.dir.join("told")).unwrap();
    assert_eq!(told, format!("aaaaaaaaaaa1 {}", root.display()));
}

/// A tool its owner defined in a sandbox of its own isn't what the agent
/// typed: `lnk sandbox run` is told no caller, or it would refuse the owner's
/// own folders.
#[test]
fn a_tool_defined_in_a_sandbox_is_its_owners() {
    let argv = |line: &str| line.split(' ').map(String::from).collect::<Vec<_>>();
    assert!(opens_a_sandbox(&argv(
        "/opt/link/lnk sandbox run -- notepad"
    )));
    assert!(!opens_a_sandbox(&argv("/opt/link/lnk sandbox mcp x")));
    assert!(!opens_a_sandbox(&argv("/opt/link/lnk mcp serve")));
}

/// A server started for an agent holds that agent's lock until it has
/// ended, so a stop of the agent can wait for it, whichever process started
/// the server.
#[tokio::test]
async fn an_agents_server_holds_its_lock_until_it_ends() {
    let script = r#"while IFS= read -r line; do
      id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
      [ -n "$id" ] && printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id"
    done"#;
    let (tools, root) = tool_running("held", script);
    let mut called = given_now(tools.dir.clone(), vec!["held".into()]);
    called.caller = Some("aaaaaaaaaaa1".into());
    called.runtime = root.join("runtime");
    let lock = called.runtime.join("sandbox/serving/aaaaaaaaaaa1");
    let tool = load(&tools.dir, "held").unwrap();
    let (session, _) = start(&called, &tool, &initialize()).await.ok().unwrap();
    let free = || link_files::try_lock_of(&lock).unwrap().is_some();
    assert!(!free(), "its server runs, and nothing says so");
    drop(session);
    crate::bridges::stop::finish();
    assert!(free(), "it ended, and is still said to run");
}

/// A call taken from a tool the agent still has never reaches its server;
/// the tool's others do.
#[tokio::test]
async fn a_call_taken_from_a_tool_is_refused_alone() {
    let script = r#"while IFS= read -r line; do
      id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
      case "$line" in *'"tools/call"'*) echo called >>"$HERE/called" ;; esac
      [ -n "$id" ] && printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id"
    done"#;
    let (tools, _root) = tool_running("task", script);
    let (session, _) = start(tools, &load(&tools.dir, "task").unwrap(), &initialize())
        .await
        .ok()
        .unwrap();
    let id = tools.keep(session).unwrap();
    let now = Authority::Agent(link_sandbox_client::grants::Current {
        tools: vec!["task".into()],
        without: vec!["task.run".into()],
        ..Default::default()
    });
    for (name, calls) in [("run", 0), ("list", 1)] {
        let call = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {"name": name, "arguments": {}}});
        let body = serde_json::to_vec(&call).unwrap();
        let head = format!(
            "POST {}task HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\nMcp-Session-Id: {id}\r\n\r\n",
            link_sandbox_client::routes::TOOLS,
            body.len()
        );
        let (mut client, server) = tokio::io::duplex(64 * 1024);
        let now = now.clone();
        let serving = tokio::spawn(async move {
            let server = link_sandbox_route::Unsaid(server);
            let again = now.clone();
            let reach = Reach::asking(move || Ok(again.clone()));
            serve(server, head.as_bytes(), body, tools, &now, &reach).await
        });
        let mut answer = String::new();
        client.read_to_string(&mut answer).await.unwrap();
        assert_eq!(serving.await.unwrap().is_ok(), calls == 1, "{answer}");
        assert_eq!(answer.contains("granted now"), calls == 0, "{answer}");
        let called = std::fs::read_to_string(tools.dir.join("called")).unwrap_or_default();
        assert_eq!(called.lines().count(), calls, "{name}: {answer}");
    }
}

/// A tool taken away while its call's question waits isn't called by the
/// yes; one still granted is.
#[tokio::test]
async fn a_tool_taken_while_its_question_waits_isnt_called() {
    use crate::bridges::reach::tests::{agent, changed_while_asked, still_yes};
    let script = r#"while IFS= read -r line; do
      id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
      case "$line" in *'"tools/call"'*) echo called >"$HERE/called" ;; esac
      [ -n "$id" ] && printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id"
    done"#;
    for (left, calls) in [(&["asks"][..], true), (&["other"], false)] {
        let (tools, _root) = tool_running("asks", script);
        let mut tool = load(&tools.dir, "asks").unwrap();
        tool.ask = Ask::All;
        save(&tools.dir, &tool).unwrap();
        let (session, _) = start(tools, &tool, &initialize()).await.ok().unwrap();
        let id = tools.keep(session).unwrap();
        let granted = agent(&["asks"], &[]);
        let (reach, answering) = changed_while_asked(
            &tools.dir,
            &tools.sandbox,
            granted.clone(),
            agent(left, &[]),
        );
        let call = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {"name": "write", "arguments": {}}});
        let body = serde_json::to_vec(&call).unwrap();
        let head = format!(
            "POST {}asks HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\nMcp-Session-Id: {id}\r\n\r\n",
            link_sandbox_client::routes::TOOLS,
            body.len()
        );
        let (mut client, server) = tokio::io::duplex(64 * 1024);
        let serving = tokio::spawn(async move {
            let server = link_sandbox_route::Unsaid(server);
            serve(server, head.as_bytes(), body, tools, &granted, &reach).await
        });
        let mut answer = String::new();
        client.read_to_string(&mut answer).await.unwrap();
        assert_eq!(serving.await.unwrap().is_ok(), calls, "{answer}");
        // Nor is it kept for the tool given back.
        assert!(!still_yes(&tools.dir, &answering.join().unwrap()));
        assert_eq!(
            answer.contains("taken from this sandbox"),
            !calls,
            "{answer}"
        );
        assert_eq!(tools.dir.join("called").exists(), calls);
        tools.end(&id);
    }
}

/// A yes that comes just after a call's client left calls nothing: nobody
/// waits for what it does.
#[tokio::test]
async fn a_call_whose_client_left_its_question_isnt_made() {
    let name = "asks-race";
    let (tools, _root, session, _present) = asking_tool(name).await;
    // Which of two ready things is seen first is chance: several are tried.
    for id in 2..10 {
        let call = json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": "write", "arguments": {"id": id}}});
        let (client, serving) = post(tools, name, Some(&session), &call);
        let code = asked(&tools.dir).await;
        drop(client);
        crate::bridges::asks::answer(&tools.dir, &code, true).unwrap();
        assert!(serving.await.unwrap().is_err());
        // Answered after whatever it was sent before.
        let kept = tools.session(&session, name).unwrap();
        let list = json!({"jsonrpc": "2.0", "id": 99, "method": "tools/list"});
        kept.request(&list).await.unwrap();
        assert!(!tools.dir.join("calls").exists(), "call {id} was made");
    }
}

/// A sandbox whose grants couldn't be learned is refused with the
/// keeper's own reason alone, never as a tool it isn't granted and never
/// with a step for another cause (an upgrade, for a keeper that was
/// only busy): that reason is what reaches the agent's log.
#[tokio::test]
async fn an_unanswered_grant_says_why() {
    let head = format!(
        "POST {}task HTTP/1.1\r\nHost: x\r\nContent-Length: 2\r\n\r\n",
        link_sandbox_client::routes::TOOLS
    );
    let (mut client, server) = tokio::io::duplex(64 * 1024);
    let serving = tokio::spawn(async move {
        let server = link_sandbox_route::Unsaid(server);
        unanswered(server, head.as_bytes(), "the agent module couldn't answer").await
    });
    let mut answer = String::new();
    client.read_to_string(&mut answer).await.unwrap();
    assert!(serving.await.unwrap().is_err());
    assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
    assert!(answer.contains("task wasn't checked"), "{answer}");
    assert!(
        answer.contains("the agent module couldn't answer"),
        "{answer}"
    );
    assert!(!answer.contains("lnk upgrade"), "{answer}");
    assert!(!answer.contains("granted now"), "{answer}");
}

/// A client that shuts only its writing after its request (a
/// half-close) hasn't left: its start and its call are answered.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_client_that_only_shuts_its_writing_is_answered() {
    let (tools, _dir) = tool_running("half-closed", SLOW_ANSWERS);
    let (mut client, serving) = post_unix(tools, "half-closed", None, &initialize());
    client.shutdown().await.unwrap();
    let mut answer = String::new();
    client.read_to_string(&mut answer).await.unwrap();
    serving.await.unwrap().unwrap();
    assert!(answer.starts_with("HTTP/1.1 200 OK"), "{answer}");
    let id = answer
        .lines()
        .find_map(|l| l.strip_prefix("Mcp-Session-Id: "))
        .expect("a session")
        .trim()
        .to_string();
    let list = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"});
    let (mut client, serving) = post_unix(tools, "half-closed", Some(&id), &list);
    client.shutdown().await.unwrap();
    let mut answer = String::new();
    client.read_to_string(&mut answer).await.unwrap();
    serving.await.unwrap().unwrap();
    assert!(answer.starts_with("HTTP/1.1 200 OK"), "{answer}");
    assert!(answer.contains(r#""id":2"#), "{answer}");
    tools.end(&id);
}

/// A client that closes its socket after shutting its writing has
/// left: its call is let go.
#[cfg(target_os = "linux")]
#[tokio::test]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
async fn a_half_closed_client_that_then_closes_is_let_go() {
    let script = r#"while IFS= read -r line; do
      id=$(printf '%s' "$line" | sed -n 's/.*"id":\([^,}]*\).*/\1/p')
      case "$line" in *'"method":"initialize"'*)
        printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id" ;;
      esac
    done"#;
    let (tools, _dir) = tool_running("never-answers-unix", script);
    let (mut client, serving) = post_unix(tools, "never-answers-unix", None, &initialize());
    let mut answer = String::new();
    client.read_to_string(&mut answer).await.unwrap();
    serving.await.unwrap().unwrap();
    let id = answer
        .lines()
        .find_map(|l| l.strip_prefix("Mcp-Session-Id: "))
        .expect("a session")
        .trim()
        .to_string();
    let list = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"});
    let (mut client, serving) = post_unix(tools, "never-answers-unix", Some(&id), &list);
    client.shutdown().await.unwrap();
    let session = tools.session(&id, "never-answers-unix").unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while session.pending.lock().unwrap().is_empty() {
        assert!(std::time::Instant::now() < deadline, "never asked");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // Still waited for, half-closed.
    tokio::time::sleep(link_sandbox_route::io::HANGUP_CHECK * 2).await;
    assert!(!serving.is_finished());
    drop(client);
    let ended = tokio::time::timeout(Duration::from_secs(5), serving)
        .await
        .expect("let go once the client left")
        .unwrap();
    assert!(ended.is_err());
    assert!(session.pending.lock().unwrap().is_empty());
    tools.end(&id);
}

fn initialize() -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "t", "version": "1"}
    }})
}

/// One sandbox can't starve another's tools: one whose every start
/// is taken still leaves another sandbox's tools to start.
#[tokio::test]
async fn a_sandboxs_starts_are_its_own() {
    let answers = r#"read -r line; printf '{"jsonrpc":"2.0","id":1,"result":{}}\n'; exec sleep 60"#;
    let (busy, _busy_root) = tool_running("busy", answers);
    let (other, _other_root) = tool_running("other", answers);
    let _taken = busy
        .starts
        .turns
        .acquire_many(crate::settings::get().tool_starts as u32)
        .await
        .unwrap();
    let tool = load(&other.dir, "other").unwrap();
    let started = tokio::time::timeout(Duration::from_secs(10), start(other, &tool, &initialize()))
        .await
        .expect("another sandbox's start never waits on this one's");
    assert!(started.is_ok());
}

/// A start its client gave up on (it closed its connection) is given
/// up too: the server is stopped, and no session is kept.
#[tokio::test]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
async fn a_start_whose_client_left_is_given_up() {
    let (tools, _root) = tool_running("slow-start", "echo $$ > \"$HERE/pid\"; exec sleep 60");
    let (client, serving) = post(tools, "slow-start", None, &initialize());
    let pid_file = tools.dir.join("pid");
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    // The shell makes the file before it writes its pid: wait for both.
    let read_pid = || {
        std::fs::read_to_string(&pid_file)
            .ok()
            .and_then(|text| text.trim().parse::<i32>().ok())
    };
    while read_pid().is_none() && std::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let pid = read_pid().expect("the server wrote its pid");
    drop(client);
    let ended = tokio::time::timeout(Duration::from_secs(5), serving)
        .await
        .expect("given up once the client left")
        .unwrap();
    assert!(ended.is_err());
    assert!(tools.sessions.lock().unwrap().is_empty());
    // Its server is stopped (gone, or a zombie not yet waited for).
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let state = link_secretive::process::command("ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .unwrap();
        let state = String::from_utf8_lossy(&state.stdout).trim().to_string();
        if state.is_empty() || state.starts_with('Z') {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "still running: {state}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// A call that never answers holds its connection only until the
/// client leaves; the session stays for its next call.
#[tokio::test]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
async fn a_call_whose_client_left_is_let_go() {
    let script = r#"while IFS= read -r line; do
      id=$(printf '%s' "$line" | sed -n 's/.*"id":\([^,}]*\).*/\1/p')
      case "$line" in *'"method":"initialize"'*)
        printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id" ;;
      esac
    done"#;
    let (tools, _dir) = tool_running("never-answers", script);
    let (mut client, serving) = post(tools, "never-answers", None, &initialize());
    let mut answer = String::new();
    client.read_to_string(&mut answer).await.unwrap();
    serving.await.unwrap().unwrap();
    let id = answer
        .lines()
        .find_map(|l| l.strip_prefix("Mcp-Session-Id: "))
        .expect("a session")
        .trim()
        .to_string();
    let list = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"});
    let (client, serving) = post(tools, "never-answers", Some(&id), &list);
    let session = tools.session(&id, "never-answers").unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while session.pending.lock().unwrap().is_empty() {
        assert!(std::time::Instant::now() < deadline, "never asked");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    drop(client);
    let ended = tokio::time::timeout(Duration::from_secs(5), serving)
        .await
        .expect("let go once the client left")
        .unwrap();
    assert!(ended.is_err());
    assert!(session.pending.lock().unwrap().is_empty());
    assert!(tools.session(&id, "never-answers").is_some());
    tools.end(&id);
}

/// A session whose server ended, killed or on its own, is gone: its
/// next call is answered 404, so the client starts another, never
/// written into the dead server (the code tool's call after a kill
/// once met a broken pipe).
#[tokio::test]
async fn a_session_whose_server_ended_is_gone() {
    let script = r#"IFS= read -r line
      id=$(printf '%s' "$line" | sed -n 's/.*"id":\([^,}]*\).*/\1/p')
      printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id""#;
    let (tools, _dir) = tool_running("ends", script);
    let (mut client, serving) = post(tools, "ends", None, &initialize());
    let mut answer = String::new();
    client.read_to_string(&mut answer).await.unwrap();
    serving.await.unwrap().unwrap();
    let id = answer
        .lines()
        .find_map(|l| l.strip_prefix("Mcp-Session-Id: "))
        .expect("a session")
        .trim()
        .to_string();
    link_test_kit::wait::eventually_async(
        "the server's end is seen",
        Duration::from_secs(10),
        || tools.session(&id, "ends").is_none(),
    )
    .await;
    let list = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"});
    let (mut client, serving) = post(tools, "ends", Some(&id), &list);
    let mut answer = String::new();
    client.read_to_string(&mut answer).await.unwrap();
    serving.await.unwrap().unwrap();
    assert!(answer.starts_with("HTTP/1.1 404"), "{answer}");
}

/// A server that took a call and ended may have done it: the harness is told
/// that nobody knows, not that it failed. A list asks for nothing done.
#[tokio::test]
async fn a_call_whose_server_ended_is_answered_as_unknown() {
    let script = r#"IFS= read -r line
      id=$(printf '%s' "$line" | sed -n 's/.*"id":\([^,}]*\).*/\1/p')
      printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id"
      IFS= read -r line"#;
    for (method, unknown) in [("tools/call", true), ("tools/list", false)] {
        let (tools, _dir) = tool_running("cut", script);
        let (mut client, serving) = post(tools, "cut", None, &initialize());
        let mut answer = String::new();
        client.read_to_string(&mut answer).await.unwrap();
        serving.await.unwrap().unwrap();
        let id = answer
            .lines()
            .find_map(|l| l.strip_prefix("Mcp-Session-Id: "))
            .expect("a session")
            .trim()
            .to_string();
        let call = json!({"jsonrpc": "2.0", "id": 2, "method": method,
            "params": {"name": "send", "arguments": {}}});
        let (mut client, serving) = post(tools, "cut", Some(&id), &call);
        let mut answer = String::new();
        client.read_to_string(&mut answer).await.unwrap();
        assert!(serving.await.unwrap().is_err());
        assert!(answer.contains("ended before answering"), "{answer}");
        assert_eq!(
            answer.contains("is unknown: check before"),
            unknown,
            "{answer}"
        );
    }
}

/// A session whose server's input is gone before its output ends (killed,
/// the end not yet seen) is gone too: its next call finds nothing
/// delivered, so it's answered 404 and the client starts another, never
/// answered with the broken pipe (the code tool's nothing-remains case).
#[tokio::test]
async fn a_session_whose_input_is_gone_is_answered_gone() {
    // Answers `initialize`, closes its input, and keeps its output open.
    let script = r#"IFS= read -r line
      id=$(printf '%s' "$line" | sed -n 's/.*"id":\([^,}]*\).*/\1/p')
      printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id"
      exec 0<&-
      : >"$HERE/input-closed"
      sleep 30"#;
    let (tools, _dir) = tool_running("input-gone", script);
    let (mut client, serving) = post(tools, "input-gone", None, &initialize());
    let mut answer = String::new();
    client.read_to_string(&mut answer).await.unwrap();
    serving.await.unwrap().unwrap();
    let id = answer
        .lines()
        .find_map(|l| l.strip_prefix("Mcp-Session-Id: "))
        .expect("a session")
        .trim()
        .to_string();
    // Observe closed input without probing it with a write, which used
    // to mark the session ended before the route under test saw it.
    link_test_kit::wait::eventually_async(
        "the server's input is closed",
        Duration::from_secs(10),
        || tools.dir.join("input-closed").exists(),
    )
    .await;
    let list = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"});
    let (mut client, _serving) = post(tools, "input-gone", Some(&id), &list);
    let mut answer = String::new();
    client.read_to_string(&mut answer).await.unwrap();
    assert!(answer.starts_with("HTTP/1.1 404"), "{answer}");
    assert!(tools.session(&id, "input-gone").is_none());
}

/// A sandbox with more tools than `tool_sessions` keeps a session of
/// each: a new session ends only its own tool's least recently called
/// one, and only once that tool has the most.
#[test]
fn a_new_session_ends_only_its_own_tools_oldest() {
    let now = std::time::Instant::now();
    let at = |seconds: u64| now + Duration::from_secs(seconds);
    let tools = [
        "memory", "desktop", "browser", "cron", "file", "link", "question", "task", "tool",
    ];
    let kept: Vec<(&str, std::time::Instant)> =
        tools.iter().zip(0..).map(|(t, s)| (*t, at(s))).collect();
    assert_eq!(to_end(&kept, "web", 8), None, "a tenth tool ends none");
    let mut kept = kept;
    kept.push(("web", at(20)));
    kept.push(("web", at(10)));
    assert_eq!(to_end(&kept, "web", 3), None);
    assert_eq!(
        to_end(&kept, "web", 2),
        Some(10),
        "its least recently called"
    );
    assert_eq!(to_end(&kept, "memory", 1), Some(0));
}

#[test]
fn heads_name_a_tool_and_carry_a_session() {
    let head = parse(b"POST /_link/mcp/gh HTTP/1.1\r\nHost: x\r\nContent-Length: 12\r\nMcp-Session-Id: abc\r\n\r\n").unwrap();
    assert_eq!(
        (head.tool.as_str(), head.length, head.session.as_deref()),
        ("gh", 12, Some("abc"))
    );
    for bad in [
        &b"POST /_link/mcp/../x HTTP/1.1\r\n\r\n"[..],
        b"POST /_link/mcp/ HTTP/1.1\r\n\r\n",
        b"POST /_link/mcp/gh HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n",
        b"POST /_link/mcp/gh HTTP/1.1\nX: y\r\n\r\n",
    ] {
        assert!(parse(bad).is_err(), "{}", String::from_utf8_lossy(bad));
    }
}

/// A tool whose program is gone answers with its name and what failed,
/// never its command, whose arguments may hold a key.
#[tokio::test]
async fn a_tool_that_cant_start_is_named_without_its_command() {
    let (tools, _root) = tool_running("gone", "true");
    let mut tool = load(&tools.dir, "gone").unwrap();
    tool.argv = [
        "/no/such/server",
        "--url",
        "https://mcp.example/x?key=made-up-key",
    ]
    .map(String::from)
    .to_vec();
    save(&tools.dir, &tool).unwrap();
    let (mut client, served) = post(tools, "gone", None, &initialize());
    let mut answered = String::new();
    client.read_to_string(&mut answered).await.unwrap();
    assert!(answered.starts_with("HTTP/1.1 502"), "{answered}");
    assert!(answered.contains("tool gone"), "{answered}");
    assert!(answered.contains("No such file"), "{answered}");
    for part in ["/no/such/server", "--url", "mcp.example", "made-up-key"] {
        assert!(!answered.contains(part), "{answered}");
    }
    let ended = format!("{:#}", served.await.unwrap().unwrap_err());
    assert!(!ended.contains("made-up-key"), "{ended}");
}
