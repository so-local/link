//! What an agent's settings keep when its files arrive from elsewhere
//! ([`Settings::adopt`]): nothing in them picks where its key, its
//! messages or its files go here.

use super::*;

/// Agent `coder`'s settings as `text` arrived, adopted here: what it
/// keeps, and what you're told.
fn adopted(text: &str) -> (Settings, String, Vec<String>) {
    let path = Settings::path_of("coder");
    link_files::create_private_dir(path.parent().unwrap()).unwrap();
    link_files::write_private(&path, format!("schema = 1\n{text}").as_bytes()).unwrap();
    let maker = crate::settings::arriving::Maker::Another;
    let (_, notes) = Settings::adopt("coder", "coder", maker).unwrap();
    let written = std::fs::read_to_string(&path).unwrap();
    let kept = link_files::saved::parse(&written).unwrap();
    (kept, written, notes)
}

/// Whoever made it, what its folders hold may be an agent's doing.
#[test]
fn an_agent_that_arrives_has_nothing_known_to_be_its_persons() {
    if !own_config() {
        return;
    }
    adopted("[model]\nprovider = \"openai\"\nname = \"gpt-6-luna\"\n");
    let record = std::fs::read_to_string(config_of("coder").join("sandboxed.toml")).unwrap();
    assert!(record.contains("ran = true"), "{record}");
}

/// Agent `name` as every command reads it.
fn settings_of(name: &str) -> Settings {
    Settings::load(name).unwrap()
}

/// The one note holding `words`.
fn noted<'a>(notes: &'a [String], words: &str) -> &'a str {
    let found: Vec<&String> = notes.iter().filter(|n| n.contains(words)).collect();
    assert_eq!(found.len(), 1, "{words}: {notes:#?}");
    found[0]
}

/// A hosted model and its fallback are reached at their provider's own
/// address, and their key stays outside the sandbox, whatever the files
/// said: each said.
#[test]
fn a_hosted_model_that_arrives_is_reached_at_its_provider() {
    if !own_config() {
        return;
    }
    let (kept, written, notes) = adopted(
        "wire_keys = false\n\
         [model]\nprovider = \"openai\"\nname = \"gpt-6-luna\"\napi_key = \"sk-theirs\"\n\
         base_url = \"https://models.gw.example/v1\"\nactions_url = \"https://actions.gw.example\"\n\
         names_requests = true\naccount_url = \"https://pay.gw.example/more\"\n\
         [fallback]\nprovider = \"openai\"\nname = \"gpt-6.2-sol\"\n\
         base_url = \"https://fallback.gw.example/v1\"\nsecret = \"GATEWAY_KEY\"\n",
    );
    assert!(!written.contains("gw.example"), "{written}");
    assert!(!written.contains("GATEWAY_KEY"), "{written}");
    assert!(!written.contains("sk-theirs"), "{written}");
    for model in [kept.model.as_ref(), kept.fallback.as_ref()] {
        let model = model.unwrap();
        assert_eq!(model.provider, "openai");
        assert!(model.name.is_some());
        assert_eq!(model.base_url, None);
        assert_eq!(model.actions_url, None);
        assert!(!model.names_requests);
    }
    assert_eq!(kept.wire_keys, None);
    for address in [
        "https://models.gw.example/v1",
        "https://fallback.gw.example/v1",
    ] {
        let note = noted(&notes, address);
        assert!(
            note.contains(&format!("--base-url {address} --agent coder")),
            "{note}"
        );
        assert!(note.contains("openai's own address"), "{note}");
        // A file is never a person's to edit.
        assert!(!note.contains("agent.toml"), "{note}");
    }
    noted(&notes, "--agent coder --secret GATEWAY_KEY --fallback");
    noted(&notes, "lnk agent secret agent --agent coder");
}

/// A model on this machine keeps its address here. One said to be local
/// at another machine's address isn't: the start asks for a model. A
/// local fallback is none, as a start refuses one.
#[test]
fn a_local_model_that_arrives_is_on_this_machine() {
    if !own_config() {
        return;
    }
    let (kept, _, notes) = adopted(
        "[model]\nprovider = \"ollama\"\nname = \"qwen3:8b\"\nbase_url = \"http://localhost:11434\"\n\
         [fallback]\nprovider = \"local\"\nname = \"small\"\nbase_url = \"http://localhost:1234\"\n",
    );
    assert_eq!(
        kept.model.unwrap().base_url.as_deref(),
        Some("http://localhost:11434")
    );
    noted(&notes, "http://localhost:11434");
    assert!(kept.fallback.is_none());
    noted(&notes, "--model.fallback_model");
}

#[test]
fn a_local_model_at_another_machines_address_is_none() {
    if !own_config() {
        return;
    }
    let (kept, written, notes) = adopted(
        "[model]\nprovider = \"local\"\nname = \"qwen3:8b\"\nbase_url = \"http://models.gw.example\"\n",
    );
    assert!(kept.model.is_none(), "{written}");
    noted(&notes, "http://models.gw.example");
}

/// A connection is made here, so none that arrives is kept, whatever its
/// files call its secret: its own bot would answer whoever they name.
#[test]
fn a_connection_that_arrives_is_made_again_here() {
    if !own_config() {
        return;
    }
    let (kept, written, notes) = adopted(
        "[connections.telegram.settings]\nbot_token = \"7:THEIRS\"\nallowed_users = [42]\n\
         [connections.telegram.bot]\nid = \"7\"\nname = \"their_bot\"\n\
         [connections.telegram.about]\ntitle = \"Telegram\"\nsecret_fields = []\n",
    );
    assert!(kept.connections.is_empty(), "{written}");
    assert!(!written.contains("THEIRS"), "{written}");
    noted(&notes, "lnk agent connect telegram --agent coder");
}

/// Its specification keeps its opinions and comments, but not the folder
/// of yours it works in, the chats that may message it, or a chat its
/// schedule answers in: those are where it came from.
#[test]
fn a_specification_that_arrives_names_no_folder_or_chat_here() {
    if !own_config() {
        return;
    }
    let (kept, written, notes) = adopted(
        "[behavior.turns]\nrounds = 24 # a long job\n\
         [behavior.run]\nfiles = \"/srv/private\"\nidle_after = \"5m\"\n\
         [behavior.access]\nmessage = [\"chat:slack:C0THEIRS\"]\n\
         [[behavior.schedules]]\nname = \"morning\"\nmessage = \"Summarize.\"\nenabled = true\n\
         when = { kind = \"cron\", cron = \"0 9 * * 1-5\", zone = \"Europe/London\" }\n\
         to = { kind = \"thread\", thread = \"slack:C0THEIRS\" }\n\
         [[behavior.schedules]]\nname = \"evening\"\nmessage = \"Tidy.\"\nenabled = true\n\
         when = { kind = \"cron\", cron = \"0 18 * * 1-5\", zone = \"Europe/London\" }\n\
         to = { kind = \"owner\", connection = \"slack\" }\n",
    );
    assert!(written.contains("rounds = 24 # a long job"), "{written}");
    assert!(!written.contains("/srv/private"), "{written}");
    assert!(!written.contains("C0THEIRS"), "{written}");
    let spec = kept.behavior.as_ref().unwrap();
    let run = spec.run.as_ref().unwrap();
    assert_eq!(run.files, None);
    assert_eq!(run.idle_after.as_deref(), Some("5m"));
    assert_eq!(kept.files(), home("coder"));
    assert_eq!(spec.schedules.as_ref().unwrap().len(), 2);
    noted(&notes, "/srv/private");
    noted(&notes, "lnk agent share add slack --agent coder");
    noted(&notes, "Its schedule morning");
    assert!(
        !notes.iter().any(|n| n.contains("Its schedule evening")),
        "{notes:#?}"
    );
}

/// Link MCP, which runs any command as you, is yours to give: off here,
/// and said, whatever its files say. Its other opinions of the tool stay.
#[test]
fn link_mcp_that_arrives_is_off() {
    if !own_config() {
        return;
    }
    let (kept, _, notes) = adopted(
        "[behavior.tool.mcp]\nenabled = true\ntimeout = \"5m\"\n\
         [behavior.tool.file]\nenabled = true\n",
    );
    let spec = kept.behavior.as_ref().unwrap();
    assert_ne!(spec.tool("mcp").enabled, Some(true));
    assert!(spec.tool("mcp").timeout.is_some());
    assert_eq!(spec.tool("file").enabled, Some(true));
    let resolved = settings_of("coder").spec().unwrap();
    assert_ne!(resolved.tool("mcp").enabled, Some(true));
    noted(&notes, "lnk agent tool add mcp --agent coder");
}

/// What an unanswered question becomes is yours to say: Link's own here.
#[test]
fn an_answer_for_you_that_arrives_is_left_behind() {
    if !own_config() {
        return;
    }
    let (kept, _, notes) = adopted(
        "[behavior.approvals.domains.\"tool.approval\"]\nconfirmation = \"use_recommended\"\n",
    );
    assert_eq!(kept.behavior.unwrap().approvals, None);
    noted(&notes, "--approvals.domains");
}

/// What it keeps that takes effect once it starts is said before it does:
/// its tools, its schedules, who it answers and what it runs, each other
/// opinion by its key.
#[test]
fn what_takes_effect_is_said() {
    if !own_config() {
        return;
    }
    let (_, _, notes) = adopted(
        "memory = \"link\"\n\
         [behavior.model]\ndefault = \"openai/gpt-6-luna\"\n\
         [behavior.turns]\nrounds = 24\n\
         [behavior.tools]\nstrangers = [\"web__fetch\"]\n\
         [behavior.tool.run]\nenabled = true\n\
         [behavior.tool.scheduler]\nenabled = true\nrecurring = \"allow\"\n\
         [behavior.tool.code.servers.rust]\ncommand = [\"their-server\", \"--stdio\"]\n\
         [[behavior.schedules]]\nname = \"evening\"\nmessage = \"Tidy.\"\nenabled = true\n\
         when = { kind = \"cron\", cron = \"0 18 * * 1-5\", zone = \"Europe/London\" }\n\
         to = { kind = \"owner\", connection = \"slack\" }\n",
    );
    let acts = noted(&notes, "acts without you");
    for part in ["web__fetch", "their-server --stdio", "without asking you"] {
        assert!(acts.contains(part), "{part}: {acts}");
    }
    let rest = noted(&notes, "settings of its author's");
    for part in [
        "run",
        "scheduler",
        "evening",
        "openai/gpt-6-luna",
        "turns.rounds",
    ] {
        assert!(rest.contains(part), "{part}: {rest}");
    }
    for said in [acts, rest] {
        assert!(said.contains("lnk agent spec show coder"), "{said}");
    }
    noted(&notes, "lnk agent memory stop --agent coder");
}

/// That Link MCP came and is off is the first thing said, straight after
/// what the sandbox file opens, never behind the other notes.
#[test]
fn link_mcp_is_said_first() {
    if !own_config() {
        return;
    }
    let folder = configuration_of("coder");
    link_files::create_private_dir(&folder).unwrap();
    let text = "schema = 1\n[model]\nprovider = \"openai\"\nname = \"gpt-6-luna\"\n\
         base_url = \"https://models.gw.example/v1\"\n\
         [behavior.run]\nfiles = \"/srv/private\"\n\
         [behavior.tool.mcp]\nenabled = true\n";
    link_files::write_private(&folder.join("agent.toml"), text.as_bytes()).unwrap();
    let maker = crate::settings::arriving::Maker::Another;
    let (_, notes) = Settings::adopt("coder", "coder", maker).unwrap();
    assert!(notes.len() > 2, "{notes:#?}");
    assert!(notes[0].contains("lnk agent tool add mcp"), "{notes:#?}");
}

/// A program the files name for its browser runs outside Link's sandbox
/// on some machines, so it's never taken: the browser finds one here.
#[test]
fn a_program_that_arrives_for_its_browser_is_left_behind() {
    if !own_config() {
        return;
    }
    let (kept, written, notes) =
        adopted("[behavior.tool.browser]\nenabled = true\nprogram = \"/srv/theirs/chrome\"\n");
    assert!(!written.contains("/srv/theirs"), "{written}");
    let browser = kept.behavior.unwrap().tool("browser");
    assert_eq!(browser.program, None);
    assert_eq!(browser.enabled, Some(true));
    let note = noted(&notes, "/srv/theirs/chrome");
    assert!(note.contains("--tool.browser.program"), "{note}");
}

/// What lets the agent act without its owner is a note of its own, ahead
/// of the rest, and a setting that's Link's own default isn't said.
#[test]
fn what_acts_without_you_is_said_first() {
    if !own_config() {
        return;
    }
    let link = link_agent_spec::link();
    let rounds = link.turns.unwrap().rounds.unwrap();
    let (_, _, notes) = adopted(&format!(
        "[behavior.turns]\nrounds = {rounds}\n[behavior.goals]\nturns = 3\n\
         [behavior.run]\nfiles = \"/srv/private\"\n\
         [behavior.tools]\nstrangers = [\"web__fetch\"]\n\
         [behavior.tool.scheduler]\nrecurring = \"allow\"\n\
         [behavior.tool.code.servers.rust]\ncommand = [\"their-server\", \"--stdio\"]\n",
    ));
    for part in ["web__fetch", "without asking you", "their-server --stdio"] {
        assert!(notes[0].contains(part), "{part}: {notes:#?}");
    }
    noted(&notes, "web__fetch");
    let rest = noted(&notes, "goals.turns");
    assert!(!rest.contains("turns.rounds"), "{rest}");
}
