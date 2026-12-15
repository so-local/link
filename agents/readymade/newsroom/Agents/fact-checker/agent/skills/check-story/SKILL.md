---
name: check-story
description: Check every claim in a draft against its source, and pass or return the story in checks/.
---

# Check a Story

1. Read `drafts/<slug>.md`, and the analyst's context and chart notes
   beside it, `drafts/<slug>-*`, and list every claim they make,
   numbers, dates, names, and quotes included.
2. For each claim, open its cited source yourself and find the passage
   that says it. A claim holds when the passage says it, as the draft
   says it, in its context.
3. Weigh each source with the weigh-sources skill.
4. Write `checks/<slug>.md`: its verdict, `pass` or `return`, then a
   table of each claim, its source, and `holds`, `single-source`,
   `wrong`, `unsupported` or `overstated`, with why.
5. Pass only when every claim holds or is a `single-source` claim the
   draft attributes by name and calls unconfirmed. Tell the editor the verdict.
6. Check each draft version once and answer once. A story that passed
   isn't checked again, and a repeated question about an unchanged draft
   gets the verdict's path, nothing more.
