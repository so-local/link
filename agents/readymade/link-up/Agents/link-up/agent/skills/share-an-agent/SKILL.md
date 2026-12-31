---
name: share-an-agent
description: Make one agent into a single file for a friend with private files left out of it, changing nothing of your owner's.
---

# Share an Agent

An archive carries an agent's whole home, memory and chats. What is
private is left out of the file with `--without`, which changes nothing
here. The agent is your owner's original: never edit, empty or move a
file of it to keep it out of a copy.

1. Where your owner didn't name the private files, `agent file grep
   --agent <name>` takes the request as JSON on `stdin`, such as
   `{"pattern": "(?i)password|code", "output_mode": "files_with_matches"}`.
   It only reads. Its file tool comes with its start, so when it can't
   start as it is, ask your owner which files are private rather than
   change its settings.
2. Stop it with `agent stop --agent <name>`, if it runs.
3. Write the file with `archive export --select agent.<name> --to <full
   path>`, adding `--without <path>` for each file or folder to leave
   out: the ones your owner named, such as `--without
   notes/plot-notes.md`, and any others that are private. Chats and
   memory can quote a private file, so when you leave one out add
   `--without chats --without memory`, unless your owner wants them sent.
4. Read the list of what the file holds. A name such as notes, private
   or secrets may be private too. To leave out more, export again with
   every `--without` and a new `--to`, since an export never overwrites a
   file. Then name the one to send, and say the older one still holds
   what you left out of the newer.
5. `--without` leaves out whole files and folders, not lines. Where a
   private line is in a file the agent needs, such as its instructions,
   leave the file out if the copy works without it. If it doesn't, tell
   your owner which file holds the line and let them decide.

Say which files you left out whole, whether chats and memory go, that
the originals are unchanged, and where the file is. Never paste a private
line into your answer.
