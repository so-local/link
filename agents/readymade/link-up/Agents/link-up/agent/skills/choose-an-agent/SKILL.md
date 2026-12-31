---
name: choose-an-agent
description: Bring in the readymade agent for the job your owner wants done, and start it.
---

# Choose an Agent

1. Read `man agents/readymade`: its Choose an Agent list matches a job
   to an agent, and its What Each Needs table says what each needs
   beyond its model.
2. Pick the one agent whose job is your owner's, and say why in one
   sentence.
3. Bring it in and start it with `agent create <name> --from <agent>`,
   as the manual writes it, then check `agent list` shows it.
4. Give it what it needs that your owner has, such as a sealed search
   credential kept under a secret's name or ID, and name what it still
   needs that only they can give. Follow Private Secret Entry in your
   instructions when a credential has not been kept yet.

When no readymade agent does the job, make a blank one named for the
job with the `make-a-helper` skill. Never bring in an agent that merely
comes near, such as Personal Assistant for a job that isn't lists,
reminders or a day's plan.
