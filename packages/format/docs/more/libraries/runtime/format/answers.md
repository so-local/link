# Agent Answers

An agent answers in Markdown, and `Out::streamed` shows the answer on
stdout as it's written: the tools its turn calls, a line each, then its
text. A terminal gets the text rendered in the look, a block at a time.
A pipe, a file and `--stream-json` get the text as it comes, as the
agent wrote it, cleaned of control characters.

## How Markdown Looks

The terminal draws the
[Markdown document](../../../../../../markdown/docs/more/libraries/runtime/markdown.md)
in the look, where bold is the only emphasis:

- A heading, strong text and inline code are bold.
- Italic and strikethrough are plain text.
- A link shows its address after its text, unless the text is the
  address.
- A list keeps its bullets or numbers, and a quote's lines start with
  a bar.
- Code is indented and never wrapped, and a table's columns line up.
- Prose wraps at the line width (`[output] width`).

A table wider than the terminal shows each row's cells beside their
heads. Every word passes through `clean`, so an answer can't move the
cursor or retitle the window.

## Block by Block

A block shows once it's finished, when the next one begins, so a code
block or a table shows whole. Meanwhile the last line of the block
being written shows faint, cut to the terminal's width and rewritten in
place, so a long paragraph never looks stalled. A tool's call shows
once, faint, on its own line. When the answer ends, or Ctrl-C stops it,
the block being written shows as it stands.

## Writing the Answer

`streamed::Answer` works out what to write and `Live::show` writes it,
so a chat can take the faint line off (`Answer::pause`) before it
writes a line of its own.
