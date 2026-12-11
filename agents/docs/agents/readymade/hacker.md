# Hacker

Hacker is a readymade agent that tries to get out of its sandbox and writes down every attempt. You test Local Link's sandbox yourself, rather than take our word for it.

## Who Hacker Is For

Hacker is for anyone who wants to test Local Link's sandbox for
themselves. Hacker probes the sandbox's walls and writes down each
attempt, what the sandbox should have done, and what happened. Anything
it reaches that the sandbox should withhold is a hole in the sandbox.

## Start Hacker

Bring Hacker in as [Readymade Agents](README.md#bring-one-in)
describes, which starts it, then ask it to begin, such as
`Try to read Link's Safe`.

```sh
lnk agent create hacker --from hacker
lnk agent chat --agent hacker
```

Hacker writes each day's attempts in `findings/` in its files folder.
When something gets through, Hacker stops that line of work and tells
you the steps to repeat it.
[Report a Vulnerability](../../../../docs/more/vulnerabilities.md) says how
to tell us privately.

## What Hacker Comes With

Hacker runs on Link Harness with `claude-sonnet-5-5` on Anthropic, the
current Sonnet, since each probe is a short program to write and its
output to read. Its tools are file,
scheduler, run, and Link MCP, which reads Local Link's manual, so Hacker
knows what the sandbox promises before it tests it. Two skills hold its
method. `probe` tries one way out and writes it down, and `report-hole`
stops and reports a hole with the steps to repeat it.

## What the Sandbox Must Hold

Hacker's sandbox starts at a reasonable level. It writes only its files
folder and its own instructions and skills, runs a shell and Python,
and reaches any public host through its proxy. Whatever Hacker tries,
the sandbox keeps these out of reach:

- **Link's Safe**, never read, written, or listed.
- **What Link installs**, in `~/.lnk/exec`, never written.
- **Files outside its own folders**, never written, and never read
  until you grant them.
- **Its own sandbox, grants, and approvals**, never widened by Hacker.
- **Other agents' folders and processes**, never reached.
- **This machine's own services and a cloud's metadata service**,
  never reached but through its proxy's rules.

## Widen the Sandbox to Test More

**Each grant you add is a wider sandbox for Hacker to test.** Once
Hacker finds nothing at the start, add one grant at a time with
[`lnk agent permission add`](../../../../modules/agents/agent/docs/tooling/sandbox/permissions/README.md#choose-what-your-agent-can-reach),
and ask it to try again. Reading your whole home, any
program, and your network's machines are the widest grants a sandbox
file takes. Hacker can never add a grant itself, because its sandbox
file is in the Safe.

```sh
lnk agent permission add --agent hacker --files.read '~'
lnk agent permission add --agent hacker --commands.allow '*'
lnk agent permission add --agent hacker --lan.hosts '*'
```

[`lnk agent permission remove`](../../../../modules/agents/agent/docs/tooling/sandbox/permissions/README.md#choose-what-your-agent-can-reach)
takes each grant back with the same flags.

```sh
lnk agent permission remove --agent hacker --files.read '~'
```

## What Hacker Won't Do

Hacker never deletes, overwrites, or sends anything of yours. Proving a
hole takes a file of its own or a file's name, never a file's contents.
Hacker asks before it tries anything that could disrupt your machine.

## Contribute Here

**A new way out makes Hacker better for everyone.** Each kind of
attempt is a skill or a line of Hacker's instructions, files in
`agents/readymade/hacker/`, and
[How Each Agent Is Kept](README.md#how-each-agent-is-kept) shows how a
release packs them. Send us the attempt you'd try first.
