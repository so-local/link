# Specifications

> Specifications for Agents and Services

**Each specification describes one agent, team or cloud resource in full.**
Each reference starts with Every Option and shows the specification before its explanations.
The [model recommendations specification](../../../modules/agents/model/docs/config/specs/recommendations.md)
defines the owner policy that narrows model recommendations.
<!-- inventory:specs:start -->

- [Agent Specification](../../../modules/agents/agent/docs/config/specs/agent.md)
- [Box Specification](../../../modules/compute/box/docs/config/specs/box.md)
- [Bundle Specification](../../../modules/tooling/bundle/docs/config/specs/bundle.md)
- [Env Specification](../../../modules/compute/env/docs/config/specs/env.md)
- [Policy Specification](../../../packages/policy/docs/config/specs/policy.md)
- [Recommendations Specification](../../../modules/agents/model/docs/config/specs/recommendations.md)
- [Sandbox Specification](../../../modules/security/sandbox/docs/config/specs/sandbox.md)
- [Team Specification](../../../modules/agents/agent/docs/config/specs/team.md)

<!-- inventory:specs:end -->

## Choose a Specification

Pick the file for what you want to describe. The [Specification Guides](guides/README.md)
explain the choices in each one before you look up its fields, and
[Specification Decisions](decisions.md) says why the files look as they do.

### Agents and Teams

An [agent's file](../../../modules/agents/agent/docs/config/specs/agent.md) sets its model,
instructions, tools, and connections. A
[team's file](../../../modules/agents/agent/docs/config/specs/team.md) names its members, who
leads, and the settings they share.

### Machines

A [box's file](../../../modules/compute/box/docs/config/specs/box.md) sets the size and place
of a cloud machine. An [environment's file](../../../modules/compute/env/docs/config/specs/env.md)
sets what's installed and running on a machine when it starts.

### Programs and Permissions

A [sandbox's file](../../../modules/security/sandbox/docs/config/specs/sandbox.md) says which
files, programs, and hosts a program may use. A
[policy's file](../../../packages/policy/docs/config/specs/policy.md) says what
each person or program may do. If you build your own release of Local Link, a
[bundle's file](../../../modules/tooling/bundle/docs/config/specs/bundle.md) names the
programs in it.

## Parts Inside an Agent's File

Two sections of an agent's file are long enough to have pages of their own.
[Agent Access](../../../modules/agents/agent/contract/identity/docs/config/specs/access.md) says
which people and services may act on an agent, and
[Schedule Definitions](../../../modules/agents/agent/contract/spec/docs/config/specs/guides/schedules.md)
say when its work runs.

<!-- inventory:spec-parts:start -->

- [Agent Access](../../../modules/agents/agent/contract/identity/docs/config/specs/access.md)
- [Schedule Definitions](../../../modules/agents/agent/contract/spec/docs/config/specs/guides/schedules.md)

<!-- inventory:spec-parts:end -->

<!-- docs-tree:start -->

## Docs

### Pages

- [Specification Guides](guides/README.md): Specification guides explain how each resource's specification fits together

### More

- [Decisions](decisions.md): Why Link's specifications are what they are: first what holds for every specification, then each one's own

<!-- docs-tree:end -->
