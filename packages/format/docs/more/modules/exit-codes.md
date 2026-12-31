# Exit Codes

**Each exit code of `lnk` and its modules means one thing, so a script can tell a refusal from a failure.** Each code has one meaning, whichever
module gives it.

## The Codes

Every code Link gives, smallest first: the shared ones, then each
module's own, then the sandbox's and an interrupt's, as a shell's.

| Code | Meaning |
|---|---|
| 0 | it did what it's for |
| 1 | it failed |
| 2 | the command line was wrong, or a question had no answer |
| 3 | a sandbox, specification, policy, or service refused it |
| 4 | the module it needs isn't installed |
| 10 | a connection's harness isn't linked |
| 11 | a connection's service refused its token |
| 12 | a connection's service refused a reply |
| 13 | a webhook was refused |
| 126 | the sandbox couldn't run the program |
| 127 | the sandbox couldn't find the program |
| 129 | its terminal closed while it ran its steps |
| 130 | it was stopped with Ctrl-C |
| 143 | it was told to stop while it ran its steps |

## A Program's Own Code

A command that runs another program, such as [`lnk sandbox run`](../../../../../modules/security/sandbox/docs/tooling/sandbox/README.md#sandbox), ends
with that program's code, as a shell would. That code is the program's
and passes through untouched, so it can be any number, these included.

## Where the List Is Kept

The list is `link-format`'s `Exit`, and a module's own code is declared
there once with its meaning, so two modules can't give one number two
meanings. A test holds this page's table to that list.

## A Full Disk

A write a full disk refused is the machine's to free, so its report
exits 2. The report says "This machine's disk is full." first, then
what couldn't be written and to free some space and try again. It reads
the system's error, or its words where another process, such as your
secrets' keeper, said it. A command run on a box through [`lnk box run`](../../../../../modules/compute/box/docs/services/boxes/ssh.md#run-lnk-on-a-box)
prints the box's report, so a full box says so in its own words.

### A Chat's Record on a Full Disk

A chat whose agent's harness couldn't save Link's record of it, because
the disk is full, ends the same way: [`lnk agent chat send`](../../../../../modules/agents/agent/docs/agents/chat/README.md#send-one-message-from-a-script) says "Link
couldn't save its record of this chat, because this machine's disk is
full.", names the file, says to free space on that disk and send again,
and exits 2. What the agent said before stays shown above, and the
report never calls Link's failure the agent's answer.
