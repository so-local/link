//! What a rule-keeping harness, bridge and command do. Off, each is the
//! plain way that looks right and isn't.

#[derive(Clone, Copy, Debug)]
pub(super) struct Rules {
    /// Another turn's first line, met at any write, ends a turn. Off:
    /// only where it writes "sent".
    pub fence_every_write: bool,
    /// Work that comes back carries the number of the call that caused
    /// it. Off: the number as it's received.
    pub stamp_by_cause: bool,
    /// A queued message is unread until a turn that began after it has
    /// answered. Off: until an answer's `seen` passes it.
    pub queued_apart: bool,
    /// A message that starts a turn takes the lease before its line, so
    /// the lease is its mark. Off: the line comes first.
    pub lease_first: bool,
    /// One that can't start a turn yet has a mark until it's answered.
    pub mark_waiting: bool,
    /// A turn that ends with a message unanswered marks it, and only
    /// then lets its lease go.
    pub leaves_mark: bool,
    /// The mark is made before the message's line.
    pub mark_first: bool,
    /// "Never made" is said only of a question that can't run any more.
    pub end_before_never: bool,
    /// The lock is looked at before `started`.
    pub lock_before_started: bool,
    /// `started` is looked at first, and the settled file after it.
    pub started_read_first: bool,
    /// One that wins an ending then looks whether it's settled already.
    pub settled_after_win: bool,
    /// One whose yes won looks whether the question was settled already.
    pub yes_looks_again: bool,
    /// So does one that lost, since what it lost to may have come late.
    pub loser_looks_again: bool,
    /// The settled file names the ending it was settled by.
    pub settled_names_ending: bool,
    /// A steer's harness ends the questions of the calls it waits on.
    pub steer_ends_calls: bool,
    /// It also ends the question of a call a crashed turn left.
    pub steer_ends_left_calls: bool,
    /// It lets a call that's running come to its end. Off: it hangs up.
    pub steer_lets_run: bool,
    /// Giving up a call whose question isn't there yet leaves a mark.
    pub mark_given_up: bool,
    /// So does giving up any other, before its questions are ended.
    pub mark_first_always: bool,
    /// The harness asks for its stops once, as it starts.
    pub start_asks: bool,
    /// It listens for news before it asks.
    pub listens_first: bool,
    /// A command tells the harness what changed, before it's said.
    pub command_tells: bool,
    /// A command waits until no call is halfway out before it's said.
    pub command_waits: bool,
    /// Whoever changes the number or a stop holds one lock as it reads,
    /// raises and writes them.
    pub one_writer: bool,
    /// The number and the stop are written in one hold. Off: the lock is
    /// let go between them.
    pub one_hold: bool,
    /// A connection writes a stop before it reads the next message. Off:
    /// a command writes it, beside what comes.
    pub written_at_receipt: bool,
    /// A command ends only the turns made before it.
    pub ends_older: bool,
    /// A message for a chat being deleted waits until that's done.
    pub deletion_waits: bool,
    /// The end of a deletion raises the number, so its harness hears that
    /// it's over. Off: it's written under the old one.
    pub deletion_raises: bool,
    /// While the stops are lost, only the owner's own message starts.
    pub loss_starts_owners: bool,
    /// Work with a number above the agent's is refused.
    pub refuses_above: bool,
    /// It's refused alone. Off: it's taken as a sign of lost stops.
    pub lost_is_missing: bool,
    /// One number for the agent that only rises, and a stop that's kept
    /// after its conversation. Off: a conversation's own, gone with it.
    pub one_number: bool,
    /// A message takes the number as it's received. Off: as it's handed
    /// over.
    pub number_at_receipt: bool,
    /// A pause makes nothing older. Off: it stops as a stop does.
    pub pause_is_state: bool,
    /// A message handed over brings its conversation's stop.
    pub hand_brings_news: bool,
    /// So does a call refused for one.
    pub refusal_brings_news: bool,
    /// A lost number holds all that's older until the owner resumes.
    pub loss_holds: bool,
    /// A resume lifts only a loss its owner was told of. Off: any.
    pub resume_lifts_told: bool,
    /// The stop of a deleted chat goes with time, unless it's paused
    /// since. Off: whatever it says.
    pub sweep_keeps_pauses: bool,
    /// News of the whole agent says nothing of a chat. Off: it says that
    /// nothing holds there.
    pub agents_news_apart: bool,
    /// A deletion is known by its number, and one asked for
    /// ahead of another erases and finishes nothing.
    pub deletion_numbered: bool,
    /// A deletion ends a steer that's under way. Off: it goes on, in what
    /// the chat is used for next.
    pub deletion_ends_steer: bool,
    /// The line of a message that was stopped says so. Off: only the
    /// stop's file does.
    pub line_says_stopped: bool,
    /// A call's name is never used again. Off: a chat's first call has
    /// the name it had before the chat was deleted.
    pub names_once: bool,
    /// A call stands as the least of the messages its model had read.
    /// Off: as the last message in the log.
    pub unread_lends_nothing: bool,
    /// A goal's own message names itself. Off: it's taken as the owner's.
    pub goal_named: bool,
}

pub(super) const KEPT: Rules = Rules {
    fence_every_write: true,
    stamp_by_cause: true,
    queued_apart: true,
    lease_first: true,
    mark_waiting: true,
    leaves_mark: true,
    mark_first: true,
    end_before_never: true,
    lock_before_started: true,
    started_read_first: true,
    settled_after_win: true,
    yes_looks_again: true,
    loser_looks_again: true,
    settled_names_ending: true,
    steer_ends_calls: true,
    steer_ends_left_calls: true,
    steer_lets_run: true,
    mark_given_up: true,
    mark_first_always: true,
    start_asks: true,
    listens_first: true,
    command_tells: true,
    command_waits: true,
    one_writer: true,
    one_hold: true,
    written_at_receipt: true,
    ends_older: true,
    deletion_waits: true,
    deletion_raises: true,
    loss_starts_owners: true,
    refuses_above: true,
    lost_is_missing: true,
    one_number: true,
    number_at_receipt: true,
    pause_is_state: true,
    hand_brings_news: true,
    refusal_brings_news: true,
    loss_holds: true,
    resume_lifts_told: true,
    sweep_keeps_pauses: true,
    agents_news_apart: true,
    deletion_numbered: true,
    deletion_ends_steer: true,
    line_says_stopped: true,
    names_once: true,
    unread_lends_nothing: true,
    goal_named: true,
};

/// The rules as they were before the model could lose a command, hold a
/// message on its way, pause, delete or forget.
pub(super) const EARLIER: Rules = Rules {
    lease_first: false,
    leaves_mark: false,
    mark_first: false,
    steer_lets_run: false,
    listens_first: false,
    one_writer: false,
    written_at_receipt: false,
    ends_older: false,
    deletion_waits: false,
    deletion_raises: false,
    loss_starts_owners: false,
    refuses_above: false,
    one_number: false,
    number_at_receipt: false,
    pause_is_state: false,
    hand_brings_news: false,
    refusal_brings_news: false,
    loss_holds: false,
    resume_lifts_told: false,
    sweep_keeps_pauses: false,
    agents_news_apart: false,
    deletion_numbered: false,
    deletion_ends_steer: false,
    line_says_stopped: false,
    names_once: false,
    unread_lends_nothing: false,
    goal_named: false,
    ..KEPT
};
