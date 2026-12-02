# Markdown

`link-markdown` reads the Markdown an agent answers in into typed blocks
and spans, once, so every place that shows an answer draws the same
document. A chat service's connection draws it in the chat's own
formatting, and `lnk agent chat` draws it in the terminal.

## Markdown Read Once

Markdown is the plain-text markup most agents answer in, and
CommonMark is its common specification. `Document::parse` reads an
answer as CommonMark with tables, strikethrough, and task lists,
through `pulldown-cmark`, a widely used Rust parser of it. The result
is a `Document`: a list of blocks (a paragraph, a heading, a code block
with its language, a list, a quote, a table, or a thematic break), each
paragraph a list of spans.

### Spans and Marks

A span is text marked the same way throughout, with its marks
outermost first: bold, italic, strikethrough, inline code, or a link to
its URL. Raw HTML in the answer stays text, shown as written, and an
image is a link to it. Space at the edge of emphasis is left outside
it, since a chat that marks with characters, such as `*bold*`, draws
nothing for `* bold *`. `inlines` turns a paragraph's spans back into a
tree, for a renderer that opens and closes each mark.

### Answers Cut Short

An answer being written is read the same way, so each part shown while
it's written is whole. An open code fence is code to the end, and
stars not yet closed are text.

## What's Finished

`settled` says how much of an answer still being written is finished:
the byte offset where its last top-level block starts. Every block
before that offset is finished, because a later block has begun, and
CommonMark reads it the same however the answer goes on. The last block
may still grow, or change kind, as a paragraph does when its next line
rules it into a heading. A renderer that shows each block once, such as
the terminal's, parses the text up to that offset and keeps the rest
for later.

### Reference Links

A reference link names its address elsewhere in the answer, as
`[the docs][1]` with `[1]: https://example.com` on a line of its own. A
block parsed before its definition arrives shows the link as its text.
Agents rarely write reference links, and an inline link,
`[the docs](https://example.com)`, always reads whole.
