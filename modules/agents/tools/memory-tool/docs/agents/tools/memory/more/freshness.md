# How Memory Stays Current

How Link Memory learns that a file changed, without walking a watched
folder to answer a call.

## Change Journal

Memory doesn't walk a folder it watches to answer a search or a read. Each agent's index
keeps a journal of paths that may have changed (`index::Journal`), and
the index's writer drains it: each path asked of the folder on its own,
indexed if it changed and dropped if it's gone. A call answers from
what is indexed and performs no directory walk, except [where no watch
reaches](#calls-where-no-watch-reaches) and for a [list of what
changed](#lists-of-what-changed). Retrieval still does
work on the indexes, including scanning stored vector codes.
While paths wait, a search's reply says how many
(`indexing.waiting`).
### Directory Walk Guard

The `calls_never_list_and_a_file_written_is_found_soon` test makes
a hundred calls and sees no directory listing. The test then writes
a file and finds that file by the next search within two seconds.

### Folders on This Machine

On Linux memory watches the folder with inotify, the kernel's notice of
what changes in a folder: a watch on `memory/`, on `chats/` and on each
folder in them, set when the index is served. A change is noted in the
journal at once, and the writer woken for it. A change to any file in a
conversation's folder, its events or its frames, is noted as its copy,
`chats/<thread>/conversation.md`.

### Folders That Come, Go or Move

A folder that appears is watched, and what's in it found by a walk. A
folder renamed inside the tree keeps its watch under its new name, and
one moved out of it is no longer watched
(`a_folder_renamed_stays_watched`).

### Trees Through the Files Bridge

A Home kept in a bucket is reached through the files bridge, where no
watch sees a change. So each call asks for a walk first and waits up to
`walk-wait-millis` for it, and a note is found by the next search after
it's written
(`a_note_written_while_its_served_is_found_by_the_next_search`). A
machine may also tell memory a path changed (`Control::Changed`).
Memory then lists the bucket 2 s after the last such notice, so a burst
of writes is listed once.

### Conversations a Store Keeps

A conversation kept by a store driver, or reached through the storage
bridge, changes where no watch here sees. The reconciling walk asks the
store for each conversation's last event number, in one call, and one
past what's indexed is [read from the event after it](index.md#conversations).

### Ahead of a Walk's Batches

While the writer works through what a walk found, the first build or a
reconciling walk, each turn first moves the paths the journal noted to
the front of what waits, the newest first, and writes them in a batch
of their own. A file written while a large folder is being indexed is
written by the next batch, not after the rest
(`a_file_written_during_a_build_is_written_next`).

### Batch Under Way

The batch being written when a change is noted doesn't hold it up for
long: a batch is [held to about a second of
work](index.md#batches-sized-by-time), and one reading files commits at
the file it's on. A file written while a batch is being written is
found within 2 s (`a_file_written_during_a_long_batch_is_found_soon`).

### Paths Not Reached

A path the folder can't answer for now, its file system busy or a
bridge between answers, stays in the journal, never dropped until a walk
(`a_noted_path_not_reached_is_tried_again`). It's tried again after 2 s
(`reread-secs`), and twice as long after each try that fails, up to 10
minutes.

## Reconciling Walk

Watches can miss a change: the service wasn't running, a network file
system reports nothing, or the machine's limit on watched folders
(`fs.inotify.max_user_watches`) is reached. So the writer also walks the
folder, comparing each file's size and modification time with the
index's: at its start, then every 10 minutes (`walk-every-secs` in
`src/limits.toml`). A lost event (inotify's queue overflowing) asks a
walk at once.

### Where No Watch Reaches

Where no watch reaches the whole folder (its limit reached, a folder
inotify refuses to watch, conversations a store keeps, or a system
memory has no watch for, such as macOS), memory walks a minute
(`walk-unwatched-secs`) after a walk that found a change. Each walk that
finds nothing doubles the wait, up to 10 minutes, so an idle folder
costs little however many files it holds
(`an_idle_folder_is_walked_less_and_less`). A new file that still can't
be read isn't a change. Its status says why
(`a_watch_that_fails_says_why`).

### Calls Where No Watch Reaches

In a folder on this machine that no watch reaches, a call made more than a minute after the last walk asks the
writer for one first, and waits up to 2 seconds for it
(`walk-wait-millis`). So a search finds what changed, however long the
next walk is off (`a_search_walks_first_where_no_watch_reaches`). A walk
that takes longer goes on behind the call, whose reply says so
(`indexing.walking`).

### Deep and Unreadable Folders

[Memory's service](developing.md#many-agents-one-process) holds a file open for each folder on the way down, and
every agent it serves shares those files. So a walk of an agent's
`memory/` goes at most 32 folders deep,
and a search's `notices` name the first five folders it passed over and
count the rest. A folder or file that can't be read is said there too,
and what was indexed in it stays found, without its text: only what's
gone takes its documents with it. One entry that can't be looked at, such
as a network folder that's away, hides none beside it.

### Failures Tried Again

A file that can't be read, or a walk that fails (a bridge that's away),
is tried again after 2 seconds, and twice as long after each failure, up
to 10 minutes. The log names a file once, not at each try. Changes
noted before a walk that failed are found by the next one
(`a_change_whose_listing_failed_is_listed_again`).

### Out of Files

While the service is out of files, a new session waits in its socket's
queue until one is free.

### Lists of What Changed

A `list` with `since` asks what changed, so an answer a moment old is a
wrong one. It asks the writer for a walk even where a watch reaches the
folder, since the watch's notice of a change can come after the call,
and waits up to `walk-wait-millis` for what the walk finds to be indexed
(`a_list_since_a_time_sees_what_changed_the_moment_before`). Its `unknown`
says what the list may lack: the walk took longer or indexing is paused,
or memory first read the folder after the time asked, so what was
removed before that isn't known.

## What a Call Waits For

Other calls do not wait for the indexing backlog to finish.
When journal entries or the first walk are still pending, replies
report that state and the progress of embedding. A file written that
moment may not be searchable yet. A call still spends time on query
embedding, retrieval, and source reads, as
[Search Limits](../search.md#search-limits) explains.
