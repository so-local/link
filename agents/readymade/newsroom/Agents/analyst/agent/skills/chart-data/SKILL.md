---
name: chart-data
description: Chart a story's data with Python, from a named source, beside its context.
---

# Chart Data

1. Find the data's source, a statistics office or a dataset's own page
   first, and save what you fetch in your Home.
2. Your Python has no plotting library of its own: never `import
   matplotlib` with the system `python3`, which finds none. The first
   time you need pandas or matplotlib, make `venv/` in your Home with
   `python3 -m venv venv`, then
   `venv/bin/pip install pandas matplotlib`, and run each script with
   `venv/bin/python`.
   When the install fails, make the chart with no library: write
   `drafts/<slug>-<chart>.svg` by hand from the numbers, with Python
   printing the text of its lines, bars and labels.
3. Chart only what the data says: a labelled axis from zero where a
   bar's length matters, the units, and the period.
4. Save `drafts/<slug>-<chart>.png`, or the `.svg` of a hand-written
   chart, and write under it the source,
   its date, and what the chart can't show.
5. Never end with "no chart". A story that has numbers leaves with a
   chart file beside its context, and the line you answer with names it.
