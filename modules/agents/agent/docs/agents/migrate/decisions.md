# Decisions

Why [bringing an existing agent under Link](README.md)
copies its state and rewrites paths in the forms that own them.

## Why copy a database through SQLite?

A live SQLite database may keep recent writes in its write-ahead log.
Stopping the harness's service and using SQLite's online backup gives
the copy those writes. Database headers identify these files before
text rewriting, and absolute paths inside them are rewritten through
SQL, so a database that happens to be valid UTF-8 is never edited as text.

## Why never open a database where it is?

A database is never opened where it is, since SQLite writes a
database's shared memory as it opens one, even to read. Its file and
log are copied as they are, again until neither changed while copied,
and that copy is read whole into the agent's. A key kept in a database,
as OpenClaw's are, is read from such a copy too.

## Why skip a file that's gone mid-copy?

A harness that still runs makes and removes files of its own while its
home is copied, such as a temporary file or a lock. A file listed in
its folder and gone before the copy reads it held nothing to keep, so
the copy leaves it out. Each copied file is then checked against its
original, and an original gone since, or one made after its folder was
read, is a change after the copy, not a fault in it. A file that
changed while it was copied still stops the migration, and an error
reading one names the file.

## Why rewrite the deepest paths first?

A harness's home can contain several agents and workspaces. Replacing
an outer path first would hide a more specific path from its own
mapping. Applying the deepest mappings first sends each copied file
to the agent and workspace it belongs to.

### Why leave portable evidence unchanged?

Native paths must follow the runtime to its new home. Portable source
records and sourced memory revisions are immutable evidence, so copying
preserves `.lnk/data/agents/context/` byte for byte. Rewriting an archived tool
result would change its meaning and break source correlation on return.

## Why does each profile become an agent?

An OpenClaw agent or Hermes profile has state of its own. Giving each
its own Link agent preserves that separation and lets the owner leave
one out before copying. The shared service is stopped once; a shared
secret is added to Link's secrets once and kept in the other copy's
settings where needed.
