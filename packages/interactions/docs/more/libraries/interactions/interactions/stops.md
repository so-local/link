# Stop Files

Each agent has a few small files of what its owner stopped, paused, archived or deleted. Work from before a stop stays ended, and what the owner asks next starts. The chats, the harness and the scheduler go by these files.

## Stop Numbers

An agent has one number, in milliseconds, and it only rises. Work carries the number it was made under, and each command raises it. A stop at a number ends all of a conversation's work below it, for good. Work that carries no number is from before every stop. Work that carries a number no command gave is refused by itself, until the agent's number passes it.

## Stop Files

An agent's `stops/` folder is beside its [question files](../questions.md), and no sandbox is given it. `number.json` is made with the agent, or the first time an agent with no stops is looked at. So one that's missing beside a stop, or beside a damaged one that was set aside, was lost. `of/<digest>.json` says what holds in one conversation, and a conversation that was never stopped has none. That file stays for as long as its conversation does. A file from a newer release is left as it is and holds its own conversation alone, until this Link is upgraded. Files of other programs there are left alone.

### One Writer at a Time

A command holds a lock from reading the number until both files are written and synced to disk. So two commands at once each have a number of their own, and neither undoes the other. A lock that another program holds for five seconds is an error that says so.

## What Holds

What a conversation's file says holds its work back, for good or until the owner lifts it. Whoever starts work or makes a call looks first.

| State | Work It Holds | Until |
|---|---|---|
| Stopped | What was made before it | Its conversation is gone |
| Paused | All of it | A resume |
| Archived | All of it | An unarchive |
| Deleting | What's new | The log is erased |

## Calls on the Way Out

A call that goes out holds a second lock, shared with others going out, from its look at the stops until it's handed over. A command that wrote its stop waits for that lock, for two seconds at most. With the lock, no call from before the stop is halfway out. Without it, the owner is told that one call may still arrive. A [question's yes](../questions.md#making-the-call) makes its call only with that lock. Where a harness never says which conversation a call is in, the call takes the lock and nothing is checked: no stop, pause, archive, deletion or loss. Those reach it only through its harness.

## Lost Files

A missing number, or a damaged file of any conversation, means the stops were lost. The number is made again above every one that can still be read, and the program's log says so. A damaged file is kept beside the others, under a name ending in `.damaged`. Older work then waits, and only the owner's own new messages start anything. The loss says whether the owner was told of it, and every look at the stops shows it until then. Once they were told, a resume in any of the agent's conversations lets the rest go on. An earlier resume lifts nothing that was lost, so the owner sends it again.

## Moves

An agent takes its stops along to another machine, so a paused conversation arrives paused. Where the agent had been before, the newer change of each conversation counts, and the later of its stops. A loss comes along too, unless the owner has resumed the agent since. An arrival that's cut short counts as lost until it's done again.

## Deleted Conversations

A deleted conversation's stop is kept for 30 days, so an answer that comes by then starts nothing in a new conversation of the same name. New messages there wait until the old log is erased. Each deletion has its number, and only the last one asked for can finish. A deletion ends a pause or an archive from before it. One set after the deletion holds, and its file stays past the 30 days.
