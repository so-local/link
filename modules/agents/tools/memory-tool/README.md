# Link Memory

Link Memory (`lnk-memory-tool`) runs locally and lets an agent search,
read, and list its folder with no API key. The tool indexes the
agent's `memory/` folder and conversations, and reads unindexed skill
files by their paths.

<!-- docs-tree:start -->

## Docs

### Pages

- [Memory](docs/agents/tools/memory/README.md): Memory lets your agent search its documents and past conversations, by words and by meaning
  - [Memory Search](docs/agents/tools/memory/search.md): Memory search turns a question into ranked source excerpts from your files and conversations
  - [Memory Benchmarks](docs/agents/tools/memory/benchmarks.md): Link Memory beats published word search on both chat and document retrieval

### References

- [Memory Tool Functions](docs/agents/tools/memory/functions.md): Every function the `memory-tool` module's program offers a model once an agent's harness adds the tool, each with its name, description, and input schema as the model receives them

### Modules

- [Link Document Converter](document-converter/README.md): Link Document Converter (`lnk-document-converter`) is a module that reads the text of PDFs and Word documents for Link Memory's index

### Packages

- [Memory Contract](contract/README.md): `link-memory-tool-contract` holds the agreement between the agent module and a memory engine's adapter for `lnk agent memory start <engine>`, and how a bound engine proves itself at an embedding endpoint

### More

- [Inside Memory](docs/agents/tools/memory/more/README.md): Inside Memory explains the indexes, background work, and service contract behind search
- [Troubleshooting](docs/agents/tools/memory/troubleshooting.md): What to do when your agent's memory isn't served, doesn't find a file or searches by words only

<!-- docs-tree:end -->

## Code

- [`algorithm.rs`](src/algorithm.rs): rank fusion and passage selection
- [`context.rs`](src/context.rs): bounded contiguous source context
- [`evidence.rs`](src/evidence.rs): retained source identities and byte validation
- [`searching.rs`](src/searching.rs): engine candidates and query evidence through copies
- [`semantic.rs`](src/semantic.rs): search by meaning
