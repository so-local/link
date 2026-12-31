# Developing

`lnk-notepad-tool` is Link Notepad: an MCP server over stdio whose one call, `remember`, writes an agent's notes. How to use it: [Notepad](../README.md).

## Build and Test

From the repository root, run:

```sh
cargo build -p link-notepad-tool
cargo test -p link-notepad-tool -p link-notepad-tool-contract
```

## How Notepad Is Put Together

`serve <folder> --notes <path> [--most <bytes>] [--from-others]` is the
tool, declared in `actions.toml` with its one tool call, `remember`.
`src/notes.rs` writes the notes file, `<path>` inside `<folder>`, and
`src/mcp.rs` answers MCP on standard input and output. `--most` is the
most the notes hold, from the agent's `[tool.notepad] notes`, and
`limits.toml`'s `most` without it.

### Whose Call Notepad Answers

With `--from-others`, set when the agent's harness is sent others'
messages, `remember` reads the call's `_meta` (`link.local/thread` and
`link.local/standing`) and saves only in the owner's conversation,
standing as the owner. Without it, every call is the owner's.

### Writing the File

A write takes an exclusive lock on the notes' folder, reads the file,
writes the new text to a temporary file beside it, and renames it over
the notes, all through the folder's handle, never following a link. A
writer that finds the notes changed since it read them tries again, up
to `limits.toml`'s `tries`.

### How the Agent Runs Notepad

The agent module defines Notepad at a start, while its specification
turns it on, as the sandbox tool `notepad-<key>`, and hands it to the
harness as `notepad`. Its command is [`lnk sandbox run`](../../../../../../../../security/sandbox/docs/tooling/sandbox/README.md#sandbox), which runs only
the program, reads only it, and writes only the notes' folder, with no
network.
