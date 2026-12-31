# Runtime and Communication

> Connect Commands to Processes and Services

**[Runtime](../../../../runtime/docs/more/libraries/runtime/runtime.md) lets
an ordinary function run async code.**
[Service Contract](../../../../service/docs/more/libraries/runtime/services.md)
defines managed services and their process protocol, including the
[Program Exchange](../../../../service/docs/more/libraries/runtime/services/exchange.md)
used to replace a running executable.

## Requests and Output

[Fetch](../../../../fetch/docs/more/libraries/runtime/fetch.md) supplies shared
HTTP behavior, and [API Client](../../../../api/docs/more/libraries/runtime/api-client.md)
provides typed request and response helpers.
[Format](../../../../format/docs/more/libraries/runtime/format.md) turns
results, failures, and next steps into output for people and programs.
[Markdown](../../../../markdown/docs/more/libraries/runtime/markdown.md)
reads an agent's answer once, for the terminal and every chat service
to draw.
[Model Stand-In](../../../../model-stand-in/docs/more/libraries/runtime/model-stand-in.md)
answers as a model does, from a script declared as data, so a test,
a benchmark or Link Models runs with no model behind it.

## Text From Third Parties

[Untrusted Content](../../../../untrusted/docs/more/libraries/runtime/untrusted.md)
fences every page, file, document and program output a tool
hands its model, so the model can tell what a third party wrote from
what the tool and the owner say.
