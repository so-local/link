/// Names the machine's approvals folder for a harness whose `HOME` is its
/// own, which `lnk-agent` hands it where it can reach the folder.
pub const STORE_VAR: &str = "LNK_INTERACTIONS";
/// Names the approvals route on a sandboxed agent's proxy
/// ([`crate::reached`]), which `lnk-agent` hands its programs where they
/// can't reach the folder.
pub const WORK_URL_VAR: &str = "LNK_WORK_URL";
pub const CODE_LENGTH: usize = 6;
pub const CODE_ATTEMPTS: usize = 128;
pub const CODE_ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
/// What the owner is told of an answer that's neither a yes nor a no to
/// something to allow, whose question still waits.
pub const UNCLEAR: &str = "I can only take a yes or a no here. Reply yes to allow exactly what I \
                           asked, or no, and tell me what to do instead.";

/// The most characters of the owner's words sent with a yes or no.
pub const MAX_WORDS_CHARS: usize = 2_000;
/// The source of a sandbox's questions: its tool calls and its pages.
pub(crate) const SANDBOX_SOURCE: &str = "sandbox";
/// How long a permission lasts that allows one operation, once: what a
/// question to allow it says by itself.
pub const ONCE: &str = "This exact operation, once";
/// What a question to allow one operation once asks.
pub const ALLOW_ONCE: &str = "Allow this once?";
/// The longest run of blanks a question shows as it is, on a line and in
/// line breaks. A longer one shows as its count.
pub const MAX_BLANKS: usize = 16;
pub const MAX_LINE_BREAKS: usize = 3;
pub const MAX_ITEMS: usize = 32;
pub const MAX_OPTIONS: usize = 64;
pub const MAX_TEXT_BYTES: usize = 64 * 1024;
pub const MAX_WAIT_SECS: u64 = 24 * 60 * 60;
pub const DEFAULT_WAIT_SECS: u64 = 120;
pub const POLL: std::time::Duration = std::time::Duration::from_millis(100);
pub const POLICY_REVISION: &str = "source-wait";
pub const CONFIRM_ITEM: &str = "confirmation";
pub const DOMAINS: &str = include_str!("../domains.toml");
pub(crate) const DESKTOP_ENV: &[&str] = &[
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "DBUS_SESSION_BUS_ADDRESS",
    "LANG",
];
pub(crate) const SYSTEM_PATH: &str = "/usr/local/bin:/usr/bin:/bin";

/// The source of the questions an agent writes itself.
pub const AGENT_SOURCE: &str = "agent";
/// The source of a webhook's questions, its label the webhook's name.
pub const WEBHOOK_SOURCE: &str = "webhook";
/// The longest question, whoever asks it. One past its asker's
/// [`MAX_ASKER_BYTES`] waits alone.
pub const MAX_QUESTION_BYTES: usize = 16 * 1024 * 1024;
/// The longest question an agent writes itself.
pub const MAX_PROPOSAL_BYTES: usize = 16 * 1024;
/// The most of one asker's questions that wait at once, and their bytes.
pub const MAX_ASKER_WAITING: usize = 100;
pub const MAX_ASKER_BYTES: u64 = 4 * 1024 * 1024;
/// The most of one asker's settled questions kept, for how long, and
/// their bytes. Its oldest leave for its next.
pub const MAX_ASKER_SETTLED: usize = 500;
/// As many of a webhook's, whose calls come from outside.
pub const MAX_WEBHOOK_SETTLED: usize = 100;
pub const MAX_SETTLED_BYTES: u64 = 4 * 1024 * 1024;
pub const SETTLED_SECS: u64 = 30 * DAY_SECS;
/// The most questions an agent asks its owner in a day.
pub const MAX_ASKED_A_DAY: usize = 200;
pub const DAY_SECS: u64 = 24 * 60 * 60;
/// The most of an outcome's text kept and sent.
pub const MAX_OUTCOME_BYTES: usize = 1024;
/// The most calls given up and not let go, for one agent.
pub const MAX_LEFT: usize = 100;
/// How long a call given up is remembered: a question of its own would
/// be over by then.
pub const LEFT_SECS: u64 = MAX_WAIT_SECS;
/// The most of a chat's name its question shows.
pub const MAX_PLACE_BYTES: usize = 80;
/// The longest name of a conversation a question keeps.
pub const MAX_CONVERSATION_BYTES: usize = 512;
/// The longest name of a conversation that can be stopped, well above any
/// a harness gives one.
pub const MAX_STOPPED_NAME_BYTES: usize = 32 * 1024;
/// The largest file of an agent's stops: such a name, each byte of it
/// written as six, and a few numbers.
pub const MAX_STOP_BYTES: u64 = 256 * 1024;
/// How long a deleted conversation's stop is kept, so that a late answer
/// starts nothing in a new one of its name.
pub const DELETED_SECS: u64 = 30 * DAY_SECS;
/// How long a program waits for the lock on an agent's stops, or on an
/// asker's folder, which one that's halted may hold for ever.
pub const LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(5);
/// How long whoever gives a call up waits for one that was allowed.
pub const GIVE_UP_WAIT: std::time::Duration = std::time::Duration::from_secs(10);
/// How long a stop waits for calls that are halfway out, and how often
/// it looks whether they are.
pub const GOING_WAIT: std::time::Duration = std::time::Duration::from_secs(2);
pub const GOING_LOOK: std::time::Duration = std::time::Duration::from_millis(5);
/// How long after a folder's last change another would have a later time,
/// on any file system.
pub const CHANGE_SETTLES: std::time::Duration = std::time::Duration::from_secs(2);
/// How often a folder the kernel can't watch is looked at.
pub const UNWATCHED_LOOK: std::time::Duration = std::time::Duration::from_secs(1);
/// The longest that whoever waits on a folder sleeps before it looks.
pub const LONGEST_SLEEP: std::time::Duration = std::time::Duration::from_secs(60);
/// How often an asker looks for its ending itself, should the kernel's
/// notice of it be lost.
pub const ENDING_LOOK: std::time::Duration = std::time::Duration::from_secs(5);
/// How often whoever waits for a call to end looks whether its program
/// died, which the kernel gives no notice of.
pub const LOCK_LOOK: std::time::Duration = std::time::Duration::from_secs(1);
