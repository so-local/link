//! Values the agent module reads by one name each, where TOML can't hold
//! them beside the code that reads them.

/// The model memory searches by meaning with when its spec names none, and
/// how much Ollama's library downloads for it.
pub const MEANING_MODEL: &str = "qwen3-embedding";
pub const MEANING_SIZE: &str = "about 4.7 GB";

/// How many of a harness step's last lines on its stderr its failure says.
pub const SAID_LINES: usize = 5;

/// What a line that says a failure opens with, in the installers and tools
/// a harness step runs: such a line is said though others came after it.
pub const FAILED_MARKS: [&str; 6] = ["✗", "error:", "ERROR:", "Error:", "fatal:", "E:"];

/// How much of a harness step's stderr is kept, from its end, to find
/// those lines.
pub const SAID_BYTES: usize = 65536;

/// The longest `lnk agent stop` waits, once it stopped the last agent
/// bound here, for the bridges and shared tools every agent shared to
/// end: each looks every few seconds whether anyone is left.
pub const HELPERS_END: std::time::Duration = std::time::Duration::from_secs(15);

/// How long a namespace asked to end is given, before it's killed: it
/// closes the question its call waits on first.
pub const NAMESPACE_END: std::time::Duration = std::time::Duration::from_secs(10);

/// How many hex characters of its target's digest name a harness install's
/// staging folder: short, as an installer writes its programs' paths into
/// their first lines, which have a limit of their own.
pub const STAGING_NAME: usize = 16;

/// The file in an agent's logs folder that keeps what its owner typed at
/// `lnk agent chat`'s prompt, for the arrow keys to recall.
pub const CHAT_HISTORY: &str = "chat.history";

/// The folder in `~/.lnk/safe/agents/<name>` that keeps what was set aside
/// as the agent left its sandbox.
pub const SET_ASIDE_FOLDER: &str = "set-aside";

/// How a folder there ends that holds what a harness's home keeps out of a
/// move out of Link, until the move ends or is given up.
pub const SET_ASIDE_LEAVING: &str = "-leaving";

/// The file there that says what each thing was, and how it goes back.
pub const SET_ASIDE_NOTE: &str = "README.txt";

/// What that file opens with.
pub const SET_ASIDE_SAYS: &str = "\
Your agent left its sandbox, so Link set aside what the agent could have
changed while it was in it and its harness would now run or trust. Of the
harness's home that's all but the agent's conversations, memory and
instructions, what it made, and what of its skills can run nothing by itself. You may have put some of it there yourself: a setting you changed
is in the settings file here.

To put one back, stop the agent, read what it holds, and move it to where it
was. Of a settings file, copy what you want into the one Link wrote since, which
is where that one was. What you put back stays until the agent next runs in its sandbox and
leaves it again.
";

/// How many of the things set aside a start names, before it says how many
/// more there are.
pub const SET_ASIDE_SHOWN: usize = 12;

/// The file in an agent's own control folder that says when it last lost
/// something, and whether it may still run with it.
pub const LOSSES: &str = "losses.toml";

/// What an agent's lock is named by while something is taken from it, or
/// a start hands it what it read: beside [`LOSSES`], whose own lock each
/// write of it holds.
pub const LOSING: &str = "losing";

/// What the lock one start of an agent holds as it sets it up is named by.
pub const STARTING: &str = "starting";

/// Link MCP's one call, as its `actions.toml` names it: what an agent
/// with Link MCP is granted.
pub const MCP_CALL: &str = "lnk";

/// How often an agent's bridge looks whether the agent's stops were lost.
pub const STOPS_LOOK: std::time::Duration = std::time::Duration::from_secs(5);

/// How often it lets go of the stops nobody needs any more.
pub const STOPS_SWEEP: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// How long an agent's schedules are down before its owner is told: past
/// what a restart or an upgrade takes.
pub const SCHEDULES_DOWN_FOR: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// How many tries failed by then, at least: a computer asleep meanwhile
/// tried none.
pub const SCHEDULES_DOWN_TRIES: u32 = 10;

/// What the owner is told, once, of schedules `down` this long.
pub fn schedules_down(down: std::time::Duration) -> String {
    format!(
        "This agent's schedules haven't run for {} minutes. They're tried again about once a \
         minute, and you're told once they run. Its bridge's log says why.",
        down.as_secs() / 60
    )
}

/// How often whoever keeps a runner going looks how it runs.
pub const SCHEDULES_LOOK: std::time::Duration = std::time::Duration::from_secs(5);

/// The most files and folders of an agent's instructions and skills that
/// are compared, how many folders deep, and the most of a file that's read,
/// what Link Harness reads of one: a larger one is told by its size and
/// start.
pub const OWN_FILES_MAX: usize = 4096;
pub const OWN_FILES_DEPTH: usize = 16;
pub const OWN_FILE_MAX: u64 = 64 << 10;
/// What's kept of an entry that can't be read, and of a folder holding
/// more than is compared.
pub const UNREADABLE: &str = "unreadable";
pub const OVER: &str = "over";
/// How long after telling its owner the next changes are gathered, and how
/// often a store off this machine is looked at.
pub const OWN_FILES_GATHER: std::time::Duration = std::time::Duration::from_secs(5 * 60);
pub const OWN_FILES_AWAY: std::time::Duration = std::time::Duration::from_secs(60 * 60);
/// How many looks at a store that fails before its owner is told.
pub const OWN_FILES_AWAY_TRIES: u32 = 3;
/// The names of the files a prompt is made of: compared and named first.
pub const OWN_FILES_FIRST: [&str; 5] = [
    "instruction.md",
    "persona.md",
    "owner.md",
    "models",
    "SKILL.md",
];
/// The most changed files one telling names.
const OWN_FILES_NAMED: usize = 10;

/// What the owner is told of agent `agent`'s files that differ between
/// `was` and `now`: each by its path and how, never its text.
pub fn own_files_changed(
    agent: &str,
    was: &std::collections::BTreeMap<String, String>,
    now: &std::collections::BTreeMap<String, String>,
) -> String {
    let paths: std::collections::BTreeSet<&String> = was.keys().chain(now.keys()).collect();
    let mut paths: Vec<&String> = paths.into_iter().collect();
    // What a prompt is made of is named however much else changed.
    paths.sort_by_key(|path| !path.split('/').any(|part| OWN_FILES_FIRST.contains(&part)));
    let changed: Vec<String> = paths
        .into_iter()
        .filter_map(|path| {
            let how = match (was.get(path), now.get(path)) {
                (before, after) if before == after => return None,
                (_, Some(state)) if state == OVER => "too many to compare in",
                (_, Some(state)) if state == UNREADABLE => "unreadable",
                (Some(state), None) if state == OVER || state == UNREADABLE => "comparing again",
                (None, _) => "added",
                (_, None) => "removed",
                _ => "changed",
            };
            Some(format!("{how} {}", link_format::clean(path)))
        })
        .collect();
    let more = changed.len().saturating_sub(OWN_FILES_NAMED);
    let named = changed[..changed.len() - more].join(", ");
    let more = match more {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    format!("{agent}'s files {named}{more}. If you didn't change them, the agent or an update did.")
}

/// What the owner is told once schedules they were told of run again.
pub fn schedules_back() -> String {
    "This agent's schedules run again.".into()
}

/// What the owner is told, once, of a schedule `asked` this and held, as
/// its answer can go nowhere for the reason `why`.
pub fn schedule_held(asked: &str, why: &anyhow::Error) -> String {
    format!(
        "A schedule is waiting, as its answer has nowhere to go: {}. Connect that chat again and \
         it runs within the hour, or ask me to cancel it. It was asked: {}",
        link_format::clean(&format!("{why:#}")).trim_end_matches('.'),
        link_connection_contract::shortened(asked)
    )
}

/// What the owner is told, once until one works, of a post their webhook
/// `name` took that their agent didn't finish with, for the reason `why`. The
/// post's own words are a stranger's, and never said.
pub fn webhook_failed(name: &str, agent: &str, why: &str) -> String {
    format!(
        "Your webhook {name} took a post, and I didn't finish with it: {}. Its sender was told it \
         was taken, so it won't come again by itself. You're told of another only once one has \
         worked. To read it, run: lnk agent chat show webhook:{name} --agent {agent}",
        link_format::clean(why).trim_end_matches('.')
    )
}

/// What the owner is told, once until one works, of the posts their webhook
/// `name` takes after a call of its conversation was cut off: they're kept,
/// and wait for the owner's word there.
pub fn webhook_waits(name: &str, agent: &str) -> String {
    format!(
        "Your webhook {name}'s posts are kept, and I don't start on them: a tool call in its \
         conversation was cut off, and nobody knows whether it was done. Look at what it did: \
         lnk agent chat show webhook:{name} --agent {agent}. Then, to have me go on: lnk agent \
         chat send --agent {agent} --chat webhook:{name} --message \"Go on\""
    )
}

/// Why a post whose conversation was stopped or held isn't started, and
/// isn't kept.
pub const POST_NOT_STARTED: &str =
    "its conversation was stopped or held before it began, so send it again if you want it";

/// Why a post its harness has already may not be finished with.
pub const POST_CUT_OFF: &str = "it was cut off after it began, and may have done part of it";

/// What's told of `who`, a schedule or a subagent cut off once it may have
/// acted, which was `asked` this: never run again by itself.
pub fn may_have_run(who: &str, asked: &str) -> String {
    let said = link_connection_contract::shortened(asked);
    format!(
        "{who} was cut off after it began, and isn't known to have finished. It isn't run \
         again, since it may have acted already: look at what it did, then ask again if you need \
         to. It was asked: {said}"
    )
}

/// The most characters a note quotes of one value that came from
/// somewhere else.
pub const NOTE_VALUE: usize = 200;

/// The most a note lists of such values.
pub const NOTE_LIST: usize = 20;

/// The most notes said of one kind of thing that came, the rest counted.
pub const NOTES: usize = 10;

/// How long a wait for another copy into an agent's files folder goes
/// unsaid: most are over sooner.
pub const WAITS_UNSAID: std::time::Duration = std::time::Duration::from_secs(3);

/// How often the files that say what an agent may reach are read, when they
/// change meanwhile, before a call is refused.
pub const READS: usize = 3;

/// The file in an agent's own control folder that says why its last start
/// failed ([`crate::unstarted`]).
pub const UNSTARTED: &str = "unstarted";

/// How long after a sleeping agent's start anew failed its bridge tries
/// it again: twice as long after each, up to [`ANEW_AT_MOST`]. A
/// message has it tried sooner ([`ANEW_FOR_A_MESSAGE`]).
pub const ANEW_AFTER: std::time::Duration = std::time::Duration::from_secs(30);

/// How long after a start anew failed a message has it tried again. The
/// messages that waited on that start come within it, and share its
/// failure.
pub const ANEW_FOR_A_MESSAGE: std::time::Duration = std::time::Duration::from_secs(5);

/// The longest a bridge waits between two starts anew ([`ANEW_AFTER`]).
pub const ANEW_AT_MOST: std::time::Duration = std::time::Duration::from_secs(30 * 60);

/// How long a start anew may take without a word, its harness installed
/// first perhaps, before it's taken for one that ended.
pub const ANEW_ENDS: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// How long from an agent's start its model's provider has to say whether
/// it takes the key, asked beside the start: a start that takes longer
/// waits for none of it, and a provider slower than this isn't heard.
pub const KEY_ASKED: std::time::Duration = std::time::Duration::from_secs(1);

/// How long a key just chosen is asked about before it's saved: one not
/// answered of by then isn't refused.
pub const KEY_CHECKED: std::time::Duration = std::time::Duration::from_secs(10);

/// How long a step of a start whose output is kept back may run before it
/// says what it's doing, and how long between saying so again.
pub const QUIET_SAID: std::time::Duration = std::time::Duration::from_secs(10);
pub const QUIET_SAID_AGAIN: std::time::Duration = std::time::Duration::from_secs(60);

/// A restart an agent asked of itself waits for its turn to end: how often
/// it looks, what it leaves the answer to be read after, and the longest it
/// waits on a harness that only counts what it works on, which new messages
/// keep above none.
pub const TURN_ASKED: std::time::Duration = std::time::Duration::from_secs(6 * 60 * 60);
pub const TURN_LOOKED: std::time::Duration = std::time::Duration::from_millis(500);
pub const TURN_SAID: std::time::Duration = std::time::Duration::from_secs(2);

/// How far down a granted folder is searched for repositories, and how many
/// of its folders at most.
pub const REPOS_DEEP: usize = 3;
pub const REPOS_LOOKED: usize = 2000;
