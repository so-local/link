# Model Runtimes

**Model runtimes are the local inference servers Local Link discovers.** `lnk model runtime` manages the runtimes. Add the server you are building at its own address so your agent can use it while you restart and develop it.

## Use a model at its own address

A model served on a port of its own is then a model like Ollama's.
[`lnk agent start --model.default <model>`](../../../../../agent/docs/agents/README.md#start-your-agent) uses it.

```sh
lnk model runtime add http://localhost:5000 --name mymodel
lnk model runtime remove mymodel
```

### Check What Your Server Answers

Your server needs to answer OpenAI's `/v1/models` and
`/v1/chat/completions`, as vLLM and llama.cpp do. Local Link adds only an
address on this machine, which is `localhost`, `127.0.0.1` or `[::1]`.
While nothing answers there, `list` shows it as not answering.

### Use a Server on Another Computer

A server on another computer is given to an agent by its address, as
[`lnk agent model set openai/mymodel --base-url http://192.168.1.2:5000/v1`](../../../../../agent/docs/agents/models/agent/README.md#switch-in-one-command). That address is never
sent your provider's key. A machine of your network also needs
[`lnk agent permission add --lan.hosts 192.168.1.2`](../../../../../agent/docs/tooling/sandbox/permissions/README.md#choose-what-your-agent-can-reach), since your agent reaches none by itself.

## List Runtime Servers

`lnk model runtime list` shows discovered and added servers, including added addresses that are not answering. `lnk model list` lists their model names. Use `lnk model runtime list` when you need a server's address.
