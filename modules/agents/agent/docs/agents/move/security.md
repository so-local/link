# Security

What moves and backups protect, which credentials they carry and what recovery may restore.

## Moving and backing up

What a move carries and checks, and what a backup and a restore keep.

### Moving your agent

`lnk agent move` carries one agent at a time between this computer and
your boxes, or between boxes.

- **What travels:** the harness's state (its memory and conversations,
  and anything it keeps in its home but its install), the files folder,
  and Link's settings for it, **including the model provider credential, the Telegram
  bot token, the Slack app's and Discord bot's tokens, and its buckets'
  encryption password**. The password is obscured, as rclone keeps it,
  which isn't encryption.
- **Images and documents** sent in a conversation travel with it from
  Link Harness's own files. Each end takes one only as a message of that
  conversation names it: its size, a type a message holds, and at most 8
  a message. The move is refused over any other file in the
  conversation's folder. A bucket or a store driver keeps messages alone,
  so a move there tells you how many stayed behind.
- On a harness Link carries connections for, **Signal's linked device**
  travels too: what the connection's module names as its link
  (`lnk-<connection> state`), never a program it installed.
- **Where to:** a box you name, or `here`. A cloud account's name (`lnk
  agent move aws`) takes its one box without asking only when this
  computer made it. A box found in the account by its tags alone is
  yours only as far as anyone who can tag machines there says so: the
  move asks on a terminal, and without one refuses and says to name the
  box.
- A box made elsewhere that is named like one of your cloud accounts is
  asked about the same way. With `--image`, the move always starts a new box from that
  image of yours in the account, which this computer makes; [an image
  holds no agent](../../../../../compute/box/docs/services/boxes/image/images.md#images-you-save), and no `lnk` login.
- **How:** one machine's `lnk agent state-send` pipes into the other's `lnk
  agent receive`, through your computer, over SSH with Link's key for a
  box, through [`lnk box run`](../../../../../compute/box/docs/services/boxes/ssh.md#run-lnk-on-a-box), or into a cloud account's adapter when it hosts
  agents. Never through a bucket or a command line. A key
  given for the move (the provider's variable, or asked for) travels in
  the switch's first line.
- **Sealed on the way:** the complete switch stream, including the
  harness's home, linked-device state, settings and secret values, is
  encrypted in records of at most 64 KiB with ChaCha20-Poly1305. HPKE
  seals a fresh stream key to the receiving machine's per-transfer key,
  or the hosting account's independent per-move receiver.
- Hosted receivers survive restart for at most 24 hours, with deletion
  requested after commit; a failed deletion remains bounded by that
  expiry. This computer passes the ciphertext through. Wrong recipients,
  modified or reordered records, interruption and a missing
  authenticated final record refuse the switch before activation.
- The first line's provider and bucket secrets are separately sealed to
  the same receiving machine. The preliminary copy carries files and memory's
  index over SSH or the account's TLS. Between machines it can also carry
  the adapter-selected harness state; linked connection state waits for
  the sealed switch.
- A link is carried as a link, and
  a folder more than 100 deep refuses the move, sending or receiving.
  A receiver reads at most 64 GB of one stream, and each extension
  entry (a PAX header, or a long name) at most 64 KB, before it reads
  one whole. A size said twice, or an entry of a kind no move sends, is
  refused. What a box's `receive` says back is read up to its own
  limit.
- The switch starts only after the agent is paused and stopped (`lnk
  agent pause`).
- **Receiving:** the stream is unpacked into `~/.lnk/safe/agents/transfers/receiving/<agent
  id>` (700, out of every harness's reach), each file checked against
  its SHA-256, and no path leaves it:
  - an entry that isn't a plain path under the folder its phase allows
    (`..`, a leading `/`) stops the receive
  - an entry reaching out through a link unpacked before it, or a hard
    link to a file outside, stops the receive
  - a stream of another format, from an older or newer `lnk`, is refused
    before anything is put in place, and so is an agent whose name
    another agent there has, with a different ID
  - Only then is anything replaced: the state the receiving machine's
    adapter names (`lnk-<harness> state`), in the harness's home, and
    the files folder, where incoming files overwrite and nothing is
    deleted. What the stream says is state counts for nothing there, and
    nothing else that came for the home (an install, a `.env`) is put in
    place.
  - The state goes in [as a restore's does](#backups-and-restores), from folder handles, and so do the files: each
    name is moved from the folder holding it, opened without following a
    link, so a link a harness process that outlived `lnk agent stop`
    swaps in for a folder there is replaced, never written through.
  - Links are carried as links, never followed on either side: a link in
    a files folder can't pull a file from outside it into the stream,
    nor send one out when received.
  - `send` opens each name from the folder holding it without following
    a link, and reads a file from what it opened, so a link swapped in
    while it reads, by a harness process that outlived `lnk agent stop`,
    goes as a link too, and one on the way to a state path stops the
    move.
  - A link is carried as it is, pointing wherever it pointed,
    `/etc/passwd` or `../..` included: a program you run outside the
    sandbox that follows it reaches that target, on the machine it lands
    on.
  - the link rules above hold by path: a hard link is a regular file,
    sent like any other, so a hard link a harness makes in its home or
    files folder to a file it can already read is carried, by moves and
    backups alike.
  - files and folders keep their permission bits only (`0o777`): never
    setuid, setgid or sticky, whatever the stream says.
  - a linked connection's device goes to
    `~/.lnk/safe/agents/<agent>/connections/<connection>` (700), for a
    known connection only. What of it comes is what its
    module on the receiving machine names (`lnk-<connection>
    state`), never what the stream says. A path out of that folder
    refuses the whole stream, and links and anything else are dropped,
    since the module runs outside any sandbox.
  - each connection is what its module on the receiving machine says of
    it (`lnk-<connection> describe`): which fields are secret, whether it's
    linked, its title. A name that can't be a connection's, or that no
    module there describes, is left out, and the receive names it.
    Titles and hints are printed without control characters.
  - **what the agent may do comes from the machine running the move**,
    never from the stream alone, which the machine it left wrote. An
    agent leaving the computer you run `lnk agent move` on keeps its
    grants, which that computer sends in the first line. One coming back
    keeps the grants it had here when it left, kept in the note of the
    move.
  - **the service it acts as**, which your secrets are given to, is the
    one this computer noted when the agent left. A stream of an agent new
    here that names the service of one that's away is refused before
    anything of it is staged.
  - **What acts or answers without you** is as it was when the agent
    left: Link MCP, who may message it, the tools strangers have it use,
    recurring schedules it makes without asking, its browser's program,
    and the answers given in your place. What the other machine narrowed
    stays narrow.
  - **Its other settings** come as they were changed, and the receive
    says each by its key, or a language server by its command. What the
    agent left with is kept, without a secret, in
    `~/.lnk/safe/agents/transfers/moved/<id>.known`.
  - **a message scheduled for it** that this computer didn't know is said
    in words, and answers you where it would answer a chat this computer
    didn't know. What such a job does is read from it, never from the kind
    it says it is, and a specification's schedule is made again from the
    specification.
  - **the folder it works in** is settled the same way, and checked
    before anything of the agent is written. A folder of yours that only
    the stream names is left out and said, and the files land in the
    folder it had here, else in its Home. One no agent may have, such as
    `~/.ssh`, refuses the switch.
  - Any other gets the stream's, but for a folder of yours, from `~` or
    by its absolute path (`--files.read`, `--files.write`,
    `--files.write_dot_files`, `--files.keep`).
  - Nor what opens the machine itself: `--network.mode host`,
    `--lan.hosts`, `--localhost.ports` and `--browser.hosts`.
  - Nor what reaches or runs past its sandbox: its endpoints
    (`--internet.tcp`), its tools (`--tools.names`), and commands named by
    a path or `*` (`--commands.allow`).
  - Nor its teams' shared folders (`[teams.<team>]`), which only this
    machine's team files and grants give: the receive names each one
    left out as the `lnk agent permission add` flags that give it (or, for a
    team's folder, `lnk agent team add`).
  - a model on the machine's own loopback (`ollama`, `local`) is taken
    from the stream only when it comes from the computer running the
    move: a box could name any local port that answers, which the
    sandbox would open to the harness as its model's.
- **The machine it left deletes its copy** once the agent answers where
  it went, running, with its ID: its settings (model provider credential, bot token),
  its harnesses' homes (state, install, `.env`) and its service go. Its
  own folder and its Home are kept in `~/.lnk/data/agents/move` (30
  days, or `keep_moved`), out of every harness's reach.
- If it doesn't answer there, the machine it left keeps its whole copy,
  stopped, keys included, until a move completes.
- If that copy can't be deleted (its keys won't leave the machine's
  secrets, or a harness home or its configuration folder, where a harness
  keeps credentials, won't go), the move keeps its journal, and the next `lnk agent move` or
  `lnk agent start` of it on your computer deletes it before anything
  starts, refusing to start while it can't.
- A move that fails after the switch holds the agent stopped where it
  was, rather than start it there again, while its copy where it went
  may run: that machine didn't answer, couldn't stop it, or a cloud
  account that took the switch didn't say the move is over. Only
  [`lnk agent start --anyway`](troubleshooting.md#start-your-agent-here-anyway) starts it
  while an account can't say, and it warns that it could run twice.
- **One place at a time:** the machine it left keeps a note of where it
  went, and `lnk agent start` refuses that agent's ID there, so two
  copies can't answer the same bot. A move between two boxes updates
  this computer's note. A box an agent left for your computer keeps no
  note: its settings are gone, so nothing there can start it.
- **One ID, one agent:** a machine refuses an arriving agent whose ID
  another agent there has, since its services, sockets and tools are
  keyed by it.
- **A box's word for an agent's ID** is taken unless this computer's
  note says that agent is on another machine: then the move refuses,
  before stopping anything. So a box can't bring home an agent under
  another's ID, which would revoke the bucket key of the box that agent
  is on and end the note of where it is. An agent this computer never
  had is known only by what its box says.
- **An ID of an agent here** is refused the same way, before any key is
  made: a box naming one would be given the key to that agent's buckets.
- The stream must then be of that ID: `lnk agent receive` is told the
  agent your computer chose, and refuses a stream of any other before
  anything of it is staged.
- **A box's backups:** a box holds no cloud account of yours. For its
  agent's buckets, your computer makes a key reaching only them. It makes
  the key once the box is ready and the move is noted, so a move that
  stops before then leaves the key the agent has.
- On AWS it's an AWS user named as the bucket, under the path `/lnk/`,
  whose inline policy allows that bucket's objects and listing it,
  nothing else, and whose permissions boundary allows no more. On Google
  Cloud it's a service account with `roles/storage.objectAdmin` on that
  bucket alone.
- It sends the key in the move's first line, sealed to the box, and
  deletes the key the bucket had before. The box keeps it in its
  `rclone.conf` (600).
- A cloud that can't make the key says why during the move, on your
  computer, and the box then says its backups are off.
- When the agent comes back to your computer, or
  goes to a cloud account that hosts agents, the key's user or service
  account is deleted; a move to another box replaces the key. A move to
  another box that can't make a key for it deletes the old box's key
  too, and says the new box has no backups.
- A move to a box that fails, or is taken back, deletes the key it made
  for that box. Where the agent stays on a box, a new key is made and put
  in place there, so its backups go on; this says so when it can't be.
- Your computer notes [each key it makes](../../../../../storage/storage/docs/services/storage/more/protocol.md#keys-still-to-revoke),
  apart from the bucket's record, until the cloud account it was made in
  answers that the key is gone. So a come-home still finds a key whose cloud
  you disconnected or whose bucket was deleted since. One that can't be
  revoked is owed and said.
- A key another of your computers made is noted there, not here. A come-home
  here finds it only by a bucket this one records or a connected cloud lists.
- The key of each box is owed on its own. A revoke for one box never ends
  what's owed for another, and neither does a new key, which replaces the
  old one only in the clouds that made one.
- An agent that backs up to no buckets has no such key to begin with, so a
  come-home, delete or uninstall of it owes and says nothing of one, even
  when a cloud can't be reached to ask.
- [Disconnecting a cloud](../../../../../storage/storage/docs/services/storage/README.md#disconnect-a-cloud)
  an agent backs up to revokes the box keys to its buckets first, while the
  cloud can still be asked, so no box keeps a key this computer can't later
  reach to revoke. It asks first, since the agent's boxes stop backing up
  there until moved home and back. The buckets stay, and the disconnect goes
  on even where a key can't be revoked, which stays noted.
- When a key can't be deleted (`lnk storage revoke` fails, naming each
  bucket whose key stays), the move says so and which command deletes it.
  The next move or start of the agent on your computer tries again, and so
  does deleting it: it revokes the key before anything of the agent goes,
  while its records still name its owner.
- An account closed for good never answers. What `lnk storage revoke` says
  then names the command that ends its key's note.
- A delete that still can't revoke that key refuses with the agent whole,
  giving the cloud's own reason and the ways on: reconnect that cloud
  account and delete again, or `lnk agent delete <name> --leave-cloud-key`
  to delete and leave the key.
- `--leave-cloud-key` then says which box had the key, for which buckets,
  and how to revoke it (`lnk storage revoke`); with the storage module gone
  the delete goes on and says the key stays, not forgetting it in silence.
- When the agent's buckets' password stays where it left (`lnk storage
  leave` fails), the move says so and what removes it.
- When you delete the box with [`lnk box delete`](../../../../../compute/box/docs/services/boxes/lifecycle/delete.md#what-deletion-does), the key is deleted with
  it, and so is your computer's note of the agent there.
- **Someone who takes over a box** gets that agent's bucket, still
  encrypted with the agent's password, which the box also holds.
- Making the key needs an account allowed to make AWS users or Google Cloud service
  accounts. Without one, the box has no backups, and the move says so.

### Backups and restores

What a backup writes, and what a restore puts back. `lnk agent backup`
and `lnk agent restore` are internal commands that help never offers.

- **Backups:** `lnk agent backup` writes the harness's state (the same
  paths a move sends, never its `.env` of keys, nor Link's settings) to
  `Backups/<harness>.tar` in the files folder (600).
- It reads the state as a move's `send` does, never through a symbolic
  link (a hard link is carried, as a move carries it), and writes the
  archive through the backup folder's handle: a link in the folder's
  place is removed first, and one swapped in after isn't written
  through. It then [`lnk storage push`](../../../../../storage/storage/docs/services/storage/README.md#back-up-a-folder)es it and the folder to your clouds,
  encrypted if the agent's buckets are.
- The three archives go up one after another. A backup cut short between
  them leaves some of the last backup's archives beside the new ones, and a
  restore then puts back that mix. Run the backup again to replace them all.
- The harness's own settings files go with it, and may hold what it keeps
  there itself, such as a local gateway's token.
- Beside it, `Backups/Agent.tar` holds the agent's instructions, skills and
  conversations' copies from its own folder. `Backups/Data.tar` holds
  its conversations' events and its files' revisions from its data. A
  backup holds never its memory's index or its scheduled jobs, so
  nothing restored from a backup acts by itself.
- A full `lnk agent restore` of an agent not here unpacks it in a
  `~/.lnk/safe/agents/transfers/restore/restoring-<random>` too, and refuses it whole if it
  holds a link anywhere, symbolic or hard: it sits in Home, which the
  agent may write. Nothing of the Home that came is ever moved into its
  own folder.
- **Going back to a backup:** `lnk agent restore` of an agent that's
  here pulls `Backups/<harness>.tar`, `Backups/Agent.tar` and
  `Backups/Data.tar` from your
  clouds and unpacks each in a
  `~/.lnk/safe/agents/transfers/restore/restoring-<random>`, out of every agent's reach, the way a move's stream is unpacked, so no
  path leaves it.
- It moves only the harness's state paths into its home, never its
  install or `.env`, only the instructions, skills and conversations'
  copies into the agent's own folder, and only the conversations' events
  and files' revisions into its data, refusing each of the last two
  archives whole if it holds a link. What was said since the backup is
  gone from all of them.
- The archive sits in the files folder, which the agent can write, but
  it only ever lands in the harness's own home, which the agent can
  write too.
- It's opened only once the agent is stopped, and through the backup
  folder's handle: the folder and the archive are each opened without
  following a link, and the archive refused unless it's a regular file,
  so a link put in the backup folder's place, to another agent's backup,
  or a pipe, is never opened.
- A harness process that outlived `lnk agent stop` may still change that
  home meanwhile, so the restore removes and moves each name from the
  folder holding it, opened without following a link: a link on the way
  to a state path stops it, and one in a state path's place is removed
  or replaced, never followed.
- **Restoring a lost agent:** `lnk agent restore <name>` finds an
  agent's buckets by their labels in your [`lnk cloud`](../../../../../cloud/cloud/docs/services/cloud/README.md#platforms) accounts, asks for
  the encryption password with echo off, and adopts the buckets with a
  key reaching only them, as a box does. The model provider credential and bot token
  aren't in a bucket: they're asked again.
- **An agent on a box that answers** isn't restored here, where it would
  run too: the refusal names `lnk agent move here`. One on a box that
  doesn't answer is restored, with a warning.
- **A restore cut short** (`lnk` killed, this computer off) is noted
  beside the agent's moves. Until the same restore is run again, which
  goes on with it, the agent isn't started, moved or backed up over its
  last backup. Offline, it goes on from the archives that had come.
- **Deleting it instead** first ends a move of the agent that hasn't
  ended. Where the agent is on a box, only what the restore put here goes:
  the agent keeps its ID and this computer's word of where it is.
- **Every archive is unpacked** before anything the agent has here goes, so
  a backup with one that can't be read replaces nothing.
- **A move that hasn't ended** refuses a backup, a restore and the deletion
  of a harness, each naming the start that ends it.
- **A bucket of files alone:** with no backup of the agent's harness,
  only files pushed with `lnk storage push`, the restore leaves those
  files in the agent's files folder, restores no agent, and names `lnk
  agent backup`, which saves the agent itself.
- A harness backup restores only its declared state paths, through
  `~/.lnk/safe/agents/transfers/restore/restoring-<random>`. Its name selects an installed
  harness: `link`, `mini`, `openclaw`, `hermes`, `deepseek`, `claude`,
  `codex`, or one you
  added from outside Link. Add an outside harness
  before restoring its state.
