---
name: commit-message
description: Commit one logical change with a message that says what and why, in the repository's own style.
---

# Commit

1. **Check what you commit.** `git status` and `git diff`: only this
   change, no build output, secrets or editor files. Stage by name
   (`git add path`), never `git add -A`, `git add .` or `git commit -a`.
   Be on your own branch, never the default one.
2. **Keep build output out.** Running tests writes build output, such as
   Python's `__pycache__/` and `*.pyc`, `target/`, `node_modules/`,
   `.venv/`, `build/` and `dist/`. When `git status` shows any as
   untracked, add it to `.gitignore` in this commit and stage the
   `.gitignore`. After committing, read `git show --stat HEAD`: if it
   lists build output, `git rm -r --cached` it, ignore it, and amend the
   commit before you push.
3. **Follow the style.** Read `git log --oneline -10` and the repository's
   guide: Conventional Commits (`fix(parser): ...`), an issue prefix, a
   sign-off (`git commit -s`) or plain sentences. Match it.
4. **Subject:** at most 72 characters, imperative mood ("Fix", "Add", not
   "Fixed"), saying what the change does, no trailing period.
5. **Body** after a blank line, wrapped near 72 columns: why the change
   was needed, what approach you took and why, side effects, and how it
   was tested. Reference the issue if one was named. Explain the reasoning,
   not the diff.
6. **One logical change per commit.** If the diff holds two, commit them
   separately (`git add -p` is interactive and not available; stage whole
   files, or split the work).
7. Commit with a heredoc or `-m` per paragraph, then `git log -1 --stat`
   to confirm. Never use `--no-verify` to bypass hooks; fix what they
   report. Never amend or rewrite a commit already pushed.
8. Add any attribution lines your instructions or the repository ask for;
   otherwise do not mention the tools or session that wrote the change.

Commit with `git commit` alone: never add or change a hook or git's
settings to make it pass. If the commit fails because `.git` is read
only (the person took back that grant), do not look for a way around it:
leave the changes in the working tree, and put the branch name, the files
and the finished message in your report so the person can commit them.

Commit, then publish with the instructions' publish rule: push the branch and open a draft pull request.
