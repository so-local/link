# Owner Questions

Your agent can stop and ask you something before it goes on. The question can ask for a choice, some text, or a
yes or no. The [bridge](../bridge.md) delivers each
question to your chats, and `lnk agent question list` reads and answers
questions from this machine's command line too. A sandboxed agent asks with the same tool as any other.

## List and Answer Questions

The bridge asks in the chat the question came from, or else in the owner's direct chats. `lnk agent question list` shows every question that waits, with the code that answers it. Add a code to review one, and `--reply TEXT` to answer it. For an agent on a box, `--agent <agent>@<box>` does the same from here. The first answer counts, and a later one is told where the question was answered. Whoever asked gets the answer and never sees the code. Each chat's question is asked at once, whatever another chat of the same agent waits on.

### Hear What Came of a Question

Each chat that was asked hears how the question ended, with its code and title. A call you allowed is told as done, as failed, or as never done with the reason. A chat that was out of reach hears later, with how long ago the question ended.

### Answer Yes With a Qualification

**A confirmation's answer starts with `yes` or `no`,** and `yes.` or `no!` is the same. The words after it are
kept as the person's qualification. A courtesy alone after a yes, such as
`please`, `go ahead`, `sounds good`, or a thumbs-up, leaves it a plain yes. An agent's own question
gives it your words, while a [webhook](../../../connections/connect/webhook/README.md#read-the-owners-words) is told `refused` with your words.

### Answer a Permission With Conditions

A permission takes only a plain yes or a no. `yes, but only the drafts`
allows nothing and closes nothing, and neither do words with no yes or no in
them. The chat says so at once, and the question waits on for its time. What
you wrote goes to the agent as a message, once the turn that asked is over.
