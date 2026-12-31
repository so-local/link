# Manual Troubleshooting

What to do when `lnk man` refuses a lookup, symptom by symptom. Each refusal exits with the usage code and names the command to run next. Start by listing the topics.

```sh
lnk man
```

## Topic Isn't a Documentation Path

Link prints "A topic is a canonical documentation path, such as services/boxes." The path has a leading or trailing slash, an empty or dot segment, or a character other than letters, digits, hyphens, and underscores. Copy the path as the topic list prints it, without a slash at either end. `lnk man` lists every topic.

## "There is no documentation topic ..."

The path is well formed but no installed program and no built-in page owns it. Check the spelling against the topic list. A topic of a module you haven't installed is listed only when the module's entry is in the registry, so [`lnk module list`](../../../../../../docs/more/modules/guide.md#get-help) shows what you have and what exists.

```sh
lnk man
lnk module list
```

## Topic Has No Component Reference

Link prints "The topic ... has no component reference." `--commands`, `--command`, or `--variables` needs a topic that belongs to a program with commands. The general guides and the front page have none. Read the topic itself with `lnk man <topic>`, or pick the program's own topic from the list.

## "... has no command ..."

The topic exists, but none of its commands has the name you gave with `--command`. The message names the command that lists them. Pass the topic with `--commands`, then copy a command's name exactly, as `box create`.

```sh
lnk man services/boxes --commands
```

## Ambiguous Command Name

Link prints "That command is ambiguous: give its complete name." Your `--command` name matches more than one command of the topic, because it is the tail of several names. Give the complete name, such as `box create` and never `create`.

## "No topic has a command ..." or "More than one topic has a command ..."

With no topic, `--command` needs a name that exactly one installed topic holds. A name no topic holds means a typo, or a module that isn't installed. A name several topics hold needs the topic beside it, as `lnk man services/boxes --command "box create"`.

## Core Could Not Answer

Link prints "The core could not answer ..." The manual asks `lnk` for its registry and documentation, and `lnk` exited with an error. The message quotes what it said. Check that the installed modules are healthy, then bring them up to date, because a manual from one build can't read another's answers.

```sh
lnk module list
lnk upgrade
```

## Module Could Not Describe Pages

Link prints "The module ... could not describe its pages." The installed program that owns the topic failed when asked for its pages. It is usually older or newer than `lnk`. [`lnk upgrade`](../../../../../../docs/more/modules/guide.md#upgrade) brings the modules to one build, and `lnk man` then reads the topic again.

```sh
lnk upgrade
```

## Installed Component Has No Page

Link prints "The installed ... has no ... page." The module is installed, but its build has no page at that path, though the website has one. The message gives the website address. The page is newer than your module, so `lnk upgrade` brings the module up to date.

```sh
lnk upgrade
```

## Installed Program Described Another Component

Link prints "The installed program described another component." The program found for the topic answered as a different module. The message suggests [`lnk module add`](../../../../../../docs/more/modules/guide.md#add-or-remove-a-module) with the right module's name, which installs the matching one.
