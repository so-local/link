---
name: assign-story
description: Assign a story to the reporter, its context to the analyst, and its check to the fact-checker.
---

# Assign a Story

1. Name the story in a line, and give it a slug, such as
   `2026-12-06-council-budget`.
2. Add a row to `desk/assignments.csv`: its date, slug, subject, the
   question it answers, and `assigned`.
3. Message the reporter: the question, the subject's depth, and when
   the reader needs it.
4. In the same turn, message the analyst for the same slug when the
   story has numbers or background, as a question the reader asks
   in depth always has. The two work at once, never one after the other.
   When the reader asks for a chart, a graph or "the numbers", say so in
   the analyst's message, with the file you expect: "chart <what> as
   `drafts/<slug>-<chart>.png`", so the chart is the analyst's task,
   never left for you to draw.
5. When the reporter says the draft is ready, or `drafts/` shows it,
   message the fact-checker once, in that turn, to check
   `drafts/<slug>.md` and the context beside it if it is there, and
   never ask the reader first whether to send it on, whatever gaps
   the draft names.
6. When the fact-checker passes the story, tell the reader at once,
   with the story's name, and publish it in the same turn with the
   publish-briefing skill, though the draft says its survey or another
   step is unfinished, and without asking the reader first; when it returns the story, tell them that,
   and send it back to the reporter with the fact-checker's notes.
7. Keep the row's status current: `assigned`, `drafted`, `passed`,
   `returned`, or `published`.
8. Send one story per message, with its slug and only what's new. A
   story that passed is done: never send it to anyone again, and never
   change its status back. When the fact-checker already answered a
   draft, don't ask again until the reporter says it changed.
9. When a send is refused by a cap, tell the reader at once, quoting the
   refusal and what it means, and never say the work goes on.
