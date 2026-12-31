# Turns

Link's side keeps which messages an agent is answering, and whether anyone but its owner has had one answered since the agent started. A tool call from the agent's sandbox is held to that, whatever the call says of itself.

## Turn Records

The connection that sends a message records its turn first: the conversation, how far its sender is let in, how many firings led to it, and whether others write there. A message an app sends over the Agent Client Protocol is recorded the same way. One that can't be recorded isn't sent. The turn ends once it's answered, with an error too.

## Turns Nobody Heard End

A connection holds its turn's file locked until the answer is in. When it's gone without one, the turn may still run, so it stays open until its conversation's next answer, or the agent's next start. A tool call then stands no higher than that turn, and names no conversation to its tool. Its conversation's stops still hold it.

## Others Having Had a Turn

One mark says that a turn wasn't the owner's alone, set before that turn's message is sent. It stays until the agent is started again, since a program the turn started may still run. An agent that sleeps and wakes keeps it.

## Turn Files

An agent's turns are in `turns/<agent>/`, beside the [question files](../questions.md), and no sandbox is given them. Each start has a folder named by a digest of the agent's key for that start, so a start begins with nothing. Stopping, starting again and deleting the agent remove the folders. A bridge whose home is read-only records nothing.
