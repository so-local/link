# Move Files

**Find what a move or a delete leaves behind, holds on its way, and copies aside.** [Agent Files](files.md) lists what an agent keeps while it's here.

```sh
lnk agent list --here
```

## `~/.lnk/safe/agents/transfers/moved/<id>.toml` (600)

A note left when an agent moved away: where to (`[to] name`, and
`cloud = true` for a cloud account that runs it, whose folders [`lnk storage push`](../../../../../storage/storage/docs/services/storage/README.md#back-up-a-folder)
and `pull` then reach, as `lnk agent list --json --here` says), when,
what it was granted here, and `files`, the folder of yours it worked in,
when that wasn't its Home. Coming back, it has both again.

### Folders put aside

`kept` names each folder of `~/.lnk/data/agents/move/` that holds what the
agent left here. It's written before anything is moved there, so a move
stopped at any point still finds them. `returned` says the agent is back,
with some of them still to put in place. Its next start, move or delete here
goes on with that, and so does a restart. A delete notes the same in the
agent's `here.toml`. The next agent of that name never has them: they're kept
their days from when it's made, and it says where.

### Notes from a newer release

A note a newer release wrote is refused, naming [`lnk upgrade`](../../../../../../docs/more/modules/guide.md#upgrade), never
taken for none, so a rollback never forgets where an agent went. The
move journal beside it, `~/.lnk/safe/agents/transfers/moving/<id>.toml`,
is refused the same way, so a move under way is never forgotten.

### `~/.lnk/safe/agents/transfers/moved/<id>.known` (600)

What an agent's specification, connections, and memory were when it left,
without a secret, with a digest of each message scheduled for it and the
names of the chats it was in. It's written before the agent's note and
before anything of the agent goes, and it goes with the note. Coming back, the agent is held to them, as
[Settings Changed While Away](../move/how-it-works.md#settings-changed-while-away)
says, and the file goes. A team moved to a cloud account leaves its own
file here the same way, which goes once no member of it is away.

## `~/.lnk/safe/agents/transfers/moving/<id>.toml`

An agent's moves that aren't over, on the computer running them, and the
box whose key to its buckets is still to delete. The next move, start or
delete of the agent there finishes both, and the file goes. On the machine an
agent goes to, it names the move that's putting it in place (`arriving`)
until all of it is there: until then the agent doesn't start there.

### `~/.lnk/safe/agents/transfers/moving/<id>.claim`

A move's hold on an agent, on the machine it leaves: the ID of the one
move whose switch has it, taken by `lnk agent pause --move <id>`. While
it's held, `pause`, `state-send`, `left` and `resume` of any other move
are refused, so two computers moving one agent at once never both
switch it. `resume` and `left` of its own move remove it, and so does
any start of the agent here. A hold that can't be read is refused,
never taken for none.

## `~/.lnk/data/agents/move/<name>-<date>` (700)

A moved agent's own folder and its Home, as `agent/` and `home/`, with
anything else in its folder as `beside/`, kept 30 days, or as
`~/.lnk/safe/agents/policy.toml`'s `keep_moved` says, so it comes back whole
if it returns. What its harness kept, such as its memory and chats, is in
`data/harnesses/<harness>/`, without its install or its credentials. A deleted agent whose files can't be one archive is kept
here too, apart from `~/Link/Archive`, which is the archive's.

### What a move doesn't carry

A move carries the agent's files folder. Where that's a folder in its
Home, or one of yours elsewhere, the rest of its Home is only here: it's
held for as long as the agent is away, and put back in its Home when the
agent returns, with the files it exported and what was beside its Home.

### Separate disk for `~/Link`

When `~/Link` is on another disk, each part is copied here, compared and
written to the disk before the original goes. Names, contents, modes and
modification times go with it. A stop leaves each part whole here, there or
in both, and the next try goes on from there. Extended attributes and access control
lists (ACLs) don't, so a file shared by an ACL is its owner's alone here.
A file you may not read, or a disk that keeps no permissions, stops the
move, naming the file and what to do.

## `~/Link/Archive/<name>-<date>.tar.gz` (600)

A deleted agent's state, its settings, sandbox file and files, as one
[archive](../../../../../tooling/archive/docs/tooling/archive/README.md)
whose `archive.toml` records its deletion, kept as long as
`~/.lnk/data/agents/move/`. An archive you exported or put there yourself
never expires. Nor does one from a delete that was cut short on an earlier
day: the delete that finishes it renames it `<name>-<date>-kept.tar.gz`, and
says so.

## `~/.lnk/data/agents/harness-history/<name>-<date>` (700)

Pruned as `~/.lnk/data/agents/move/` is, and removed by [`lnk uninstall`](../../../../../../docs/more/modules/guide.md#uninstall).
A move never keeps an agent's harness homes: a harness keeps
secrets there, so they go when the agent leaves.

## `~/.lnk/safe/agents/transfers/receiving/<id>/` (700)

An arriving agent's copy and switch, by its ID, with `move.json` (its
move, when its copy came, and whether that move is `over`), before it's put in place; removed then,
when its switch fails, or 7 days after a copy no switch came for.

## `~/.lnk/safe/agents/transfers/sending/` (700)

Where a move copies a file over 8 MB, or memory's index, aside, unnamed,
to hash and send it as it was hashed.

## `~/.lnk/safe/agents/<name>/paused`

The agent is paused for a move's switch: what carries its connections
takes no message; `paused.quiet` beside it, once it stopped. A start
removes both.

## `~/.lnk/safe/agents/transfers/restore/restoring-<random>` (700)

Where a restore unpacks a backup, made new for each restore, and removed
a week after a restore cut short left it.

## `~/.lnk/safe/agents/places/.spool/` (700)

Where a push or pull of a hosted agent's or team's folders, by [`lnk storage push`](../../../../../storage/storage/docs/services/storage/README.md#back-up-a-folder) and `pull`, copies
a large file aside to hash it, and keeps what a pull brought until it's
put in place.
