# Troubleshooting

What to do when [`lnk secret`](README.md) refuses a grant, leaves a copy behind, or
can't reach its keeper. Start by inspecting the current state, then use the symptom below to choose the next check.

```sh
lnk secret list
```

## A secret is refused for an agent

Told `... is granted to main plain, and an agent is given a secret
sealed only`, create it again with `--internet-host <its host>`, then give it to the agent with `lnk secret add`. Told `main is on
aws-1: a secret is granted to it there`, run `lnk box ssh aws-1`, then
`lnk secret create` and `lnk secret add` there.

## A store of before IDs is refused

Told `it keeps secrets by their names, as an earlier lnk did`, your
store was written before secrets had IDs: remove it (`rm
~/.lnk/safe/secrets/secrets.toml`), add each secret again with `lnk
secret create`, and start your agents again for their own.

## An agent's keys are asked for again

Told `main's keys are kept with your secrets now ...`, give each again
as the message says, with [`lnk agent start`](../../../../../agents/agent/docs/agents/README.md#start-your-agent) or [`lnk agent connect`](../../../../../agents/connections/docs/agents/connections/README.md#connect-an-app).

## Copies on a box

A move leaves a copy of an agent's own secrets on the box it went to.

### A copy stays behind

Told `secret:k3m4n5p6q7r8 is left on aws-1: ...`, the box was stopped
or offline: start it with [`lnk box start aws-1`](../../../../../compute/box/docs/services/boxes/lifecycle/README.md#start-a-box), then run `lnk secret
delete secret:k3m4n5p6q7r8` again. Told `... on cloud-1: removed with
the agent there`, remove the agent there (`lnk agent delete`), or move
it away from there.

### A copy on a box after an uninstall

[`lnk uninstall --keep secrets`](../../../../../../docs/more/modules/guide.md#uninstall) keeps your secrets and deletes the list of
your boxes with `clouds`. A copy on a box is then out of Link's reach,
which the uninstall says before it asks. Delete that secret first, or keep
`clouds` too.

### After a reinstall

`lnk secret delete` leaves the copy noted, told
`... this computer has no record of it`. Connect the box's account again
and run [`lnk box list`](../../../../../compute/box/docs/services/boxes/README.md#list-your-boxes), which finds the box, then delete the secret. If
the box is gone, say so with [`lnk box delete aws-1`](../../../../../compute/box/docs/services/boxes/lifecycle/delete.md#what-deletion-does).

## Your secrets can't be reached

Your secrets are kept in a file of yours, or by a keeper on Linux.

### Your secrets can't be read

Told `your secrets can't be read, so a key on a box may be forgotten`, an
uninstall stops there, since the damaged file may be the only note of a
copy on a box. Mend the file it names, or delete it, which forgets any
copy, then uninstall again.

### The keeper doesn't answer

Told `your secrets' keeper isn't answering at
/run/lnk-secrets/keeper.sock`, its service is stopped: `sudo systemctl
start lnk-secrets`, and `journalctl -u lnk-secrets` says why it
stopped.

### The keeper is busy

The keeper answers a few calls of each user at once, and the rest
wait their turn. Told `your secrets' keeper ... closed the call
unanswered: it's busy with your other calls`, or that it `was busy with
your other calls for the whole wait`, programs of yours made more calls
at once than it would hold: run the command again once they've ended.

## Two stores of your secrets

Told `~/.lnk/safe/secrets/secrets.toml keeps secrets of yours, which the
keeper, lnk-secrets, never takes`, your own file is there beside the
keeper's store: remove the file, then create each of its secrets again
with `lnk secret create`.

## No systemd

Told `the keeper runs as a service of systemd, which this machine
doesn't run`, your secrets stay in your own file, mode 600, which any
program you run outside a sandbox can read.

## A replaced secret stays in the Keychain

On a Mac, a secret created again leaves the Keychain item of the one it
replaced only when the Keychain won't delete it. The new secret is kept
all the same, and a note names the item, `link:secret/<id>`, which holds
a value nothing reaches, for you to delete with Keychain Access.
