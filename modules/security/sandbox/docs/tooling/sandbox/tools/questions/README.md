# Sandbox Questions

Some calls ask you first before the sandbox lets them through. One kind
is a tool's call you haven't allowed, and another is a page to open in
your browser. Each is a question with a short code, answered once, yes
or no.

## Answer What a Sandbox Asks

A call that asks you first, such as a tool's or a page to open, shows a
dialog on this computer's screen. It also asks on the terminal the
sandbox started from, with a six-character code to type back. For a
sandbox that a background program started, it asks on your chats too.
While you wait on an agent's answer, as [`lnk agent chat send`](../../../../../../../agents/agent/docs/agents/chat/README.md#send-one-message-from-a-script) does, its
tool's call waits for you, and [`lnk agent question list`](../../../../../../../agents/agent/docs/agents/more/interface/questions/README.md#list-and-answer-questions) answers it.
Two minutes without an answer is no, and ten for such a program's. The
first answer counts. The sandbox's settings and the starting program's
specification [change the wait](../README.md#asking-you).

```sh
lnk sandbox question list
lnk sandbox answer k7m2pq yes
lnk sandbox answer k7m2pq no
```

`lnk sandbox question list` shows each question's code, the time it has
left, after which it counts as no, and the question line by line as it's
written.

### Which Answer Counts

A question that ends elsewhere closes its dialog, and the terminal says how
it ended and asks the next. `Allowed once.` means that your yes is the
answer that counts.

### Long Questions on a Terminal

A question longer than a screen ends with its action and its size, just above
the prompt, `Allow this once?`. Scroll up to read the rest before you type its code.

## With No One to Ask

When no dialog, terminal, or chat can ask, such as for a program in the
background on a box, a tool's call is refused at once. The refusal names
the `lnk sandbox tool add <tool> --add <call>` that lets the call
through. With no desktop, a page to open is refused at once, because no
browser can open it. [A call that asks by one of its arguments](../../reach.md#asked-by-an-argument)
(`--ask-if`) asks even when `--add` names it, so its refusal names
what was added with the tool as letting it through (`--ask-if-hint`),
such as an owner's setting. Without one, the refusal names the argument
to give `false`.
