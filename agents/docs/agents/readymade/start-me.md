# Start Me

Start Me is your first agent: ask what Local Link can do, and Start Me answers from Local Link's manual with the command to type. Your first `lnk agent start` creates Start Me, so it needs no import.

## Who Start Me Is For

Start Me is for anyone who just installed Local Link. Ask how to start
another agent, give an agent a permission, or bring in an agent someone
shared, and Start Me gives you the command and what it does.

## Ask Start Me Anything About Local Link

On a computer with no agent, [`lnk agent start`](../../../../modules/agents/agent/docs/agents/README.md#start-your-agent) creates Start Me from
the archive the agent module carries and starts it. Then chat with it in
this terminal.

```sh
lnk agent start
lnk agent chat
```

Ask `What can you do?`, `Which agent should I use to train for a
marathon?` or `How do I text you from my phone?`. Start Me reads the manual's page
for each question and answers from it, never from memory. Start Me
runs no command for you: you type each one.

## What Start Me Comes With

Start Me runs on Link Harness with `claude-haiku-5-5` on
Anthropic, the current Haiku, which its settings name. Its tools are
[Link MCP](../../../../modules/agents/tools/mcp/docs/agents/tools/mcp/README.md),
which reads Local Link's offline manual, and file and scheduler.
File and scheduler let you try both without making a second agent: ask
Start Me to keep a note, or to remind you in two minutes.

### Start Me's Skills

Five skills shape its answers: `what-can-you-do` answers from its
tools and the manual, `choose-an-agent` recommends the readymade agent
for the job you want done, `next-step` sets up one thing a command
at a time, `map-my-install` maps where Local Link keeps things and your
secrets from what [`lnk loc list`](../../../../core/cli/docs/config/locations.md#list-the-locations) prints on your computer, and
`make-a-helper` brings in a helper agent for a hobby or a job, with
what it must know in a skill.

## What Start Me Can Reach

Start Me's sandbox writes only its files folder and its own instructions
and skills. Start Me reaches its model through its proxy, runs no
program, and calls no other tool.

```sh
lnk agent show --agent start-me --permissions
```

## Make Start Me Your Own

**Start Me is plain files you can change, like every agent.** Its
instructions are in `~/Link/Agents/start-me/agent/instructions/instruction.md`,
and a skill you add there teaches Start Me a task of yours. Start your
next agent once Start Me has shown you how.

## Contribute Here

**A question Start Me answered badly makes a good first change.** Start Me
answers from Local Link's manual through its skills, so a better
answer is a sharper skill or a clearer manual page.
[How Each Agent Is Kept](README.md#how-each-agent-is-kept) shows where
Start Me's files live and how a release packs them. Send us the question
and the answer you wanted.
