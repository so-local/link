# Report a Vulnerability

**Report a vulnerability privately, on the repository's [Security tab](https://github.com/so-local/link/security/advisories/new) or by mail to so@local.link.** Choose **Report a vulnerability** on the tab. Please don't open a public issue or pull
request for a vulnerability.

## What to say

Say what is affected (`lnk`, a module, `install.sh`, or the
documentation website) and how to reproduce it.
You'll get an answer within a few days, and fixes are credited in the
release notes unless you'd rather not.

## What gets fixed

The latest release of `lnk` and its modules receives fixes, which [`lnk upgrade`](modules/guide.md#upgrade) installs. A report of a gap already listed on these pages is still welcome
if you see a way to make it worse than described.

## Security update notices

Releases include advisories authenticated by their signed checksums.
`lnk upgrade --check` reports advisories affecting the installed version
and keeps them for subsequent commands. A critical advisory appears on
stderr every command, including with JSON output, without a terminal and
with `LNK_UPDATE_NOTICE=off`. It names the fix and `lnk upgrade`. Notices
never block commands or wait for the network, and failed checks retain
known guidance. Recommended advisories follow the ordinary notice policy.

### Older Releases Still Trusted

A release stays signed for good, so an old one can be offered as the
latest, by mistake or on purpose, or because a newer one was withdrawn.
`lnk upgrade --check` then says so, adds that release's advisories, and
takes back none it knew. A release as new as the newest one seen says
which advisories still hold. Each place releases come from
(`LNK_RELEASES_URL`) answers only for its own, and only the one in use is
heeded.
