# Agent

The `lnk agent` module starts, uses, connects, and moves an agent. It
runs the agent's harness sandboxed in the background, and it starts the
connections, tools, and stores the agent uses.

<!-- docs-tree:start -->

## Docs

### Pages

- [Agents](docs/agents/README.md): An agent is an AI that gets things done for you
  - [What Are Agents](docs/agents/agent.md): An agent is a long-running computer program that can accomplish a wide variety of tasks
  - [Start Your Agent](docs/agents/start/README.md): Your first `lnk agent start` creates Link Up, an agent that does anything Local Link can do for you
  - [Talk to Your Agent](docs/agents/chat/README.md): Talk to your running agent in a terminal, send a message from a script, or text your agent from your phone
  - [Use Your Editor](docs/agents/apps/README.md): Talk to your running agent from an editor or agent development environment, and watch each answer stream in
  - [Share Your Agent](docs/agents/share/README.md): Share an agent as one file that a friend can start
  - [Create a Team](docs/agents/team/README.md): A team splits one job between agents by purpose
  - [Move Your Agent](docs/agents/move/README.md): Move your agent to a box in your own cloud, and back
  - [Migrate Your Agent](docs/agents/migrate/README.md): Migration moves an agent between Local Link, Hermes, OpenClaw, and DeepSeek
  - [State](docs/agents/state/README.md): An agent's state is the files and folders the agent has access to, and the ones that make its tools work
  - [Switch Harnesses](docs/agents/harnesses/use/README.md): Switch the harness that runs your agent with `lnk agent harness set <harness>`
  - [Switch Models](docs/agents/models/agent/README.md): Change what your agent thinks with, in one command
  - [Share a Conversation](docs/agents/connections/connect/share/README.md): Let the people in a Slack channel, Telegram group, or Discord channel use your agent
  - [Webhooks](docs/agents/connections/connect/webhook/README.md): Let GitHub, a script, or another service send your agent a message when something happens
  - [Manage Tools](docs/agents/tools/use/README.md): Choose the tools your agent can call, and add reusable instructions for recurring work
- [Permissions](docs/tooling/sandbox/permissions/README.md): Choose which folders, programs, and hosts your agent can reach

### References

- [Agent Specification](docs/config/specs/agent.md): An agent, written down: the file `lnk agent start --spec` reads and `lnk agent spec show` prints
- [Team Specification](docs/config/specs/team.md): A team's file: its head (`[access]` among it), its roster and its shared settings, the opinions every member shares in `[settings.agent]`
- [Agent Commands](docs/more/reference/modules/agents/agent.md): Look up what each command does and the flags it takes

### Packages

- [Agent Contract](contract/README.md): `link-agent-contract` defines what an agent is, for every program that reads an agent without running it

### More

- [Decisions](docs/agents/connections/connect/decisions.md): Why connections pair an owner, isolate conversations and delegate delivery through a bridge
- [Security](docs/agents/connections/connect/security.md): How connections establish their owner, bound shared conversations and authenticate service events
- [More](docs/agents/more/README.md): Inspect your agent's configuration and stored files, understand its security boundaries, and integrate with its runtime interfaces

<!-- docs-tree:end -->

- [Agent Configuration](docs/agents/more/settings/README.md): An agent's specification, this machine's settings, and the files `lnk agent` keeps for each agent
- [Decisions](docs/agents/more/decisions.md): Why agents work the way they do
- [Interface](docs/agents/more/interface/README.md): What other programs can rely on from `lnk agent`: its commands' output, the commands a move runs, and what other modules ask of it
- [Agent Bridge](docs/agents/more/interface/bridge.md): What `lnk agent` runs beside an agent's harness to carry its connections and serve Link's tools
- [Troubleshooting](docs/agents/models/agent/troubleshooting.md): What to do when your agent's model doesn't start, answer or remember
- [Security](docs/agents/more/security.md): What each part of an agent is kept from reaching, starting with the harness that runs it

## Code

- [`adapter.rs`](src/adapter.rs): the harness program's commands
- [`dispatch.rs`](src/dispatch.rs): each `lnk agent` command, sent to what runs it
- [`launching.rs`](src/launching.rs): a harness set up and started
- [`settings.rs`](src/settings.rs): an agent's settings file
- [`transfer.rs`](src/transfer.rs): moving an agent between machines
