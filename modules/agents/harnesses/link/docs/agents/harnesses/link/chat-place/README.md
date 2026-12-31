# Chat Places

Link Harness finds the chats your agent kept in a bucket or database, and
goes on without a place that no longer answers.

## Chats Left in a Bucket

A chat begun in your agent's bucket has no folder here to name it, so
your machine keeps a list of the places your agent's chats were ever kept
at, where no agent's sandbox reaches. Each is still asked for its chats once
the setting changes, so your agent needs the bucket until you move them.
A move or a start forgets a place that holds no chat and no tool list kept
only there. An agent restored from its bucket lists the chats it finds there.

## Deleted Buckets

A deleted bucket, or one whose key is lost, takes only its own chats. The
rest are listed and go on, and the list says which place didn't answer. A
chat you start has an ID of its own and begins. One of a connection, such as
Telegram, is refused while that place may hold it. To go on without
the place, give it up. A chat whose tool list is kept only there may then
use every tool. Nothing at the place is deleted, and naming it in `[storage]
conversations` again brings its chats back.

```sh
lnk agent chat-place remove bucket
```
