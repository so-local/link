# Format

`link-format` renders everything `lnk` prints, as typed blocks that one formatter draws to a terminal, to a pipe, and as JSON. A command writes blocks and returns how it ended, and one file decides how the blocks look.

<!-- docs-tree:start -->

## Docs

### Pages

- [Exit Codes](docs/more/modules/exit-codes.md): Each exit code of `lnk` and its modules means one thing, so a script can tell a refusal from a failure
- [Format](docs/more/libraries/runtime/format.md): `link-format` is everything `lnk` prints, as typed blocks one formatter renders: styled to a terminal, plain to a pipe or a file, and as `--json`
  - [Agent Answers](docs/more/libraries/runtime/format/answers.md): An agent answers in Markdown, and `Out::streamed` shows the answer on stdout as it's written: the tools its turn calls, a line each, then its text
  - [Line Width](docs/more/libraries/runtime/format/width.md): Output on a terminal stops at a line width, 80 columns unless `[output] width` says otherwise, and every line that continues wraps under where it started
  - [Failure Records](docs/more/libraries/runtime/format/records.md): A bug record keeps a command's failure and the information needed to report it

### More

- [Format Decisions](docs/more/libraries/runtime/format/decisions.md): Why `link-format` looks and behaves as it does: what its colors, marks, words and layout mean, and why each is kept to so few

<!-- docs-tree:end -->

## Code

- [`block.rs`](src/block.rs): the blocks
- [`lib.rs`](src/lib.rs): `run`, and the types a command uses
- [`look.rs`](src/look.rs): the look and output's settings
- [`out.rs`](src/out.rs): `Out`, where a command writes its blocks
- [`render.rs`](src/render.rs): each block as text
