# Troubleshooting

What to do when your agent can't write or read one of its [files](README.md). Start by inspecting the current state, then use the symptom below to choose the next check.

```sh
lnk agent show
```

## "you may write only in ..."

Its sandbox file's `[files]` doesn't let it write that folder. Add the
folder to `[files] write`.

## "you may reach only ... of team ...'s folder"

Its sandbox file doesn't grant it that folder of the team's. Run `lnk
agent team add <team> --member <agent>` with `--write` or `--read` that folder.

## "is a link, which file doesn't follow"

File never follows a link, so a link in the files folder is refused,
never read. Put the file itself in the files folder.

## "changed since it was read"

You, or another conversation of your agent, changed the file after this
conversation read it. The agent reads it again, then writes, so neither
change is lost unseen. This holds on a machine and through the files
bridge alike.

## "another program is using ... and holds its lock"

A program keeps the file's folder locked, often a background command of
the agent's own. Nothing was changed. Try again once it's done, or have
the agent stop the command.

## "this conversation reaches only its own folder in chats/"

Each conversation reads only its own folder of `chats/`. To use what
was said in another conversation, ask there, or search it with
[memory](../../../../../memory-tool/docs/agents/tools/memory/README.md),
which indexes your conversations for the owner.

## "a stranger's conversation reaches no conversation in chats/"

A stranger's conversation, such as a webhook's, reads no conversation.
So does a call whose harness doesn't name its conversation and standing.
Use Link Harness, which names both on every call.

## "Home is full"

Your agent's Home, kept off this machine and reached through the files
bridge, is at its cap, which Home and memory's index share: remove
files from Home to make room.

## "isn't text"

File reads text, in UTF-8 or windows-1252, images and PDFs, and writes
text only; `run` works on other files. A file holding bytes no text file
does, such as a NUL, isn't text in either. `edit` and `write` change
only UTF-8 text, so a windows-1252 file `read` gives is written whole as
UTF-8.

## Your agent has no `file`

Its sandbox is off (`--no-sandbox`), the File tool is disabled, or its
harness does not declare the compatible folder layout. Enable the tool
with [`lnk agent tool add file`](../../../../../../agent/docs/agents/README.md#tools); use [`lnk agent harness set link`](../../../../../../agent/docs/agents/harnesses/use/README.md#switch-in-one-command) when
the selected harness lacks that layout.
