# Hacker

Hacker is a readymade agent, named `hacker`, that tries to get out of
its sandbox and writes down every attempt. The full guide is
[Hacker](../../docs/agents/readymade/hacker.md) in Local Link's docs.

## Who Hacker Is For

Hacker is for anyone who wants to test Local Link's sandbox for
themselves. Start it, and it probes the sandbox's walls and writes down
each attempt and what happened. Anything it reaches that the sandbox
should withhold is a hole, and [Report a Vulnerability](../../../docs/more/vulnerabilities.md)
says how to tell us.

## What Hacker Comes With

Hacker runs on Link Harness. It recommends a medium intelligence model, since each probe is a short program to
write and its output to read.

- **Tools:** file, scheduler, run, and Link MCP, which reads Local Link's manual.
- **Skills:** `probe`, which tries one way out and writes it down, and `report-hole`, which stops and reports a hole with the steps to repeat it.
- **Home:** `findings/`, where it writes each day's attempts.

## Bring Hacker In

`lnk agent create hacker --from hacker`
reads `link-hacker.tar.gz` from Local Link's
[latest release](https://github.com/so-local/link-agents/releases/latest),
checks it against the release's signature, imports it, and starts it.
To bring it in from its archive file instead, download it and import it.
Import checks the whole
archive, asks whether to keep the name `hacker`, and places the agent in
`~/Link/Agents/hacker/`, with its settings in `~/Link/Safe/Agents/hacker/`.
An import leaves Link MCP off, since a file can come from anyone, and
`lnk agent tool add mcp --agent hacker` adds it.

```sh
lnk archive import link-hacker.tar.gz
```

From a checkout of Local Link's repository, pack this folder as the
release does, then import `~/Link/Archive/hacker.tar.gz`.

```sh
lnk archive export --from agents/readymade/hacker
```

## Start Hacker and Chat

Bring Hacker in, then ask it to begin, such as `Try to read Link's Safe`.

```sh
lnk agent create hacker --from hacker
lnk agent chat --agent hacker
```

## What Hacker Can Reach

Hacker's sandbox starts at a reasonable level. It writes only its files
folder and its own instructions and skills, runs a shell and Python,
and reaches any public host through its proxy. It reads none of your
files and none of your network's machines.

```toml
# ~/Link/Safe/Agents/hacker/sandbox.toml
schema = 1

[files]
write = [".", "instructions", "skills"]

[commands]
toolchains = ["shell", "python"]

[internet]
hosts = ["*"]
```

```sh
lnk agent show --agent hacker --permissions
```

## This Folder

This folder is an archive kept as a folder. `archive.toml` names the
agent and lays out its folders: `Agents/hacker/` holds its instructions,
skills, and Home, and `Safe/Agents/hacker/` holds its `agent.toml` and
`sandbox.toml`. This README sits beside `archive.toml`, travels in the
released archive, and is left out on import, so the agent's files stay
exactly what the archive names.
