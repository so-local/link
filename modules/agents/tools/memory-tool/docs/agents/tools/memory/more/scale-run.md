# Scale Run

**The scale run measures Link Memory as its files grow to fill a disk budget.**
Each step times indexing and search. The sections below give the method and
the last recorded run.

## Benchmark Matrix

The benchmark matrix separates preparation and retrieval for word search,
meaning search, and their combination. A fair comparison uses the same
corpus, filters, result limit, build profile, and cache conditions.
The available measurements below cover different parts of that matrix.
A meaning-only ranking comparison keeps the shared indexes and still
executes both retrieval paths. It does not isolate installation cost,
preparation cost, or request latency.

| Search Mode | Preparation Work | Published Measurement |
|---|---|---|
| Words | SQLite catalog and Tantivy word index | Shared indexing stages and separate word-search timings |
| Meaning | Shared indexes and document vectors | Ranking comparison over shared engine candidates |
| Hybrid | Shared indexes and document vectors | Adaptive setup stages and live-query search timings |

## Bundled Components

The distributed Memory program includes Tantivy and SQLite.
Their inclusion avoids separate library installation, but their
indexes still consume CPU time and disk space. Disabling the embedding
model avoids model inference. Setting an engine's fusion weight to
zero changes its contribution to ranking, rather than removing its
compiled dependencies or preparation work.

## Preparation Method

Preparation starts with document discovery, text extraction where
needed, and passage creation. SQLite records source identities,
locations, versions, and progress. Tantivy builds the word index.
Document embedding then produces vectors that are reduced, encoded,
and written beside the catalog. These stages make word and meaning
retrieval ready at different times.

### Model Preparation

A model download, loading the model, document inference, and vector
storage are different costs. Word search requires no embedding model.
The adaptive measurement replays real document vectors and times
their reduction, encoding, and writes. Those timings include no
document-model inference. Model download and cold-start time are
not recorded in this run.

### Adaptive Disk Budget

The test probes visible filesystem capacity and available bytes after
the build. Source files and index growth share a budget with a
1 GiB reserve. The initial index allowance is twice source allocation.
A pilot replaces that estimate with the observed index-to-source
allocation ratio multiplied by 1.5. The usable fraction is 0.9.
Later checkpoints grow the corpus while checking remaining space.

### Corpus Construction

The corpus uses deterministic compositions from 128 recorded passage
inputs, with fixed source dates and seed 241219. Fixed judged sources,
conversations, links, and long documents accompany the generated files.
The final corpus has 169,896 distinct document hashes and 199 distinct
passage hashes. Two sources each contain 100,008 lines. Recombining a
small vocabulary creates storage scale with limited semantic diversity.

## Retrieval Method

The library-level test searches after each indexing and vector-writing
stage. Queries run sequentially over the prepared corpus. Live query
embedding uses a separate local model server. Timings include engine
retrieval, combining, source reads, and diagnostic observations.
Timings exclude the agent's answer generation and the harness,
proxy, and tool-protocol transport. The library benchmark does not
apply the normal tool reply's token budget.

### Timed Passes

The first observed pass measures 45 queries with a limit of 50 hits.
Quality is judged at the first five results. Each call is followed by
an untimed ordinary search with the same 50-hit limit to verify result
equivalence. Three later passes measure 135 observed searches with a
five-hit limit. These passes have different result limits, so their
timings are not a controlled cold-versus-warm comparison.

### Latency Statistics

The median is the middle observed duration, averaging the middle two
for an even sample. The 95th percentile uses the nearest ranked sample
at or above 95 percent. The model is already loaded, and the test
does not clear filesystem caches. Read, list, and link timings have
only three samples each. Their reported 95th percentile is the largest
sample, rather than a stable tail-latency estimate.

### Quality and Correctness

Each stage runs 43 answerable questions and two no-answer probes.
Source recall measures whether the judged sources occur within five
results. Evidence recall checks whether displayed text contains the
judged quote after normalizing highlighting, case, and whitespace.
No-answer probes report unexpected results separately. Source-line
readbacks verify shown text against actual files. Semantic failures,
partial indexing, and stopped word retrieval fail the scale test.

## Test Environment

The disk-adaptive capture records the following runner and storage
properties. CPU model, RAM capacity, and physical storage-device type
are not recorded. Visible filesystem capacity describes the runner's
filesystem, rather than a physical drive model or storage bandwidth.

| Property | Recorded Value |
|---|---|
| Operating system | Linux |
| Architecture | x86_64 |
| Available logical CPUs | 4 |
| Query inference | CPU, float32, four model threads |
| Visible filesystem capacity | 33,770,192,896 bytes, or 31.45 GiB |
| Available after build | 3,847,749,632 bytes, or 3.58 GiB |
| Free-space reserve | 1,073,741,824 bytes, or 1 GiB |
| Physical CPU, RAM, and drive model | Not recorded |

### Software Profile

The capture uses Rust 1.99.0 and optimization level three for the
Memory package inside the development profile. Dependencies remain
development builds, and debug assertions are enabled. The production
source revision is `7d5c65092ed9a1a4d2167257ea9b450058155f5a`.
This measurement does not establish release-profile performance.

### Embedding Provenance

The model is [Qwen3-Embedding-0.6B](https://huggingface.co/Qwen/Qwen3-Embedding-0.6B/tree/97b0c614be4d77ee51c0cef4e5f07c00f9eb65b3).
The pinned revision is `97b0c614be4d77ee51c0cef4e5f07c00f9eb65b3`.
Capture uses transformers 4.53.3, torch 2.16.0, float32,
last non-padding-token pooling, L2 normalization, and a 512-token limit.
Documents carry no prefix, and queries carry memory's instruction for
the model. The model gives 1024 dimensions, and the
[recording](../../../../../tests/quality/recording.json) keeps the 256 the
index reads, using the production `qwen3-embedding` alias.

## Storage Results

Every file is indexed and every indexed passage has a stored vector
at all three checkpoints. Logical bytes are file lengths.
Allocated source bytes count filesystem file blocks.
Index bytes include the catalog, word index, and vector files at the
checkpoint. Filesystem metadata and temporary growth also consume
space and remain reflected in the free-space probes.

| Stage | Files | Passages | Source Bytes | Allocated Source Bytes | Index Bytes |
|---|---:|---:|---:|---:|---:|
| 1 | 11,631 | 118,666 | 66,905,140 | 104,030,208 | 59,836,010 |
| 2 | 80,672 | 740,035 | 412,322,668 | 669,614,080 | 349,257,158 |
| 3 | 169,897 | 1,543,060 | 858,714,936 | 1,400,545,280 | 714,271,703 |

### Final Allocation

The final index occupies 714,506,240 allocated bytes.
Its vector files have 469,090,240 logical bytes.
The filesystem retains 1,731,194,880 available bytes, above the reserve.
The test removes its temporary source and index tree after completion.
The saved report remains outside that temporary tree.

## Preparation Results

The shared-index timer includes opening the index, discovering files,
and updating SQLite and Tantivy together, without separating their
individual times. The vector timer includes replay
lookup, vector reduction, encoding, and storage. Stage two and three
are incremental updates to the preceding checkpoint, rather than
independent empty-index builds. Source generation is timed separately.
The vector column is not model-embedding throughput.

| Stage | Added Files | Shared Index Time | Vector Replay and Writes |
|---|---:|---:|---:|
| 1 | 11,631 | 34.189 s | 18.306 s |
| 2 | 69,041 | 162.161 s | 98.915 s |
| 3 | 89,225 | 209.987 s | 137.024 s |

### Interpreting Setup Cost

The shared-index column shows the catalog and word-index work common
to this implementation. Summing it does not measure a fresh
word-only installation at the final size. The capture records neither
standalone meaning-only preparation nor full document inference.
The complete test takes 858.76 seconds, including generation,
retrieval, correctness checks, reporting, and cleanup.

## Retrieval Results

**Search takes 321 ms at the median across 169,897 files,
including CPU query embedding.** All 43 answerable questions
retrieve their sources in the first five at every checkpoint.
Excerpts show answer quotes for 42. Repeated five-hit searches
collect diagnostics. The first observed 50-hit pass is reported
separately.

| Files | Sources Found | Answers Shown | Repeated Search Median | Repeated Search p95 |
|---|---:|---:|---:|---:|
| 11,631 | 43/43 | 42/43 | 203.983 ms | 258.155 ms |
| 80,672 | 43/43 | 42/43 | 256.743 ms | 373.489 ms |
| 169,897 | 43/43 | 42/43 | 320.743 ms | 396.050 ms |

### Final Operation Timings

The final stage includes the following timed operations.
The first observed search pass permits 50 hits, while repeated
searches permit five. Source readbacks check excerpts in judged
documents, not every result in the generated background corpus.
The smaller operation samples establish observed durations without
a broad tail-latency guarantee.

| Operation | Samples | Median | p95 |
|---|---:|---:|---:|
| First observed search, 50 hits | 45 | 353.101 ms | 421.853 ms |
| Judged-source readback | 126 | 0.036 ms | 0.063 ms |
| Repeated observed search, 5 hits | 135 | 320.743 ms | 396.050 ms |
| Read eight source lines | 3 | 0.176 ms | 0.239 ms |
| List within a folder | 3 | 66.299 ms | 93.208 ms |
| Follow a source link | 3 | 0.301 ms | 0.838 ms |

### Resource Counters

Peak resident set size (RSS) is 298,000,384 bytes, or 284.20 MiB,
for the benchmark process. The separate model server is excluded.
Work counters span 45 observed searches, 45 untimed ordinary
equivalence checks, 135 repeated searches, and the other operations.
Small-vector reads total 33,454,640 bytes. Word ranking scores
3055 passages. Logical process reads total 79,557,173 bytes.
That read counter excludes memory-mapped page-fault input.

### Answer Limits

The missing `check-calibration` quote lies beyond the selected
context window even though the correct document ranks first.
Both long-source questions show their answers. The two no-answer
probes each return five unrelated hits. These fixed engineering
checks do not establish reliable abstention or general answer
quality for arbitrary personal files.

### Evidence Selection Comparison

A separate fixed-corpus comparison keeps engine candidates unchanged.
Bounded context improves development evidence from 11/24 to 24/24,
while preserving the original 15/16 first-result and 16/16 evidence
regression floors. A fresh check after the choice is frozen improves
shown answers from 2/4 to 3/4, with all four documents first.
That small independent check is separate from the exposed scale questions.

## Word Search Measurement

A separate word-search comparison uses a four-processor Linux runner
with 15 GB of memory, a release build, and warm filesystem caches.
Each value is the median of seven searches asking for ten results.
The SQLite reference uses full-text search, rather than its metadata
catalog alone. The corpus uses 5000-line generated files. Hardware, data,
result limits, and build profile differ from the adaptive run,
so this table cannot isolate the incremental cost of hybrid search.

| Query | SQLite Full Text, 45,000 Files | Tantivy, 3000 Files | Tantivy, 15,000 Files | Tantivy, 45,000 Files |
|---|---:|---:|---:|---:|
| Rare word | 28 ms | 1.8 ms | 1.2 ms | 2.0 ms |
| Middling word | 193 ms | 0.9 ms | 1.3 ms | 2.2 ms |
| Common word | 6.1 s | 1.2 ms | 1.7 ms | 2.9 ms |
| Two common words | 6.2 s | 1.5 ms | 2.6 ms | 4.5 ms |
| Two middling words | 48 ms | 1.2 ms | 2.3 ms | 3.8 ms |
| Middling and rare words | 16 ms | 0.9 ms | 1.5 ms | 2.8 ms |
| Six-word question | 1.0 s | 1.7 ms | 4.1 ms | 17 ms |

### Corpus and Index Work

The Tantivy corpora contain 0.74 GB, 3.7 GB, and 11.1 GB
of source text. Common-word retrieval scores about 9000 passages
at each size while matching passages grow fifteenfold.
No word search reaches its 300 ms ranking deadline.
The recorded word index and catalog occupy 0.22 times the corpus
and build at 16 MB/s. This record has no separate model setup cost.

## Repeat the Measurements

The benchmark's settings, source inputs, and judgments are versioned
with the tests. Reports keep the inference provenance, algorithm,
per-stage resources, and query results. Each rerun states its own
available storage and actual corpus size. Reproducing the method
on another machine does not reproduce these exact timings.

### Replay the Comparison

From the public Cargo workspace, the ordinary quality tests use
the checked-in real model outputs. No model download or live model
server is required. The comparison isolates combining and evidence
selection over fixed candidates, rather than the request latency of
three separately installed engine setups.

```sh
cargo test --locked -p link-memory-tool --test memory quality:: -- --show-output
```

### Run the Adaptive Corpus

The explicit ignored test grows a materialized corpus to its disk
budget. The default settings replay both document and query vectors.
A compatible local endpoint configured with the pinned model and
inference settings enables live query inference. Only that live-query
mode corresponds to the adaptive latency results above.

```sh
cargo test --locked --config profile.dev.package.link-memory-tool.opt-level=3 -p link-memory-tool --test memory quality::scale::run::search_quality_scales_to_available_disk -- --ignored --show-output
```

### Run Data and Output

[Scale settings](../../../../../tests/quality/scale.toml) define the corpus
and budget. `LNK_TEST_MEMORY_SCALE` selects a complete alternative
settings file. Its optional `endpoint` enables live queries, and
`output` saves JSON outside the temporary corpus.
`LNK_TEST_MEMORY_EMBEDDINGS` selects a matching real-output recording.
Changing model inputs requires matching captured outputs.

### Report Contract

`types.toml` declares the settings and report shapes.
The report records logical and allocated storage, all indexed and
embedded passage counts, content diversity, timing samples, work
counters, and every fixed query's results. The model server's full
memory use, physical disk throughput, concurrent indexing,
cold starts, and transport overhead are outside the adaptive capture.
[Search Evaluation](developing.md#search-evaluation) defines its metrics.
