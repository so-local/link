# List and Show Agents

**List your agents, ask whether one runs, and see everything about an agent in one readout.** The list shows every agent, running or not.

```sh
lnk agent list
lnk agent show
lnk agent show --instructions
```

## List Your Agents

`lnk agent list` asks your boxes for their agents too. `--refresh` also
asks your clouds for boxes made on your other computers, and `--here`
lists only this machine's agents, asking nothing else. A column no agent
fills, such as Memory, isn't shown, and Files names only a folder other
than the agent's own.

```sh
lnk agent list --refresh
lnk agent list --here
```

### Agents with Unreadable Settings

An agent whose settings can't be read is still listed, by its name
alone. A warning says what's wrong with its settings, and the rest of
your agents are listed as usual.

## Agent IDs

Every agent has an ID, `agent:<id>`, reserved when it was created and
kept through renames and moves.

### Name an Agent by ID

Every agent action takes the ID, so a name you type is looked up live in your
agents (`lnk agent list`: here, moved from here, or on your boxes and
accounts) and sent as its ID, once, before the command runs; the ID
itself is taken too. A name is unique within its place. One meaning
agents in two places is refused, naming each as `<name>@<place>`, and
`--agent` takes the ID, or `<name>@<place>`, to choose.

### Found Nowhere

A name or ID that no place lists is refused. An agent a cloud account
hosts is listed only while you're logged in to that account, so when the
module keeping the login answers that you're logged out, the refusal
adds the account and the command that logs in, as that module says:
`no agent here has the ID agent:<id>, ...; you're logged out of
<account>: <command> logs in`.

## Check Whether an Agent Runs

`status` says one of five states. **running** means its harness answers,
and **running in a terminal** that it runs there, from
`lnk agent start --foreground`. **asleep** means it stopped for being
idle and its next message starts it. **stopped** means it isn't running.
Either says why the last start failed, if it did.
**not answering** means it runs but its harness doesn't answer, and
[`lnk agent log show`](log/README.md) shows why. Asleep and the two running states exit with success, the others with a failure.

```sh
lnk agent show work
lnk agent log show --follow
lnk agent log show --live
```

## Paused Wires and JSON

`status` succeeds for running and asleep agents. When its proxy has
paused its wire, or every wire is stopped, it says so and why. On a box,
where no notification shows, that's where you see it. For other
programs, `status --json` and `list --json` are in
[contracts](../../../../../../docs/more/modules/contracts.md).

## Everything About an Agent

`lnk agent show` reads the agent whole. It opens with its name, state
and machine, then gives each part of it a section.

### Its Sections

Model gives its model, fallback and the context window its specification
prefers. Harness lists its harness, tools and skills. Connections and
Memory say what it's connected to and what it remembers. Sandbox gives
each kind of grant on its own line, then its network. Who gives its ID,
owner and teams, and Today its memory and spend once [`lnk measure`](../../../../../tooling/measure/docs/tooling/measure/README.md#measure) has
them. Where names each of its folders and files on this machine.

### As JSON

`lnk agent show --json` prints its name, harness, model and specification
opinions as one JSON document, for a program to read.
`lnk agent show --json` prints what `lnk agent list --json` gives for
it.

## Prompt the Harness Builds

Link Harness shows the prompt it assembles from the agent's instruction
files, tool descriptions, skills and notes. [Link Harness](../../../../harnesses/link/docs/agents/harnesses/link/customize.md#say-who-your-agent-is)
explains its section order, caching and editable sources. A harness
from outside Link builds its own prompt, which this command cannot show.
