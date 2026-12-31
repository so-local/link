# Question Files

Each agent has a folder of its own for what it asks its owner, so one agent's questions never slow or block another's. A question is asked, ended once, and settled. The question tool, sandboxes and webhooks ask this way, and the agent's bridge asks in chats.

## Question Folders

An agent's folder is named by its ID, in Link's approvals folder. Sandboxes that run no agent share one, named `sandbox`. `open/` holds the questions that wait, `settled/` those that are over, and `left/` the calls given up. Files of other programs there are left alone. No sandbox is given any of them.

### Question Files

A waiting question has up to four files, each named by its response code.

- **Question:** `<code>.<call>.<asker>.question.json`, written by whoever asks. It holds the exact call it allows, and one that allows anything always names its call. Its name says whose it is, so a large one costs nobody else a read.
- **Sent:** `<code>.sent.json`, written by the agent's bridge. It names the chats the question was asked in, and stays until each of them is told what came of it.
- **Ending:** `<code>.end.json`, written by whoever ends it first.
- **Started:** `<code>.started.json`, written by whoever asked, as it hands the call over.

### Whole or Absent

A file is written under a temporary name and synced to disk, then linked to its own, which fails if that name is taken. So a program sees a whole file or none, after a power cut too, and of all who try to end one question, one wins. A full disk leaves a question open for the next answer. A file that a failing disk damaged is removed by the next sweep. Its chats hear that the question is over, and what came of its call is said not to be known.

## Asking

The program that asks holds the question's lock while it waits, and the system lets go of that lock if the program dies. An answer to a question nobody holds is refused. A webhook's question is marked as held by nobody, waits for its time by itself, and never allows a call.

### Where a Question Is Asked First

A question names the conversation its call is made in. Work the owner started from one of their chats, such as a subagent's, names that chat too, and is asked there.

### Waiting

An asker sleeps until the system says that the folder changed, through inotify on Linux and kqueue on macOS. A program has one watch with the system, however many questions it waits on. An asker also looks for its ending each 5 seconds, in case a notice was lost. A folder the system can't watch, or one it says was removed, is looked at each second, and the program's log says why once. Any other wait looks once a minute, since a folder that a program holds open can be removed with no notice.

### Making the Call

The asker makes a call only on a yes it reads in the ending, to exactly the call it asked about. It first looks at the [stops](interactions/stops.md) of the call's conversation, which hand it their lock. A harness that never says which conversation a call is in gets the lock alone, and no stop is checked. Then it writes `started`, which needs that lock and fails if it's there already. So a yes makes one call at most, and a crash never hides that a call may have been made. A call that isn't handed over after all says why, and its question is settled with that, so its chats hear what became of the yes.

### Asked Once

A call that names its number is asked about once for each thing it does. One that comes again, whatever it now holds, is refused and never made, so whoever made it hears what came of the first.

## Ending

An answer, the time running out, the caller leaving, a stop and a steer all write the same file, and the first one counts. Everyone who tried then looks whether the question was settled, and is told the ending that counted. An answer that was saved is never told as a failure: if that look fails, its person hears that it's saved and couldn't be confirmed. The same answer delivered twice is told that it counted, once the question is settled too. Only who was asked, where they were asked, is told how it ended.

### Answers Neither Yes Nor No

A yes with a condition, such as "yes, but only the drafts", allows nothing and ends nothing. Its person is told so once, in the chat, the terminal or the dialog they answered in, and the question stays open. From a chat, the words also reach the agent, behind the turn that asked.

### Answers Delivered Twice

A chat connection gives each message an ID. An answer is known as the same one by that ID, whether typed with a code or sent as a reply.

### Replies With Another Code

A reply may name the code of another question asked in the same chat. Neither question is answered then, and the code reaches no asker. The owner is told to send that code without replying.

## Giving Up a Call

A harness gives a call up when its owner steers it, or after a crash, and is told what became of it. A call that was allowed and isn't made yet isn't made from then on. A call may have been asked about more than once, and then all of its questions end.

| Answer | What It Means |
|---|---|
| Ended | The call was made, and how it ended |
| Never made | No yes can make it any more |
| Not known | It asked nothing, or its program died as it was made |
| Still going | It was allowed, and its program still holds it |

### Call Names

A call is named by its number and the random ID of the log it's in, or of its harness's session. A conversation that's deleted and used again has another log, so its new calls inherit nothing from the old ones.

### Given-Up Marks

Giving up a call leaves a mark first and looks for its questions second. A question looks for the mark as soon as it's written, and again before its call is made, so a question that comes later makes no call either. Once a question of the call is settled, its file says that the call was given up, and the mark goes. Any other mark goes once the harness has written down how the call ended, as the sandbox's bridge starts, or after a day, the longest a question waits. A harness that can't leave a mark says so in its log and takes the owner's message all the same.

## Settling

A settled question is one file with its ending and what came of the call, in a fixed sentence and never in the tool's own words. A sweep settles the questions of programs that died: a call with no `started` was never made, and one with it isn't known. It gives every question it settled.

### Telling the Chats

The agent's bridge tells each chat that was asked, as it starts and whenever the folder changes. It looks for a `sent` with no question beside it, reads what came of that question, and takes each chat off the list once it's told. A question that ends while it's being sent to a chat is found the same way, and keeps the IDs of its messages for a reply. So a chat hears of a yes whichever program died meanwhile. A bridge that dies right after it told a chat tells it once more. A `sent` goes with its settled question at the latest.

### Sends That Fail

A message may arrive although its send reports failure. The chat stays noted, so an answer from there counts, and the question is sent again while it waits. Such a chat may hear how a question ended that it never saw.

### Chats That Are Down

The bridge tells one chat at a time and asks what's new before the next. A chat that can't be told is waited for as a whole, however much it's owed. New questions for other chats go on meanwhile.

### Full Disks

A send may work while the note of it fails. The bridge remembers the send and tries only the note again, so a running bridge tells no result twice. Message IDs that couldn't be noted are noted later in the same way.

### Chats That Can't Be Read

The bridge reads the owner's chats as it starts, and again when a question or a result needs one it doesn't have. A result stays owed while its connection's chats can't be read. A chat that its connection no longer lists is told nothing.

## Limits

Each source of an agent's questions has its own limits. Each webhook counts as one, and so does each sandbox that runs no agent, by its name. Questions of one source are written one at a time, so many asked at once stay within them. One that waits five seconds behind another program's is refused, and says so. No limit refuses an answer or an ending.

| Limit | At Most |
|---|---|
| Questions waiting | 100, and 4 MiB together. A larger one waits alone |
| Questions an agent writes itself, in a day | 200 |
| One question | 16 MiB, or 16 KiB for one an agent writes itself |
| Settled questions kept | 500 and 4 MiB, or 100 for a webhook, for 30 days |
| Calls given up and not yet let go | 100 for each agent |
