# Troubleshooting

What to do when your agent's [Signal number](README.md) doesn't link or doesn't
answer.

## "Signal isn't linked on ..."

The agent's number isn't linked on this machine. Connect again in a
terminal and scan the code from the agent's phone.

```sh
lnk agent connect signal
```

## Your agent doesn't answer

Text it from the number you gave as yours, since your agent ignores every
other. Then check that the agent is running, and read its log for anything
that failed.

```sh
lnk agent show
lnk agent log show
```

## `connect signal` says the phone is another number

The QR code was scanned from a phone of another number, such as yours.
Scan it from the agent's own phone, the number you gave as the agent's.

## A Mac's `signal-cli` can't reach Signal

On a Mac, `signal-cli` can't get through the proxy that filters your agent's
network, so Signal answers `407`. Turn that filter off for this agent, or run
the agent on Linux, where Signal works as it is. With the filter off, your
agent can reach any address on the internet and your own network, not only the
ones you allowed. The second command puts the filter back.

```sh
lnk agent permission add --network.mode host
lnk agent permission remove --network.mode host
```
