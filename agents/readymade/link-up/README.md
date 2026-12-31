# Link Up

Link Up is your first agent, named `link-up`: ask what Local Link
can do, and Link Up answers from Local Link's manual with the command
to type. The full guide is
[Link Up](../../docs/agents/readymade/link-up.md) in Local Link's
docs.

## Who Link Up Is For

Link Up is for anyone who just installed Local Link. Ask which agent
fits a job, how to give an agent a permission, or how to bring in an
agent someone shared, and Link Up gives you the command and what it
does.

## What Link Up Comes With

Link Up runs on Link Harness and stays awake. It recommends a low intelligence model. You choose the model service at its first start.

- **Tools:** Link MCP, which reads Local Link's offline manual, and file and scheduler, so you can try both.
- **Skills:** `what-can-you-do`, which answers from its tools and the manual, `choose-an-agent`, which recommends the readymade agent for the job you want done, `map-my-install`, which maps where Local Link keeps things and your secrets from what `lnk loc list` prints on your computer, `make-a-helper`, which brings in a helper agent for a hobby or a job, and `share-an-agent`, which makes an agent into one file for a friend with its private lines taken out.
- **Home:** a files folder that starts empty.

## Start Here

The agent module carries this folder, and the first `lnk agent start` on
a computer with no agent creates Link Up from it.

```sh
lnk agent start
lnk agent chat
```

## What Link Up Can Reach

Link Up's sandbox writes only its files folder and its own instructions
and skills. Link Up reaches its model through its proxy, runs no
program, and calls no other tool.

## This Folder

This folder is an archive kept as a folder. `archive.toml` names the
agent and lays out its folders: `Agents/link-up/` holds its instructions
and Home, and `Safe/Agents/link-up/` holds its `agent.toml` and
`sandbox.toml`. This README and the license files, `LICENSE-MIT` and
`LICENSE-APACHE`, sit beside `archive.toml` and are left out on
import, so the agent's files stay exactly what the archive names.
