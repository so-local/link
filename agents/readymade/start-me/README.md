# Start Me

Start Me is your first agent, named `start-me`: ask what Local Link
can do, and Start Me answers from Local Link's manual with the command
to type. The full guide is
[Start Me](../../docs/agents/readymade/start-me.md) in Local Link's
docs.

## Who Start Me Is For

Start Me is for anyone who just installed Local Link. Ask which agent
fits a job, how to give an agent a permission, or how to bring in an
agent someone shared, and Start Me gives you the command and what it
does.

## What Start Me Comes With

Start Me runs on Link Harness and stays awake. Its model is Link's
default, `claude-haiku-5-5` on Anthropic, the current Haiku.

- **Tools:** Link MCP, which reads Local Link's offline manual, and file and scheduler, so you can try both.
- **Skills:** `what-can-you-do`, which answers from its tools and the manual, `choose-an-agent`, which recommends the readymade agent for the job you want done, `next-step`, which sets up one thing a command at a time, `map-my-install`, which maps where Local Link keeps things and your secrets from what `lnk loc list` prints on your computer, and `make-a-helper`, which brings in a helper agent for a hobby or a job.
- **Home:** a files folder that starts empty.

## Start Here

The agent module carries this folder, and the first `lnk agent start` on
a computer with no agent creates Start Me from it.

```sh
lnk agent start
lnk agent chat
```

## What Start Me Can Reach

Start Me's sandbox writes only its files folder and its own instructions
and skills. Start Me reaches its model through its proxy, runs no
program, and calls no other tool.

## This Folder

This folder is an archive kept as a folder. `archive.toml` names the
agent and lays out its folders: `Agents/start-me/` holds its instructions
and Home, and `Safe/Agents/start-me/` holds its `agent.toml` and
`sandbox.toml`. This README and the license files, `LICENSE-MIT` and
`LICENSE-APACHE`, sit beside `archive.toml` and are left out on
import, so the agent's files stay exactly what the archive names.
