# Share a Team

**One archive file carries a whole team, with every agent, the team file, and the shared folder.** Whoever imports the archive gets a new team of new agents, ready to start.

```sh
lnk agent team stop research
lnk archive export --select team.research
lnk archive import research.tar.gz
```

## Export a Team

Stop the members first, since export refuses a running agent.
[`lnk archive export --select team.research`](../../../../../tooling/archive/docs/tooling/archive/README.md#export)
writes the team and every member to one archive, and lists each one. Each
member goes as [Export Your Agent](../share/export.md) describes, its
secrets and approvals left behind.

### Teams of Your Own Agents Alone

A team with another account's agent on it stays here, and export names
the member to take off. Its shared folder must be in its own folder,
`~/Link/Teams/<team>`, which the archive carries. A team with no shared
folder goes as its file alone.

### Machine Records Stay Here

The record of a team made from its specification, and its memory's
index, stay here. The index is built again from the shared folder once
the team's memory is on where it lands.

## Import a Team

Import brings each member with the team, though only the team is
selected, and asks about each name as it asks about any agent's. Each
member arrives first, then the team, with an ID of its own, each member
pointing at the agent it became here. A team renamed on import takes its
shared folder and each member's grant to its new name.

### Members Keep the Team's Order

Import asks about the lead first, then each member in the order the
team's file lists them. Every write of a team's file keeps that order,
the lead first, so an export carries it and the next import asks in it
too.

### Archives Never Join Your Agents

A team's members are exactly the agents its archive brought. A member
that came as anything but an agent, or that didn't come, refuses the
team, so a stranger's archive never puts an agent already here on its
team. The agents it brought stay imported.

### Import on a Cloud

`lnk agent team create copy --cloud <cloud> --archive research.tar.gz`
sends the archive whole to a cloud that hosts teams. The cloud makes
every member and the team, all or none, with new IDs, under the name
given, which the command requires. Its answer names each member's
connections to make again.

### Start the Team

Import ends with the command that starts the whole team. Each member
starts on the model its own specification names, with the tools its
archive chose, and a model provider's key is asked for once, at the
first member's start.
`lnk agent team start research` starts every member.

<!-- docs-tree:start -->
<!-- docs-tree:end -->
