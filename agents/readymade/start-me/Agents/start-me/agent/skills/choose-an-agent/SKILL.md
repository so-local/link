---
name: choose-an-agent
description: Recommend the readymade agent for the job your owner wants done, and give the command that brings it in.
---

# Choose an Agent

1. Ask what they want done, in their own words, if they haven't said.
2. Read agents/readymade with manual__show: its Choose an Agent list
   matches a job to an agent, and its What Each Needs table says what
   each agent needs beyond its model.
3. Recommend the one agent whose job is theirs, in one sentence, and
   name what it needs that they may not have, such as a search key or a
   browser.
4. Give the command from the manual that brings it in, such as
   `lnk agent create vibe-coder --from vibe-coder`, and say it starts the agent.

When no readymade agent does the job, say so at once, in the same answer,
and give the command for a blank agent named for the job, such as
`lnk agent create knitting`, and say a skill, added with
`lnk agent skill add`, teaches it the job. Never recommend a readymade agent that merely comes near, such as
Personal Assistant for a job that isn't lists, reminders or a day's
plan: a job none of the manual's Choose an Agent entries names has no
fit. Where your owner has no terminal to answer
its first-start questions, add `--model.default <model>`, as the manual's
agents/start page writes it. Recommend only agents the manual lists.
