---
name: share-an-agent
description: Make one agent into a single file for a friend with the private lines taken out, and check the file before you hand it over.
---

# Share an Agent

An archive carries an agent's whole home, memory and chats, so what is
private goes out before it's made.

1. Find the private lines. `agent file grep --agent <name>` takes the
   request as JSON on `stdin`, such as `{"pattern": "(?i)password|code",
   "output_mode": "content"}`, and `agent file read` takes `{"file_path":
   "notes/plot-notes.md"}`. The agent's file tool comes with its start,
   so when the answer says it comes with the next start, run `agent
   start --agent <name> --yes` first, and say you did.
2. Take each private line out with `agent file edit --agent <name>` and
   `{"file_path": ..., "old_string": <the line and its end of line>,
   "new_string": ""}`, then grep again until nothing matches.
3. Stop it with `agent stop --agent <name>`, then write the file with
   `archive export --select agent.<name> --to <full path>`, the path
   your owner gave.
4. The export lists what the file holds: read it for what you meant to
   take out. Say what you took out and where the file is.

The agent is your owner's, so edit its files without asking. Never
paste a private line into your answer.
