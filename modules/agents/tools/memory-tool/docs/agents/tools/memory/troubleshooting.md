# Troubleshooting

What to do when [your agent's memory](README.md) isn't served, doesn't find a file
or searches by words only. Start by inspecting the current state, then use the symptom below to choose the next check.

```sh
lnk agent show
```

## "Your agent's memory isn't served" at a start

[Start memory](../../../../../../agent/docs/agents/state/files.md#lnksafesandboxestoolsmemory-idjson-600) again: it says what failed, and serves
your agent's memory once that's fixed.

```sh
lnk agent memory start
```

## `$LNK_MEMORY` is empty in `lnk agent harness run`

The variable is empty when your agent has no memory to serve it: [`lnk agent memory`](../../../../../../agent/docs/agents/state/files.md#lnksafesandboxestoolsmemory-idjson-600) says so, and starts one.

## A file isn't found

It isn't in `memory/`, or it's larger than `[tool.memory] file` (16 MB unless you
chose otherwise; a PDF or Word document, 32
MiB), hidden, a link, or not a file it reads.

## A file just written isn't found

On macOS memory finds a change by walking the folder, at most once a
minute: search again a minute after the last search. On Linux a change
is found within a couple of seconds, unless the machine's limit on
watched folders is reached, which a search's reply says, and then as on
macOS. While memory
reads a large folder for the first time, a search's reply says so and
how many changes wait (`indexing`), and a file written meanwhile is
indexed by the next batch.

## "Indexing is paused"

A search's reply gives the reason (`indexing.paused`), and calls go on
answering from what's indexed. The disk has less free than
`[tool.memory] reserve` (1 GB unless you chose otherwise), or a commit
found it full: free some room, and indexing resumes at its next turn, or
within a minute of a full disk. Another process writes the same index:
indexing resumes once that process has nothing left to write.

## "found by its name only"

The PDF or document has no text to read (a scan), it's locked with a
password, the module that reads it isn't added, which [`lnk mod add document-converter`](../../../../../../../../docs/more/modules/guide.md#add-or-remove-a-module) adds, or its parser
failed, crashed or took over five minutes: the reply says which, whether
it's a search's notice or a `read` of the document. A running
agent's memory runs only what was installed when it started, so after
adding the module, [`lnk agent restart --agent <agent>`](../../../../../../agent/docs/agents/start/README.md#stop-and-restart) has it read the
documents, as the reply says too.

## "Search is by words only"

The embedding model isn't there or isn't running. Install it with `lnk
model install qwen3-embedding`, or start Ollama (`lnk model list
--start`). A model still starting is used once it answers, with no
restart. An index kept off the machine past `[tool.memory] kept_off`
(2 GB unless you chose otherwise) is searched by words, as its reply
says.

## "Can be searched by meaning so far"

Memory is still reading your notes for search by meaning, which it does
once after you install the model. Until it ends, a question in other
words than the note's may miss it. [`lnk agent show`](../../../../../../agent/docs/agents/models/agent/README.md#set-its-model-and-how-hard-it-thinks) says how many
passages are left and about how long they take. It goes on while your
agent is quiet, and stops once all your
agents are stopped.

## A search says it stopped

A search ranks by words until `[tool.memory] deadline` (300 ms unless
you chose otherwise), then answers with the best of what it ranked
(`stopped`). Add words to the search, or raise the deadline in the
agent's specification.
