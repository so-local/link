# Bucket Store Decisions

Why the bucket store keeps a long conversation the way it does. What it does
is on [Bucket Store](bucket.md#long-conversations).

## Why is every event still kept alone?

Events are the truth, and a [block](bucket.md#blocks-of-older-events) is only
a copy that makes a read shorter. Losing every block loses nothing, a block
that's wrong is passed over, and no write ever looks at one. The cost is
storage: a long conversation is kept about twice.

### Why aren't copied events deleted?

Deleting the events a block holds would end the doubled storage and the long
listing, but the block would then be the only copy. Each number would have to
be read back from its block just before it's deleted, under the same lock, a
group would have to be deleted in an order an append can follow, and the first
event would have to look for blocks too. None of that is built.

## Why are blocks fixed groups of 256?

Groups are fixed by number, 1 to 256, then 257 to 512, so any driver works out
the same ones with nothing kept beside them. A block closes before the event
that would take it past 1 MiB, which bounds what a driver holds in memory and
how long an append waits. One of 32 events or fewer isn't written, since a
read already asks for 32 at once.

## Why does a driver look for events and not for groups?

A driver can be killed at any moment, so a group may have a block for only
part of it. It looks for the events no block covers, never for whether a group
has a block, so the next run finishes what the last one left.

## Which storage gets blocks?

Blocks are written to S3, storage that speaks S3, and Google Cloud Storage. A
wrong block is caught on any of them by the check each read makes. A drive
gets none, since listing it asks no cloud for anything, and other clouds may
keep two files of one name.

## Why does each read check a block?

A block is checked by each read that uses it, and never read back after it's
written, since every read has the events to fall back on. The check compares
the numbers, sizes and times the listing already gives, so it costs no
request. The time tells an event from another of its number and size, in a
conversation removed and begun again.

## Why does a removal count?

A block written after its conversation was removed would bring removed events
back into the bucket. A removal raises a count in the lock file before it
lists, and a block is written only while the count is the one its writer
began with. One count serves the whole bucket, so removing one conversation
also stops the blocks of another, which its next run finishes.

## Why does only a read fail for a missing event?

An append, the last number, the list of conversations and a removal never
need the event that's missing, so none of them fails for it. A read says which
is missing, and removing the conversation is the way out. Going on past the
gap would need an event that says so, which every harness would have to
understand.

## What does a long conversation cost?

A conversation of 50,000 events of 2 KB takes 50,051 requests to read whole
without blocks and 327 with them, about 160 seconds against 6 where the cloud
takes 100 ms a request. At 5,000 events it's 5,006 against 162. An append
takes 6 requests either way. What's left is the listing, a page for each 1,000
names, which can't start at the newest since names are encrypted.
