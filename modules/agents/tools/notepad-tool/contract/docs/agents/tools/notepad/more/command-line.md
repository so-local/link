# Notepad Tool Command Line

`link-notepad-tool-contract` gives the callers of Link Notepad, `lnk-notepad-tool`, its `serve` command's runtime arguments as a Rust type and the command line that gives them. Both are generated from the tool's declarations, its `actions.toml` and `types.toml`, as is the parser the tool reads that line with, so a flag is spelled in one place.

## Commands

Link runs every command, never a person, so each is plumbing, hidden
from help. `serve` takes the agent's own folder, the notes' path in it
(`--notes`), the most they hold (`--most`), and whether the harness is
sent others' messages (`--from-others`).

## Building a Command Line

A caller fills `NotepadToolServeArgs` and runs the program with the
words its `argv` writes. `calls()` gives the tool's calls, as `lnk
sandbox tool add` takes them, so the agent module adds the tool with
exactly the calls it declares.
