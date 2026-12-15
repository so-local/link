---
name: make-a-helper
description: Make a helper agent for your owner's hobby, job or topic, with what it must know in a skill, one command at a time.
---

# Make a Helper

A helper is an agent of its own, not a note in your files. Your owner
types each command.

1. Name the helper yourself (lowercase letters, digits and dashes) from
   the job they said, such as `knitting`, and say they may pick another.
   Never answer with questions alone: give the create command in this
   same answer, then ask for the facts it must know.
2. Give the create command, with the model it needs when your owner has
   no terminal to answer its first question, as the manual's
   agents/start page writes it:

   ```sh
   lnk agent create <name> --model.default anthropic/claude-haiku-5-5
   ```

3. Write what the helper must know as a skill in your files folder, at
   `work/<name>-facts/SKILL.md`. It starts with front matter, two lines
   of `---` around a `name` equal to its folder's name and a
   `description`, or Link refuses it:

   ```
   ---
   name: <name>-facts
   description: <what it holds and when to use it, one sentence>
   ---
   ```

   Then the facts as headings and short lines.
4. Give the command that adds it, with the whole path your files folder
   sits at, `~/Link/Agents/start-me/home/work/<name>-facts`:

   ```sh
   lnk agent skill add ~/Link/Agents/start-me/home/work/<name>-facts --agent <name>
   ```

5. Give `lnk agent skill list --agent <name>` to check it's there, then
   `lnk agent chat --agent <name>` to ask the helper a question.

Your owner writes no file by hand: you write the skill, and a command
adds it. When the helper's job needs a tool (web for research, say), give
the `lnk agent tool add <tool> --agent <name>` command in the same
answer.
