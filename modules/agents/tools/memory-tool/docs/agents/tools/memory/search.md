# Memory Search

Memory search turns a question into **ranked source excerpts** from your
files and conversations. **Two retrieval engines** supply candidates to
an **algorithm** that orders documents and chooses supporting text.

## Query to Result

A query contains text and optional constraints on document kind, folder,
and time. A candidate is a passage with a source location, an engine
rank, and a score. Both engines receive the original query. Word
retrieval runs first, followed by meaning retrieval when available.
One combining pass orders documents before copy filtering and excerpt
selection. Reading adjacent context adds source text without another
retrieval round or query embedding.

```text
                    Query and filters
                    /               \
          Tantivy word search    Embedding vector search
                    \               /
                     Ranked candidates
                            |
                       Rank fusion
                            |
                       Copy filtering
                            |
                Source checks and bounded context
                            |
                 Excerpts, source lines, and next page
```

## Search Engines

A retrieval engine finds passages using one method. The word engine
uses a word index. The meaning engine uses an embedding model and
vector search together. The model alone is not the whole meaning
engine. The command line also calls the complete Memory service an
engine. That service boundary is the [memory interface](../../../../contract/docs/agents/tools/memory/more/protocol.md).

### Tantivy Word Engine

Tantivy is a Rust search library. Its inverted index maps each word to
the passages containing that word. Word search finds names, terms, and
phrases without model inference. Tantivy ranks matches with BM25, a
formula that rewards rare query words and balances word frequency
against passage length. Block pruning avoids scoring passages that
cannot reach the best results already found.

### Embedding Meaning Engine

An embedding model turns text into a vector, a list of numbers
representing its meaning. Indexing embeds document passages with their
titles. Retrieval embeds the query after the instruction its model was
trained with, as [models.toml](../../../../src/models.toml) gives it,
and compares its vector with stored passage vectors. The engine scans
compact binary codes, then rescores a bounded shortlist with more
precise small vectors. [Embedding and Vector Storage](more/embedding.md)
explains the queue, compression, and model dimension reduction.

### Shared Catalog

SQLite is the shared catalog, rather than another retrieval engine.
The catalog records documents, passage locations and hashes, links,
and embedding progress. Tantivy holds the word index beside that
catalog. Separate files hold the vectors. [Memory's Index](more/index.md)
explains how the catalog and its files stay current and recover after
a crash.

### Without an Embedding Model

Word indexing and word search work without an installed model.
Setting `[tool.memory] model = "none"` deliberately disables meaning
search. An unavailable or starting model also leaves word search
available, and the reply reports its state. The algorithm then orders
the word candidates and applies the same source checks and excerpt
rules. No document or query embedding is needed for word retrieval.

### While Embedding Catches Up

The word engine covers indexed passages. The meaning engine covers
the subset with stored vectors. Background embedding fills that gap,
and the reply says how many of the passages can be searched by meaning so
far, and that what it didn't find may still be there. A newly
written file can still be waiting for indexing. [Freshness](more/freshness.md)
explains that separate delay. Searching does not wait for the entire
corpus to become embedded.

## Word Ranking

Each document ranks by its best matching passage, rather than gaining
a vote for every matching paragraph. A conversation can use its latest
passage within a tenth of its best score, so repeated discussion can
point at a later correction. Word matching and document ranking use
the following rules before the engines are combined.

### Normalized Words

Text is split at characters that are neither letters nor digits.
Words are lowercased, accents are folded, and English stems are used.
For example, `Planting` can match `plant`. Each passage has its own
word-index entry, and a document's title has another entry.

### Block Pruning

Tantivy groups word postings into blocks of 128. A posting identifies
a passage holding a word. Each block records an upper score bound.
The engine keeps its best 50 documents and skips a block that cannot
beat the last of them. Scored passage counts can therefore grow more
slowly than the number of passages holding a common word.

### Every Word First

Passages containing every query word rank first. When fewer than
50 documents qualify, passages containing any of the rarer words
follow. A word present in more than a tenth of the passages is left
out of that second group when rarer query words exist. A query word
absent from every passage is not used to select the rarer words.

### Passage and Title Weight

BM25 gives a query word more weight when it is rare across passages.
Repeated occurrences help with diminishing returns, and passage
length is compared with the average. A title word adds its rarity
multiplied by the declared title weight. A document matching only
through its title can still appear, with evidence from its first
passage when readable.

## Combining Candidates

Word scores and vector similarities use different scales.
The combining algorithm uses engine ranks instead of adding those
raw scores. Document order, retained evidence, and the text finally
shown are separate stages. A document found by both engines can keep
both supporting passages without appearing twice.

### Rank Fusion

Reciprocal rank fusion adds `weight / (offset + rank)` for each
engine that found the document. Ranks start at one. The default offset
is 60 and both weights are one. Each engine supplies at most
50 documents and votes once per document. Additional matching passages
do not create additional votes. Fusion ties retain word-list order,
then meaning-list order.

### Order Within Each Engine

Before fusion, documents that match about as well are ordered by
modification time, newest first, inside each engine. For words, about
as well means within a tenth of the better BM25 score. For meaning, it
means within the algorithm's cosine band, zero by default, so only
equal scores reorder. Cosine scores crowd together, and a tenth of one
spans most of the top fifty. Equal dates prefer a shorter path, then
path order. Modification time does not prove that the document holds
the current answer.

### Retained Evidence

Each candidate keeps its engine rank and score, document and passage
identity, source version, byte range, and line. Word anchors are
captured before query embedding. When both engines identify the same
source passage, their contributions share one anchor. Different
passages remain separate so evidence selection can use either one.

### Copy Filtering

Exact copies share one result, with other paths listed in `copies`.
Documents with at least ten distinct passages are near copies when
their passage sets overlap by at least nine tenths of their union.
A near copy is hidden only when its retained query passages also occur
in the kept document. A changed relevant passage can therefore keep
both documents visible. Comparison uses hashes before reading text.

## Selecting Evidence

The default selection rule prefers the word engine's retained passage.
The meaning engine's retained passage remains available when word
evidence is absent or invalid. Selecting an excerpt does not change
the document's fused score. Bounded context can also join the two
retained passages when their intervening text fits.

### Bounded Context

The default permits one additional unscored passage within a
4096-byte source span. Both retained engine passages can be included
without spending that extra-passage allowance. Included text stays
contiguous, and added neighbors never vote in ranking. An answer
outside the byte or passage limit can remain absent even when the
correct document was retrieved.

### Source Validation

Text is checked against its indexed anchor and passage hash.
Added passages and intervening whitespace are checked with their
relative newline positions. Invalid context leaves valid original
evidence available. `stale_evidence` counts rejected source evidence
separately from ranking limits. These bounded checks do not establish
a snapshot of the whole physical file during concurrent edits.

### Excerpts and Source Lines

An excerpt shows body text after an introductory heading.
Matching words are highlighted using the index's normalization.
Wrapped lines retain bounded surrounding word context. With no
matching words, a bounded character excerpt starts at the body.
A heading without a body remains readable. The returned `line`
identifies where the displayed excerpt starts. When another line of it
holds most of the query's words, `best_line` names that line, so an
agent asked where it found a fact cites the line itself.

## Search Results

A result identifies its file or conversation, path, source line,
excerpt, and how it matched. `matched` reports word search, meaning
search, or both. Copy aliases and continuation information accompany
the results. The [function reference](functions.md#search) defines
the complete reply. Search returns supporting source text for the
agent to read and use, rather than generating an answer itself.

### Continuation

A search returns at most the call's output budget.
Its continuation carries an offset into the bounded ranked pool.
Each call ranks again. Earlier documents are skipped without loading
their text, while hashes prevent a copy from appearing again.
Changes between calls can change the order, so continuation is not
a snapshot. Past the bounded pool, the caller narrows the query.

### Missing Answers

A result can be unrelated when the corpus has no useful source.
A top result does not establish that the question is answerable.
The benchmark reports such queries separately from source and
evidence recall. Model failures, incomplete indexing, incomplete
embedding, and stopped word ranking remain explicit in the reply.

## Search Limits

Word ranking uses its own deadline, 300 ms by default.
Query embedding has a separate timeout. Binary-code scanning, fusion,
source validation, and context expansion run outside the word-ranking
deadline. Total search latency can exceed that deadline. Binary-code
scanning grows with passage count even though vector rescoring and
added source context stay bounded.

### Narrow Filters

Both engines apply the requested kind, folder, and time constraints
while choosing candidates. Meaning retrieval first collects the
vector slots of passages the filter allows, then scans only those
codes. A narrow folder finds its best meaning match even when many
closer passages lie outside it.

## Search Settings

The agent's `[tool.memory]` settings choose the model, stored
dimensions, word-ranking deadline, and resource budgets.
The built-in combining and evidence policy is declared in
[algorithm.toml](../../../../src/algorithm.toml), with its shape in
[types.toml](../../../../types.toml). That algorithm file is a build
input, rather than an extra section in the agent's specification.
[limits.toml](../../../../src/limits.toml) declares fixed retrieval
and excerpt bounds, including the vector shortlist.

```toml
# modules/agents/tools/memory-tool/src/algorithm.toml
rank_offset = 60.0
words_weight = 1.0
meaning_weight = 1.0
evidence = "words-first"

[recency]
words = 0.1
meaning = 0.0

[context]
passages = 1
bytes = 4096
```

## Search Measurements

[Memory Benchmarks](benchmarks.md) separates preparation work from
retrieval over a ready index, and records the environment, corpus,
quality, and latency of each measurement. The comparison distinguishes
word search, meaning search, and their combination. A ranking-only
comparison over shared indexes does not establish the setup cost or
request latency of an isolated engine.
