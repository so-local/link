# Interactions

> Interactions Keep Every Answer in Its Place

Link Interactions asks an agent's owner questions and keeps what the owner stopped. Each agent has small files of its own, so no agent waits on another's.

## Questions and Responses

A request contains an ordered set of confirmation, text or bounded choice items. Items have stable IDs, recommendations, optional Other answers and typed defaults. A submitted response can answer any subset, include item notes or contain only overall clarification. Skipped items stay skipped after submission. A recommendation never submits an answer by itself.

### Target a Response

An owner response names its question by a platform reply or by text holding its code. A code alone answers only a single confirmation. Ordinary messages, including an unmarked `yes`, remain conversation. The connection authenticates the owner and supplies the route, and an answer counts only where its question was asked.

### Preserve Wording

Results retain supplied option wording, its supplier, the recommendation flag and the selecting owner separately. Other text, item notes and overall clarification preserve the user's exact text and input modality. Selecting generated wording does not make its author the user. Automatic fallback results have no selecting owner and never become owner responses.

### Resolve Deadlines

A finite deadline is frozen when the question is created. Information questions may expire, use typed defaults or return marked recommendations. Permission questions always fail closed. A source that passes on only yes or no reads a yes with a condition as no. A partial submission resolves the entire set and can't later take timeout answers.

### Native Forms

Native dialogs show the frozen review before opening an empty answer form. Multiline text supports the same question set directives and qualifications as a chat or the command line, and nothing is selected automatically. Linux uses Zenity or KDialog, and macOS uses AppleScript. macOS question sets and reviews above 32 KiB use a chat or the command line. A winning response, the deadline or shutdown closes the open dialog.

### A Dialog's Review File

The review reaches a dialog through a private file, never as a program's argument, which every program on the machine can read. A file left by a process that was killed goes when the next dialog or bridge starts.

### Longest Question a Surface Shows

Telegram, Slack, Discord and Signal show a question of at most 256 KiB, measured as its rendered text, in as many messages as it takes. A longer one is never cut: its owner is told there what it asks and may only refuse it, and the command line shows it whole and takes any answer. A terminal's chat does the same past 32 KiB. Each surface's number is `review_bytes` in `capabilities.toml`.

### Declared Capabilities

The built in catalogue declares applicable source shapes and delivery surfaces on Linux and macOS. Agent questions support confirmation, text and choice, and sandbox, owner configuration and webhook questions ask confirmation only. Terminal, CLI chat, Link chat and the four messaging connections support text forms and sets. Hosted, website and other operating system adapters require their own capability declarations.

## What a Yes Allows

A question that only asks has no permission state. A question that allows a call holds one confirmation and an immutable operation, payload digest, review and scope. [Link Approvals](../../../../../approvals/docs/more/libraries/interactions/approvals.md) checks that they belong together. A yes with words beside it requires clarification, and allows nothing.

## Files Kept for Each Agent

[Question Files](questions.md) describes what an agent asks, how one ending counts and how a yes makes a call once at most. [Stop Files](interactions/stops.md) describes what the owner stopped, paused, archived or deleted. A stop ends the open questions of its
conversation. [Turns](interactions/turns.md) describes the record of whom an agent is answering. A move carries what's stopped with the agent. Deleting an agent removes all three.

### What a Caller Does

The types refuse a yes with no look at the stops, another agent's or conversation's look, and a call with no name. A program that asks, stops or starts work keeps the rest of these rules itself.

| When | What It Does |
|---|---|
| Naming a call | Spells its log and ID as every program does |
| Calls that never name a conversation | Uses `go_out_unnamed`, which checks no stop |
| Any other call | Uses `go_out`, with the conversation |
| Before `start` | Checks the grant and the tool again |
| `Held` or `Refused` | Settles the question with why |
| Message arrives | Takes its number at receipt, before any wait |
| Stop, first | `change`, then ends the chat's questions |
| Stop that couldn't be saved | `catch_up`, before any new number |
| Stop, next | `none_going_out`, then tells the harness |
| `none_going_out` is false | Says that one call may still arrive |
| News is heard | Merges it within one conversation only |
| Deletion | Erases the log for the number in `deleting` |
| Log is erased | `deleted`, with that same number |
| Erasure older than what's known | Skips it |
| Program starts | Finishes deletions, and sweeps |
| Now and then | Sweeps again |
| Sending a question to a chat | `sent_to` first, from one thread of one bridge |
| `let_go_of_all` | As the bridge starts, of marks a minute old |
| Agent's folder was restored | `agents` before anything else |

## Harnesses and Sandboxes

A harness and a scheduler ask what the owner stopped, and what became of a call. A program that reaches Link's settings opens the approvals folder itself, at the folder `lnk-agent` names in `LNK_INTERACTIONS`. A sandboxed program reaches no settings, so `lnk-agent` names a route of the agent's proxy in `LNK_WORK_URL`.

### The Approvals Route

The route is at `/_link/work` behind the proxy's URL secret, served outside the sandbox by the agent module's action bridge. The proxy proves each call as its agent's, by the agent's key, and the route's grant names the agent. A call asks the news of some conversations, looks whether a piece of work may go on, gives a call up, or lets go of one that ended. Both sides state the protocol version in `src/reached/protocol.toml`, and refuse another version by name.

## Owner Presence

A program that can reach the owner holds a small file in the approvals folder while it does. The system's lock on the file ends when the program exits, so a stale file counts for nothing. The presence tells which chat started a turn and whether anyone is there to ask. A presence supplies no answer and no authority.

## Related Contracts

[Interaction References](../../../../contract/docs/more/libraries/interactions/interactions/contract.md)
defines the shared shapes. [Decisions](interactions/decisions.md) explains the
design choices, and [Security](interactions/security.md) states the guarantees
callers must preserve.
