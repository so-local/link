# Scheduler Guide

Scheduler lets your agent check in on a schedule, hand work to subagents, and message its team. Five uses show how to put it to work.

## Schedule a Daily Check-In

You want your agent to speak first, each morning or evening, without your asking. [Fitness Coach](../../../../../../../../agents/docs/agents/readymade/fitness-coach.md) is the readymade agent for this. Fitness Coach schedules an evening check-in from Monday to Saturday and a weekly review on Sunday.

```sh
lnk agent start --agent fitness-coach
```

### What to Ask

Ask `Check in with me every weekday at 6 in the evening about my training`. Your agent calls [`schedule`](functions.md#schedule), offered as `cron__create`, with a five-field `cron` such as `0 18 * * 1-5` and a prompt. Each match starts a conversation of its own with that prompt, and the answer comes to your chat. [Schedule Expressions](README.md#schedule-expressions) explains the fields.

### Get the Most Out of It

Tell the agent your time zone once, such as `Europe/Lisbon`. A schedule carries its own `zone`, so it fires on your clock through summer time, as [Schedule Time Zone](README.md#schedule-time-zone) explains. A recurring schedule asks you first unless you let it through, as [A Recurring Schedule Asks First](README.md#recurring-schedules-ask-first) says. Fitness Coach and Personal Assistant arrive with it allowed, and [Let Recurring Schedules Through](README.md#let-recurring-schedules-through) shows the setting for other agents.

## Get a Reminder or a Quiet Watch

You want one nudge at a set time, or a check that stays silent until something changes. Both use a schedule with a chosen answer destination.

### What to Ask

Ask `Remind me on Telegram at 2:30 on the 28th to send the invoice`. Your agent calls `cron__create` with `recurring = false`, a `cron` that pins the minute, hour, day, and month, and `answer` set to `telegram`. The reminder fires once and is gone. [Where an Answer Goes](README.md#where-an-answer-goes) lists the services.

### A Check That Speaks Only With News

Ask `Check the forecast every morning at 7 and tell me only if it will rain`. Your agent schedules a check whose `answer` is `nowhere`, with a prompt that messages you with `agent__send` only when there is news. A dry morning sends nothing, and a wet one reaches you in your chat.

### Get the Most Out of It

Keep recurring checks five minutes apart or more, since a faster `cron` is refused when it's made. [How Often a Schedule Repeats](README.md#how-often-a-schedule-repeats) says why. Ask `What do I have scheduled?` at any time, and your agent calls [`list`](functions.md#list). [`cancel`](functions.md#cancel) removes one, and [Schedules Alone](README.md#schedules-alone) shows what each list call sees.

## Delegate Work to Subagents

You have a task that splits into parts, such as three searches or a review of three files. Subagents work on the parts at once, each in a conversation of its own, and your agent answers when all are in.

### What to Ask

Ask `Research these three suppliers at once and compare them`. Your agent calls [`task`](functions.md#task), offered as `task__agent`, three times, each with a `prompt` and a short `description`. Each answer comes back to your conversation. [Subagent Model and Tools](README.md#subagent-model-and-tools) says what each subagent has.

### Get the Most Out of It

Write each prompt to stand alone, since a subagent sees nothing else of your conversation. Ask your agent to start cheaper subagents on a model alias for simple parts. Five subagents work at once and chains run eight deep in Link's settings, as [Scheduler Settings](README.md#scheduler-settings) lists. Every subagent is a turn of your agent's model, billed as any turn is.

## Plan Work in Steps

You want design, then build, then review, each step waiting on the one before. A coordinating agent starts all the steps and lets each begin when its inputs are in.

### What to Ask

Ask `Plan the change, then build it, then review it, in that order`. Your agent starts the planner, then the builder with `after` naming the planner, then the reviewer with `after` naming the builder. [Steps After Others](README.md#steps-after-others) says what happens when a step fails.

### Get the Most Out of It

Cancel a whole chain by cancelling its first step, since cancelling a subagent cancels its children and what waits on it. A subagent already at work finishes its turn, as [Stop a Subagent](README.md#stop-a-subagent) explains. To see every conversation's work, ask `lnk agent task list --all` from your terminal, as [Scheduler Actions From a Terminal](README.md#scheduler-actions-from-a-terminal) describes.

## Hand Work to a Team

You run several agents as a team, and you want one to pass work to the others. The member you message hands out the parts and answers once their answers are in.

```sh
lnk agent team create research --with scout --with writer --with checker
```

### What to Ask

Ask your agent `Have scout find sources and checker verify them, then give me a summary`. Your agent calls [`send`](functions.md#send), offered as `agent__send`, with a teammate's name or the team's name for every member. Each answer returns as a message from that teammate, never from you.

### Get the Most Out of It

Messages go only between members of one team. Two members answering each other stop at the cap on hops, and a teammate may refuse a message past its own daily cap, as [Who a Message May Reach](README.md#who-a-message-may-reach) explains. The day's cap on messages is in [The Day's Cap](README.md#daily-cap).
