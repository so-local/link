# Code Guide

Put Code to work on the errors, names, and callers of a project, answered by its language servers instead of by searching text. Each use case below says what to ask, what Code does, and how to get the most from it.

## Fix the Errors in a File

A build fails, or an editor shows red lines, and you want them gone.
Start [Vibe Coder](../../../../../../../../agents/docs/agents/readymade/vibe-coder.md)
with your project as its files folder and ask
`What's wrong in the main file of work/app, and fix it`. Vibe Coder calls
[`diagnostics`](functions.md#diagnostics), which starts `rust-analyzer`
in the crate and answers with each error and its line, then edits the
file with File and asks again until the list is empty.

### Check After Every Change

Ask the agent to check the file again after each edit. A diagnostics
call waits until the server is quiet, as [Find What's Wrong](README.md#find-whats-wrong)
says, so an empty answer means the server found nothing, and the
agent proves a fix instead of guessing at one.

### Ask for the Whole Project

Without a `file_path`, `diagnostics` gives every problem the servers
started so far report. Ask `What else is broken in the project?` after
the agent has opened a few files, and the answer covers them all.

## Find Every Caller Before a Rename

Renaming a function by text search misses calls through other names and
hits unrelated words. Ask Vibe Coder
`Where is parse_date defined, and what calls it?`. The agent uses
[`definition`](functions.md#definition) to find where the name is
defined and [`references`](functions.md#references) to list every place
it is used, each as `path:line:column:` and the line.

### Name the One You Mean

A name several things share, such as two types' `new`, is listed by
`definition` and refused by `references`, as
[Several Symbols of One Name](README.md#several-symbols-of-one-name)
says. Give the file, line, and character of the one you mean, and the
agent asks again.

### Trust a Long List

An answer lists at most 200 places and counts the rest, as
[Bounded Answers](README.md#bounded-answers) says. For a widely used
name, ask for one folder at a time, so each answer lists every place.

## Work in a Language the Agent Doesn't Know Yet

Link knows seven languages, listed under [What Code Works On](README.md#what-code-works-on).
A project in another one, such as Zig, needs its server named once. Ask
Vibe Coder `Add the zls language server for Zig to my specification`, or
write the TOML that [Change or Add a Language](README.md#change-or-add-a-language)
shows. Each key is its own, so a specification that names only a
program keeps Link's file types and root files.

### Pin a Server You Installed

A server in your home folder, such as rustup's `rust-analyzer`, is found
on your `PATH` already, as [A Server in Your Home Folder](README.md#servers-in-your-home-folder)
says. Name its full path in `command` only when two versions are
installed and the agent should use one.

### Tune a Server

A server reads the settings an editor would give it. [Give a Server Settings](README.md#give-a-server-settings)
shows how, such as searching symbols among functions and constants as
well as types.

## Check Code the Agent Wrote

A model's edit can look right and still break the build. After
Vibe Coder changes several files, ask `Check everything you changed`.
The agent calls `diagnostics` on each file and reports what the
compiler's own server says, not what the model expects.

### Give the Server What It Builds With

A server runs the project's build, so it needs its toolchain's programs,
such as `cargo` for Rust, as [What Some Servers Need](README.md#what-some-servers-need)
says. [Grant the Server's Toolchain](README.md#grant-the-servers-toolchain)
shows the grant, and a project's dependencies come from files already in
the folder, since a server has no network.

## Use Code from a Terminal

A script or a quick check can call a function without a chat. A terminal
call uses the running agent's tool and grants, as [Call Code Yourself](README.md#call-code-yourself)
says. Put the arguments in a file and pass it with `--request`, or pipe
them in, and add `--json` for output a program reads.

```sh
lnk agent file diagnostics --request request.json --agent work
```

### Read the Answer's Completeness

An answer from a server still working says it may not be all, and its
result's `complete` is `false`, as [How Long a Call Waits](README.md#how-long-a-call-waits)
says. Run the call again once the server has finished.
