# Troubleshooting

What to do when [DeepSeek Harness](README.md) doesn't install, start or answer. Start by inspecting the current state, then use the symptom below to choose the next check.

```sh
lnk agent show
```

## "the Node Link downloaded isn't the one it pins"

A bad download: the Node it fetched doesn't match the SHA-256 in its
source. Nothing ran, so try again later.

## `status` says it isn't answering

[`lnk agent log show --follow`](../../../../../../../../modules/agents/agent/docs/agents/start/log/README.md#read-the-log) has `dsh`'s own errors, which say why it
doesn't answer its endpoint.

## "the harness did not initialize within 120 s"

`dsh` hangs at its start, and `lnk agent log show --follow` has its errors.
The next check or message starts it again.

## "startup failed: 1 required plugin did not activate"

`dsh` couldn't load Link's plugin, so it runs nothing rather than run a chat
in the wrong sandbox. Start the agent again, which writes the plugin anew.

## "it's a link, or not a folder where one goes"

Link writes its files in the agent's home only, so it stops where that file
or a folder above it is a link. Move the link aside, then start the agent.

## Another program uses one of your agent's ports

Stop that program, then start your agent again.
[`lnk agent list --json`](../../../../../../../../modules/agents/agent/docs/agents/start/show.md#list-your-agents) shows which ports DeepSeek Harness uses.

## It answers without web search

Expected, because its search goes through DeepSeek's API, which Link
turns off. Its `web_fetch` works.
