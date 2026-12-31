# Resume or Undo a Migration

**Finish a [migration](README.md) that stopped partway, or undo one that finished.** Each
way is one command.

## Carry On a Stopped Migration

Each step of a migration shows as it starts, counted. Stopped partway by
Ctrl-C, by `kill`, or by its terminal closing, the command says the step
it stopped at and the command to run again, and that command carries on
from the step it stopped at. Every stage of a move is in one record, so a move
through Local Link resumes inside whichever stage stopped. An agent
doesn't start while its move in is unfinished.

## Copy Again What Changed Meanwhile

A move in carried on after the old service ran again copies what was copied
before once more. A move out carried on stops the agent and copies its home
again, so what the agent did meanwhile goes along, after switching the agent
again if you gave it another harness since.

## Start an Agent Partway Out

An agent whose move out stopped or failed can start, and carrying on then stops it
and writes it again as it is now. Where the native service was on
already, the start turns it off first. While a move out runs, the agent
can't be started, switched, restarted or deleted. A start still setting up
as the agent moves out ends there.

## Stop the Agent Before a Move Out

A move out stops the agent right before copying its home, and nothing starts,
restarts or switches it until the move ends. A start still setting the agent up
when a move finishes doesn't run it. A stop that fails ends the move with what
the stop said. A link in place of the folder being copied is refused by its
path, since the agent could have made it. Remove the link and run the command
again.

## Keep What Changed in the Native Home

A move that failed may have written the native home already, and you may have
worked there since. Carrying the move on, or clearing it with `lnk agent delete
<name>`, replaces or removes only what Local Link wrote. A native home that
holds anything else is put aside in `~/.lnk/data/agents/move/`, and the command
says where and for how long it's kept. A move out never merges into or
overwrites a native home, even one made while a move out was stopped partway:
carrying on refuses and names it.

### Credentials in a Set-Aside Home

That folder may hold the agent's
credential for its model, and `lnk agent migrate --clean` names it.

## Move to Another Harness After a Failed Move

A move out to another harness than the one that failed clears that one
first, as `lnk agent delete <name>` does, and then starts over. The plan
says so before you confirm.

## Undo a Move In

`lnk agent delete <name>` undoes a move in, whether finished or not. It
asks first, as [any delete](../start/create.md#delete-an-agent) does,
and keeps the agent's files unless you say otherwise. It deletes the
Local Link copy with the keys given to it, and turns the original's
service back on, so the original runs as it did. An unfinished one also
takes back each secret it gave the agent. A secret the migration kept is
deleted, and one kept before it stays, with every other agent given it.

## Clear a Move Out That Stopped

`lnk agent delete <name>` of an agent whose move out stopped partway
deletes what the move wrote, and the agent stays under Local Link as it
was. A native install whose service was on already is turned off first.
Where anything in it changed since the move wrote it, it may have answered
someone, so it's put aside instead. The command says where, and `lnk agent
migrate --clean` names it. A move through Local Link whose copy here
began to be deleted only finishes that.

## Undo a Move Out

`lnk agent start <name>`, `lnk agent restart` and `lnk agent harness set`
undo a finished move out. The kept Local Link agent starts once the native
service is off, so the two never run at once. Hermes's main gateway serves
its profiles too, so an agent that moved out to one turns it off as well,
and the start says so.

### What Stays After an Undo

The native copy stays until `lnk agent migrate --clean` sets it aside.
`lnk agent delete <name>` isn't the undo: it deletes the agent that's kept,
and it answers from the native install it was in last. Start that
install yourself if no service runs it. An install it came from
before that stays off, so the two don't both answer, and the delete names
the `--clean` that sets it aside.

### Stop an Install You Started by Hand

An install that no service runs, such as one you started in a terminal, is
yours to stop: the start asks whether it's stopped, and without a terminal
needs `--yes`.
