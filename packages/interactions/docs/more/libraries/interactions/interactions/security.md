# Interaction Security

Interaction authority depends on trusted source and owner connections around private files. The library checks typed bindings while resource owners enforce actual execution.

## Trust Boundaries

Models supply ordinary question proposals, never privileged domains, owner identities, response codes or execution effects. Programs outside the sandbox bind the source, the tool call and the conversation. Connections authenticate the owner before they submit a response. Local hosts name the authenticated owner of this machine `owner`, an actor beside the principals Link mints, since no identity source vouches for that person yet.

### Actors

Saved and sent, an actor says its kind: `{ kind = "owner" }`, or `{ kind = "principal", principal = "service:<id>" }`. A response code is a target hint, never an authentication credential.

### Approvals Route

A sandboxed program reaches the agent's approvals only through the route on
its proxy, and anything in its sandbox can reach that route too. A harness
that runs its model's commands inside the sandbox lets them read the proxy's
URL secret. So the route trusts nothing a call says about who calls. The
proxy proves the agent, the route's grant names it, and the bridge refuses a
call proved as any other agent.

### What a Sandboxed Process Can Do

A process in the sandbox can read what holds in its own agent's
conversations, and give up its own agent's calls. No request on the route
answers a question or lifts a stop. A question that a sandbox asks still waits
for the owner's answer on the owner's own channels.

## Source Enforcement

The resource source keeps its payload and independent policy checks. The program that asks makes a call only on a yes it reads in the ending, to exactly that call, and once at most. An approval never relaxes kernel confinement or overrides an independent grant.

## Private State

The files are private, read without following links, and written whole or not at all. No sandbox is given the approvals folder. A damaged file, or one of an unknown version, is refused and allows nothing. Displayed review is complete, and invisible control characters are rendered visibly.
