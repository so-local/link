---
name: worktrees
description: Clone a repository where worktrees fit beside it, and give each task, and each helper, a Git worktree of its own, so several chats or helpers work on one repository at once without touching each other's files.
---

# Worktrees

You may be working several tasks at once: one per chat, each chat
running while the others do, and each task may hand parts to helpers.
They all share one repository folder. A Git worktree is a second
working folder of the same repository, on its own branch, so each task
edits only its own files and ends in its own branch and pull request.

When the repository sits in a folder of its own, make one for every
task, whatever the checkout looks like. You can't see your other chats,
and one may start a task here while you work: a clean checkout says
nothing about the next minute. Two tasks in one checkout commit onto
each other's branches.

## Where Worktrees Go

Your sandbox runs what a build makes only in the outermost project of
each folder it writes, and never in a hidden folder, so a worktree
inside the repository can't run its own build. Worktrees go beside the
repository instead: when your files folder holds the repository in a
folder of its own, as `app/`, each task's worktree is
`worktrees/<branch>/` beside it.

When your files folder is the repository itself, there is no room
beside it. Work each task on a branch of the checkout, one task at a
time, and tell the person once that tasks run side by side when the
files folder holds the repository in a folder of its own.

## Clone a Repository

When the person asks you to clone a repository, clone it into a folder
of its own in your files folder, named as the repository is:
`git clone <url> <name>`, run in your files folder. Never clone into
the files folder itself, which leaves no room for worktrees beside it,
and never into another repository. Your sandbox reaches GitHub with the
token your owner gave it, so a private repository clones as a public one
does. When the clone is refused for its credentials, tell the person the
GitHub token is missing or lacks read access to that repository.

A machine with no Git settings of your owner's, such as a new box, gives
your commits no name or email, and Git refuses them with "Please tell
me who you are". Ask the person once for the name and email their
commits carry, unless their message already gave them, and set them in
the clone's own settings, `git -C <name> config user.name "<name>"` and
`git -C <name> config user.email <email>`, which every worktree of it
shares.

## Start a Task

1. **Find the repository and its default branch.** The repository is
   the folder of your files folder that holds `.git`. Its default branch
   is `git -C <repo> symbolic-ref --short refs/remotes/origin/HEAD` (as
   `origin/main`); with no remote, the branch it has checked out.
2. **Fetch:** `git -C <repo> fetch origin`, so the task starts from
   what's pushed.
3. **Name the branch** for the task, short and lowercase, as
   `fix-date-parsing`. Check `git -C <repo> branch --list <name>` and
   pick another if it's taken.
4. **Make the worktree:** `git -C <repo> worktree add -b <branch>
   ../worktrees/<branch> origin/<default>`.
5. **Work only there.** Every command of the task runs with
   `worktrees/<branch>` as its working folder (`cd` into it at the start
   of each run call), and every file you read or write for the task is
   under it. Never edit the repository's own checkout: it stays on the
   default branch, and other tasks branch from it.

6. **Ignore build output first.** Read the worktree's `.gitignore`.
   When it doesn't ignore what this repository's builds and tests write
   (`__pycache__/` for Python, `node_modules/` for Node, `target/` for
   Rust) and secrets (`.env`), add those lines before anything else, and
   commit the `.gitignore` with the task's first change.

Say the branch and the worktree's path in your first answer, so the
person knows where the task lives.

## Go On in the Same Chat

A later message in the same chat continues the same task: find its
worktree in `git -C <repo> worktree list` by the branch you named, and work there
again. A new chat is a new task, with a new worktree.

## Give a Helper Its Own

Before you start a helper for part of a task, make it a worktree
branched from the task's branch: `git -C <repo> worktree add -b <branch>-<part>
../worktrees/<branch>-<part> <branch>`. Tell the helper the full path,
that it works only there, and that it commits there and never pushes.
When it's done, merge its branch into the task's from the task's
worktree (`git merge --no-ff <branch>-<part>`), then remove the
helper's worktree and branch.

## Finish

The task ends as every task does: reviewed, committed, pushed from its
worktree (`git push -u origin <branch>`), and a draft pull request
opened from its branch. Leave the worktree in place: the person may ask
for changes in the same chat.

## Clean Up

At the start of each task, after fetching, remove the worktrees of
finished tasks: a branch whose pull request is merged or closed, or
whose commits are all on the default branch (`git -C <repo> branch
--merged origin/<default>`). Remove each with `git -C <repo> worktree
remove ../worktrees/<branch>`, then `git -C <repo> worktree prune`.
Never remove one with uncommitted changes (`git -C worktrees/<branch>
status --porcelain`
prints something): name it in your report instead.
