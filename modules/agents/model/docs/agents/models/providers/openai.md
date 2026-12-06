# OpenAI

Give your agent OpenAI's GPT models, with your own OpenAI API key. OpenAI bills you, and Local Link adds no inference fee.

## Start Your Agent on GPT

OpenAI is the company that trains the GPT models. Its API answers a
request with a GPT model's reply, billed to your OpenAI account. Create
an API key on OpenAI's platform, then start your agent with a GPT model.
The start reads the key from `OPENAI_API_KEY` in the environment you
start it from, or asks you to paste it.

```sh
lnk agent start --model.default openai/gpt-6-luna
```

### Your OpenAI API Key

Local Link keeps the OpenAI key with your secrets and reads
`OPENAI_API_KEY` again at each start to renew it, and no flag takes the
key. A GPT model takes only an OpenAI key. With only
`OPENROUTER_API_KEY` set, `openai/gpt-6.1-sol` asks for an OpenAI key
rather than going to OpenRouter.
[Switch Models](../../../../../agent/docs/agents/models/agent/README.md#give-the-key)
says how the key is found and kept.

### Default GPT Model

With an OpenAI key and no `--model.default`, every harness gets
`gpt-6-luna`, at $0.10 a million tokens in and $0.50 out. A prompt past
272,000 tokens costs twice as much in and half as much again out, and
an agent fills its window only up to there unless its specification says
otherwise. The agent specification's `[model.openai] default`, or its
flag `--model.openai.default`, names another GPT model as OpenAI names
it. The [shared default](README.md#its-default-model) explains the
price jump.

## Switch an Agent to GPT

Set a GPT model on an agent that runs another model. A running agent
restarts with the model once you say yes, and a stopped one keeps the
model for its next start.

```sh
lnk agent model set openai/gpt-6.1-sol
```

### Name a GPT Model

A GPT model's ID is `openai/<model>`, with OpenAI's own name for the
model, which has no slash. A bare name starting `gpt-` or `chatgpt-`, or
an `o3`-like name, goes to OpenAI unless a model of exactly that name
runs on this computer. `openai/openai/gpt-6-luna` is refused with
`openrouter/openai/gpt-6-luna` suggested, the same model through
[OpenRouter](openrouter.md).

### See What a GPT Model Costs

Local Link includes the window, longest answer, thinking, and price of
GPT-6 Astra, GPT-6.1 Sol, GPT-6.1 Terra, and GPT-6 Luna, refreshed at
every release. `lnk model show` prints them for one model, and
[Model Providers](README.md#what-link-knows-of-a-model) explains the
figures.

```sh
lnk model show gpt-6-luna
```

## How Local Link Reaches OpenAI

Local Link speaks OpenAI's Responses API at `api.openai.com`. OpenAI's
current models take tools only through it, and an agent always offers
its tools. Local Link sends the whole conversation each turn and asks
OpenAI to keep none of it (`store` false), so a call and its answer go
back as items of their own. Thinking off asks for the least effort these
models take, which is low.

### OpenAI Through the Agent's Proxy

With [keys on the wire](README.md#keys-on-the-wire), the agent's
proxy passes chat completions, responses, embeddings, audio
transcriptions, and the models list, and nothing else of the account.
The key goes in `Authorization` as a bearer token, and the harness's
placeholder keeps its `sk-proj-` or `sk-svcacct-` prefix.

### Harnesses on OpenAI

Every harness Local Link starts fresh takes OpenAI models, as
[Compare Harnesses](../../../../../../../interop/agents/harnesses/docs/agents/harnesses/adapters/compare.md)
shows. OpenClaw on a Mac runs OpenAI models only without the sandbox,
which its [guide](../../../../../../../interop/agents/harnesses/openclaw/docs/agents/harnesses/openclaw/guide.md#openai-on-a-mac)
explains.

### OpenAI's Prompt Cache

OpenAI's GPT-6 models keep a prompt for at least thirty minutes, at 1.25
times the input price to write, without being asked. Local Link asks for
no other lifetime, so Link Harness leaves OpenAI's twelve-hour cache
unused. Link Harness's
[Decisions](../../../../../harnesses/link/docs/agents/harnesses/link/decisions.md#the-prompt-cache)
explain the cache.

### Voice Notes

An agent on OpenAI hears a voice note with OpenAI's
`gpt-4o-mini-transcribe`, which Local Link's specification sets in
`[model.openai] transcribe`. The note's words become the message. The
[agent specification](../../../../../agent/docs/config/specs/agent.md)
sets another transcription model, or `"none"`.

### Models That Search by Nature

OpenAI's search and deep research models search the web whatever a
request asks, past any list of hosts the agent's sandbox has. With such a
list, the proxy refuses those models, and [`lnk agent start`](../../../../../agent/docs/agents/README.md#start-your-agent) says to pick
another model. What else the proxy removes is in
[Models and Secrets on the Wire](../../../../../../security/sandbox/contract/route/docs/tooling/sandbox/more/contract/models-and-secrets.md#searching-by-nature).
