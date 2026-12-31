# Bucket Store

`lnk-bucket-store` is the `bucket` place's driver: an agent's
collections as objects in its bucket, the first encrypted one
`lnk storage` connected for it, through `lnk storage`'s engine. It keeps
[every collection](../../../../../contract/docs/agents/more/stores/protocol.md), jobs too, and the storage bridge runs it outside every
sandbox. Inspect the connected clouds before selecting bucket storage.

```sh
lnk storage list
```

## Its objects

Every collection is objects under `.link/agent/`, which a push, a pull
and a clean of its Home never touch, as `link_store_contract::store::objects`
keeps them over any bucket of versioned objects: each event, lease,
list of tools, job and file an object, each change written only at the
version read.

### Whole or not there

An object on a drive is written aside in the bucket's `.link/aside`,
flushed to the disk and only then named, so a write that's stopped
midway leaves what was there. A write that was stopped leaves its part
aside, which the next write clears.

### Versions

An object's version is the SHA-256 of what it holds, and a write that
names one reads the object first, under a lock on this machine for the
agent's bucket.

### Logical File Revisions

The [object-store implementation](../../../../../contract/src/store/objects.rs)
wraps each logical file in a strict record with a nonzero revision and
its base64 contents. Deletion retains a revision-bearing tombstone, hidden
from file reads and listings, so recreation advances the existing revision.
The caller’s numeric file revision is distinct from the backend’s content
hash used for conditional object writes.

### An object that isn't there

An object counts as missing only when the storage engine says so. A
sign-in refused, a network that fails, or some of many objects that
didn't arrive is an error, never a shorter answer. A bucket on a drive
whose disk isn't mounted is refused, so an agent never starts on an
empty store.

### Its names

A conversation's name is read back from one spelling only (its escapes
in uppercase hex), so two objects can't pass for one conversation.

### What each call costs

Each object read or written alone is a run of the engine, so many are
read in one. An append checks only the event before it and its own number,
at the same cost in a conversation of any length. A read lists its
conversation, then fetches every event asked for in one run. Leases are
apart from the events, in `leases/`, so looking at them lists nothing
else. A folder's files are listed without being read, but for those as
small as a removal's mark. Listing conversations, and an append another
writer got ahead of, still list the names of events.

### What a call asks its cloud

An object is asked for by its name alone, one request each, with no look
at the others beside it. A listing takes the time each object was written only
where the listing itself gives it, and otherwise asks for none. The
engine's own check of each object before it reads it is left out: the
encryption finds a changed byte, and a record that's cut short doesn't
read. The tests count the requests, of a stand-in and of the `rclone` on
the `PATH` where there is one.

## Long conversations

A long conversation costs a bucket the most to read and to remove, since
each event is an object of its own. Blocks, a check for missing events, and
removal in parts keep both within what one call may take.

### How long a conversation can get

A call is stopped after 30 seconds, and a read asks its cloud for up to 32
objects at once. Where the cloud takes 100 ms a request, a conversation
stays readable to about 290,000 events of up to 4 KB with [blocks](#blocks-of-older-events),
and to about 9,000 without them. Both are estimates, and a slower connection
ends sooner. Past that its events stay in the bucket and new ones are still
added, but the agent can't go on with that conversation: start a new one, with
`/new` in the chat. Compacting doesn't help, since every event is kept.

### Blocks of older events

A block is a copy of up to 256 older events in one object, under the
conversation's `blocks/`. A read takes a block in place of its events where
that spares it 32 requests or more. Every event keeps its own object, so
losing a block loses nothing, and a conversation takes about twice its room.

### When a block is used

A block's first line lists each event it copies by its number, its size, and
the time the bucket lists for it. S3's time is when the bucket took the
event, and Google Cloud Storage's comes from the clock of the machine that
wrote it. The block is used only when that's exactly what the bucket lists and each line is its event, so a conversation
begun again under a removed one's name never shows an old event. A bucket
whose listing gives no times has no blocks.

### When a block is bad

A block that's stale, cut short, or doesn't decrypt is passed over, and its
events are read one by one. It's removed before any of them is read, and the
driver starts to copy them into a new block, so a read that's stopped leaves
the next one less to do. A block is kept when the cloud only failed to answer for now, and when one of its events has lost its
own object, since the block may hold the only copy.

### When blocks are written

Each 256 events, the driver copies the events before them into blocks, after
it has answered and on a thread of its own. It does so on S3, storage that
speaks S3, and Google Cloud Storage. A block holds at most 1 MiB of events, and
very large events get none, since a block of 32 or fewer spares nothing. A
driver stopped midway leaves some blocks and every event, and the next time
goes on from there. A read that finds older events without a block starts this
too.

#### Blocks once the reader has ended

A program that reads one conversation and ends, as [`lnk agent chat show`](../../../../../../agent/docs/agents/chat/README.md#manage-history)
does, leaves its driver to finish the blocks it began. The driver ends by
itself once they're written, or after five minutes, and the next read goes
on with any that are left.

### Reading while blocks are written

A read of a very long conversation whose blocks are missing can take longer
than a call may. It then stops after 25 seconds and says to try again in a
minute, while the driver goes on copying the older events into blocks.

### Waiting for a block

A new event waits while a block is written, since the engine's own run holds
the bucket's lock until it ends. A block that takes over 5 seconds, as on a
slow connection, is given up so the event can be written, and its events are
read one by one until a later try.

### A missing event

A read that finds an event missing lists the conversation again, then names
the missing event and the next one there. Only a read fails for it, and
removing the conversation works from that state.

### Removing a long conversation

A conversation's blocks are removed first, so none outlives an event it
copies. Then its events are removed many at a time, the last ones first. Each
part of a removal, and each block written, is counted in the bucket's lock
file on this machine, so a writer that began before a removal can tell, and
a removal finds a block written between two of its parts. A lock file that
holds no number is given a new one. A removal that
runs short of time stops itself and says how many events are left, and
removing the conversation again goes on from there.

### A block written after a removal

The lock file is this machine's own. A removal on another machine, or an
upload given up just as the bucket took it, can leave a block that holds
removed events. No read shows them, but the block stays, encrypted, in the
bucket until a conversation of that name is removed.

## On one machine at a time

**It's safe on one machine at a time only:** two machines writing one
agent's bucket at once aren't kept apart, as an agent runs on one
machine at a time and a move pauses it where it was before it answers
where it goes. The pause waits for a write the agent had begun. An agent copied by hand and started on two machines over
one bucket isn't kept apart.

## Its encryption

Its encryption (rclone's crypt) keeps names and contents unreadable but
doesn't bind an object to its name or its time, so whoever can write
the bucket can put back an object it held before, an older lease or
list of tools among them. It can also cut one short: contents are
sealed in blocks of 64 KiB, and an object cut where a block ends still
reads, without the rest. It can't change a block, or write one of its
own that reads.

### A bucket it refuses

A bucket that isn't encrypted is refused, and so is a call for an agent
with no bucket, or a name that isn't an agent's ID. The bridge takes
each call only as the agent's own.

## Its tests

The [shared driver checks](../../../../../contract/docs/agents/more/stores/protocol.md#test-a-driver) define the event, lease, file, and job obligations for a bucket driver. Exercising this adapter also needs a connected encrypted bucket and its storage engine; shared contract fixtures alone do not establish that provider’s behavior.
