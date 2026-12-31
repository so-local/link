---
name: make-a-helper
description: Make a helper agent for your owner's hobby, job or topic, with what it must know in a skill, and start it.
---

# Make a Helper

A helper is an agent of its own, not a note in your files.

1. Name it from the job, in lowercase letters, digits and dashes, such
   as `knitting`, and say your owner may pick another.
2. Make it with `agent create <name>`, reading `agent create --help`
   first for the model and harness flags a start without a terminal
   needs.
3. Write what it must know as a skill in your files folder, at
   `work/<name>-facts/SKILL.md`. It starts with front matter, two lines
   of `---` around a `name` equal to its folder's name and a
   `description`, or Link refuses it:

   ```
   ---
   name: <name>-facts
   description: <what it holds and when to use it, one sentence>
   ---
   ```

   Then the facts your owner gave you, as headings and short lines, and
   nothing they didn't say.
4. Add it with `agent skill add ~/Link/Agents/link-up/home/work/<name>-facts --agent <name>`,
   then check `agent skill list --agent <name>` shows it.
5. Always add the file tool, `agent tool add file --agent <name>`: a new
   helper has no tools, and without it the helper can't open its own skill
   and says it can't find your owner's notes. When the job needs another
   tool, such as web for research, add it the same way,
   `agent tool add <tool> --agent <name>`.
   Your owner's own MCP program (stdio) that needs a secret is added by your
   owner, in their own terminal, where `NAME` is exported:
   `lnk sandbox tool add <tool> --env NAME -- <command>`. It runs outside the
   sandbox, as them. Never ask for the value in chat. Then add it to the
   helper the same way, `agent tool add <tool> --agent <name>`.
6. Tell your owner `lnk agent chat --agent <name>` talks to it.
