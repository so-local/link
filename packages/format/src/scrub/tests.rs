use super::*;
use crate::{Address, Name, Path, sentence};

/// A secret is told by its words, its shape, or a code beside the
/// word for it; plain facts, numbers among them, are not.
#[test]
fn the_shapes_read() {
    let shapes = shapes();
    assert!(shapes.code_digits > 0 && shapes.code_reach > 0);
    assert!(shapes.name_part_longest > 0);
    assert!(!shapes.secret_like.is_empty() && !shapes.code_words.is_empty());
    let lower = |words: &[String]| words.iter().all(|w| *w == w.to_lowercase());
    assert!(lower(&shapes.secret_like) && lower(&shapes.code_words));
    assert!(!shapes.value_kinds.is_empty() && !shapes.system_folders.is_empty());
    assert!(shapes.api_routes.iter().all(|r| r.starts_with('/')));
    assert!(lower(&shapes.plain_arguments) && !shapes.plain_arguments.is_empty());
}

#[test]
fn a_secret_is_told_by_its_words_or_shape() {
    for secret in [
        "The wifi password is hunter2.",
        "API_KEY is in the drawer",
        "Use sk-abcdefghijklmnopqrstuv for the account.",
        "token: 12ab34cd56ef78gh90ij12kl",
        "The locker code is 4821.",
        "Gym locker code: 4821",
        "My PIN is 0042",
        "Card number 4111 1111 1111 1111",
        "locker combo 4821",
        "pw: hunter2",
        "Her SSN is 123-45-6789.",
        "4821 is the garage code",
        "key /home/ada/abcdefghijklmnopqrstuvwxyz0123456789",
        // Dashes alone don't make a credential a name: its parts are
        // no words, or one is too long to be one.
        "use a1b2c3d4e5f6-g7h8i9j0k1l2-m3n4o5p6q7r8",
        "use aB3dE-fG7hI_jK9lM-nO1pQ-rS5tU",
        "use live-token-a1b2c3d4e5f6g7h8i9j0k1l2m3n4",
        concat!("postgres://link", ":s3cr3tvalue@db.example.com:5432/link"),
    ] {
        assert!(secret_shaped(secret).is_some(), "{secret}");
    }
    for fact in [
        "Maya is my sister.",
        "Pin the tomatoes to the trellis.",
        "The dentist is at 4 pm on the 21st, room 302.",
        "Favorite color is teal.",
        "The locker is by the door.",
        "Pin the tomatoes to the trellis by room 302.",
        "The project is at /srv/projects/2024backups/archive",
        "Run id 123e4567-e89b-12d3-a456-426614174000 failed.",
        "Fixed in commit 4f2a9c1e8b7d6a5f4e3d2c1b0a9f8e7d6c5b4a39.",
        "The PIN pad is by the door, in building 1200 on the far side.",
        // A name made of words is read, however long, so a refusal
        // that quotes one reaches whoever reads it whole.
        "\"fail-service-killed-c6106d7a0940\" isn't a name: lowercase letters, digits \
         and dashes, starting with a letter, at most 30",
        "agent personal-assistant-backup-7f3a9c2e1b4d is here",
    ] {
        assert_eq!(secret_shaped(fact), None, "{fact}");
    }
}

fn scrub() -> Scrub {
    Scrub::new(
        Some(PathBuf::from("/home/ada")),
        Some("ada".into()),
        Some("ada-laptop\n".into()),
    )
}

#[test]
fn a_diagnosis_is_scrubbed_by_its_json_types() {
    let s = scrub();
    s.know("agent", "my-otter");
    let mut doc = serde_json::json!({"blocks": [{"fields": [
        ["Name", {"agent": "my-otter"}],
        ["Files", {"path": "/home/ada/Link/agents/my-otter"}],
        ["Reads", {"path": "~/Work docs"}],
        ["Reached at", {"address": "203.0.113.4:22"}],
        ["Said", "token=abc"],
        ["Log", "ada ran it on ada-laptop"],
    ]}], "exit": 0});
    assert_eq!(s.json(&mut doc), 1);
    let shown = doc.to_string();
    assert!(shown.contains(r#"{"agent":"<agent 1>"}"#), "{shown}");
    assert!(shown.contains("~/Link/agents/<agent 1>"), "{shown}");
    assert!(shown.contains("~/Work docs"), "{shown}");
    assert!(
        shown.contains("<address>") && shown.contains("<left out>"),
        "{shown}"
    );
    assert!(shown.contains("<user> ran it on <host>"), "{shown}");
    assert!(
        !shown.contains("ada") && !shown.contains("203.0"),
        "{shown}"
    );
}

#[test]
fn values_are_scrubbed_by_type() {
    let s = scrub();
    let otter = Name::new("agent", "my-otter");
    let said = sentence!(
        "Couldn't start {} or {} in {} from {}, at {}.",
        &otter,
        Name::new("agent", "beaver"),
        Path::new("/home/ada/Link/agents/my-otter"),
        Path::new("/srv/private/data"),
        Address::new("203.0.113.4:22"),
    );
    s.meet(&said.0);
    assert_eq!(
        s.spans(&said.0),
        "Couldn't start <agent 1> or <agent 2> in ~/Link/agents/<agent 1> from <path>, at <address>."
    );
    assert_eq!(
        s.spans(&sentence!("Again {}.", &otter).0),
        "Again <agent 1>."
    );
}

/// A sentence adopted from an error is words alone: they're scrubbed
/// by pattern, as text from elsewhere is.
#[test]
fn an_adopted_sentence_is_scrubbed_by_pattern() {
    let s = scrub();
    let said = crate::Sentence::adopt("unknown module /home/ada/secret-place on 203.0.113.4");
    assert_eq!(s.spans(&said.0), "unknown module ~/secret-place on <ip>.");
    // Words a secret is said with leave the error's words out, as a
    // trace's line is, though no word is shaped like a credential.
    let said = crate::Sentence::adopt("login refused: password hunter2 is wrong");
    let shown = s.spans(&said.0);
    assert!(!shown.contains("hunter2"), "{shown}");
    assert!(shown.contains("<left out>"), "{shown}");
}

/// A corpus of real-shaped logs and errors, with the private words
/// planted in them.
#[test]
fn text_from_elsewhere_is_scrubbed_by_pattern() {
    let s = scrub();
    s.meet(&sentence!("Started {}.", Name::new("agent", "my-otter")).0);
    let corpus = [
        (
            "pip: error: /home/ada/.lnk/safe/agents/harness-grants/hermes/bin/pip exited 1",
            Some("pip: error: ~/.lnk/safe/agents/harness-grants/hermes/bin/pip exited 1"),
        ),
        (
            "ssh: connect to host 203.0.113.4 port 22: Connection refused",
            Some("ssh: connect to host <ip> port 22: Connection refused"),
        ),
        (
            "ada@ada-laptop:~$ lnk agent start my-otter",
            Some("<user>@<host>:~$ lnk agent start <agent 1>"),
        ),
        (
            "mail sent to ada.lovelace@example.com.",
            Some("mail sent to <email>."),
        ),
        (
            "listening on [2001:db8::1]:8080 and 127.0.0.1:3000",
            Some("listening on [<ip>]:8080 and 127.0.0.1:3000"),
        ),
        (
            "using key sk-ant-api03-abcdefghijklmnop for the model",
            Some("using key <token> for the model"),
        ),
        (
            "commit 4f2a9c1e8b7d6a5f4e3d2c1b0a9f8e7d6c5b4a39 on ada's box",
            Some("commit <token> on <user>'s box"),
        ),
        ("Authorization: Bearer abc", None),
        ("export OPENAI_API_KEY=whatever", None),
        ("the password is hunter2", None),
        (
            "started at 2026-10-25T14:05:11Z in 3.2s",
            Some("started at 2026-10-25T14:05:11Z in 3.2s"),
        ),
        ("adapter ada_x readable", Some("adapter ada_x readable")),
    ];
    for (line, want) in corpus {
        assert_eq!(s.line(line).as_deref(), want, "{line}");
    }
    let (kept, left_out) = s.lines(["ok", "token=abc", "fine"]);
    assert_eq!((kept, left_out), (vec!["ok".to_string(), "fine".into()], 1));
}

/// A name of a kind the failure never met is a name all the same: an
/// object of one member is one unless its member is a value's own
/// kind. A folder, a host and an address in plain text are told by
/// their shape, and what's only met later stands in earlier too.
#[test]
fn a_diagnosis_keeps_no_name_host_or_folder_of_a_new_kind() {
    let s = scrub();
    s.know("agent", "otter");
    let mut doc = serde_json::json!({"blocks": [
        {"note": "Reads harbor-legal's notes at https://wiki.acme-merger.example/a?b."},
        {"section": {"heading": "Sandbox", "blocks": [{"fields": [
            {"label": "Teams", "value": [{"team": "harbor-legal"}]},
            {"label": "Skills", "value": [{"skill": "merger-notes"}]},
            {"label": "Something new", "value": {"newkind": "acme"}},
            {"label": "Reads", "value": "/srv/clients/acme-merger"},
            {"label": "Beyond", "value": "--files.read '/srv/clients/our merger' and \"/opt/a b\""},
            {"label": "Internet", "value": "intranet.acme-merger.example"},
            {"label": "Network", "value": "only *.acme-merger.example:8443"},
            {"label": "Runs", "value": "/usr/lib/lnk 0.0.1, claude-sonnet-4.5"},
            {"label": "At", "value": {"address": "localhost:4100"}},
            {"label": "Version", "value": {"version": "0.0.1"}},
            {"label": "Memory", "value": {"bytes": 5}},
            {"label": "State", "value": {"state": "running", "tone": "good"}},
        ]}]}},
    ], "exit": 0});
    assert_eq!(s.json(&mut doc), 0);
    let shown = doc.to_string();
    for private in [
        "harbor-legal",
        "merger",
        "acme",
        "otter",
        "/srv",
        "intranet",
    ] {
        assert!(!shown.contains(private), "{private}: {shown}");
    }
    for kept in [
        "Reads <team 1>'s notes at <address>.",
        r#"{"skill":"<skill 1>"}"#,
        r#"{"newkind":"<newkind 1>"}"#,
        "--files.read '<path>' and \\\"<path>\\\"",
        "/usr/lib/lnk 0.0.1, claude-sonnet-4.5",
        "localhost:4100",
        r#"{"version":"0.0.1"}"#,
        r#""running""#,
    ] {
        assert!(shown.contains(kept), "{kept}: {shown}");
    }
}

/// Every value and block whose JSON is one member naming a string is
/// either a name or on the list of those that aren't.
#[test]
fn a_values_own_kinds_are_read_as_what_they_are() {
    let time = std::time::SystemTime::UNIX_EPOCH;
    let values: Vec<Value> = vec![
        crate::Product::new("Telegram").into(),
        crate::Version::new("0.0.1").into(),
        crate::Time(time).into(),
        crate::look::Mark::Warning.into(),
    ];
    let blocks: Vec<crate::Block> = vec![
        crate::Note(sentence!("It went on.")).into(),
        crate::Text(crate::prose!("It went on.")).into(),
        crate::Verbatim::new().line("as it is").into(),
        crate::Progress::new("installing").into(),
    ];
    let doc = serde_json::json!({ "values": values, "blocks": blocks });
    let mut scrubbed = doc.clone();
    scrub().json(&mut scrubbed);
    assert_eq!(scrubbed, doc);
}

/// One made-up credential of each shape is replaced in a line, and
/// refused where a model would read it again; what only looks long, a
/// version, a path and a place in the code, is neither.
#[test]
fn a_credential_in_parts_is_told_by_its_parts() {
    let long = "AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw1";
    for secret in [
        format!("eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.{long}"),
        format!("123456789:{long}"),
        format!("https://api.telegram.org/bot123456789:{long}/getMe"),
        format!("SG.ngeVfQFYQlKU0ufo8x5d1A.{long}-9a8b7c6d"),
        // In parts: whole, it's refused as a real one by who publishes it.
        concat!(
            "https://hooks.slack.com",
            "/services/T00000000/B00000000/x1XxXXxXXxXXxXXxXXxXXxXX"
        )
        .into(),
        concat!("postgres://app", ":hunter2@db:5432/app").into(),
        concat!("postgres://app", ":hunter2@localhost").into(),
        concat!("postgres://app", ":hunter2@db.example.com:5432/app").into(),
    ] {
        let line = scrub().line(&format!("sent {secret} there")).unwrap();
        let left: String = line.replace("<token>", "").replace("<address>", "");
        assert_eq!(left, "sent  there", "{secret}: {line}");
        assert!(
            secret_shaped(&format!("Use {secret} there")).is_some(),
            "{secret}"
        );
    }
    for kept in [
        "lnk 0.0.1 on linux x86_64",
        "at modules/agents/agent/src/harness.rs:97",
        "at packages/format/src/render/markdown.rs:1204:33",
        "read ~/.lnk/data/agents/work/logs/link.log",
    ] {
        assert_eq!(scrub().line(kept).as_deref(), Some(kept));
    }
    for fact in [
        "The recipe is at https://food.example/recipes/how-to-bake-bread-in-2024.",
        "The sheet is https://docs.example.com/d/1AbCdEfGhIjKlMnOpQrStUvWxYz0123456789/edit",
        "Built at 2026-10-25T14:05:11.042Z from release-2026.10.25-build",
        "The ratio is 123456789:4.",
    ] {
        assert_eq!(secret_shaped(fact), None, "{fact}");
    }
}

/// What was typed after the command's own words is the person's: each
/// is its flag's kind and a number, the same all through, and a
/// program's own arguments aren't shown at all.
#[test]
fn a_commands_arguments_stand_in_as_names() {
    let s = scrub();
    let typed = |args: &[&str], words: &[&str]| {
        let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
        Command::typed(args.iter().map(|a| a.to_string())).worded(&words)
    };
    let shown = s.command(&typed(
        &[
            "lnk",
            "agent",
            "chat",
            "show",
            "merger plans",
            "--agent",
            "otter",
            "--limit",
            "20",
            "--team=harbor-legal",
            "--json",
        ],
        &["agent", "chat", "show"],
    ));
    assert_eq!(
        shown,
        "lnk agent chat show <argument 1> --agent <agent 1> --limit 20 --team=<team 1> --json"
    );
    assert_eq!(
        s.line("no chat merger plans of otter").as_deref(),
        Some("no chat <argument 1> of <agent 1>")
    );
    assert_eq!(
        s.command(&typed(
            &[
                "lnk",
                "sandbox",
                "run",
                "--files.read",
                "/srv/acme",
                "--",
                "acme",
                "-x"
            ],
            &["sandbox", "run"],
        )),
        "lnk sandbox run --files.read <path> -- <arguments>"
    );
    // An alias before a word that's known is the command's; a word no
    // parser matched is the person's.
    assert_eq!(
        s.command(&typed(&["lnk", "mod", "add", "scout"], &["module", "add"])),
        "lnk mod add <argument 2>"
    );
    assert_eq!(
        s.command(&typed(
            &[
                "lnk",
                "agent",
                "start",
                "--model",
                "sk-abcdefghijklmnop",
                "--at",
                "https://a.b/c"
            ],
            &["agent", "start"],
        )),
        "lnk agent start --model <token> --at <address>"
    );
    // A command of Link's own has its words, and each value it holds
    // is a name too.
    assert_eq!(
        s.command(&crate::cmd!("lnk agent show {} --name <name>", "otter")),
        "lnk agent show <agent 1> --name <name>"
    );
}

/// A harness, tool, connection or memory engine Link publishes is said by
/// its name, any other of the kind stands in, and the harness `link`
/// leaves the word alone wherever else it is.
#[test]
fn a_published_module_is_said_by_its_name() {
    let modules = [
        "harness",
        "mini-harness",
        "hermes",
        "run-tool",
        "telegram",
        "agent",
    ];
    let s = scrub().publishing(modules.map(String::from));
    let typed = Command::typed(
        [
            "lnk",
            "agent",
            "start",
            "--harness",
            "hermes",
            "--harness=scout",
        ]
        .map(String::from),
    )
    .worded(&["agent".into(), "start".into()]);
    assert_eq!(
        s.command(&typed),
        "lnk agent start --harness hermes --harness=<harness 2>"
    );
    let mut doc = serde_json::json!([
        {"harness": "link"}, {"harness": "mini"}, {"tool": "run"}, {"engine": "link"},
        {"connection": "Telegram"}, {"connection": "harbor"}, {"agent": "hermes-2"},
        "read logs/hermes.log, then the link module's scout",
    ]);
    s.json(&mut doc);
    assert_eq!(
        doc,
        serde_json::json!([
            {"harness": "link"}, {"harness": "mini"}, {"tool": "run"}, {"engine": "link"},
            {"connection": "Telegram"}, {"connection": "<connection 2>"}, {"agent": "<agent 1>"},
            "read logs/hermes.log, then the link module's <harness 2>",
        ])
    );
    // What a person called something that has a module's name in it, or is
    // one, is theirs: a flag says what kind it names.
    let named = Command::typed(
        [
            "lnk",
            "agent",
            "start",
            "hermes merger plans",
            "--agent",
            "hermes",
        ]
        .map(String::from),
    )
    .worded(&["agent".into(), "start".into()]);
    assert_eq!(
        s.command(&named),
        "lnk agent start <argument 1> --agent <agent 2>"
    );
    // An agent called what a module is stays an agent.
    let mut doc = serde_json::json!([{"agent": "hermes"}]);
    s.json(&mut doc);
    assert_eq!(doc, serde_json::json!([{"agent": "<agent 2>"}]));
}

/// A flag that names no kind of thing says nothing of its value's, so a
/// name met before stands in as what it is: which harness it was is said.
#[test]
fn a_flag_that_is_no_kind_takes_the_name_already_met() {
    let s = scrub().publishing(["hermes".into()]);
    s.know("agent", "otter");
    s.know("harness", "hermes");
    let typed = |args: &[&str]| {
        Command::typed(args.iter().map(|a| a.to_string())).worded(&["agent".into()])
    };
    assert_eq!(
        s.command(&typed(&[
            "lnk",
            "agent",
            "--from",
            "otter",
            "--to",
            "hermes",
            "--message",
            "hi you"
        ])),
        "lnk agent --from <agent 1> --to hermes --message <message 1>"
    );
    // One that is a kind keeps to it, and a person's name that's a
    // module's too stands in.
    assert_eq!(
        s.command(&typed(&[
            "lnk", "agent", "--agent", "hermes", "--to", "hermes"
        ])),
        "lnk agent --agent <agent 2> --to <agent 2>"
    );
}

/// A name that holds another met before it stands in whole.
#[test]
fn a_name_in_a_longer_one_leaves_none_of_it() {
    let s = scrub();
    s.know("agent", "otter");
    s.know("argument", "otter merger plans");
    assert_eq!(
        s.line("no otter merger plans of otter").as_deref(),
        Some("no <argument 1> of <agent 1>")
    );
}

/// A place in text is told however it's written, and what's alike on
/// every machine is kept.
#[test]
fn a_place_is_told_however_it_is_written() {
    let s = scrub();
    for (line, want) in [
        ("open file:///srv/acme/x.", "open file://<path>."),
        ("open file://localhost/srv/acme/x", "open file://<path>"),
        ("dial unix:///run/acme/x.sock:", "dial unix://<path>:"),
        (
            "dial tcp/10.1.2.3:443, udp/acme-box:53 and tcp/localhost:80",
            "dial tcp/<address>, udp/<address> and tcp/localhost:80",
        ),
        (
            "from ::ffff:10.1.2.3 and [::ffff:10.1.2.3]:443",
            "from <ip> and [<ip>]:443",
        ),
        (
            "dial tcp/10.1.2.3 and tcp4/acme-box:80, udp6/[fd00::7]:53, ::ffff:10.0.0.1:443",
            "dial tcp/<address> and tcp4/<address>, udp6/[<ip>]:53, <ip>",
        ),
        (
            "on tcp/127.0.0.1, tcp4/localhost:80 and either tcp/udp",
            "on tcp/127.0.0.1, tcp4/localhost:80 and either tcp/udp",
        ),
        (
            "dial unix://localhost/srv/acme/x.sock",
            "dial unix://<path>",
        ),
        ("ssh root@acme_box: refused", "ssh <user>@<host>: refused"),
        ("open //srv/acme/x", "open <path>"),
        ("tar -C/srv/acme/x -xf a", "tar -C<path> -xf a"),
        (
            "route 10.1.2.0/24 via 10.1.2.3/acme",
            "route <ip>/24 via <ip>",
        ),
        (
            "addr 2001:db8::1/64 on fe80::1%eth0",
            "addr <ip>/64 on <ip>",
        ),
        ("ssh root@acme-box: refused", "ssh <user>@<host>: refused"),
        ("ssh root@10.0.0.7 refused", "ssh <user>@<ip> refused"),
        (
            "cp: /srv/our merger notes: No such file",
            "cp: <path>: No such file",
        ),
        ("read /srv/our notes/acme.txt twice", "read <path> twice"),
        (
            "line 3 of /srv/x.py failed: no",
            "line 3 of <path> failed: no",
        ),
        (
            "POST /v1/messages answered 500",
            "POST /v1/messages answered 500",
        ),
        (
            "GET /v1/clients/acme and /api/acme-merger, /api/tags",
            "GET <path> and <path>, /api/tags",
        ),
        (
            "POST /v1/messages/count_tokens of /usr/lib/python3/dist-packages/apt",
            "POST /v1/messages/count_tokens of /usr/lib/python3/dist-packages/apt",
        ),
        (
            "POST /v1/messages?beta=true and GET /v1/models/claude-haiku-5-5?a=1",
            "POST /v1/messages?beta=true and GET /v1/models/claude-haiku-5-5?<query>",
        ),
        (
            "GET /v1/models/anthropic/claude-sonnet-4.5, /v1/models/a/b/c",
            "GET /v1/models/anthropic/claude-sonnet-4.5, <path>",
        ),
        (
            "GET /v1/messages?/srv/acme and /v1/clients?beta",
            "GET /v1/messages?<query> and <path>",
        ),
        ("no name in /etc/resolv.conf", "no name in /etc/resolv.conf"),
        ("read /etc/acme/key", "read <path>"),
        ("see https://a.b/c or d/e", "see <address> or d/e"),
        ("curl -d @/srv/acme.json", "curl -d @<path>"),
        (
            "runs */5 * * * *, -1/2 of ./x/y",
            "runs */5 * * * *, -1/2 of ./x/y",
        ),
        ("in node_modules/x@latest", "in node_modules/x@latest"),
        (
            "npm i openclaw@2026.10.2 failed",
            "npm i openclaw@2026.10.2 failed",
        ),
        (
            "model anthropic/claude-haiku-5-5 and claude-haiku-5-5-20261001",
            "model anthropic/claude-haiku-5-5 and claude-haiku-5-5-20261001",
        ),
        (
            "at http://localhost:3000/v1/x",
            "at http://localhost:3000/v1/x",
        ),
    ] {
        assert_eq!(s.line(line).as_deref(), Some(want), "{line}");
    }
    let mut doc = serde_json::json!([
        "at harness.rs:97, see lnk.log",
        "at docs.acme.rs",
        "/srv/our merger notes",
        "/usr/lib it is",
        "/home/ada/our notes",
    ]);
    s.json(&mut doc);
    assert_eq!(
        doc,
        serde_json::json!([
            "at harness.rs:97, see lnk.log",
            "at <address>",
            "<path>",
            "/usr/lib it is",
            "~/our notes"
        ])
    );
    for secret in [
        "wxk4-9fj2-kd83-lq0s-m2n5-zz81",
        "acme/q8w7e6r5t4y3u2i1o0p9a8s7",
    ] {
        let shown = s.line(secret).unwrap();
        assert!(shown.contains("<token>"), "{secret}: {shown}");
    }
}

/// A path under home is shown without what would draw on a terminal.
#[test]
fn a_path_under_home_is_shown_cleaned() {
    let s = scrub();
    let path = Value::from(Path::new("/home/ada/a\x1b]0;owned\x07b\u{202E}"));
    assert_eq!(s.value(&path), "~/a]0;ownedb");
}

/// A short flag is read as the parser reads it, its value joined to it or
/// not; one no parser knew stands in all the same.
#[test]
fn a_short_flags_value_stands_in_as_its_flags_kind() {
    let short = |letter, long: &str, value| crate::Short {
        letter,
        long: Some(long.to_string()),
        value,
    };
    let shorts = [
        short('a', "agent", true),
        short('m', "message", true),
        short('j', "json", false),
        short('v', "verbose", false),
    ];
    let shown = |args: &[&str]| {
        let typed = Command::typed(args.iter().map(|a| a.to_string()));
        scrub().command(&typed.spelled(&shorts).worded(&["chat".into()]))
    };
    let want = "lnk chat --agent <agent 1> --message <message 1>";
    assert_eq!(
        shown(&["lnk", "chat", "-a", "otter", "-m", "hello you"]),
        want
    );
    assert_eq!(shown(&["lnk", "chat", "-aotter", "-mhello you"]), want);
    assert_eq!(
        shown(&["lnk", "chat", "-jva=otter", "-xsecret plan", "-5"]),
        "lnk chat --json --verbose --agent <agent 1> -x<argument 1> -5"
    );
    // Letters no parser knew keep none of what's joined to them.
    assert_eq!(
        shown(&["lnk", "chat", "-xotter=plans", "-y=otter"]),
        "lnk chat -x<argument 1> -y=<argument 2>"
    );
    assert_eq!(
        shown(&["lnk", "chat", "-x", "merger", "--", "-aotter"]),
        "lnk chat -x <argument 1> -- <arguments>"
    );
}

/// A known route stays and what was asked of it doesn't, in quotes or not,
/// but for a pair that's alike on every machine.
#[test]
fn a_routes_query_stands_in_but_for_the_pairs_it_knows() {
    let s = Scrub::new(None, None, None);
    for (line, want) in [
        (
            "GET \"/v1/files?name=acme merger\" failed",
            "GET \"/v1/files?<query>\" failed",
        ),
        ("GET '/v1/files?key=hunter2'", "GET '/v1/files?<query>'"),
        (
            "GET /v1/files?key=hunter2: 401",
            "GET /v1/files?<query>: 401",
        ),
        ("GET /v1/files?acme-merger", "GET /v1/files?<query>"),
        ("(/v1/files?a=acme,merger|b).", "(/v1/files?<query>)."),
        (
            "GET /v1/files?name=\"acme merger\" failed",
            "GET /v1/files?<query> failed",
        ),
        (
            "GET /v1/files?at=/srv/our notes/acme.txt twice",
            "GET /v1/files?<query> twice",
        ),
        (
            "POST \"/v1/messages?beta=true&name=acme&id=merger\"",
            "POST \"/v1/messages?beta=true&<query>\"",
        ),
        (
            "at http://localhost:3000/v1/files?name=acme",
            "at http://localhost:3000/v1/files?<query>",
        ),
        ("GET \"/v1/files?name=acme merg", "GET \"/v1/files?<query>"),
        ("is it /v1/messages? or not", "is it /v1/messages? or not"),
        ("why? see /v1/files", "why? see /v1/files"),
    ] {
        assert_eq!(s.line(line).as_deref(), Some(want), "{line}");
    }
    let mut doc = serde_json::json!(["/v1/files?name=acme merger", "/v1/messages?beta=true"]);
    s.json(&mut doc);
    let want = serde_json::json!(["/v1/files?<query>", "/v1/messages?beta=true"]);
    assert_eq!(doc, want);
}
