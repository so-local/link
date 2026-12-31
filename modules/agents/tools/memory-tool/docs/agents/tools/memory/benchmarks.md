# Memory Benchmarks

**Link Memory beats published word search on both chat and
document retrieval.** The results below measure finding evidence,
CPU search speed, and storage costs.

## What You Can Conclude

Link Memory is good at finding what was said in long chat histories. It
found the evidence for 89 of 100 questions in its first five results, where
the best search in the benchmark's own paper found 72. Memory uses a newer
model than that paper did, which may explain part of the lead.

### Searching Documents

The lead over plain word search is small on documents, 69.0 to 66.5. If you
skip the embedding model, Memory searches by words alone and scores 63.4,
a little under that same baseline. The model is worth its download if you
search by meaning rather than by exact words.

### What the Numbers Leave Out

Every score measures whether the right text was found, never whether an
agent then answered well. Memory also returns its best matches when nothing
fits, so your agent has to judge them.

## Standard Benchmarks

Two public benchmarks measure what memory finds: LongMemEval, for
memory of long chat histories, and SciFact, from the BEIR (Benchmarking
Information Retrieval) collection, for search over documents. Each run
uses memory's defaults, the same quantized vectors and ranking an
agent gets, and Qwen3-Embedding-0.6B served on the CPU. Each
downloads its data at run time from a pinned revision, and the
repository holds none of it.

### LongMemEval

LongMemEval asks 500 questions about past chats. Its M set has
about 475 sessions and 1.5 million tokens per question. Each
session's user turns form one indexed document. Following the
benchmark's code, scoring excludes 30 unanswerable questions and
51 with evidence only in assistant turns, leaving 419.

#### LongMemEval Results

**Memory finds evidence for 89 of 100 questions in its first five
results, versus 72 for the paper's best retriever.** Recall@5 of
0.890 means evidence for 89% of questions in the first five. nDCG@5
of 0.743 means 74/100 for ranking useful results. Higher is better
for both, with 1 being ideal. Neither measures the agent's answer
accuracy. Comparison rows are the paper's Table 9 runs.

| Search | Recall@5 | nDCG@5 | Recall@10 | nDCG@10 |
|---|---:|---:|---:|---:|
| Memory, words and meaning | 0.890 | 0.743 | 0.921 | 0.772 |
| Contriever, as the paper publishes it | 0.723 | 0.634 | 0.823 | 0.663 |
| Stella V5 1.5B, as the paper publishes it | 0.720 | 0.594 | 0.794 | 0.615 |
| BM25, as the paper publishes it | 0.634 | 0.516 | 0.710 | 0.540 |

#### Time Questions

A time question names when something happened, such as "What did I
buy ten days ago?". Each search result says when its document last
changed, and `since` and `until` keep a search to a span, so an agent
searches only the days a question names. The run's `read_dates`
setting stands in for the agent: it reads "ten days ago" or "last
Saturday" back from the question's date, on the 127 time questions
only, as the paper's Table 4 measures its own time-aware search with
GPT-4o. It names a span for 20 of them.

| Time Questions | Recall@5 | nDCG@5 | Recall@10 | nDCG@10 |
|---|---:|---:|---:|---:|
| Memory, with spans | 0.890 | 0.735 | 0.906 | 0.760 |
| Memory | 0.850 | 0.702 | 0.898 | 0.740 |
| Stella V5 1.5B, with GPT-4o's spans, as published | 0.654 | 0.660 | 0.707 | 0.679 |
| Stella V5 1.5B, as published | 0.639 | 0.630 | 0.651 | 0.707 |

#### Questions With No Answer

Memory returns its best matches for every question and leaves the
judgment to the agent that reads them. A score could not make that
judgment here. On the 30 questions whose history holds no answer, the
best meaning score has a median of 0.56. Where memory ranks an answer
first, the median is 0.60, so no cutoff keeps the answers and drops
the rest.

#### LongMemEval Speed

A search over a question's 475 sessions takes a median of 44 ms and
60 ms at the 95th percentile, with the query's vector already made.
Most of that time is spent showing the results: 29 ms goes to
choosing and cutting each result's text, and the meaning scan takes
under half a millisecond.

### SciFact

SciFact tests finding evidence for 300 scientific claims among
5,183 paper abstracts, the papers' short summaries. Supporting and
refuting papers both count as relevant. BEIR's nDCG@10 rewards
relevant abstracts higher in the first ten results. Recall@10 is
the share of claims with a relevant abstract in those ten.

#### SciFact Results

**Combined search scores 69.0/100 for ranking, ahead of BEIR's
word baseline at 66.5/100.** The score measures ordering useful
papers, not correct answers. Memory also beats either engine
alone. Tantivy's BM25 ranks passages in Memory. BEIR's BM25 ranks
each whole abstract with its title.

| Search | nDCG@10 | Recall@10 |
|---|---:|---:|
| Memory, words and meaning | 0.690 | 0.833 |
| Memory, meaning only | 0.656 | 0.803 |
| Memory, words only | 0.634 | 0.783 |
| BM25, as BEIR publishes it | 0.665 | Not published |

#### Search Speed

SciFact's 300 searches take a median of 39 ms and 53 ms at the 95th
percentile, with each query's vector already embedded, on four
processors with debug assertions on. Embedding a query adds about
0.1 s on the same machine.

### Embedding Cost

**These runs use CPU inference, not GPU acceleration.** On four
threads, Qwen3-Embedding-0.6B in bfloat16 embeds about 1,000
tokens or five passages a second, the main indexing cost. A
compatible GPU server can speed up embedding. Word search and
index work stay on the CPU. GPU speedup is unmeasured.

### Run the Standard Benchmarks

The runs need a model server on the machine. `tests/quality/serve.py`
serves the pinned model over the OpenAI embeddings shape on loopback,
in bfloat16 or float32, using only Python's standard library with
PyTorch and Transformers. Vectors are kept between runs in Cargo's
target folder, so a second run embeds only new queries.
`LNK_TEST_MEMORY_BENCHMARK` names another settings file, and
`LNK_TEST_TIME_SCALE=100` gives a long run room past the tests'
deadline.

```sh
cargo test --locked --config profile.dev.package.link-memory-tool.opt-level=3 -p link-memory-tool --test memory quality::standard::longmemeval::longmemeval -- --ignored --nocapture
cargo test --locked --config profile.dev.package.link-memory-tool.opt-level=3 -p link-memory-tool --test memory quality::standard::beir::scifact -- --ignored --nocapture
```

### Benchmark Settings

[LongMemEval's settings](../../../../tests/quality/longmemeval.toml) and
[SciFact's](../../../../tests/quality/scifact.toml) name the data's
pinned addresses, the model server, and its inference. A settings file
may also set `query_prefix`, `algorithm`, `read_dates` for LongMemEval's
time questions, or `questions` for a quick run, and `output` for the
JSON report. The report records the machine,
the algorithm, every metric, embedding cost, and stage latencies.

### Data Credits

LongMemEval is by Di Wu and others (2024), under the MIT License.
SciFact is by David Wadden and others (2020), released under CC BY-NC
2.0 and gathered into BEIR by Nandan Thakur and others (2021).
Qwen3-Embedding-0.6B is by the Qwen team, under the Apache License 2.0.
The tests download each at run time, and nothing of them is kept in
the repository.

## Many Files

A search over 169,897 generated files took 321 ms at the median on four
processors with no GPU, including turning the question into numbers the
search compares. All 43 test questions that had an answer found the right
file in the first five results. The files repeat a small vocabulary, so
your own may be harder to search. [Scale Run](more/scale-run.md) has the
method, storage, and every timing.
