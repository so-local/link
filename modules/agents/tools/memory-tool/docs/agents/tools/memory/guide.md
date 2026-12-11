# Memory Guide

Put Memory to work finding what you and your agent already wrote, recalling past conversations, and keeping facts across chats. [Memory](README.md) explains how the tool works.

## Remember Facts About You

Some facts should follow your agent into every chat, such as a sister's name or how you like answers. [Personal Assistant](../../../../../../../../agents/docs/agents/readymade/personal-assistant.md) is the readymade agent for this, and it uses Memory to keep what it learns.

### Ask Your Agent

Say "Remember that my sister is Maya," and later ask "When is my sister's birthday?" in a fresh chat.

### What Memory Does

Memory's [`remember`](functions.md#remember) saves a line to [the notes file](README.md#notes-file), and Link Harness puts the notes in every prompt of your own conversations. [Who Sees the Notes](README.md#who-sees-the-notes) says whose conversations never see them, and [What a Note May Hold](README.md#what-a-note-may-hold) says why a password is refused.

### Get the Most Out of It

Open the notes file now and then, since you can read and edit every line. Ask the agent to forget a note that went stale. Keep the notes short, because [Memory's limit](README.md#notes-file) applies to every prompt.

## Search Your Own Documents

Years of notes and files are hard to search by hand. Copy a document, such as a PDF of last year's tax return, into the memory folder, as [Give Memory a Document](README.md#give-memory-a-document) says.

### Ask Your Agent

Ask "What did I plant last spring?" and the agent finds "tomatoes, April, the back bed" even though the question shares none of its words.

### What Memory Does

[`search`](functions.md#search) ranks documents by words and by meaning together, and [`read`](functions.md#read) gives the best one, whole or by lines. [What Memory Reads](README.md#what-memory-reads) lists the file types, and the [Document Converter](../../../../document-converter/docs/agents/tools/memory/documents.md) adds PDFs and Word documents.

### Get the Most Out of It

Install the embedding model once, as the main page's quickstart shows, and the first indexing runs in the background, as [The First Time](README.md#first-indexing) explains. Name files by what they hold, since a scan with no text is found by its name alone.

## Recall an Earlier Conversation

A decision made weeks ago lives in an old chat. Ask "What did we decide about the garden fence?" and the agent searches past conversations beside the documents.

### What Memory Does

Memory indexes each conversation whole, however long, so a word from its first turn is found as easily as one from its last. [A Conversation's Copy](README.md#conversation-copies) says what a search sees, and [`search`](functions.md#search) marks each result as a `file` or a `conversation`.

### Get the Most Out of It

Ask in the words you would have used then, and add a name or a date. A search never finds the question being asked, so repeat nothing from the current chat.

## Catch Up at the Start of a Session

An agent that works every day needs to know what changed since yesterday. Ask "What notes changed since Monday?" and [`list`](functions.md#list) answers with the most recently changed documents first.

### What Memory Does

With `since`, `list` gives only what changed, and [`links`](functions.md#links) follows what a document links to and what links back, from Markdown links and wiki links. [How Much a Call Gives](README.md#how-much-a-call-gives) says how a long answer carries on.

### Get the Most Out of It

Write notes that link to each other with `[[Other note]]`, so the agent can walk from one to the next. A change shows up within seconds on Linux and within a minute on macOS, as [Where Memory Works](README.md#where-memory-works) says.

## Keep Memory Within Your Machine

A laptop and a server with a large disk need different limits. Set what Memory may spend in the agent's specification, as [Memory Settings](README.md#memory-settings) shows, from `memory` and `reserve` to `threads`.

### Get the Most Out of It

Lower `threads` on a laptop so indexing never takes the machine over, and raise `file` for a folder of large documents. Choose `model = "none"` to search by words only and skip the embedding download.

## More About Memory

[Decisions](more/decisions.md#how-does-your-agent-reach-its-memory) says why Memory works this way, [Developing](more/developing.md) covers its code, and [Troubleshooting](troubleshooting.md) helps when a file isn't found.
