# Inside Memory

> Memory Details Behind Every Search

Inside Memory explains the indexes, background work, and service
contract behind search. These details support the
[search pipeline](../search.md) and its [benchmarks](../benchmarks.md).

## Indexes and Updates

[Memory's Index](index.md) describes source identities, passage
locations, persistence, and crash recovery. [Embedding and Vector
Storage](embedding.md) follows the model queue and compressed vectors.
[Freshness](freshness.md) explains how changes reach the index while
calls continue using what is ready.

## Contracts and Development

[Developing](developing.md) explains the process, source boundaries,
and evaluation interfaces. The [memory interface](../../../../../contract/docs/agents/tools/memory/more/protocol.md)
defines how a complete backend serves the tool.
[Decisions](decisions.md) records the choices behind the current
implementation and links their measured evidence. [Scale Run](scale-run.md)
measures search as the files grow.

<!-- docs-tree:start -->

## Docs

### Pages

- [Memory's Index](index.md): How Link Memory keeps each agent's index, writes it in the background, and keeps it whole through a crash, a schema change or a full disk
- [What Is Embedded, and When](embedding.md): How Link Memory chooses which passages to embed next, how one thread embeds for every agent a service serves, and how the vectors are kept
- [How Memory Stays Current](freshness.md): How Link Memory learns that a file changed, without walking a watched folder to answer a call
- [Scale Run](scale-run.md): The scale run measures Link Memory as its files grow to fill a disk budget

### More

- [Developing](developing.md): `lnk-memory-tool` is Link Memory, the memory engine a Link agent uses by default: an MCP server over stdio that searches, reads and lists the agent's files and past conversations, keyless and local
- [Decisions](decisions.md): Why Link Memory is named, indexes, is sandboxed, and searches as it does

<!-- docs-tree:end -->
