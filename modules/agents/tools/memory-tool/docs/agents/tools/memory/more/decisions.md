# Decisions

Why Link Memory is named, indexes, is sandboxed, and searches as it
does.

## Link Memory

What Link Memory is called, what it changes, and how an agent reaches
it.

### What is Link Memory called?

Link Memory, the plain word, no brand. You type `lnk agent memory start
link`; its program is `lnk-memory-tool` and its module `memory-tool`,
mapped by the agent module’s `MEMORIES` catalogue.

### How does your agent reach its memory?

As a tool outside its sandbox, through the bridge every tool uses (`lnk
sandbox tool add`), at `$LNK_MEMORY`: one way in for every harness, the
calls logged and gated by the proxy. The tool is the agent's own,
`memory-<agent id>`, defined again at a start when its settings, the
engine or Link changed since, or the tool is gone, so it follows the
agent to another machine and a new release of the engine. The harness
gets one variable, whatever the agent's name.

### Does Link Memory write?

Only its own index. Everything else it searches, reads, and lists, and
never changes. An agent's notes are Notepad's, a tool of their own, and
Link Memory neither writes them nor names them.

### Why traverse a parent without reading it?

The agent's private parent folder is opened for traversal without
reading its entries. Chat copies and skills are opened through their own
granted child folders, so reading them needs no read access to the rest
of `agent/`.

### What does Link Memory add to a folder?

Only what's true of any folder of text: search by words and meaning,
filters, what changed since, links, a size limit. It assumes no kind of
note (people, projects, facts), runs no model over the notes, and
imports nothing. An engine built around one way of working plugs in by
the engine contract instead.

### What does a memory engine's contract fix?

Only how the engine starts: `install`, and `launch show <folder> <state>`
printing the command that serves MCP over stdio and which calls don't
ask you first (`link_memory_tool_contract`). The bridge passes each server's
tools through, so no engine's names are translated, and a harness reads
each tool's description. Engines compete on what they serve, not on a
shape Link picked.

## What memory indexes

Which folders memory reads, and why it reads what it does.

### Which folder does memory read?

The agent's own: its Home, and its conversations in its own folder. One
folder shared by several agents would be a new decision about the
layout, and agents are kept apart everywhere else.

### Why does memory index only `memory/` and the conversations?

So what's searchable is what you put there, the same on every machine,
and a move never changes it. Indexing the whole files folder found
drafts, scratch files and a repository's code among your documents, and
paid to embed them. `memory/` is a folder of the layout for it;
everything else is still read by `file`, and a skill by its path through
memory's read.

### Why does memory read PDFs and Word documents?

Because the documents people keep are often PDFs: a tax report, a lease.
Memory extracts their text for its index, on every machine; the file
stays as it is, and `file` still reads text only. A document over 128
MiB is left out. Of a longer text, the first 16 MiB is indexed. Their
parsers run in the separate `lnk-document-converter` program, given no
environment, no key, and resource limits: the process serving memory holds every
bound agent's key, and a parser is where a crafted file would get in.

### Where does the converter run?

Inside memory's own sandbox, as a child. Memory, whether served for one
agent or by the service for all of one owner's agents, runs in [`lnk sandbox run`](../../../../../../../../security/sandbox/docs/tooling/sandbox/README.md#sandbox),
and no second sandbox starts inside a sandbox. So memory's sandbox
grants the converter's program to be read and run, and the converter
reaches what memory reaches: the agents' folders it reads and the state
it writes.
Extraction runs after the indexing that found a document,
on a thread of its own, each document's text written in its own short
transaction, so a slow parser never holds up indexing or a call.

### Why index a long conversation whole?

A long conversation is worth searching all the way back, and an agent
asked what was decided months ago looks there. Indexing only its newest
part lost the rest, and rewrote that part at every turn. Read from where
the last read ended, a turn costs what it says, so the whole history
fits.

### Where are conversations in memory's folder?

In `chats/`, where Link Harness keeps them, a folder per
conversation, its `conversation.md` the one indexed, never the event
files. A conversation kept compact or by a store driver has none on
disk: memory makes the same copy from its events, at the same path.
Memory follows the harness, and an end-to-end test holds the two
together. A search says which results are conversations, so a document
isn't lost among the chats about it.

## Memory's Index

What the index keeps, how it stays current, and where it's kept.

### Why doesn't the index keep the text?

The files are the source of truth. Keeping their text again, once in
the full-text table and once in every chunk, made the index 2.7 times
the corpus, and kept a second copy that could disagree. So the index
keeps each passage's place in its file and its hash, and a read, a
snippet or an embedding reads the file. Only what memory makes itself
and no file holds, a document's extracted text and a conversation's copy
made from its events, is kept in the index.

### Why doesn't a call refresh the index?

A call's cost should depend on what it asks, never on the folder's size.
Walking the folder before each call made a search over 150,000 files
wait for the walk. So a journal of changes, fed by a watch, the files
bridge's notices and the reconciling walk behind them, keeps the index
current in the background, and a call answers from what's indexed, as
[How Memory Stays Current](freshness.md) explains. Only where no watch
reaches does a call wait for a walk, at most once a minute and 2 seconds
long: walking an idle folder each minute instead cost more than the
calls it served.

### How does an agent catch up on what changed?

`list {since}`, with `since` on `search` too: what was changed or first
seen after a time, each `new` or `changed`, and what was removed. The
index notes when it first saw each document, and keeps the paths and
titles of what was deleted, the latest 10,000. The folder is walked before
the answer, and what the list can't tell is said (`unknown`), because an
agent told "removed: none" repeats it as nothing was removed.

### Why isn't a back-dated file new?

A document whose own modification time is earlier than when the index
first saw it counts from its own time: a note made and back-dated with
`touch -d`, or a file copied in keeping an old date, was there by then,
whether the index saw it before or after its time was set back. It's
listed only once it changes again, and as `changed`. The time is the only
witness memory has, since a copy that keeps a date and a note set back
look alike on disk.

### What was there before

What was in the folder when memory first read it counts as there before,
not new, so turning memory on doesn't make everything news. `since`
takes a date, since a model writes one more reliably than a count of
seconds, or the seconds `list` gives. It holds for any folder of text,
as everything Link Memory adds does.

### Where is memory's index kept?

The index lives in the agent's data at
`~/.lnk/data/agents/<name>/memory/<engine>`, outside the harness's
reach, since no person reads an index. It follows the agent and is
included when [`lnk uninstall`](../../../../../../../../../docs/more/modules/guide.md#uninstall) removes agents.

### How is an index kept in a bucket?

The index's copy, one archive of its parts, is split into 8 MiB
segments named by their SHA-256, with a manifest written last (`link_store_contract::files::index`). A write
succeeds only against the version it read. Changed segments are
uploaded, and a concurrent writer receives a refusal and reads again,
preserving both writers' changes.

## Memory's sandbox

Why one process serves every agent's memory, and what its sandbox
reaches.

### Why does one process serve every agent's memory?

A session of memory on its own is a sandbox, the engine and its model
server: about 37 MB and six processes, started for each agent, and again
after it's been idle. Many agents on one machine would pay that many
times over, for one program reading folders.

### One engine for an owner

So an engine that can serve many folders (Link Memory) runs once for an
owner's agents, started by the first session that needs it and ending a
few seconds after its last, and each session is a small process that
passes its messages on. Each session is answered from its own agent's
folder, named by Link outside every sandbox, never by the agent.

### Told which agent

A team's shared tool runs one server for every member's session, as is,
which an agent's memory can't: each session reads a different agent's
folder, so the engine itself is told which agent each session is. One
owner's agents share it, never two owners': the folders its sandbox
holds together are all one person's, and no agent reaches the process
but through the session Link opened for it.

### Why does the memory engine run in a sandbox too?

It runs outside the agent's sandbox, as every tool does, but it needs
nothing a tool usually runs outside for: no logins, no desktop. So it
gets the least: it reads Home, the agent's conversations and skills in
its own folder, and its program, and writes its state folder. Link
Memory already reads and writes nothing else; the sandbox makes that
true of any engine.

### Why is memory's model served outside its sandbox?

Link Memory searches by meaning with a model [`lnk model serve`](../../../../../../../model/docs/agents/models/local.md#serve-one-on-this-machine) serves,
and running that from inside would need `lnk`, the models module and
what they run, so its sandbox read the whole folder its program is in.

### Started outside

Instead Link starts the model server for it outside, once for the
service its owner's agents share, and gives it the address, as a harness
is given its tools'. The address is a port chosen before the server
starts, so a runtime that comes up late is found there, its server
started again until it does, without the engine started again. Its
sandbox reads its own program and nothing beside it.

### How does Link Memory's sandbox reach its model?

On Linux, through its proxy's filtered path to a model
(`[localhost.linux] models`), at the one port its model is served on,
for inference only. The model keeps its address, so the engine calls it
as it would outside. The machine's whole network would reach every port
here, and a cloud's machine refuses it, since it reaches the metadata
service that hands out the machine's credentials. On macOS a sandbox
keeps a model's address only with the machine's network, so it has
`[network.macos] mode = "host"`. Either way it reads only its folder, and
writes only its state.

## Search

How memory searches by meaning, ranks, merges and keeps its vectors, and
how much a call gives.

### How does memory search by meaning?

With an embedding model on your machine, served by `lnk model serve`, so
memory stays keyless and free. A hosted model through the proxy would be
one more source, but memory is kept keyless. Each document's
[passages](index.md#what-the-index-holds) are embedded, each with its
document's title in front, read from the file as it's embedded.

### How does memory rank what it finds?

By its [words](../search.md#word-ranking) and by its meaning, the two lists merged by their ranks. A document ranks by its
best passage. Within the word list, documents within a tenth of the best
BM25 score around them match about as well, and the newest of them comes
first: a newer note beats an older one saying nearly the same, never one
that matches clearly better. A title from a file's name is embedded as
words (`passport-renewal.txt` as `passport renewal`), so it counts by
meaning as it does by words.

### Why Does Meaning Rank by Meaning Alone?

The meaning list reorders only equal scores, never close ones, because
cosine scores crowd together. A tenth of the best cosine spans most of
the top fifty, so a band that wide ranks by file age, and on SciFact it
costs meaning search about 0.1 of its nDCG@10.

### Copies

Copy filtering preserves different retrieved evidence while avoiding
repeated copies of the same source. A shared document body can contain
one changed sentence with a different answer, so body similarity alone
is not enough to hide it. [Copy Filtering](../search.md#copy-filtering)
describes the hash comparison and retained-evidence rule used before
reading source text.

### How do words and meaning merge?

Reciprocal rank fusion: each ranks its best 50 documents, and a document
scores the sum of 1 / (60 + its rank) in each. There are no scores to
calibrate between the two, and a new model needs no retuning. There is
one `search`, no mode to pick: `matched` says why each hit came back.

### Why Retain Both Passages?

Two engines can find the same document through different passages.
Keeping both lets the algorithm choose evidence after document ranking
without discarding the other engine's contribution. Shared passages
retain both ranks, and each engine still votes once per document.
Selection tries at most two retained source anchors. A changed first
passage can fall back to valid evidence from the other engine. The
selection policy lives beside the fusion weights in `src/algorithm.toml`.

### Why Keep the Reference Ranking?

Eleven declared algorithms share identical engine candidates from pinned
Qwen outputs. Bounded context improves shown evidence with the reference
fusion weights and document votes. Both context limits tie on development quality,
so declared order selects one extra passage within 4096 source bytes.
`tests/quality/selected.toml` records the choice before the independent
check. Tests require the default to match and preserve fifteen first
results and sixteen evidence successes on the original regression set.

### How Is Evidence Selection Evaluated?

The comparison freezes the choice before inspecting fresh held-out
questions. Exposed questions become development evidence.
[Evidence Selection Comparison](scale-run.md#evidence-selection-comparison)
records the shown-answer results and the remaining context limit.
Small fixed questions establish the measured behavior rather than
general retrieval quality.

### Why Tantivy for Search by Words?

SQLite's full-text search scores every passage holding a word before it
can rank one. Over a generated corpus of 45,000 files of 5,000 lines
(11 GB), a common word took 6.1 s and a question of six words 1.0 s, and
both grew a little faster than the corpus. Tantivy, a search library
widely used in Rust, finds the best passages with block-max pruning
instead, skipping the blocks that can't beat them. The rest of the index
stays in SQLite: documents, passages, links, counters and the embedding
queue.

### What Do the Measurements Establish?

[Memory Benchmarks](../benchmarks.md) separates preparation from retrieval,
records the runner and corpus for each result, and distinguishes
fixed-candidate ranking comparisons from isolated-engine timing.
Quality is reported on public benchmarks, LongMemEval and BEIR's SciFact,
so anyone can compare another system's published numbers with memory's.
The scale run demonstrates the specified workload with limited passage
diversity. Its recorded document vectors do not measure full model
inference over the corpus.

## Embedding

How vectors are kept and embedded, with which model, and who pays for a
team's.

### Why binary codes, not a graph index?

Compact codes and small vectors avoid loading every full vector into
the service. The files need no graph training or whole-index rebuild
when a passage changes. Code scanning still grows with passage count,
while the more precise rescoring pool stays bounded.
[Vector Storage](embedding.md#how-vectors-are-kept) describes the formats,
and [Retrieval Results](scale-run.md#retrieval-results) records the
observed cost on the measured runner.

### Why does embedding run in the background?

So the first index doesn't hold up a search: what's embedded is searched
by meaning, the rest by words, and the reply says how far it got. What's
embedded first is the [queue's](embedding.md) front. The embedding
thread reads the queue through a connection of its own to the index's
file, and the vectors stay in their files from one session to the next,
so only what changed is embedded again.

### Which embedding model does memory ask for?

`qwen3-embedding`, Apache-2.0 and many languages, over the smaller
`nomic-embed-text`. A model under terms that aren't permissive isn't
asked for. Memory asks it with the query instruction its model card
recommends, which raised SciFact's nDCG@10 by about 0.03.

### Another model

The agent's specification can name another, or `none` to search by words only. A
specification that names something that isn't a model's name is refused, so a
typo never runs another model than asked.

### Why does a team's member search by words unless the team says?

A search by meaning embeds its query, a call someone pays for, and a
team's embeddings are billed to whoever pays for the team's memory. So
a member that doesn't keep the team's index embeds nothing unless [the
team's specification](../../../../../../../agent/contract/team/docs/agents/more/interface/contract/team.md#team-settings) turns search by meaning on, with a cap a day its members
share.
Naming a payer grants no spending: the service hosting the team checks
that account's consent before each paid call, outside the engine.

## Search Results

How a search bounds its answer and lets a caller follow related documents.

### How much does a memory call give?

At most about 6,000 tokens, four characters each, unless the call asks
for another size: under the 32 KiB Link Harness keeps of a tool's
answer, so an answer arrives whole rather than cut mid-way. `search`
gives whole results and `read` whole lines, at least one, and each says
where it stopped (`next`), so the next call carries on from there rather
than starting again. A search's and a list's `next` is a [page](../search.md#continuation)
that records its position. Search ranks again on the next call,
while earlier results are skipped without loading their source text.

### What's cut

Only a single line longer than the size is cut, and the read says so
(`cut`). `list` and `links` keep the same size, leaving out whole
entries that don't fit, and a title is at most 200 characters, so no one
document fills an answer.

### How does memory follow links?

`links {path}` gives what a document links to and what links to it, from
markdown links and wiki links, the two ways notes link in a folder of
text. The index keeps each link as written, resolved against the folder,
and matches it to documents when asked, so a link to a note made later
starts working without reindexing.

### Wiki links

A wiki link names a document by its path or its file's name; several of
that name, the shortest path, as notes apps do. Nothing is followed on
disk: a link only names an indexed document, and one to the web or out
of the folder is no link. It is a fourth read-only call, so it never
asks you first. A document keeps its first 1,000 links, and none longer
than 512 bytes.
