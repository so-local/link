# Answers to Other Modules

`lnk-agent --link-answer <question>` answers what other modules ask of
`lnk agent`. The command is hidden: the asking module runs it directly,
never through `lnk`. It answers the questions of the modules below this
one, as its manifest's `answers` lists them, [each asked and answered in its envelope](../../../../../../../core/framework/docs/more/modules/protocol.md#questions),
in the asker's types and its protocol.

## `secret.copies`

For [`lnk secret delete`](../../../../../../security/secret/docs/config/secrets/README.md#an-agent-that-leaves): each copy of a secret a move gave, reached. On a box, it's removed there with [`lnk box run <box> -- secret delete <name> --here --service service:<id> --own <use>`](../../../../../../compute/box/docs/services/boxes/ssh.md#run-lnk-on-a-box), or gone with a box that's no longer yours; on a cloud account, gone once the account answers without the agent, else held with it.

## `box.held`

For [`lnk box delete`](../../../../../../compute/box/docs/services/boxes/lifecycle/delete.md#what-deletion-does), before it deletes: each agent this computer's note puts on the box lives only there, said with `lnk agent move here --agent <name>`, which brings it home first. An agent the box answers it no longer lists, deleted there, doesn't live there, and a box that doesn't answer keeps all its agents.

### Agent Whose Move Hasn't Ended

An agent whose move to or from the box was cut off, alone or with its
team, counts too, whatever its note says: it may be on that box alone.
It's said with `lnk agent start --agent <name>`, which finishes the move
or takes it back, with the agent's ID where another agent here has its
name. A move cut off still copying doesn't count: the agent answers where
it was. One that runs holds the box itself, so `lnk box delete` refuses.

### Agent Whose Move Was Taken Back

The box it was going to may keep a stopped copy. That box counts while the
copy runs there, said with the `lnk agent stop` that ends that, and until
the place the agent is now says it has all of it. It's then said with `lnk
agent start --agent <name>`, which settles which copy stays once that place
answers or is gone, and with the start on the box that runs the copy, if
neither ever happens. The box it
came from counts while the agent isn't here and no note puts it elsewhere.

## `box.removed`

For [`lnk box delete`](../../../../../../compute/box/docs/services/boxes/lifecycle/delete.md#what-deletion-does): each agent this computer's note puts on the deleted box went with it, so the key made for that box to reach the agent's buckets is revoked (`lnk storage revoke`) and the note ends. A key that won't go keeps its note, and the answer says it, with the command that revokes it.

## Sandbox Questions

What the sandbox asks: what an agent may reach, and what goes when a tool
is removed.

### `sandbox.grants`

For the sandbox's bridge, at each tool call: what an agent may reach
now from its sandbox. Every file is read again for each question.

#### Refused Rather Than Guessed

Settings, grants or a map of locations that can't be read refuse the
call. When a file changes while the answer is read, all are read again,
and the call is refused only if they keep changing. A missing
`agent.toml` refuses the call too, and a missing `sandbox.toml` grants
nothing. Asking writes no file, so the next `lnk agent` command is what
makes a missing one again.

### `sandbox.tool-removed`

For [`lnk sandbox tool remove`](../../../../../../security/sandbox/docs/tooling/sandbox/reach.md#call-a-tool-that-runs-outside): the tool goes from each agent's own grants and from what each harness asked for and was allowed, so another tool added under its name starts with none. The answer names each that had it, and each whose grants couldn't be read or changed.

## `secret.grantee` and `secret.token`

For [`lnk secret add --to agent:<name>`](../../../../../../security/secret/docs/config/secrets/README.md#grant-access-to-a-secret): where the agent is: `here`, by `agent:<its ID>` and its principal, `service:<id>`; `unstarted`, with the command that gives it an ID; `on` another machine, by the name you know it by, whether its note here or the box itself lists it; `none` by that name; or `unkept`, a kind this module doesn't keep; for the secret bridge, an agent's own token for a host.

## `storage.folders`

For [`lnk storage`](../../../../../../storage/storage/docs/services/storage/README.md#storage), which backs up each owner's folder by the owner's ID:
this machine's agents' files folders, each owned by `agent:<its ID>`;
each agent a cloud account hosts, as the account lists it or as its move
from here noted it, with that account and its folder here,
`~/Link/Agents/<name>`; and
each hosted team's folder (`~/Link/Teams/<team>/shared`), owned by its
group, `group:<its ID>`, with its account. `lnk storage` treats these
kinds as data; only this module knows what they mean.

## `storage.home`

For [`lnk storage push`](../../../../../../storage/storage/docs/services/storage/README.md#back-up-a-folder) and `pull`: an owned folder with its account,
pushed from or pulled to its folder here, through the cloud account
that hosts it. Only what the other end doesn't hold the same goes. A
file it holds differently, or whose place a folder or another file takes
there, is kept and named unless `replace` is asked, and with `dry_run`
nothing changes at either end. The answer is what
went, how many were the same already and what differs.

### Hosted Agent Folders

A hosted agent (`agent:<id>`) has three folders on the account, its
Home, its instructions and its skills, laid out in its folder here as
an agent's folder on a machine is: `home/`, `agent/instructions/` and
`agent/skills/`. Paths are relative to that folder, so `home/notes.txt`
is Home's `notes.txt`.

### How Each File Goes

Each goes as storage's file actions on the
account (`agent.agent.show` for the folders' IDs, then
`storage.file.list`, `read` and `write`), each a typed call through the
adapter's `agent-call`, which the account's own API checks as yours.
The folders hold text files alone, so a file here that isn't text
refuses the push by name before anything is written. A write names the
revision the account listed, so a file that changed there since is
refused, never overwritten. A path in none of the three folders is
refused by name.

### Hosted Team Folders

A hosted team's folder (`group:<id>`) goes as a stream instead
(`agent-receive` and `agent-send` with phase `files`).

## `storage.owner`

For [`lnk storage connect --owner <kind>:<name>`](../../../../../../storage/storage/docs/services/storage/README.md#use-a-bucket-from-another-machine): the ID of the agent
(`agent:<name>`), or of the hosted team's group (`group:<name>`), of
that name, or whose ID's id the name is. An agent with no ID yet is
unstarted, a name none has is none, and any other kind is unkept. A
storage command this module runs itself names the agent by its ID,
`--owner agent:<id>`, and never asks.

## Reading and Measuring

What asks how far each agent here has read, and what each uses.

### `model.readers`

For [`lnk model install`](../../../../../model/docs/agents/models/README.md#run-a-model-on-your-computer): each agent here whose memory searches by
meaning with that model and has passages it hasn't read, with how many it
has and how many can be searched by meaning so far, as its memory's engine
says. An agent whose engine can't say is named with why. Asking changes
nothing.

### `measure.agents`

For [`lnk measure`](../../../../../../tooling/measure/docs/tooling/measure/README.md#measure): the agents running here, their processes, folders
and where their harnesses report. Its existing shape remains compatible
with older readers.

### `measure.inventory`

The agents plus `traffic` entries naming each provider and its private
snapshot directory, in the measurement contract's types. Measure prefers this
answer, falling back to `measure.agents` for an older or unavailable provider.
The sandbox source uses existing per-PID files, without taking over cleanup.
