# Model Stand-In

`link-model-stand-in` answers as a model does, with no model, no key and nothing spent, from a script declared as data. It answers Anthropic's Messages, OpenAI's Chat Completions and Responses, and Ollama's chat, in-process or over HTTP.

<!-- docs-tree:start -->

## Docs

- [Model Stand-In](docs/more/libraries/runtime/model-stand-in.md): `link-model-stand-in` answers as a model does, from a script declared as data, so a test, a benchmark or a provider stood in for runs with no model behind it

<!-- docs-tree:end -->

## Code

- [`src/http.rs`](src/http.rs): serving over HTTP/1.1
- [`src/lib.rs`](src/lib.rs): the stand-in, its requests and its answers
- [`src/turn.rs`](src/turn.rs): reading a turn in each format, what a script says to it (`deciding.rs`), its cues (`cues.rs`) and the calls beside it (`around.rs`)
- [`src/wire.rs`](src/wire.rs): writing an answer in each format
- [`types.toml`](types.toml): the script's declaration
