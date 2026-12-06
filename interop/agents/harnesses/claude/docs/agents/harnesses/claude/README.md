# Claude Code

> Claude Code, a Coder in Every Chat

Claude Code is Anthropic's coding agent, and Link runs it as a harness
over its Agent Client Protocol (ACP) adapter, in Link's sandbox, with your Anthropic key.

<!-- quickstart -->

## Start

Start the agent that will run Claude Code. Its [guide](guide.md) explains supported model providers and the credentials they need.

```sh
lnk agent start --model.default anthropic/claude-sonnet-5-5
```

## Use

Select `claude` as the harness, installing its pinned runtime on the first use. Read the [switching and state details](guide.md) before transferring conversations from another harness.

```sh
lnk agent harness set claude
```

## Connect

Connect Claude Code to Telegram through Link’s bridge. The [guide](guide.md) explains how messages reach this harness and what state each chat keeps.

```sh
lnk agent connect telegram
```

## Manage and Transfer

Use Claude Code for a fresh managed agent with its native coding tools. Its [guide](guide.md#create-a-fresh-agent) distinguishes creation and control from unsupported installation migration and conversation transfer, alongside the choices in [Harness Adapters](../../../../../docs/agents/harnesses/adapters/README.md).

## Adapter Details

[Decisions](decisions.md) explains the claude adapter’s runtime and configuration choices. [Security](security.md) covers installed programs, credentials, and execution limits, and [Troubleshooting](troubleshooting.md) helps with startup and recovery.

## Developer References

[Runtime](more/runtime.md) explains the claude adapter’s installation, settings, and process boundary. [Developing](more/developing.md) gives local build and test commands for the adapter.

<!-- docs-tree:start -->

## Docs

### Pages

- [Claude Code Guide](guide.md): Run Claude Code with an Anthropic API key or a compatible local model, then connect it to your chats
- [Runtime](more/runtime.md): The Claude Code adapter installs, configures, and runs the native harness for Link

### More

- [Developing](more/developing.md): Build and inspect the claude adapter from its workspace package
- [Decisions](decisions.md): Why `lnk-claude` runs Claude Code the way it does
- [Security](security.md): What `lnk-claude` installs and runs, beyond what Link's sandbox guarantees every harness
- [Troubleshooting](troubleshooting.md): What to do when Claude Code doesn't install, start or answer

<!-- docs-tree:end -->
