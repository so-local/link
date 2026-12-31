# What a Delete Does

**See what goes when you delete an agent, and what stays.** If a delete is interrupted or refused, run the delete again until everything the agent had is gone.

## What a Delete Removes

`delete` stops the agent and deletes its settings, its harnesses with
their installs, memory and conversations, its log, its keys, its
sandbox rules and its memory's and scheduler's tools. The questions it
asked you and what you stopped of it go too, in its own
[question](../../../../../../packages/interactions/docs/more/libraries/interactions/questions.md)
and [stop files](../../../../../../packages/interactions/docs/more/libraries/interactions/interactions/stops.md).
Its [environment's](create.md#create-with-an-environment) services stop, without
the env module as well.

## Run a Stopped Delete Again

`delete` first takes the agent off the calendar and stops it. The agent's
settings go last, so whatever stops a delete,
running the same command again finishes it. The error names the
archive already made, if one was. An archive that holds everything left
is the one kept, and one made on an earlier day stays until you delete it.
Files already put aside in a folder are finished there, not archived. With
`--delete-files`, that folder goes too.

## Delete an Agent on a Box

`lnk agent delete writer` here deletes the agent on its box, then this
computer's note of it. An agent the box no longer has, such as one
deleted on the box itself, is only forgotten here, and the delete says
so. `lnk agent list` forgets it too once the box answers without it. A
box deleted in its cloud, outside Link, took the agent with it, so the
delete finds it gone and deletes the agent here, saying so. A box that
doesn't answer for another reason deletes nothing. If the agent was moving
to another box when its own went, the delete finds it there and says so.

## Delete an Agent Whose Move Didn't End

`delete` first ends a move of the agent, or of its team, that was cut
off. A move taken back leaves the agent here, and the delete goes on. An
agent whose move finished runs where it went, so the delete stops, says
where that is and names `lnk agent move here --agent work`.

### When the Other End Doesn't Answer

If the agent may be running on a box or an account that doesn't answer,
nothing is deleted, since the agent could go on there. Run the delete
again once it answers. `lnk agent start --anyway` starts the agent here
without waiting, where the delete names it.

### Team That Came Home

A member of a team that came here from an account is deleted only once the
account has let the whole team go, so no copy of the member stays there.

### Held by Another Computer's Move

An agent that a move from another of your computers holds isn't deleted.
That move finishes or takes it back. If the move was lost, `lnk agent
start --agent work` ends the hold, and then the delete works.

### Team Files Link Can't Read

A team file that can't be read stops no delete. The agent goes, and
`delete` names the file and why it can't be read. Make the team again with
`lnk agent team create <team> --spec <file>`. The unreadable file is kept
beside the new one, as `<team>.toml.unreadable`.

## Files a Delete Can Keep

Its files are its Home and its own folder, with its instructions, skills,
conversations, memory's index and scheduled jobs. Its harnesses' homes, its
browser's sign-ins, its caches and its log are never kept, because they hold
keys.

### How Long Kept Files Stay

`keep_moved` in `~/.lnk/safe/agents/policy.toml` changes how long the
[archive](../../../../../tooling/archive/docs/tooling/archive/README.md) of
kept files stays, and a files folder you chose outside its Home stays where
it is. An archive that an earlier try of the same delete made stays too, even
with `--delete-files`, and the delete names it.

### Buckets After a Delete

Its buckets stay in your clouds, and this computer forgets their
encryption. If that fails, the delete says so and names the command that
finishes it. What the agent kept in its bucket, such as conversations
with `[storage]` set to `bucket`, isn't in the archive. The delete names
each such part and the `lnk agent restore` command that brings the agent
back from its bucket.

### When an Archive Can't Hold the Files

A file no archive carries, such as a link or a file with a second name,
keeps its files as a folder in `~/.lnk/data/agents/move/<name>-<date>`
instead, for as long, and the delete says why. Import doesn't take a
folder, so copy what you want out of it.

### Agents on Another Harness

An agent on a harness other than Link Harness kept its chats and memory
in that harness's home, which goes, so its archive holds its settings and
files only. [`lnk archive import`](../../../../../tooling/archive/docs/tooling/archive/README.md#import) doesn't take that archive. The delete
says so before it asks, and names the `tar` command that takes the files
out.

## Retired IDs

`delete` retires [the agent's ID](show.md#agent-ids) on this computer, so the
ID never names another agent here: an agent created again with the same name
gets a new ID, and nothing granted to the old one, such as a secret, reaches
it. Only that same agent, brought back from its buckets, takes the old ID
again, never one imported from its archive.

## What Stays After a Delete

What [`lnk measure`](../../../../../tooling/measure/docs/tooling/measure/README.md#measure) recorded of it stays until it ages out. It leaves
every team it was on, and the teammates that run restart to take that.
A team whose file can't be read is named, with how to remove the agent later.
With one agent left, commands act on it without `--agent`.
