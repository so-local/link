# Link Up

Link Up is your first agent, the Link agent: ask it for anything Local Link can do, and Link Up does it for you. Your first `lnk agent start` creates Link Up, so it needs no import.

## Who Link Up Is For

Link Up is for anyone who just installed Local Link. You never need to
learn a command first, and you never configure a permission. Link Up
shows each command as it runs it, so you learn Local Link by watching.

## Ask Link Up for Anything

On a computer with no agent, [`lnk agent start`](../../../../modules/agents/agent/docs/agents/README.md#start-your-agent)
creates Link Up and starts it. Then chat with it in this terminal.

```sh
lnk up
lnk agent start
lnk agent chat
```

Link Up introduces itself as the Link agent. Ask it `Make me a new
agent for my sourdough log`, `Import this team and move it to Google
Cloud`, or `Make a box, and leave a file on it`. Link Up reads the
manual's page for the job, then runs the commands itself.

## What Link Up Can Reach

**Link Up can do everything you can do with Local Link.** Its tool is
[Link MCP](../../../../modules/agents/tools/mcp/docs/agents/tools/mcp/README.md), which runs any `lnk` command as
you, outside Link Up's sandbox. Link Up creates and deletes agents,
grants permissions, sets secrets, installs tools, moves agents and
manages boxes, and asks nothing first.

### Give Link Up a Secret

**Give Link Up a secret in the chat.** Link Up passes the value to
`lnk`, which keeps it in Link Safe. The value passes through Link Up's
model on the way.

### Run Local Link Another Way

**Want Local Link run another way?** Make an agent without Link MCP.
Link Up is for people who want Local Link to just work.

## What Link Up Comes With

Link Up runs on Link Harness with `claude-haiku-5-5` on Anthropic, the
current Haiku, which its settings name. Its tools are Link MCP, file and
scheduler. File and scheduler let you try both without making a second
agent: ask Link Up to keep a note, or to remind you in two minutes.

### Link Up's Skills

Its skills teach jobs that take several commands: `choose-an-agent`
creates the readymade agent for the job you want done, `make-a-helper`
creates a helper for a hobby and writes its skill from your facts,
`share-an-agent` makes an agent into one file for a friend with its
private lines taken out, and `map-my-install` shows where Local Link
keeps your things.

## Contribute Here

**A job Link Up did badly makes a good first change.** Link Up works
from Local Link's manual through its skills, so a better result is a
sharper skill or a clearer manual page.
[How Each Agent Is Kept](README.md#how-each-agent-is-kept)
shows where Link Up's files live. Send us what you asked and what you
wanted done.
