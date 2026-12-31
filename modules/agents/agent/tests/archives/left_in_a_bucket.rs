//! An agent whose chats were kept in its bucket before its settings named
//! its folder: nothing here says so but this machine's own record.

use link_store_contract::store::Store as _;
use link_test_kit::env;

use super::databases::{bucket, owned};
use super::*;

/// Chats begun in a bucket are listed and opened while the agent is
/// stopped, go in its archive and are named by its deletion, once new
/// ones go to its folder; and a move back empties the bucket, which is
/// asked for none again.
#[test]
fn chats_left_in_a_bucket_are_still_the_agents() {
    if !link_test_kit::gate::program("python3", &["--version"]) {
        return;
    }
    let (home, lnk) = machine_with_sockets("bucket-left");
    let bin = home.join("bin");
    an_agent(&home, "coder", "link");
    for program in ["lnk-harness", "lnk-file-store"] {
        let built = link_test_kit::programs().join(program);
        link_test_kit::link_program(&built, &bin.join(program)).unwrap();
    }
    let driver = bucket(&home, &bin);
    let run = |args: &[&str]| {
        env::command(bin.join("lnk-agent"), &home)
            .env("LNK_EXE", &lnk)
            .env("LNK_SERVICES", "off")
            .env("LNK_RCLONE", home.join("rclone"))
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .args(args)
            .output()
            .unwrap()
    };
    let chats = || -> serde_json::Value {
        let listed = run(&["chat", "list", "--agent", "coder", "--json"]);
        ok(&listed);
        serde_json::from_slice(&listed.stdout).unwrap()
    };
    let settings = home.join("Link/Safe/Agents/coder/agent.toml");
    let elsewhere = std::fs::read_to_string(&settings).unwrap();
    let afar = format!("{elsewhere}\n[behavior.storage]\nconversations = \"bucket\"\n");
    std::fs::write(&settings, afar).unwrap();
    assert_eq!(chats()["chats"].as_array().unwrap().len(), 0);
    let here = || {
        let here = home.join(".lnk/safe/agents/coder/here.toml");
        std::fs::read_to_string(here).unwrap_or_default()
    };
    // Asked for its chats, it holds none yet.
    assert!(!here().contains("bucket"), "{}", here());
    let chat = "chat:mainmainmain";
    let begun = home.join(".lnk/data/agents/coder/chats/chat-mainmainmain");
    std::fs::create_dir_all(&begun).unwrap();
    std::fs::write(begun.join("thread.json"), format!("{chat:?}")).unwrap();
    let mut log = String::new();
    for (seq, role, text) in [(1, "user", "Kept afar"), (2, "assistant", "It is")] {
        let said = serde_json::json!({
            "schema": 1, "seq": seq, "role": role, "text": text, "at": "2026-12-21T00:00:00Z",
            "message": format!("m{seq}"),
        });
        log += &format!("{said}\n");
    }
    std::fs::write(begun.join("events.jsonl"), log).unwrap();
    ok(&run(&[
        "chat", "export", "--agent", "coder", "--format", "bucket",
    ]));
    assert!(here().contains("bucket"), "{}", here());
    // As one begun there is: no folder here says so.
    std::fs::remove_dir_all(&begun).unwrap();
    assert_eq!(driver.threads(&owned()).unwrap().len(), 1);
    assert_eq!(chats()["chats"][0]["id"], chat);

    std::fs::write(&settings, &elsewhere).unwrap();
    assert_eq!(chats()["chats"][0]["id"], chat);
    let show = || ok(&run(&["chat", "show", chat, "--agent", "coder"]));
    assert!(show().contains("Kept afar"), "{}", show());

    let to = home.join("left.tar.gz");
    let at = to.display().to_string();
    let exported = env::command(link_test_kit::programs().join("lnk-archive"), &home)
        .env("LNK_EXE", &lnk)
        .env("LNK_RCLONE", home.join("rclone"))
        .args(["export", "--select", "agent.coder", "--to", &at])
        .output()
        .unwrap();
    ok(&exported);
    assert!(unpacked(&to).contains("Kept afar"));

    ok(&run(&[
        "chat", "export", "--agent", "coder", "--format", "log",
    ]));
    assert!(driver.threads(&owned()).unwrap().is_empty());
    assert!(show().contains("Kept afar"), "{}", show());
    assert_eq!(chats()["chats"][0]["id"], chat);
    assert!(!here().contains("bucket"), "{}", here());
    // No socket of a command's is left behind.
    let harness = home.join(".lnk/data/agents/coder/harnesses/link");
    for file in std::fs::read_dir(harness).unwrap() {
        let name = file.unwrap().file_name().into_string().unwrap();
        assert!(!name.ends_with(".sock"), "{name}");
    }
}

/// Agent `coder` of `test`'s home, its first chats kept in its bucket.
struct Left {
    home: link_test_kit::TempDir,
    lnk: PathBuf,
    driver: link_store_contract::store::Driver,
    elsewhere: String,
    _port: link_test_kit::HeldNumber,
}

const WITHIN: std::time::Duration = std::time::Duration::from_secs(20);

impl Left {
    fn new(test: &str) -> Self {
        let (home, lnk) = machine_with_sockets(test);
        let bin = home.join("bin");
        let port = link_test_kit::HeldNumber::first("ports", (12000..14000).step_by(20), |base| {
            (base..base + 20)
                .all(|port| std::net::TcpListener::bind(("127.0.0.1", port as u16)).is_ok())
        });
        crate::common::write_agent(
            &home,
            "coder",
            &format!(
                "id = \"agent:{ID}\"\nport = {}\nharness = \"link\"\n\
                 files = \"~/Link/Agents/coder/home\"\n\
                 [model]\nprovider = \"anthropic\"\napi_key = \"sk-ant-secret-key\"\n",
                port.number()
            ),
        );
        std::fs::create_dir_all(home.join("Link/Agents/coder/home")).unwrap();
        for program in ["lnk-harness", "lnk-file-store"] {
            let built = link_test_kit::programs().join(program);
            link_test_kit::link_program(&built, &bin.join(program)).unwrap();
        }
        let driver = bucket(&home, &bin);
        let elsewhere = std::fs::read_to_string(settings(&home)).unwrap();
        let left = Self {
            home,
            lnk,
            driver,
            elsewhere,
            _port: port,
        };
        left.keeps_at("bucket");
        left
    }

    /// New chats go to `place`.
    fn keeps_at(&self, place: &str) {
        let named = format!(
            "{}\n[behavior.storage]\nconversations = \"{place}\"\n",
            self.elsewhere
        );
        std::fs::write(settings(&self.home), named).unwrap();
    }

    fn command(&self, args: &[&str]) -> std::process::Command {
        let bin = self.home.join("bin");
        let mut command = env::command(bin.join("lnk-agent"), &self.home);
        command
            .env("LNK_EXE", &self.lnk)
            .env("LNK_SERVICES", "off")
            .env("LNK_RCLONE", self.home.join("rclone"))
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .args(args)
            .args(["--agent", "coder"]);
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    /// The bucket's one chat, begun there.
    fn says(&self) {
        let said = serde_json::json!({
            "schema": 1, "seq": 1, "role": "user", "text": "Kept afar",
            "at": "2026-12-21T00:00:00Z", "message": "m1",
        });
        let chat = "chat:mainmainmain";
        self.driver.append(&owned(), chat, &said).unwrap();
    }

    fn here(&self) -> String {
        let here = self.home.join(".lnk/safe/agents/coder/here.toml");
        std::fs::read_to_string(here).unwrap_or_default()
    }

    /// Starts it in a terminal until it's up, then ends it: what it said.
    fn starts(&self) -> String {
        let log = self.home.join("start.log");
        let file = std::fs::File::create(&log).unwrap();
        let mut start = self.command(&["start", "--foreground"]);
        start.stdout(file.try_clone().unwrap()).stderr(file);
        let start = link_test_kit::ChildGroup::spawn(&mut start).unwrap();
        let said = || std::fs::read_to_string(&log).unwrap();
        link_test_kit::eventually("the agent to be up", WITHIN, || {
            assert!(start.try_status().unwrap().is_none(), "{}", said());
            said()
                .contains("Ctrl-C stops it")
                .then_some(())
                .ok_or_else(said)
        });
        start.terminate();
        link_test_kit::eventually("the agent to end", WITHIN, || {
            start.try_status().unwrap().is_some()
        });
        said()
    }
}

/// Conversation `thread` of `coder`'s, begun in its folder with `text`.
fn begins(home: &Path, thread: &str, text: &str) {
    let folder = home
        .join(".lnk/data/agents/coder/chats")
        .join(thread.replace(':', "-"));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("thread.json"), format!("{thread:?}")).unwrap();
    let said = serde_json::json!({
        "schema": 1, "seq": 1, "role": "user", "text": text,
        "at": "2026-12-21T00:00:00Z", "message": "m1",
    });
    std::fs::write(folder.join("events.jsonl"), format!("{said}\n")).unwrap();
}

fn settings(home: &Path) -> PathBuf {
    home.join("Link/Safe/Agents/coder/agent.toml")
}

/// A start asks each place the agent's chats were kept at: one that holds
/// any is asked on, and one that holds none is let go of.
#[test]
fn an_empty_place_left_behind_is_let_go_of_at_a_start() {
    if !link_test_kit::gate::program("python3", &["--version"]) {
        return;
    }
    let left = Left::new("left-empty");
    left.says();
    // One begun there that nothing here says is noted as it starts.
    left.starts();
    assert!(left.here().contains("bucket"), "{}", left.here());
    left.keeps_at("file");
    let listed = ok(&left.run(&["chat", "list"]));
    assert!(listed.contains("Kept afar"), "{listed}");
    let before = left.here();
    let started = left.starts();
    assert!(
        left.here().contains("bucket = 1"),
        "{before}\n{}\n{started}",
        left.here()
    );
    left.driver.remove(&owned(), "chat:mainmainmain").unwrap();
    // The tools a chat not begun was narrowed to are something it holds.
    let narrowed = "telegram:7";
    let only = ["memory__search".to_string()];
    left.driver.tools_narrow(&owned(), narrowed, &only).unwrap();
    left.starts();
    assert!(left.here().contains("bucket"), "{}", left.here());
    // Its folder has a list of its own, as a move leaves it.
    begins(&left.home, narrowed, "Kept here");
    let folder = left
        .home
        .join(".lnk/data/agents/coder/chats/telegram-7/tools.json");
    // One wider than the place's, as an older archive restored here has,
    // or that can't be read isn't all the place holds.
    for wider in [r#"["memory__search","web__search"]"#, "cut sho"] {
        std::fs::write(&folder, wider).unwrap();
        left.starts();
        assert!(left.here().contains("bucket"), "{wider}: {}", left.here());
    }
    std::fs::write(folder, serde_json::to_vec(&only).unwrap()).unwrap();
    left.starts();
    assert!(!left.here().contains("bucket"), "{}", left.here());
}

/// A bucket that's gone, or whose key is, takes its own chats alone: the
/// rest are listed, and once its owner gives it up it's asked no more.
#[test]
fn a_bucket_that_is_gone_is_given_up_once_its_owner_says() {
    if !link_test_kit::gate::program("python3", &["--version"]) {
        return;
    }
    for gone in ["deleted", "keyless"] {
        let left = Left::new(&format!("left-{gone}"));
        left.says();
        left.starts();
        let refused = left.run(&["chat-place", "remove", "bucket", "--yes"]);
        assert!(!refused.status.success(), "{}", said(&refused));
        assert!(said(&refused).contains("keeps its new chats at"));
        left.keeps_at("file");
        ok(&left.run(&["chat", "create", "--title", "Here"]));
        match gone {
            "deleted" => {
                let clouds = left.home.join(".lnk/safe/storage/clouds.toml");
                std::fs::write(clouds, "schema = 1\n").unwrap();
            }
            _ => {
                let refuses = "#!/bin/sh\necho 'AccessDenied: 403' >&2\nexit 1\n";
                link_test_kit::write_program(&left.home.join("rclone"), refuses).unwrap();
            }
        }
        let listed = left.run(&["chat", "list"]);
        let text = ok(&listed);
        assert!(text.contains("Here"), "{text}");
        let way_on = "lnk agent chat-place remove bucket --agent coder";
        assert!(text.contains(way_on), "{text}");
        // One it can't hold is made meanwhile.
        ok(&left.run(&["chat", "create", "--title", "New"]));
        let started = left.starts();
        assert!(started.contains("chat-place remove bucket"), "{started}");

        // What can be read goes, and what can't is named.
        begins(&left.home, "telegram:1", "Kept here");
        let moved = left.run(&["chat", "export", "--format", "compact"]);
        assert!(!moved.status.success(), "{}", said(&moved));
        assert!(
            said(&moved).contains("telegram:1: log to compact"),
            "{}",
            said(&moved)
        );
        assert!(said(&moved).contains(way_on), "{}", said(&moved));
        let to = left.home.join("left.tar.gz");
        let exported = env::command(link_test_kit::programs().join("lnk-archive"), &left.home)
            .env("LNK_EXE", &left.lnk)
            .env("LNK_RCLONE", left.home.join("rclone"))
            .args(["export", "--select", "agent.coder", "--to"])
            .arg(&to)
            .output()
            .unwrap();
        assert!(said(&exported).contains(way_on), "{}", said(&exported));
        assert!(unpacked(&to).contains("Kept here"));
        assert!(left.here().contains("bucket"), "{}", left.here());

        let asked = left.run(&["chat-place", "remove", "bucket"]);
        assert!(!asked.status.success(), "{}", said(&asked));
        assert!(left.here().contains("bucket"), "{}", left.here());
        let given_up = ok(&left.run(&["chat-place", "remove", "bucket", "--yes"]));
        assert!(given_up.contains("It held 1 chat"), "{given_up}");
        assert!(!left.here().contains("bucket"), "{}", left.here());
        let text = ok(&left.run(&["chat", "list"]));
        assert!(text.contains("Here") && !text.contains("bucket"), "{text}");
        let again = left.run(&["chat-place", "remove", "bucket", "--yes"]);
        assert!(said(&again).contains("has kept no chats at"));
    }
}
