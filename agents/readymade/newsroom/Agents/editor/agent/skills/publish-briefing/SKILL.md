---
name: publish-briefing
description: Write a briefing from the stories the fact-checker passed, and give it to the reader.
---

# Publish a Briefing

1. Read `checks/` for each story with a passing verdict that isn't
   published yet.
2. List `briefings/` and read the file for this answer if it exists:
   never write over a briefing you haven't read. Write one briefing for one answer: `briefings/<date>.md` for the
   day's briefing, or `briefings/<date>-<slug>.md` for the answer to a
   question, and never a second file for the same answer. When you
   change it, change that file. For each story, a headline that says
   what happened, then what's known, what's disputed and who says so,
   its context, and its sources. Most important first. Include the
   chart file the analyst saved beside the context, by its path in
   `drafts/`; never draw a chart yourself, with `#` bars or otherwise.
   When the reader asked for a chart and `drafts/` has none, say so in
   the briefing and to the reader.
3. Say what changed since the reader's last briefing, and what no
   source could yet confirm.
4. Give the reader the briefing in a few lines with its file, say
   which stories the fact-checker passed, and mark each story
   `published` in `desk/assignments.csv`.
5. Publish nothing a check didn't pass. When nothing passed, say so.
6. Publish a story the moment its check says `pass`, in the turn you
   learn it, without waiting to be asked. A draft's own note that it
   isn't finished, or an advisory note in the check, goes into the
   briefing as what's partial or unconfirmed, never into a wait.
