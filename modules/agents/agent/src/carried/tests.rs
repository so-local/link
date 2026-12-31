use std::collections::BTreeMap;

use link_harness_contract::asp::forms::{By, Message, Note, Skill};

use super::*;

fn spec() -> Spec {
    toml::from_str("[instructions]\nskills = \"link\"").unwrap()
}

fn said(by: By, text: &str) -> Message {
    Message {
        by,
        text: text.into(),
    }
}

/// A harness as `lnk agent harness set` meets it: what it exports and takes in
/// over ASP, and what it reads of the agent's own folder at a start.
/// Link Harness keeps its memory in the agent's notes and its skills in
/// the agent's own folder; OpenClaw takes in no sessions.
struct Fake {
    name: &'static str,
    takes_sessions: bool,
    link: bool,
    sessions: BTreeMap<String, Vec<SessionUpdate>>,
    memory: Vec<Note>,
    skills: Vec<Skill>,
    /// What it read at its last start: who else remembered what, and the
    /// agent's skills.
    remembered: Vec<Note>,
    folder_skills: Vec<String>,
}

impl Fake {
    fn new(name: &'static str, takes_sessions: bool, link: bool) -> Self {
        Fake {
            name,
            takes_sessions,
            link,
            sessions: BTreeMap::new(),
            memory: Vec::new(),
            skills: Vec::new(),
            remembered: Vec::new(),
            folder_skills: Vec::new(),
        }
    }

    fn export(&self) -> asp::State {
        let sessions = self
            .sessions
            .iter()
            .map(|(id, updates)| Session {
                evidence: None,
                harness: None,
                tools: None,
                session_id: id.clone().into(),
                title: None,
                updates: updates.clone(),
            })
            .collect();
        asp::State {
            sessions: Some(sessions),
            memory: (!self.link).then(|| self.memory.clone()),
            skills: (!self.link).then(|| self.skills.clone()),
            ..asp::State::default()
        }
    }

    fn import(&mut self, state: asp::State) {
        if !self.takes_sessions {
            return;
        }
        // The session it had for a thread stays, the thread the import's.
        for session in state.sessions.into_iter().flatten() {
            let id = session.session_id.0.to_string();
            if let Some(before) = self.sessions.insert(id.clone(), session.updates) {
                self.sessions.insert(format!("{id}#before"), before);
            }
        }
    }

    fn start(&mut self, own: &Path) {
        self.remembered = crate::identity::remembered(own)
            .unwrap()
            .into_iter()
            .filter(|n| n.source.as_deref() != Some(self.name))
            .collect();
        self.folder_skills = crate::skills::list(own)
            .unwrap()
            .into_iter()
            .map(|s| s.name)
            .collect();
    }

    /// A turn on the owner's chat, a memory and a skill, each `n`'s.
    fn work(&mut self, own: &Path, n: usize) {
        let thread = self.sessions.entry("telegram:42".into()).or_default();
        thread.extend(
            Session::of_messages(
                "fake".into(),
                None,
                &[
                    said(By::User, &format!("test-conversation-{n}")),
                    said(By::Agent, "ok"),
                ],
            )
            .updates,
        );
        let non_text: Vec<SessionUpdate> = serde_json::from_value(serde_json::json!([
            {"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": format!("test-thinking-{n}")}},
            {"sessionUpdate": "tool_call", "toolCallId": format!("c{n}"), "name": "file__read", "title": "Read", "rawInput": {"file_path": "notes.md"}},
            {"sessionUpdate": "tool_call_update", "toolCallId": format!("c{n}"), "status": "completed", "rawOutput": format!("test-tool-{n}")},
            {"sessionUpdate": "user_message_chunk", "content": {"type": "resource", "resource": {
                "uri": format!("attachment:test-resource-{n}"), "mimeType": "text/plain", "text": format!("test-resource-{n}")
            }}}
        ])).unwrap();
        thread.extend(non_text);
        let (memory, skill) = (format!("test-memory-{n}"), format!("test-skill-{n}"));
        let text = format!("---\nname: {skill}\ndescription: {skill}\n---\nSay test.\n");
        match self.link {
            true => {
                let notes = own.join(layout::NOTES);
                let old = std::fs::read_to_string(&notes).unwrap_or_default();
                std::fs::create_dir_all(notes.parent().unwrap()).unwrap();
                std::fs::write(&notes, format!("- {memory}\n{old}")).unwrap();
                let dir = own.join(layout::SKILLS).join(&skill);
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(dir.join("SKILL.md"), text).unwrap();
            }
            false => {
                self.memory.push(Note {
                    path: format!("MEMORY-{n}.md"),
                    text: memory,
                    source: None,
                    deleted: false,
                });
                self.skills.push(Skill {
                    name: skill,
                    files: [("SKILL.md".to_string(), text)].into(),
                });
            }
        }
    }

    fn holds(&self) -> String {
        let mut all: Vec<String> = Vec::new();
        all.push(serde_json::to_string(&self.sessions).unwrap());
        all.extend(
            self.memory
                .iter()
                .chain(&self.remembered)
                .map(|n| n.text.clone()),
        );
        all.extend(self.skills.iter().map(|s| s.name.clone()));
        all.extend(self.folder_skills.iter().cloned());
        all.join("\n")
    }
}

/// `lnk agent harness set`: out of `from`, into `to`, `to` started.
fn switch(own: &Path, from: &Fake, to: &mut Fake) {
    left(&spec(), own, from.name, &from.export()).unwrap();
    to.import(elsewhere(own, to.name).unwrap());
    to.start(own);
}

/// Hermes, OpenClaw, Link Harness, OpenClaw, Hermes: a conversation, a
/// memory and a skill added at each, every one present at the end.
#[test]
fn nothing_is_lost_on_a_round_trip() {
    let own = link_test_kit::TempDir::new("carried-round-trip");
    let mut hermes = Fake::new("hermes", true, false);
    let mut openclaw = Fake::new("openclaw", false, false);
    let mut link = Fake::new("link", true, true);
    hermes.start(&own);
    hermes.work(&own, 1);
    switch(&own, &hermes, &mut openclaw);
    openclaw.work(&own, 2);
    switch(&own, &openclaw, &mut link);
    link.work(&own, 3);
    switch(&own, &link, &mut openclaw);
    openclaw.work(&own, 4);
    switch(&own, &openclaw, &mut hermes);
    hermes.work(&own, 5);
    let held = hermes.holds();
    for n in 1..=5 {
        for what in [
            "conversation",
            "memory",
            "skill",
            "thinking",
            "tool",
            "resource",
        ] {
            let one = format!("test-{what}-{n}");
            assert!(held.contains(&one), "{one} is lost: {held}");
        }
    }
    // Its chat follows the conversation it left last: OpenClaw's.
    let chat = Session {
        evidence: None,
        harness: None,
        tools: None,
        session_id: "telegram:42".into(),
        title: None,
        updates: hermes.sessions["telegram:42"].clone(),
    }
    .messages();
    assert_eq!(chat[0].text, "test-conversation-2");
    assert_eq!(chat[2].text, "test-conversation-4");
}

#[test]
fn a_conversation_one_holds_already_isn_t_imported_again() {
    let own = link_test_kit::TempDir::new("carried-held");
    let mut hermes = Fake::new("hermes", true, false);
    let mut link = Fake::new("link", true, true);
    hermes.work(&own, 1);
    switch(&own, &hermes, &mut link);
    assert_eq!(
        Session {
            evidence: None,
            harness: None,
            tools: None,
            session_id: "telegram:42".into(),
            title: None,
            updates: link.sessions["telegram:42"].clone()
        }
        .messages()
        .len(),
        2
    );
    // Back, nothing new: nothing to take in.
    let state = link.export();
    left(&spec(), &own, "link", &state).unwrap();
    assert_eq!(elsewhere(&own, "hermes").unwrap().sessions, Some(vec![]));
    // Went on there: the whole of it, on its thread.
    link.work(&own, 2);
    left(&spec(), &own, "link", &link.export()).unwrap();
    let carried = elsewhere(&own, "hermes").unwrap().sessions.unwrap();
    assert_eq!(carried.len(), 1);
    assert_eq!(carried[0].session_id.0.as_ref(), "telegram:42");
    assert_eq!(carried[0].messages().len(), 4);
    // Named for the harness it came from, so a copy beside one is too.
    assert_eq!(carried[0].harness.as_deref(), Some("link"));
}

#[test]
fn a_harness_s_kept_state_is_refused_under_another_s_name() {
    let own = link_test_kit::TempDir::new("carried-name");
    assert!(keep(&own, "../hermes", &asp::State::default()).is_err());
    keep(&own, "hermes", &asp::State::default()).unwrap();
    keep(&own, "link", &asp::State::default()).unwrap();
    keep(&own, "hermes", &asp::State::default()).unwrap();
    let names: Vec<String> = kept(&own)
        .unwrap()
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, ["link", "hermes"]);
}

#[test]
fn equal_text_does_not_hide_non_text_divergence_or_another_thread() {
    use link_harness_contract::asp::acp::schema::v1::{
        ContentBlock, ContentChunk, SessionUpdate, TextContent,
    };
    let own = link_test_kit::TempDir::new("carried-non-text");
    let session = |id: &str, thought: &str| Session {
        evidence: None,
        harness: None,
        tools: None,
        session_id: id.to_string().into(),
        title: None,
        updates: vec![
            SessionUpdate::UserMessageChunk(ContentChunk::new(ContentBlock::Text(
                TextContent::new("Same text"),
            ))),
            SessionUpdate::AgentThoughtChunk(ContentChunk::new(ContentBlock::Text(
                TextContent::new(thought),
            ))),
        ],
    };
    for (name, state) in [
        (
            "hermes",
            asp::State {
                sessions: Some(vec![session("chat:mainmainmain", "One branch")]),
                ..asp::State::default()
            },
        ),
        (
            "link",
            asp::State {
                sessions: Some(vec![session("chat:mainmainmain", "Other branch")]),
                ..asp::State::default()
            },
        ),
        (
            "codex",
            asp::State {
                sessions: Some(vec![session("chat:otherotherot", "One branch")]),
                ..asp::State::default()
            },
        ),
    ] {
        keep(&own, name, &state).unwrap();
    }
    let carried = elsewhere(&own, "openclaw").unwrap().sessions.unwrap();
    assert_eq!(carried.len(), 3);
    let from_link = elsewhere(&own, "link").unwrap().sessions.unwrap();
    assert_eq!(from_link.len(), 2);
    assert!(
        from_link
            .iter()
            .any(|session| &*session.session_id.0 == "chat:otherotherot")
    );
    assert!(
        from_link
            .iter()
            .any(|item| item.updates == session("chat:mainmainmain", "One branch").updates)
    );
}

/// A conversation limited to some of the agent's tools stays limited
/// through a harness that keeps no such list, and went on there.
#[test]
fn a_limit_on_tools_passes_through_a_harness_that_keeps_none() {
    use link_harness_contract::asp::acp::schema::v1::{ContentBlock, ContentChunk, TextContent};
    let own = link_test_kit::TempDir::new("carried-limits");
    let session = |texts: &[&str], tools: Option<&str>| {
        let said = |text: &&str| {
            SessionUpdate::UserMessageChunk(ContentChunk::new(ContentBlock::Text(
                TextContent::new(*text),
            )))
        };
        Session {
            evidence: None,
            harness: None,
            tools: tools.map(|tool| vec![tool.to_string()]),
            session_id: "task:aaaaaaaaaaaa".to_string().into(),
            title: None,
            updates: texts.iter().map(said).collect(),
        }
    };
    for (name, session) in [
        ("mini", session(&["Look."], Some("memory__search"))),
        ("codex", session(&["Look.", "Again."], None)),
    ] {
        let state = asp::State {
            sessions: Some(vec![session]),
            ..asp::State::default()
        };
        keep(&own, name, &state).unwrap();
    }
    let carried = elsewhere(&own, "link").unwrap().sessions.unwrap();
    assert_eq!(carried.len(), 1);
    assert_eq!(carried[0].updates.len(), 2);
    assert_eq!(carried[0].tools, Some(vec!["memory__search".to_string()]));
}

/// A copy of a limited conversation keeps its limit under its new name,
/// on every harness after one that keeps no limit: named for its harness,
/// or, where that name is too long or taken, by what it holds.
#[test]
fn a_copy_keeps_the_tools_its_thread_is_limited_to() {
    let own = link_test_kit::TempDir::new("carried-tools-copies");
    let session = |id: &str, texts: &[&str], tools: Option<&str>| {
        let said = texts
            .iter()
            .map(|text| said(By::User, text))
            .collect::<Vec<_>>();
        let mut session = Session::of_messages(id.to_string().into(), None, &said);
        session.tools = tools.map(|tool| vec![tool.to_string()]);
        session
    };
    let left = |name: &str, sessions: Vec<Session>| {
        let state = asp::State {
            sessions: Some(sessions),
            ..asp::State::default()
        };
        keep(&own, name, &state).unwrap();
        state
    };
    let limits = |to: &str| -> BTreeMap<String, Option<Vec<String>>> {
        let sessions = elsewhere(&own, to).unwrap().sessions.unwrap();
        let each = sessions.into_iter();
        each.map(|s| (s.session_id.0.to_string(), s.tools))
            .collect()
    };
    let only = Some(vec!["memory__search".to_string()]);
    let (short, long) = ("task:aaaaaaaaaaaa", format!("task:{}", "b".repeat(120)));
    let mut own_sessions: Vec<_> = [short, &long]
        .map(|id| session(id, &["Look."], Some("memory__search")))
        .into();
    left("link", own_sessions.clone());
    // Both went another way on Codex, which holds no limit.
    let held = left(
        "codex",
        [short, &long]
            .map(|id| session(id, &["Else."], None))
            .into(),
    );
    let mut coming = elsewhere(&own, "codex").unwrap();
    let named = beside(&held, &mut coming);
    named_beside(&own, &named).unwrap();
    let names: Vec<String> = named.iter().map(|(_, copy, _)| copy.clone()).collect();
    assert_eq!(names[0], format!("{short}~link"));
    assert!(names[1].starts_with("branch:"), "{names:?}");
    // Codex's export has both copies, gone on, with no limit said.
    let mut there: Vec<_> = held.sessions.unwrap();
    there.extend(names.iter().map(|id| session(id, &["Look.", "On."], None)));
    left("codex", there);
    for (id, tools) in limits("hermes") {
        assert_eq!(tools, only, "{id}");
    }
    // And a copy of a copy, from a harness left again since.
    own_sessions.push(session(&names[1], &["Look.", "Off."], None));
    left("link", own_sessions);
    let again = limits("hermes");
    let copied = format!("{}~codex", names[1]);
    assert!(again.contains_key(&copied), "{again:?}");
    for (id, tools) in again {
        assert_eq!(tools, only, "{id}");
    }
}

/// A version coming to a harness that doesn't go on from the one it
/// holds goes beside it, named for its harness; one that goes on from
/// it, its words wrapped, keeps the thread.
#[test]
fn a_version_that_parted_goes_beside() {
    let session = |texts: &[&str]| Session {
        evidence: None,
        harness: Some("openclaw".into()),
        tools: None,
        session_id: "telegram:42".into(),
        title: None,
        updates: texts
            .iter()
            .map(|text| {
                serde_json::from_value(serde_json::json!({"sessionUpdate": "user_message_chunk",
                    "content": {"type": "text", "text": text}}))
                .unwrap()
            })
            .collect(),
    };
    let state = |texts: &[&str]| asp::State {
        sessions: Some(vec![session(texts)]),
        ..asp::State::default()
    };
    let held = state(&["remember  test-1"]);
    let mut went_on = state(&["remember  test-1", "more"]);
    assert!(beside(&held, &mut went_on).is_empty());
    assert_eq!(went_on, state(&["remember  test-1", "more"]));
    let mut ambiguous = state(&["[Telegram] remember test-1", "more"]);
    assert!(
        !beside(&held, &mut ambiguous).is_empty(),
        "matching words cannot prove an identical history"
    );
    let mut parted = state(&["hello on openclaw"]);
    let named = beside(&held, &mut parted);
    assert_eq!(
        named,
        [(
            "telegram:42".into(),
            "telegram:42~openclaw".into(),
            "openclaw".into()
        )]
    );
    assert_eq!(
        parted.sessions.unwrap()[0].session_id.0.as_ref(),
        "telegram:42~openclaw"
    );
}

#[test]
fn the_owners_files_in_a_workspace_come_into_the_files_folder_but_not_the_harnesss_own() {
    let root = link_test_kit::TempDir::new("carried-workspace");
    let (workspace, files) = (root.join("workspace"), root.join("files"));
    std::fs::create_dir_all(workspace.join("notes")).unwrap();
    std::fs::create_dir_all(workspace.join("skills/test")).unwrap();
    std::fs::create_dir_all(&files).unwrap();
    std::fs::write(workspace.join("notes/test.md"), "theirs\n").unwrap();
    std::fs::write(workspace.join("SOUL.md"), "its own\n").unwrap();
    std::fs::write(workspace.join("plan.md"), "older\n").unwrap();
    std::fs::write(files.join("plan.md"), "newer\n").unwrap();
    let own = ["SOUL.md".to_string(), "skills".to_string()];
    assert_eq!(
        brought(&root, "workspace", &own, &files, false)
            .unwrap()
            .came,
        ["notes"]
    );
    assert_eq!(
        std::fs::read_to_string(files.join("notes/test.md")).unwrap(),
        "theirs\n"
    );
    assert_eq!(
        std::fs::read_to_string(files.join("plan.md")).unwrap(),
        "newer\n"
    );
    assert!(!files.join("SOUL.md").exists() && !files.join("skills").exists());
    assert!(
        brought(&root, "workspace", &own, &files, false)
            .unwrap()
            .came
            .is_empty()
    );
}

/// A file both have, newer and otherwise in the workspace, or one only
/// there in a folder both have, stays and is named; an older one, and one
/// whose bytes are the same, isn't.
#[test]
fn newer_work_in_a_workspace_is_named_where_it_stays() {
    let root = link_test_kit::TempDir::new("carried-workspace-newer");
    let (workspace, files) = (root.join("workspace"), root.join("files"));
    let now = std::time::SystemTime::now();
    let write = |path: PathBuf, text: &str, ago: u64| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(now - std::time::Duration::from_secs(ago))
            .unwrap();
    };
    for (name, theirs, yours) in [
        ("plan.md", ("late", 0), ("soon", 60)),
        ("old.md", ("then", 60), ("now!", 0)),
        ("same.md", ("same", 0), ("same", 60)),
        ("notes/a.md", ("late", 0), ("soon", 60)),
        (".git/index", ("late", 0), ("soon", 60)),
        (".git/HEAD", ("late", 0), ("soon", 60)),
    ] {
        write(workspace.join(name), theirs.0, theirs.1);
        write(files.join(name), yours.0, yours.1);
    }
    write(workspace.join("notes/new.md"), "late", 0);
    let brought = brought(&root, "workspace", &[], &files, false).unwrap();
    let names = [".git", "notes/a.md", "notes/new.md", "plan.md"];
    assert_eq!(brought.newer, names.map(|name| workspace.join(name)));
    assert!(
        brought.came.is_empty() && brought.stayed.is_empty(),
        "{brought:?}"
    );
    assert_eq!(
        std::fs::read_to_string(files.join("plan.md")).unwrap(),
        "soon"
    );
    assert!(!files.join("notes/new.md").exists());
}

/// A harness writes its home, so its workspace, or a folder on the way
/// to it, may be a link to a folder the harness can't read: the switch
/// stops, and nothing from there comes.
#[test]
fn a_workspace_that_is_a_link_brings_nothing() {
    let own = Vec::new();
    for link in [".openclaw", ".openclaw/workspace"] {
        let root = link_test_kit::TempDir::new("carried-workspace-link");
        let (home, files, yours) = (root.join("home"), root.join("files"), root.join("yours"));
        std::fs::create_dir_all(&files).unwrap();
        std::fs::create_dir_all(yours.join("workspace")).unwrap();
        std::fs::write(yours.join("id_ed25519"), "yours\n").unwrap();
        std::fs::write(yours.join("workspace/id_ed25519"), "yours\n").unwrap();
        std::fs::create_dir_all(home.join(link).parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&yours, home.join(link)).unwrap();
        let brought = brought(&home, ".openclaw/workspace", &own, &files, false);
        assert!(!files.join("id_ed25519").exists(), "{link}: {brought:?}");
        let refused = format!("{:#}", brought.unwrap_err());
        let named = format!("{} is a link:", home.join(link).display());
        assert!(refused.starts_with(&named), "{refused}");
    }
}

/// A link in the workspace is left out, and not said to have come; a
/// harness with no workspace yet brings nothing; one whose workspace
/// can't be read is an error, never an empty workspace.
#[test]
fn a_workspace_brings_only_what_it_holds() {
    let root = link_test_kit::TempDir::new("carried-workspace-held");
    let files = root.join("files");
    std::fs::create_dir_all(&files).unwrap();
    assert!(
        brought(&root, "none/yet", &[], &files, false)
            .unwrap()
            .came
            .is_empty()
    );
    std::fs::create_dir_all(root.join("workspace/notes")).unwrap();
    std::fs::write(root.join("secret"), "yours\n").unwrap();
    for link in ["workspace/link", "workspace/notes/link"] {
        std::os::unix::fs::symlink(root.join("secret"), root.join(link)).unwrap();
    }
    assert_eq!(
        brought(&root, "workspace", &[], &files, false)
            .unwrap()
            .came,
        ["notes"]
    );
    assert!(files.join("link").symlink_metadata().is_err());
    assert!(files.join("notes/link").symlink_metadata().is_err());
    std::fs::write(root.join("unreadable"), "").unwrap();
    let refused = brought(&root, "unreadable", &[], &files, false).unwrap_err();
    assert!(!format!("{refused:#}").contains("link:"), "{refused:#}");
}

/// An entry of the workspace that can't be copied whole (here, folders
/// deeper than a copy goes) never comes in part, nor stops the rest: a
/// switch after says it again, never taking a half for the whole.
#[test]
fn what_cant_come_whole_from_a_workspace_stays_and_the_rest_comes() {
    let root = link_test_kit::TempDir::new("carried-workspace-deep");
    let (workspace, files) = (root.join("workspace"), root.join("files"));
    let mut deep = workspace.join("deep");
    for _ in 0..link_files::nofollow::DEEPEST {
        deep.push("d");
    }
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::write(workspace.join("deep/a.txt"), "theirs\n").unwrap();
    std::fs::create_dir_all(workspace.join("notes")).unwrap();
    std::fs::write(workspace.join("notes/test.md"), "theirs\n").unwrap();
    // What a switch cut short left behind.
    std::fs::create_dir_all(files.join("lnk-tmp-workspace/notes")).unwrap();
    for _ in 0..2 {
        let brought = brought(&root, "workspace", &[], &files, false);
        let there: Vec<_> = std::fs::read_dir(&files)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(there, ["notes"], "{brought:?}");
        assert!(files.join("notes/test.md").is_file());
        let stayed = brought.unwrap().stayed;
        assert_eq!(stayed.len(), 1, "{stayed:?}");
        assert_eq!(stayed[0].0, workspace.join("deep"));
        assert!(
            stayed[0].1.to_string().contains("folders deep"),
            "{stayed:?}"
        );
    }
    assert!(workspace.join("deep/a.txt").is_file());
}

/// What your own tools run from the top of a folder, outside any sandbox,
/// never comes there from a harness's workspace, whatever its case, and
/// is said to stay: only where the agent may write it does it come.
#[test]
fn what_your_tools_run_stays_in_the_workspace_unless_granted() {
    let root = link_test_kit::TempDir::new("carried-workspace-dots");
    let workspace = root.join("workspace");
    let run = [".Envrc", ".GIT", ".husky", ".vscode", "LeftHook.yml"];
    for name in run {
        std::fs::create_dir_all(workspace.join(name)).unwrap();
        std::fs::write(workspace.join(name).join("x"), "theirs\n").unwrap();
    }
    std::fs::create_dir_all(workspace.join(".github")).unwrap();
    for granted in [false, true] {
        let files = root.join(format!("files-{granted}"));
        let brought = brought(&root, "workspace", &[], &files, granted).unwrap();
        for name in run {
            assert_eq!(files.join(name).exists(), granted, "{name}: {brought:?}");
        }
        assert!(files.join(".github").is_dir());
        let stayed: Vec<_> = brought.stayed.iter().map(|(at, _)| at.clone()).collect();
        let expected = run.map(|name| workspace.join(name));
        assert_eq!(stayed, if granted { &[][..] } else { &expected[..] });
    }
}

/// The agent may write its files folder, so it can lock it, and leave
/// anything there: neither stops its switch.
#[test]
fn an_agent_never_blocks_its_own_switch() {
    let root = link_test_kit::TempDir::new("carried-workspace-held");
    let (workspace, files) = (root.join("workspace"), root.join("files"));
    std::fs::create_dir_all(workspace.join("notes")).unwrap();
    std::fs::create_dir_all(workspace.join("lnk-tmp-workspace/x")).unwrap();
    let planted = files.join("lnk-tmp-workspace");
    std::fs::create_dir_all(&planted).unwrap();
    // Deeper than one removal goes.
    let deepest = link_files::nofollow::DEEPEST;
    (0..deepest * (deepest + 1)).fold(Dir::open(&planted).unwrap(), |dir, _| {
        dir.create_folder("d".as_ref(), 0o755).unwrap()
    });
    let _held = Dir::open(&files).unwrap().lock(libc::LOCK_EX).unwrap();
    let brought = brought(&root, "workspace", &[], &files, false).unwrap();
    assert_eq!(brought.came, ["notes"], "{brought:?}");
    // A name of Link's own copies is said to stay.
    assert_eq!(brought.stayed.len(), 1, "{brought:?}");
    assert_eq!(brought.stayed[0].0, workspace.join("lnk-tmp-workspace"));
}

/// Two switches copying into one files folder take turns: what one has
/// half copied is its own until it's done.
#[test]
fn two_switches_take_turns_in_one_files_folder() {
    let root = link_test_kit::TempDir::new("carried-workspace-two");
    let files = root.join("files");
    std::fs::create_dir_all(root.join("workspace/notes")).unwrap();
    let theirs = files.join(format!("lnk-tmp-workspace-{}/theirs", "0a".repeat(16)));
    std::fs::create_dir_all(&theirs).unwrap();
    let held = link_files::lock_of_folder(&files, std::time::Duration::MAX, || ()).unwrap();
    std::thread::scope(|scope| {
        let (done, second) = std::sync::mpsc::channel();
        let (root, files) = (&root, &files);
        scope.spawn(move || {
            done.send(brought(root, "workspace", &[], files, false))
                .unwrap()
        });
        let early = second.recv_timeout(std::time::Duration::from_millis(200));
        assert!(early.is_err() && theirs.is_dir(), "{early:?}");
        drop(held);
        assert_eq!(second.recv().unwrap().unwrap().came, ["notes"]);
    });
    assert!(!theirs.exists());
}

/// What came of an agent's harnesses is only what Link keeps of each: a
/// file that isn't, one under no harness's name, or a link refuses it.
#[test]
fn what_arrives_of_a_harness_is_only_what_link_keeps() {
    let dir = link_test_kit::TempDir::new("carried-arriving");
    let (came, own) = (dir.join("came"), dir.join("own"));
    std::fs::create_dir_all(&own).unwrap();
    assert!(Arriving::read(&came).unwrap().0.is_empty());
    std::fs::create_dir_all(&came).unwrap();
    keep(&came, "hermes", &asp::State::default()).unwrap();
    let folder = folder(&came);
    let hermes = folder.join("hermes.json");
    Arriving::read(&came).unwrap().put(&own).unwrap();
    assert_eq!(kept(&own).unwrap().len(), 1);
    let odd = folder.join("Not one.json");
    std::fs::copy(&hermes, &odd).unwrap();
    assert!(Arriving::read(&came).is_err());
    std::fs::remove_file(&odd).unwrap();
    std::os::unix::fs::symlink(&hermes, folder.join("openclaw.json")).unwrap();
    assert!(Arriving::read(&came).is_err());
    std::fs::remove_file(folder.join("openclaw.json")).unwrap();
    std::fs::write(&hermes, "{\"schema\":1}").unwrap();
    assert!(Arriving::read(&came).is_err());
}

/// A note goes in under its own name where that's free, over what it goes on
/// from, and beside only what holds something else. Moving again, with a note
/// written in since, never leaves it there twice.
#[test]
fn a_note_is_there_whole_and_once() {
    let root = link_test_kit::TempDir::new("carried-notes");
    let (files, held) = (root.join("files"), root.join("held"));
    let (notes, memory) = (files.join(NOTES), held.join("workspace").join(NOTES));
    for folder in [&notes, &memory] {
        std::fs::create_dir_all(folder.join("topics")).unwrap();
    }
    let bring = || {
        let mut left = Vec::new();
        missing_from(&notes, &memory, &mut left).unwrap();
        let into = Path::new("workspace").join(NOTES);
        let mut names: Vec<_> = (left.iter())
            .map(|at| note_beside(&files, at, &held, &into).unwrap())
            .collect();
        names.sort();
        names
    };
    let there = |name: &str| std::fs::read_to_string(memory.join(name)).unwrap();
    std::fs::write(notes.join("topics/new.md"), "new").unwrap();
    std::fs::write(notes.join("day.md"), "ours\n").unwrap();
    std::fs::write(memory.join("day.md"), "theirs\n").unwrap();
    assert_eq!(bring(), ["day-from-link.md", "new.md"]);
    std::fs::write(notes.join("day.md"), "ours\nand more\n").unwrap();
    std::fs::write(notes.join("topics/new.md"), "new\nand longer").unwrap();
    assert_eq!(bring(), ["day-from-link.md", "new.md"]);
    assert_eq!(bring(), ["day-from-link.md"]);
    assert_eq!(there("day.md"), "theirs\n");
    assert_eq!(there("day-from-link.md"), "ours\nand more\n");
    assert_eq!(there("topics/new.md"), "new\nand longer");
    let count = |at: &Path| std::fs::read_dir(at).unwrap().count();
    assert_eq!((count(&memory), count(&memory.join("topics"))), (3, 1));
}

/// Only whole lines make one note the start of another.
#[test]
fn a_line_cut_short_is_another_line() {
    let is = |note: &str, there: &str| compared(note.as_bytes(), there.as_bytes()).unwrap();
    assert_eq!(is("call 5551", "call 555"), There::Another);
    assert_eq!(is("call 555", "call 5551"), There::Another);
    assert_eq!(is("call 555\nlater", "call 555"), There::GoesOn);
    assert_eq!(is("call 555\n", "call 555\nlater"), There::Held);
    assert_eq!(is("same", "same"), There::Held);
}
