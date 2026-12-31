# What Is Embedded, and When

How Link Memory chooses which passages to embed next, how one thread
embeds for every agent a service serves, and how the vectors are kept.

## Embedding Queue

Embedding turns a passage's text into a vector, a list of numbers a
search by meaning compares, and on a computer's own processor it takes
far longer than indexing a passage's words. So every passage not
embedded yet waits in its index's queue, and memory embeds the front of
it first. A search by meaning covers what's embedded so far, a search by
words covers everything, and a search's reply says how much is embedded
(`embedded`), read from counters kept as passages are written.

### What Comes First

What the last search's words matched comes first, with the documents the
agent read since, so asking again finds them by meaning too. Then come
conversations and notes, then documents whose text was extracted from a
PDF or a Word document, each newest first. Triggers keep the queue as passages are
written and embedded, in the index's `queue` table (`src/queue.rs`).

### Openings Before the Rest

The first passage of every conversation and note is embedded before any
is read to its end. A hundred long notes hold thousands of passages, so
what each is about is known within the first hundred, not once the
newest few are finished.

### How Long Is Left

Each batch keeps the pace it took, a passage's time in microseconds,
beside the counters. A search's reply multiplies it by what's left (`The
rest will be ready in about 14 minutes`), and so does `lnk agent show`.
Four processor threads embed about [five passages a second](../benchmarks.md#embedding-cost),
so 4,000 passages take about 13 minutes.

### Picking a Batch

A batch of 16 is read from the queue's own index (`queue_order`), so
picking one reads 16 rows however many wait: the same with a thousand
passages waiting as with a hundred thousand
(`picking_a_batch_costs_the_same_however_many_wait`). Each passage is read
from its file as it's embedded. One whose file no longer holds what the
index says waits at the back until the index writes it again.

## One Thread for Every Agent

A service serves every agent of an owner, and one thread embeds for all
of them (`queue::Embedding`). It takes a batch from each agent's index in
turn, so one agent's large corpus doesn't hold up another's new note. An
index whose model fails waits 5 s before its next turn, and the others
go on. The service ends only once what it began to embed is finished,
unless the model stops answering. An index joins once its model answers, and leaves when it closes.

## How Vectors Are Kept

Each embedded passage keeps two compressed forms in files beside
the catalog, rather than full floating-point vectors in memory.
At 256 dimensions, a binary code uses 32 bytes and a small vector
uses 272 bytes including its header. That arithmetic excludes the
catalog and word index. [Storage Results](scale-run.md#storage-results)
records actual allocated and logical sizes for the measured corpus.

### Binary Codes

A binary code keeps one bit a dimension, its sign: 32 bytes a passage at
256 dimensions. A search by meaning compares its query's code with every
code by counting the bits that differ, from the codes' file mapped
rather than read, so its pages are the system's page cache, never a copy
in the service. One pass over the file fills both the nearest and the
distinct shortlists, and a filtered search skips the slots its filter
leaves out. On SciFact, the shortlist and small vectors rank as exact
cosine does, at nDCG@10 0.666 against 0.666.

### Small Vectors

A small vector keeps one byte a dimension, with its scale. A search
rescores at most 800 passages by their angle to the query: 400 nearest
slots plus 400 representatives with distinct binary codes, deduplicated
by slot. Repetition cannot consume the distinct pool. Both bounds are
in `src/limits.toml`. Each document ranks by its best passage; the
small vector reads remain bounded independently of corpus size
(`the_true_nearest_is_found_from_codes_and_small_vectors`).

### Slots

A passage's vectors sit at its slot, the same in both files. A slot let
go, as its passage changes or goes, is taken by the next passage
embedded, so the files never need rewriting whole. Each small vector
names its passage, so a slot taken again since a search began is never
read as another's. The files go with the index, in a move and in the
[copy kept off the machine](developing.md#streaming-it-back). Another model, another number of dimensions, or files missing
or short beside the index start them over, every passage embedded
again.

### Fewer Dimensions

A model trained to be cut (Matryoshka) keeps most of what it knows in its
first dimensions, so memory keeps those (`src/models.toml` lists the
models, the default `qwen3-embedding` among them). Any other model's
vectors are turned by a fixed random rotation first, so each dimension
kept holds an even share, and a search's reply says so.
