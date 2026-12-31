//! The connection contract's values: read here, used by their one name.

use std::time::Duration;

/// How long a harness a switch started has to take in the conversations
/// from elsewhere, from when it first answers (its install and start
/// count against none of it), and so the longest a message waits for
/// them ([`crate::arriving`]).
pub const ARRIVING: Duration = Duration::from_secs(300);

/// The longest a message waits for those held before it to be handed over
/// ([`crate::held_first`]).
pub const HELD_FIRST: Duration = Duration::from_secs(60);

/// How often a waiting message looks whether they've arrived.
pub const ARRIVING_LOOK: Duration = Duration::from_millis(250);

/// How long a switch waits for the messages already on their way to the
/// harness it leaves ([`crate::leaving`]), and how often it looks.
pub const LEAVING: Duration = Duration::from_secs(30);
pub const LEAVING_LOOK: Duration = Duration::from_millis(20);

/// How soon a bridge looks again for a harness that's starting, and the
/// longest it goes without looking, however long the start takes.
pub const STARTED_LOOK: Duration = Duration::from_millis(20);
pub const STARTED_LOOK_MOST: Duration = Duration::from_millis(250);

/// How long an agent woken from idle may take to answer: its door holds a
/// connection that long while it wakes the agent, then closes it, so a
/// bridge's challenge on that connection waits as long for its answer
/// ([`crate::connection`]'s proof).
pub const WAKING: Duration = Duration::from_secs(120);

/// How long a bridge waits for the harness's close frame, once it sent
/// its own, before it lets the connection go: WebSocket's closing
/// handshake, which a harness that's gone never finishes.
pub const CLOSE_WAIT: Duration = Duration::from_secs(2);

/// How often a bridge that waits for an answer looks whether its harness
/// said anything, and pings one that didn't; and how many pings in a row go
/// unanswered before the harness is stuck. So a stuck one is noticed in two
/// and a half minutes, and a busy machine has two to answer in.
pub const PING_EVERY: Duration = Duration::from_secs(30);
pub const PINGS_MOST: u32 = 4;

/// The most characters a bridge keeps of what an endpoint's refusal
/// says (its `message` and `told`, [`crate::Refused`]): more is cut.
pub const TOLD_MAX: usize = 500;

/// The most characters of a tool call's line an answer being written
/// shows (`› run command cargo test`): a longer title is cut with `…`.
pub const CALL_LINE_MAX: usize = 200;

/// How long a code a cloud makes is, one word of ASCII letters and
/// digits, as a bot that pairs on a cloud reads one it doesn't know
/// ([`crate::looks_like_code`]): never so short a greeting is taken for
/// one, nor so long a message is.
pub const CLOUD_CODE: std::ops::RangeInclusive<usize> = 16..=64;

/// The longest line an app's ACP carries to the harness, one JSON-RPC
/// message ([`crate::relay_acp`]): a prompt's images and documents are in
/// it, so it's as long as the WebSocket that carries it on takes whole.
pub const ACP_LINE_MAX: usize = 64 << 20;

/// How many answers a harness may leave unread on one ACP connection, what
/// it asked at most [`ACP_LINE_MAX`] in all: past either the bridge lets it
/// go, since each answer waits in the bridge's own memory. A harness has a
/// few requests under way at once.
pub const ACP_UNREAD: usize = 1024;

/// JSON-RPC's code for a method its server doesn't offer: what an app is
/// answered for one of the bridge's own (`_link/`, `_asp/`), which the
/// relay never carries ([`crate::relay_acp`]).
pub const ACP_METHOD_NOT_FOUND: i64 = -32601;

/// JSON-RPC's code for a request's parameters refused: what an app is
/// answered for a message in a conversation that isn't its owner's own
/// ([`crate::is_owners_thread`]).
pub const ACP_INVALID_PARAMS: i64 = -32602;

/// The longest message, and frame, either end of an ACP connection reads. It
/// holds a prompt's images and documents, and the longest update a
/// conversation keeps, each in its own envelope.
pub const ACP_MESSAGE_MOST: usize = 64 << 20;

/// How long a harness has to say what it speaks, once it took a
/// connection, before a caller that moves its state gives up on it.
pub const STATE_STARTS: Duration = Duration::from_secs(30);

/// How long a harness has to give or take one message of its state
/// ([`link_agent_state_protocol::parts`]) before its caller gives up on it.
pub const STATE_MOVES: Duration = Duration::from_secs(300);

/// The most bytes of one file a connection saves, where its opinions name
/// none (`[connections] file_max`).
pub const FILE_MAX: u64 = 2 << 30;

/// The most bytes of text files a message passes to the model as text:
/// past it a file is saved and named only. The hub's `text_most` says as
/// much of another harness.
pub const TEXT_MAX: u64 = 200_000;

/// How long a file's download or upload may move nothing before it's
/// given up: it may take as long as it takes while it moves.
pub const FILE_STALL: Duration = Duration::from_secs(60);

/// The bytes of disk a chat's files never take: none is saved that would
/// leave less free. The memory tool keeps as much.
pub const DISK_RESERVE: u64 = 1 << 30;

/// The most characters of a saved file's name, its random start aside.
pub const SAVED_NAME_MAX: usize = 80;

/// The most of the owner's messages that wait for a turn in one chat, and
/// in all their chats ([`crate::queue`]): more than a person sends while
/// an answer is written, and few enough to hold.
pub const OWNER_WAITING_IN_CHAT: usize = 100;
pub const OWNER_WAITING: usize = 400;

/// The most messages of a shared chat's members that wait for a turn: one
/// person's in one chat, enough for a burst of short ones, everyone's
/// there, and in all of them. A person's is a quarter of their chat's, so
/// nobody shuts the others out. They're
/// counted apart from the owner's, so none of theirs is ever left out for
/// a member's.
pub const MEMBER_WAITING_IN_CHAT: usize = 20;
pub const MEMBERS_WAITING_IN_CHAT: usize = 80;
pub const MEMBERS_WAITING: usize = 400;

/// How many of the turns answered at once ([`crate::MAX_ANSWERING`])
/// members' leave for the owner.
pub const OWNERS_TURNS: usize = 1;

/// How many people are told at once that a message was left out: one
/// past it is told the next time a message of theirs is.
pub const TELLING: usize = 8;

/// How many people it's remembered of that they were told, each until
/// half their places and their chat's are free.
pub const TOLD_KEPT: usize = 256;

/// What a person whose message found no room is told, once.
pub const LEFT_OUT: &str = "Too many messages are waiting for me here, so I left out the one you \
                            just sent, and leave out any more until I've answered some. Send \
                            those again then.";

/// What each person whose message wasn't begun is told when the bridge
/// stops, once.
pub const STOPPED: &str =
    "I'm stopping, so your message wasn't answered. Send it again when I'm back.";

/// What the owner is told of a `/stop` that found nothing to end.
pub const NOTHING_TO_STOP: &str = "Nothing to stop: no answer is being written here.";

/// What the owner is told of a `/stop` where the agent's harness is down.
pub const STOPPED_WHILE_DOWN: &str = "Stopped. The agent isn't running now, and it won't go on \
                                      with what you asked before this.";

/// [`STOPPED`], for a person who has an earlier message begun.
pub const STOPPED_LATER: &str = "I'm stopping, so what you sent after the message I was on \
                                 wasn't answered. Send that again when I'm back.";

/// What the owner is told at a pause of the messages they were told wait on
/// a paused or archived conversation: nothing keeps those then.
pub const HELD_LET_GO: &str = "I'm pausing, so I've let go of what waited here until this goes \
                               on. Send it again when I'm back.";

/// What each person whose message is kept until the bridge is back is
/// told when it stops, once.
pub const KEPT: &str = "I'm stopping. I've kept what I haven't answered yet, and answer it when \
                        I'm back.";

/// How many messages it's remembered of that they were taken: more than a
/// chat service hands over again (Telegram's 100 at most).
pub const TAKEN_KEPT: usize = 256;

/// What the chat is told of an answer with no words.
pub const ANSWERED_NOTHING: &str = "(Your agent answered nothing.)";

/// How many times a bridge started again begins on a message that waited:
/// one that ended it each time would otherwise keep it from the rest.
pub const TRIES: u32 = 3;

/// What the sender of a message begun [`TRIES`] times in vain is told.
pub const GIVEN_UP: &str = "I stopped each time I began on your message, so I've let it go and \
                            done nothing about it. Send it again another way.";

/// How long a message may have waited, in seconds, before the agent is
/// told when it came: a day.
pub const OLD_AFTER: u64 = 24 * 60 * 60;

/// In how many hours words are tried that can't be sent: a week of them,
/// not counting those nothing ran in ([`crate::Failing`]).
pub const UNSENT_HOURS: u32 = 7 * 24;

/// The most answers kept until they can be sent, in one conversation and
/// in all: each is held in memory and written with the rest, and nobody
/// writes much where nothing can be sent.
pub const UNSENT_IN_THREAD: usize = 10;
pub const UNSENT: usize = 50;

/// What whoever sent a message is told once it waited [`HELD_FIRST`] for one
/// held before it, which is at work.
pub const WAITS_BEHIND: &str =
    "I'm still at work on what came before your message, so it waits for that.";

/// What a conversation is told once in place of the answers let go past
/// [`UNSENT`].
pub const LET_GO: &str = "I couldn't send my answers here for a while, and let some of them go. \
                          Ask me again for what you still need.";

/// How long a bridge waits before it sends words again that couldn't be
/// sent: at first, and at most, doubled each time.
pub const SEND_AGAIN: std::time::Duration = std::time::Duration::from_secs(5);
pub const SEND_AGAIN_MOST: std::time::Duration = std::time::Duration::from_secs(60);

/// What a person is told once the bridge is back from an end nobody saw,
/// whose message was begun and its answer lost.
pub const LOST_MIDWAY: &str = "I stopped before I finished your last message. Some of it may be \
                               done already: ask me about it.";

/// What a person is told whose message was begun, where its answer is lost.
pub const STOPPED_MIDWAY: &str = "I'm stopping before I finished your message. Some of it may be \
                                  done already: ask me when I'm back.";

/// What a person is told at a pause whose message was begun, where its
/// answer is kept.
pub const PAUSED_MIDWAY: &str = "I'm pausing. The answer to your message follows.";

/// How long telling them may take: what stops the bridge waits for it.
pub const STOP_TELLING: Duration = Duration::from_secs(3);

/// How many updates of a turn wait to be read, each a piece of its
/// answer or a call: past them its harness waits, so one that streams
/// faster than its answer is shown never fills the bridge's memory.
pub const STREAMED_WAITING: usize = 64;

/// The most characters of a file's name a message says: whoever sent the
/// file chose it.
pub const FILE_NAME_MAX: usize = 100;

/// What whoever sent a file is told when it wasn't saved for
/// [`DISK_RESERVE`].
pub const NO_ROOM: &str = "I couldn't save your file: this machine is short of disk, and I leave \
                           1 GB of it free. Send it again once there's room.";

/// What the owner is told after an answer or a command of theirs that
/// came with a file.
pub const FILE_LEFT: &str = "I left out the file you sent with it.";

/// [`link_interactions::UNCLEAR`], where the answer came with a file.
pub const UNCLEAR_AND_FILE_LEFT: &str = "I can only take a yes or a no here. Reply yes to allow \
                                         exactly what I asked, or no, and tell me what to do \
                                         instead. I left out the file you sent with it.";

/// What the owner is told of an answer to a question that couldn't be
/// recorded.
pub const NOT_RECORDED: &str = "Your answer wasn't recorded: the questions kept on this machine \
                                couldn't be read. Send it again once they can.";

/// How long a harness gives the turns that a stop ends, before it says
/// that one still runs.
pub const ENDING_WAIT: Duration = Duration::from_secs(10);

/// How much longer whoever told it waits for that answer.
pub const ANSWERING: Duration = Duration::from_secs(5);

/// How long a harness has to list its conversations, and the scheduler its
/// jobs, for a command of the owner's.
pub const LISTING: Duration = Duration::from_secs(10);

/// How long a message waits while its conversation is being deleted, and
/// how often its harness is asked again meanwhile.
pub const DELETING_WAIT: Duration = Duration::from_secs(30);
pub const DELETING_LOOK: Duration = Duration::from_secs(1);
