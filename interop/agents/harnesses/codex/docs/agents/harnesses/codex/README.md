# Codex

> Codex, a Coder in Every Chat

Codex is OpenAI's coding agent, and Link runs it as a harness over its
Agent Client Protocol (ACP) adapter, in Link's sandbox, with your OpenAI or OpenRouter key.

<!-- quickstart -->

## Start

Start the agent that will run Codex. Its [guide](guide.md) explains supported model providers and the credentials they need.

```sh
lnk agent start --model.default openai/gpt-6.1-sol
```

## Use

Select `codex` as the harness, installing its pinned runtime on the first use. Read the [switching and state details](guide.md) before transferring conversations from another harness.

```sh
lnk agent harness set codex
```

## Connect

Connect Codex to Telegram through Link’s bridge. The [guide](guide.md) explains how messages reach this harness and what state each chat keeps.

```sh
lnk agent connect telegram
```

## Manage and Transfer

Create and control a managed Codex agent while keeping your standalone installation separate. The [guide](guide.md#create-a-fresh-agent) describes native-data moves and transfer limits, and [Harness Adapters](../../../../../docs/agents/harnesses/adapters/README.md) compares the available routes.

## Adapter Details

[Decisions](decisions.md) explains the codex adapter’s runtime and configuration choices. [Security](security.md) covers installed programs, credentials, and execution limits, and [Troubleshooting](troubleshooting.md) helps with startup and recovery.

## Developer References

[Runtime](more/runtime.md) explains the codex adapter’s installation, settings, and process boundary. [Developing](more/developing.md) gives local build and test commands for the adapter.

<!-- docs-tree:start -->

## Docs

### Pages

- [Codex Guide](guide.md): Run Codex with an OpenAI or OpenRouter API key, or a compatible local Responses API runtime
- [Runtime](more/runtime.md): The Codex adapter installs, configures, and runs the native harness for Link

### More

- [Developing](more/developing.md): Build and inspect the codex adapter from its workspace package
- [Decisions](decisions.md): Why `lnk-codex` runs Codex the way it does
- [Security](security.md): What `lnk-codex` installs and runs, beyond what Link's sandbox guarantees every harness
- [Troubleshooting](troubleshooting.md): What to do when Codex doesn't install, start or answer

<!-- docs-tree:end -->
