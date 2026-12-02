# Markdown

`link-markdown` reads the Markdown an agent writes into typed blocks and spans, once, for every place that shows it. It also says how much of an answer still being written is finished.

<!-- docs-tree:start -->

## Docs

- [Markdown](docs/more/libraries/runtime/markdown.md): `link-markdown` reads the Markdown an agent answers in into typed blocks and spans, once, so every place that shows an answer draws the same document

<!-- docs-tree:end -->

## Code

- [`src/lib.rs`](src/lib.rs): The document, its blocks and its spans.
- [`src/parse.rs`](src/parse.rs): Markdown read into a document.
- [`src/settled.rs`](src/settled.rs): How much of an answer is finished.
