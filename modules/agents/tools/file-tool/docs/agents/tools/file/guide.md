# Files Guide

Put File to work on the notes, logs, drafts, and code your agent keeps for you. Each use case below says what to ask, what File does, and how to get the most from it.

## Keep a Log in Plain Files

A log your agent writes is a file you can open, sort, and fix yourself,
not a memory hidden in a chat. Tell [Fitness Coach](../../../../../../../../agents/docs/agents/readymade/fitness-coach.md)
`Ran 10 km easy in 58 minutes, felt good`, and Fitness Coach reads
`endurance/sessions.csv` with [`read`](functions.md#read), appends a
row with [`edit`](functions.md#edit), and answers with the line it wrote.
The change's diff in each answer, as [Write a File](README.md#write-a-file)
says, lets the agent check its own work before it replies.

### Give Each Log a Fixed Home

A log stays consistent when its file, columns, and units never change.
Describe them once in a `README.md` in the files folder, as Fitness Coach's
Home does, and the agent reads that file before it writes. A CSV opens
in any spreadsheet, and a wrong row is replaced rather than deleted.

### Ask for Totals From the File

Ask `How far did I run this month?` and the agent reads the log rather
than recalling the chat, so the answer counts every row. A log longer
than one read is paged with `offset`, as [Read a File](README.md#read-a-file)
says, so a year of rows still adds up.

## Draft a Document Together

A report, a letter, or a plan is easier written in turns: the agent
drafts, you edit, and the agent revises. Ask
`Draft a one-page proposal in work/proposal.md` and the agent writes the
file whole with [`write`](functions.md#write). Edit the file in your own
editor, then ask `Tighten the second section`, and the agent replaces
only that text with [`edit`](functions.md#edit).

### Edit Freely While the Agent Works

Your edits are never lost to an agent's stale copy. A write to a file
you changed since the agent read it is refused, as
[Stale Files Refused](README.md#stale-files-refused) says, so the agent
reads your version and works from that one. Two conversations editing
one draft are held to the same rule.

### Write Where the Agent May

Link's own sandbox file lets File write `work/`, so drafts belong there
unless you grant another folder.
[Widen What Files Writes](README.md#widen-what-files-writes) shows the
grant, which adding File asks for before saving it.

## Work in a Whole Repository

A coding agent finds its way around a project by name and by content,
then changes exactly the lines it means to. Start
[Vibe Coder](../../../../../../../../agents/docs/agents/readymade/vibe-coder.md)
with your repository as its files folder and ask
`Where is the date parser, and what calls it?`. Vibe Coder finds files
with [`glob`](functions.md#glob), finds lines with
[`grep`](functions.md#grep), and reads the matches before it edits.

### Grant the Whole Folder

A repository needs `write = ["."]`, the whole files folder, as
[Whole Files Folder](README.md#whole-files-folder) shows. File still
never writes `.git` and the other dot files your tools run, as
[Dot Files a Person's Tools Run](README.md#dot-files-a-persons-tools-run)
says, so commits go through the run tool and a grant of its own.

### Search Narrowly First

A search passes over what `.gitignore` names, hidden files, and large
files, as [What a Search Passes Over](README.md#what-a-search-passes-over)
says, so `node_modules/` never buries the source. Ask for the files
that match first, then the lines in one of them, which spends fewer
tokens than every line at once.

## Teach Your Agent a New Skill

An agent that keeps doing a task your way can write that way down as a
skill and follow it next time. After a good result, ask
`Save how you just planned my week as a skill`, and the agent writes
`skills/plan-week/SKILL.md` with [`write`](functions.md#write). The
agent reads the skill whenever the task comes up again, in every
conversation.

### Decide Who Changes the Instructions

Link's sandbox file lets the agent change its own `instructions/` and
`skills/`. A sandbox file that only reads `instructions` keeps standing
instructions yours alone, as [Widen What Files Writes](README.md#widen-what-files-writes)
shows, while the agent still adds skills.

## Share Drafts on a Team

Agents on a team hand work to each other through one shared folder.
Ask `scout` to `Collect three sources on heat pumps in the team's sources folder`,
then ask `writer` to `Draft the report from the team's sources`. Each
agent reads and writes `teams/research/` with the same five functions,
as [Team Folders](README.md#team-folders) says.

### Grant Each Member Its Part

A member reaches only the folders of the team its grant names, so a
writer can read the sources and write only the drafts.
[Team Folders](README.md#team-folders) shows the command that grants
each folder, and a refused path names the grant it needs.

## Read a Scan or a PDF

A receipt, a chart, or a signed form is often an image or a PDF rather
than text. Put the file in the files folder and ask
`What's the total on work/receipts/march.pdf?`. File's
[`read`](functions.md#read) gives a model that reads images the whole
file, up to 2 MiB, as [Read a File](README.md#read-a-file) says.

### Choose a Model That Reads Images

What the agent makes of an image depends on its model, since File only
hands the file over. File writes text alone, so the agent answers about
a scan in text and records what it found in a Markdown or CSV file of
its own.
