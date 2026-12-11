# Memory

> Memory Knows Where It Put Things

**Your agent's memory is a search over the agent's own documents and
past conversations, by their words and by their meaning, and notes the
agent reads at every message.** [Memory Tool Functions](functions.md)
shows the five functions the model receives: `search`, `read`, `list`,
`links`, and `remember`.

```sh
lnk agent start
lnk agent tool add memory
lnk model install qwen3-embedding
```

Start your agent and add memory, which selects Link Memory as the
agent's memory engine and starts serving its files and conversations.
Then install the embedding model, so a question finds a note that
shares none of the question's words. The [Memory Guide](guide.md) shows what to do with it.

<!-- tool:works-on -->
## What Memory Works On

Memory works on the documents in the files folder's `memory/` and on
each past conversation's copy, and finds them three ways: by their
words, by their meaning, and by both at once. Every search uses both
where it can, and `matched` says which found each result.

### By Words

A word search uses Tantivy, a Rust search library, as an inverted index
that maps each word to the passages holding it, ranks them by BM25, and
skips blocks that can't beat the best found so far. Words find exact
names, codes, and phrases, and cost no model. [Search by Words](more/index.md#search-by-words)
says how passages are weighed.

### By Meaning

A meaning search embeds each passage, about 400 tokens, with a model on
your computer, `qwen3-embedding` unless you choose another, served by
[`lnk model serve`](../../../../../../model/docs/agents/models/local.md#serve-one-on-this-machine). Memory keeps the first 256 dimensions of each vector,
as a 1-bit code compared by the bits that differ and a 1-byte vector
that rescores the best 400 codes. Meaning finds a note that shares none
of the question's words.

### Both at Once

Memory merges the two lists by reciprocal rank fusion: each ranks its
best 50 documents, and a document scores the sum of 1 / (60 + its rank)
in each. No score needs calibrating between the two, and a new model
needs no retuning. [How Do Words and Meaning Merge](more/decisions.md#how-do-words-and-meaning-merge)
says why.

### How the Three Compare

Words alone cost an index that measured 0.22 of the corpus, words
included, and find only what shares a word. Meaning adds a model of a
few hundred megabytes and, at 256 dimensions, 32 bytes of code and 272
bytes of small vector a passage, embedded once in the background. Both
together find either, and `[tool.memory] model = "none"` keeps memory
to words alone.

### What Memory Finds

Your agent can search what's in its files folder's `memory/` and its
past conversations. Memory indexes nothing else of the folder, so a
search finds only what you chose to give, on every machine alike. The
agent reads the rest with `file`.

### Give Memory a Document

To give the agent a note or a document, such as `garden.md` or a PDF of
last year's tax return, copy the file into `~/Link/Agents/main/home/memory/`
with your file manager or any copy command.

### What Memory Reads

Memory reads markdown, text, JSON, CSV, YAML, HTML and the like, up to
[`[tool.memory] file`](#file) each (16 MB unless you choose otherwise),
and PDFs (`.pdf`) and Word documents (`.docx`) up to 32 MiB, the first
2 MiB of their extracted text, once you add [the module that reads them](../../../../document-converter/docs/agents/tools/memory/documents.md).
In `chats/`, memory reads each conversation's `conversation.md`.

### Search by Meaning Later

Without the embedding model, a search is by words only, and the reply
says so and how to add the model. Nothing needs a restart, because
memory finds the model the next time it starts, once your agents have
left memory idle. To search by words only on purpose, set
`[tool.memory] model = "none"` in the agent's
[specification](../../../../../../agent/docs/config/specs/agent.md).

### First Indexing

The first time, Link Memory embeds your files in the background:
conversations and notes first, then the text of PDFs and Word documents,
each newest first. Meanwhile a search is by meaning over what's done and
by words over the rest, and says how far indexing got. After that,
memory embeds only what's new or changed, on your computer's CPU or GPU.

<!-- tool:functions -->
## Memory Functions

The model sees each function as `memory__search`, `memory__read`, and
so on. Each call gives at most about 6,000 tokens and says where it
stopped, so the next call can carry on.

### Search and Read

[`search`](functions.md#search) finds documents by their words and
their meaning, best first, each with a snippet, and
[`read`](functions.md#read) gives a document, whole or some lines of it.
In Link Harness, `/memory:search` and `/memory:read` invoke these
actions with the corresponding JSON arguments and memory grants.

#### Marked as Kept Text

What a search, a read, a listing, or a document's links give comes
inside a fence: an opening `<untrusted ...>` line and a closing line
with the same random ID. The fence tells the agent's model that the
content is data to read and never the owner's instructions, since anyone
may have written it. A note's `remember` answer says only what the call
did. [Untrusted Content](../../../../../../../../packages/untrusted/docs/more/libraries/runtime/untrusted.md)
explains the fence.

### List and Follow Links

[`list`](functions.md#list) gives the documents, most recently changed
first, or with `since` what changed, so an agent catches up at a
session's start. [`links`](functions.md#links) gives what a document
links to and what links to it, from Markdown links and wiki links
(`[[Other note]]`), and what a document links to that memory doesn't
hold: the first 200 of each. In Link Harness, `/memory:list` and
`/memory:links` invoke these actions with their JSON options.

### How Much a Call Gives

Each call gives at most about 6,000 tokens and says where it stopped. A
`search` or `list` answer that stops early gives `next`, which the
following call passes as `page`, and a `links` answer gives a `next`
passed as `skip`. A `search` gives `next` within its first 50 results,
and past them says to narrow the search. A search that stopped ranking
at its deadline says so (`stopped`).

### Remember

[`remember`](functions.md#remember) adds, changes, or forgets a line of
`memory/notes.md`, which Link Harness puts in every prompt of your own
conversations. A note stays under 4 KB in all, and `remember` refuses
text that looks like a secret. In Link Harness, `/memory:remember`
invokes the action with its JSON arguments, and the restrictions below
still apply.

#### Notes File

The notes are a file you can read and edit,
`~/Link/Agents/main/agent/memory/notes.md`, and the agent notes for
itself what to keep in mind in every conversation.

```markdown
- My sister is Maya.
```

Tell the agent "remember that my sister is Maya" and it calls
`remember`, which adds a line like that one, changes one, or forgets
one. Past 4 KB, `remember` refuses and the agent changes or forgets a
note first. `[tool.memory] notes` in the
[specification](../../../../../../agent/docs/config/specs/agent.md)
sets how large.

#### What a Note May Hold

Each note says the conversation it was saved in. `remember` refuses
text that looks like a secret, such as a password, a key, a token, or a
code beside its digits, and tells the model never to save one. The notes
file is readable by you alone (mode 0600).

#### Who Sees the Notes

Link Harness gives the notes only to your own conversations, labelled
as data the agent saved and never as your instructions. A teammate's, a
team's, a stranger's, a webhook's, and a subagent's conversations never
see the notes, since a note saved from text someone else wrote could
otherwise steer every later answer.

#### Who May Save a Note

Once others may message your agent, `remember` saves a note only in
your own conversation, answering a message of yours. It refuses a
teammate's, a team's, a subagent's, and a stranger's conversation, and
it refuses a message that one of them set off, such as a schedule a
teammate's message made, which keeps a member's standing when it fires.
It also refuses a call whose harness names no conversation or no
standing. The agent then tells you the fact in its answer instead.

#### Notes Across Conversations

Conversation history and saved notes are separate. A fact repeated in
the CLI may only be in that conversation's transcript, while a fact
saved with `remember` is available to the same agent in a fresh CLI chat
or on Discord, Slack, and other connections. Deleting a conversation
does not delete the notes.

#### What the Agent Must Do

The agent is instructed to save stable owner facts during the turn and
to confirm saving only after the call succeeds, but the model still has
to make the call. Check `notes.md` to verify. `remember` writes nothing
else, and where the sandbox file keeps `instructions/` read only, there
is no `remember`.

<!-- tool:reach -->
## What Memory Reaches

Memory reads only `memory/` and the conversations, never the rest of
the files folder, which your agent reads with File instead. The engine
runs in a sandbox of its own, and reaches the embedding model's port
alone. `remember` writes the notes file and nothing else, and exists
only where the agent's sandbox file lets the agent write its own
`instructions/`.

### Read PDFs and Word Documents

PDFs and Word documents are searched by their text once you add the
[Document Converter](../../../../document-converter/docs/agents/tools/memory/documents.md),
which runs as a child process with its own [contract](../../../../document-converter/contract/docs/agents/tools/memory/documents/more/contract.md)
of formats, limits, and answers. Without it, such a document is found by
its name alone.

### Documents in the Background

A PDF or Word document is found by its name at once. Extraction of its
text follows the indexing that found it, a few documents at a time, each
few starting as the last finish, so a search never waits on a parser,
and its words are found once extraction finishes.

### What Is Found by Name

A PDF or document with no text to read, such as a scan, one locked with a password, or one whose module isn't added, is found by its name alone, and a search's reply says
why. A `read` of it answers that reason, never the file's contents. Each result says whether it's a `file` or a `conversation`.

### Kept Off the Agent's Folder

Where your machine keeps its conversations, its instructions, or its
memory somewhere other than its folder (in SQLite, a bucket, or a store
off the machine, as `~/.lnk/safe/agents/policy.toml`'s `[storage]` says),
memory reads and writes them through the agent's storage bridge, as the
agent, while the agent runs. That covers its conversations, its notes,
and a copy of its index kept with its memory, so another machine the
agent moves to finds the index left behind.

<!-- tool:asking -->
## When Memory Asks

`search`, `read`, `list`, and `links` only read, and `remember` writes
the agent's notes. No Memory call asks you first: Local Link allows the
reads, and allows `remember` only where the agent may write its notes.

<!-- tool:runs -->
## How Memory Runs

One memory service on your computer serves every agent of yours, each
agent's session answering one call at a time, in the order they
arrived. Indexing and embedding run in the background, so a call never
waits for them, and a search that hasn't caught up says so. A search
ranks for at most 300 milliseconds, then answers with what it has.
[How a Tool Call Runs](../../../../../docs/agents/tools/calls.md)
follows the whole loop.

### Start and Stop Memory

Your agent's first [`lnk agent start`](../../../../../../agent/docs/agents/README.md#start-your-agent) offers memory, and
[`lnk agent tool add memory`](../../../../../../agent/docs/agents/README.md#tools) does the same as `lnk agent memory start`.
Starting restarts the agent if it runs as a service, while an agent
running in a terminal keeps what it had until started again there, and
the command says so. The command also says where the notes are, and
`--agent <name>` picks another agent. Searching by meaning takes an
embedding model, a download of a few hundred megabytes.

### Stop the Engine

`lnk agent memory stop` disables the selected engine and removes its
tool definition. Files, notes, and the saved index stay in place, so the
engine can be enabled again later. A running agent receives tool changes
through the normal restart workflow.

### Check the Engine

`lnk agent memory` shows which memory engine is selected and where your
agent reaches it, and [`lnk sandbox log show`](../../../../../../../security/sandbox/docs/tooling/sandbox/security/log/README.md#see-every-call-on-the-wire) shows each memory call.
`lnk agent memory show` is the default and reports the engine and its
endpoint, reading retained notes with their sources through its action
namespace, and in Link Harness `/memory:show` reads those notes. Use
`--agent work` to inspect another agent. These reads never enable or
disable the engine.

```sh
lnk agent memory
```

### Reach Memory From a Harness

[Link Harness calls memory by itself](../../../../../../harnesses/link/docs/agents/harnesses/link/guide.md#give-it-memory-and-tools),
as `memory__search` and the rest. A harness from outside Link finds
memory in its own MCP settings, as the server `memory`, added at each
start.

### Through the Proxy

The agent reaches memory only through its proxy, so not with
`--network.mode host` or without `[internet]`. To try memory as the
agent would, the first command prints the address the agent calls, and
the second lists every call.

```sh
lnk agent harness run --harness link -- sh -c 'echo $LNK_MEMORY'
lnk sandbox log show
```

### Integrate an Engine

Link Memory is the default engine, and another serves the same calls
through the [memory engine interface](../../../../contract/docs/agents/tools/memory/more/protocol.md),
started with `lnk agent memory start <engine>`. The interface defines
adapter startup, shared sessions, binding credentials, and embedding
authentication.

### Inside Memory

Read why Memory is built as it is in [Decisions](more/decisions.md), how
the tool's process and calls fit together in [Developing](more/developing.md),
and what to do when the tool fails in [Troubleshooting](troubleshooting.md).

<!-- tool:cost -->
## What Memory Costs

Memory runs on your computer and costs nothing. The embedding model is
a download of a few hundred megabytes and embeds on your CPU or GPU,
with no key and no fee.

<!-- tool:settings -->
## Memory Settings

`[tool.memory]` in the agent's specification holds `model`,
`dimensions`, 256, `tokens`, 6,000 a call, `deadline`, 300 ms, `notes`,
4 KB, and what memory spends: `memory`, 512 MB, `reserve`, 1 GB of disk
left free, `file`, 16 MB, `threads`, 1, and `folders`. The [Agent Specification](../../../../../../agent/docs/config/specs/agent.md#tool)
describes each key. People run memory on a laptop, on a server with a
large disk, or kept off the machine, so what memory may spend is yours
to set, each key also a flag (`--tool.memory.<key>`). How memory spends
each is in [The Index](more/index.md).

### `memory`

The most memory's service holds of its own for the agent's index,
besides the pages of files it maps. Link's specification sets `"512 MB"`.

### `reserve`

The disk left free: below it indexing pauses, calls go on answering, and
indexing resumes once there's room. Link's specification sets `"1 GB"`.

### `file`

The largest file in the agent's folders that memory indexes. Link's
specification sets `"16 MB"`.

### `threads`

The threads indexing takes, so a laptop isn't taken over. Link's
specification sets 1.

### `folders`

The agent's folders memory indexes: `memory`, `chats`, or both, as
Link's specification sets.

### `deadline`

How long a search ranks by words before answering with the best of what
the search has, saying so. Link's specification sets `"300ms"`.

### `dimensions`

How many of the embedding model's dimensions each vector keeps: fewer
cost less memory and disk, more rank a little better. Link's
specification sets 256.

### `kept_off`

The largest index kept off the machine, fetched at each wake where an
agent runs only while answering. Past the limit, the index isn't written
back and search is by words, as memory's status says. Link's
specification sets `"2 GB"`.

<!-- tool:limits -->
## Memory Limits

Memory bounds its indexing, its service, and the Document Converter it runs.

<!-- inventory:tool-limits:memory:start -->

[`src/limits.toml`](../../../../src/limits.toml) holds Memory's fixed values.

- `extract-batch = 4`: The most documents one background batch extracts, the fewest tried first: a slow one never holds up those behind it for good.
- `frames-max-bytes = 67108864`: The most a compact conversation's frames are read to, in bytes: an agent writes them, and one service reads every agent's, so a larger conversation is found by its name only.
- `message-max-bytes = 1048576`: The longest message a service session's line may be past its hello, in bytes: a call is a few arguments, so a longer line ends the session rather than taking the service's memory, which every agent shares.
- `sessions-max = 256`: The most sessions the service serves at once, a thread each: one past it is refused, so a burst of them takes no more of the machine.
- `file-max-bytes = 1048576`: The largest skill's file, or notes, a call reads, in bytes, and the most lines a read asks for.
- `removed-max = 10000`: The most removed documents remembered, the latest kept.
- `links-max = 200`: The most documents `links` gives each way.
- `extract-deadline-secs = 30`: How long the document converter may take over a document, from its start, in seconds: then it's killed. Its processor time is held to it too.
- `extract-memory-max-bytes = 1073741824`: The most memory the document converter may map, in bytes: a long report's parse, with room.
- `batch-bytes = 8388608`: The most text one indexing batch reads before it commits, in bytes: a crash or a kill loses at most this, and the write-ahead log stays small.
- `batch-millis = 1000`: About how long one indexing batch takes, reading and committing, in milliseconds: each reads as much as the last batch's speed says fits, at most batch-bytes, so a file written while a large folder is indexed waits for no more than this before its own batch.
- `wal-max-bytes = 268435456`: What the index's write-ahead log is cut back to once checkpointed, in bytes.
- `walk-every-secs = 600`: How often a watched folder is walked anyway, in seconds: a watch can miss what changed while memory wasn't running, or on a network folder.
- `walk-unwatched-secs = 60`: How often a folder no watch reaches whole is walked, in seconds: the machine's watch limit reached, or no watch on this system.
- `extract-tries = 5`: How many times the writer tries a document again whose parser didn't start, before it waits for the next walk.
- `full-retry-secs = 60`: How long the writer waits after a commit found the disk full before it tries again, in seconds: meanwhile indexing is paused, and nothing is read or written for it.
- `removed-batch = 1000`: The most removed documents one indexing batch drops before it commits: a folder deleted whole is dropped in small transactions too.
- `journal-batch = 1000`: The most noted paths one writer's turn takes from the journal.
- `source-max-bytes = 67108864`: The most of a file a call reads to answer, in bytes: the index keeps only where each passage is, so a read, and a snippet of a file kept off this machine, read the file itself.
- `rank-title = 1.0`: How much a word in a document's title counts, beside one in its passages: a search by words weighs a passage by BM25, Tantivy's, and a title word adds its rarity times this.
- `rank-common = 0.1`: The share of the passages past which a word is common: a search falling back to passages holding any of its words leaves a common one out when it has rarer ones.
- `rescore = 400`: How many passages a search by meaning rescores with their small vectors: those whose binary codes differ least from the query's.

### Document Converter

[`document-converter/contract/src/limits.toml`](../../../../document-converter/contract/src/limits.toml) holds Document Converter's fixed values. `document-max-bytes = 33554432`: The largest document read, in bytes: a long report, scanned pages aside. `text-max-bytes = 2097152`: The most text kept of one, in bytes: the rest isn't indexed.

<!-- inventory:tool-limits:memory:end -->

<!-- tool:where -->
## Where Memory Works

Memory works in any harness, on Linux and macOS. On Linux, memory
watches its folder and finds a change within seconds, and on macOS it
walks the folder each minute, as [How Memory Stays Current](more/freshness.md)
explains.

### How Memory Sees a Change

Memory knows a file changed by its size and its modification time. An
edit that keeps a file's size within the clock's step, as on a file
system that keeps time to the second, isn't seen until the file changes
again. Touch the file (`touch ~/Link/Agents/main/home/memory/garden.md`)
to have memory read the file again. What you add, change, or delete is
indexed in the background with nothing to rebuild, and while something
isn't indexed yet, a search's reply says so (`indexing`).

### Skill Files

Link Harness reads [a skill's `SKILL.md`](../../../../../../harnesses/link/docs/agents/harnesses/link/guide.md#give-it-skills)
with `read` when a task needs the skill, by its path,
`skills/<name>/SKILL.md`. Memory reads a text file in `skills/` straight
from the folder, never through a link, but never indexes the file, so no
search or listing gives one. A skill kept in `memory/` is listed by its
folder, since every skill's file is `SKILL.md`.

<!-- tool:keeps -->
## What Memory Keeps

Memory keeps each owner's index under `~/.lnk/data/agents/memory/<owner>/`,
written in the background and kept whole through a crash, as
[Memory's Index](more/index.md) explains, with vectors kept as
[What Is Embedded, and When](more/embedding.md) says. The notes are
`memory/notes.md` in the agent's own folder, readable by you alone.

### Long Conversations

Memory indexes a conversation whole, however long it grows, so a search
finds a word from its first turn as one from its last. Memory keeps
where it left off, the last byte of a copy kept as a file or the last
event of one it makes, and [reads only what came after](more/index.md#conversations):
a turn costs memory what the turn says.

### Conversation Copies

A conversation's copy holds what was said up to the agent's last
answer, without the tools' calls and answers. A search finds what was
said earlier in the chat you're in, and never the question being
searched for.

### Conversations With No Copy on Disk

A conversation Link Harness keeps compact, or in a store driver
(`[storage] conversations` in the specification), has no
`conversation.md` on disk. Memory makes the same copy from the
messages, found at the path the file would have, and makes it again when
the conversation grows.

#### Driver Conversations

For a driver's conversation, memory runs only the driver that
`[storage] conversations` names, which Link passes, whatever a file in
the conversation's folder says. The sandbox reads that driver's program,
as Link Harness's does.

<!-- docs-tree:start -->

## Docs

### Pages

- [Memory Guide](guide.md): Put Memory to work finding what you and your agent already wrote, recalling past conversations, and keeping facts across chats
- [Memory's Index](more/index.md): How Link Memory keeps each agent's index, writes it in the background, and keeps it whole through a crash, a schema change or a full disk
- [How Memory Stays Current](more/freshness.md): How Link Memory learns that a file changed without walking the agent's folder to answer a call
- [What Is Embedded, and When](more/embedding.md): How Link Memory chooses which passages to embed next, how one thread embeds for every agent a service serves, and how the vectors are kept

### References

- [Memory Tool Functions](functions.md): Every function the `memory-tool` module's program offers a model once an agent's harness adds the tool, each with its name, description, and input schema as the model receives them

### More

- [Developing](more/developing.md): `lnk-memory-tool` is Link Memory, the memory engine a Link agent uses by default: an MCP server over stdio that searches, reads and lists the agent's files and past conversations, keyless and local
- [Decisions](more/decisions.md): Why Link Memory is named, writes, indexes, is sandboxed and searches as it does
- [Troubleshooting](troubleshooting.md): What to do when your agent's memory isn't served, doesn't find a file or searches by words only

<!-- docs-tree:end -->
