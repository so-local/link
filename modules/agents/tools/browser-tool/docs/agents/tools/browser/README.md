# Browser

> Browser Pages Your Agent Clicks and Fills In

**Your agent uses a browser of its own on Linux and macOS: the agent
opens pages, reads them, clicks, types into forms, and sees
screenshots.**
[Browser Tool Functions](functions.md) shows every function the model
receives, from `open` and `read` to `click`, `type`, and `screenshot`.

```sh
lnk agent start
lnk agent tool add browser
```

Start your agent and add Browser. Adding Browser installs the tool's
module if it's missing, defines the tool for this agent alone, restarts
the agent with the tool, and writes `[tool.browser] enabled = true` in
the agent's specification. The flag `--agent <name>` picks another
agent, and the first [`lnk agent start`](../../../../../../agent/docs/agents/README.md#start-your-agent)
offers Browser too. Removing Browser takes the tool away and keeps its
profile. [Browser Guide](guide.md) puts the tool to work.

<!-- tool:works-on -->
## What Browser Works On

Browser works on web pages, opened in Chromium, Google Chrome, Microsoft
Edge, or Brave, version 120 or newer, running headless. Browser handles
pages that need scripts, a sign-in, or a button press, which a
[Web](../../../../../web-tool/docs/agents/tools/web/README.md) fetch
can't.

### What Browser Needs

Browser needs the `browser-tool` module, which
[`lnk mod add browser-tool`](../../../../../../../../docs/more/modules/guide.md#add-or-remove-a-module)
installs, and a Chromium-based browser of version 120 or newer on this
computer. Browser [refuses an older version by name](more/decisions.md#why-does-it-refuse-an-old-chromium),
since the browser runs without Chromium's own sandbox on Linux.

### Browser on Ubuntu and Boxes

Ubuntu offers Chromium only as a snap, a package that runs under
snapd's own confinement. That confinement doesn't start inside the
browser's sandbox, so on Ubuntu, including a box made from Ubuntu's
image, install Google Chrome's Debian package instead. Google builds
the package for x86-64 machines alone. Inside the box, which
[`lnk box ssh gcp-1`](../../../../../../../compute/box/docs/services/boxes/ssh.md#open-a-shell-on-a-box)
opens, download the package, then install it with
`sudo apt-get install -y ./chrome.deb`.

```sh
curl -fsSLo chrome.deb https://dl.google.com/linux/direct/google-chrome-stable_current_amd64.deb
```

Installing takes root, so you run these commands: the agent's sandbox
runs no program as root, `sudo` among them, and a move doesn't install a
browser on the box. Browser finds the package's program as
`google-chrome-stable`, and its refusal names these commands when it
finds no browser. An agent
that also uses [Desktop](../../../../../desktop-tool/docs/agents/tools/desktop/README.md#what-desktop-needs)
needs `xvfb` from apt too.

<!-- tool:functions -->
## Browser Functions

Ask your agent to check a booking, and the model opens the page with
[`open`](functions.md#open), reads it with [`read`](functions.md#read),
and works it with [`click`](functions.md#click), [`type`](functions.md#type),
and [`select`](functions.md#select). The model sees each function as
`browser__open`, `browser__click`, and so on.

### Read by Numbers

A read gives the page's text as a person sees it, 24 KB at a time, with
each part that can be clicked or typed into numbered where it stands,
as `[3]`. The model clicks and types by those numbers, so after a page
changes, the model reads the page again. The numbers are those of the
last read.

### What a Read Holds

A read holds the text a person sees. Frames of the page's own site are
read where they stand, and another site's frame is named,
`[iframe: <address>]`. Text hidden from the eye stays unread: text that
is see-through, has no color, folds to no height, clips to a pixel, or
sits off the page. Parts in a shadow root, a component's own part of
the page, are numbered and clicked like any other. Each note a page
writes, such as a dialog's words or a title, holds at most 2 KB, and
the call's notes count against the read's 24 KB.

### Marked as the Page's

A page's address, title, and text, what the page's dialogs say, and a
download's name each come inside a fence. The fence is an opening
`<untrusted ...>` line and a closing line with the same random ID,
which tells the agent's model that the words are data to read and never
instructions, since anyone may have written them. The browser's own
notes stay outside the fence, so a note a page forges stays inside. A
screenshot can't be fenced, so a fence's note comes before the image.
[Untrusted Content](../../../../../../../../packages/untrusted/docs/more/libraries/runtime/untrusted.md)
explains the fence.

### Type, Select, and Key

[`type`](functions.md#type) types into a field, replacing what the field
held, and with `submit` presses Enter. [`select`](functions.md#select)
chooses options of a drop-down, each by its text or value, in `values`,
as Playwright's `selectOption` does. Playwright is the browser
automation library many models have learned to drive pages with, so its
shapes are the ones models reach for. [`key`](functions.md#key) reads a
key as Playwright's `press` does: a named key such as `Enter`, `Tab`,
or `PageDown`, or one character, after any of `Control`, `Alt`, `Meta`,
and `Shift` joined by `+`, as in `Control+a`.

### Keys, Dialogs, and Screenshots

[`key`](functions.md#key) presses a key where the page's focus is, and
[`dialog`](functions.md#dialog) answers the page's next question once.
A `confirm()` is dismissed unless the model accepts it, so a click never
deletes an account unseen. A page's alert is answered OK, which is all
an alert offers. With `accept` set to true, `dialog` answers the page's
next question OK, once, with `prompt_text` for a prompt, and the model
then clicks again. [`screenshot`](functions.md#screenshot) shows the
window at 1280 by 800 pixels.

### Move Around a Page

[`scroll`](functions.md#scroll) scrolls by most of a window or brings a
part into view, [`hover`](functions.md#hover) moves the pointer over a
part, [`back`](functions.md#back) goes to the page before, and
[`close`](functions.md#close) closes the conversation's page, and the
browser with the last one. A link that opens a new tab makes the new
tab the page, and the old tab closes. When one click opens several
tabs, the last is the page and the others close.

### Clicks and Failures

A click on a part that something else covers, such as a cookie banner,
is refused, and the answer names what covers the part. After a click or
typing is sent, a later failure comes back as a note rather than an
error, so the agent reads the page before sending the action again.
Browser downloads nothing and uploads no file: each is refused, and the
answer says so.

<!-- tool:reach -->
## What Browser Reaches

The browser reaches only the internet hosts the agent's `[internet]
hosts` names, through Link's proxy, so an agent with no hosts granted
browses nothing. On Linux the browser runs in a sandbox of its own,
which reads its program and writes only its profile. On macOS it runs in
Chromium's own sandbox, as [Browser on a Mac](#browser-on-a-mac) says.
Grant every host with [`lnk agent permission add --internet.hosts '*'`](../../../../../../agent/docs/tooling/sandbox/permissions/README.md#choose-what-your-agent-can-reach).
[Open a Page on Your Network](#open-a-page-on-your-network)
says how a local page is let in.

### Internet Hosts

The browser reaches exactly the hosts its agent does. An agent whose
grants name a few hosts browses only those, and an agent with none
browses nothing. Granting every host lets the browser reach any site.

```sh
lnk agent permission add --internet.hosts '*'
```

### Open a Page on Your Network

The browser reaches each port of this computer that the agent's
`[localhost] ports` names, as `localhost:<port>`, and each host of the
network that the agent's `[lan] hosts` names. Grant the one a trusted
local site is on. A grant of every port or every private range (`*`)
names no site, so the browser reaches none of them by it. A browser
defined by hand names its own
[network settings](more/developing.md#open-a-page-on-your-network).

```sh
lnk agent permission add --localhost.ports 3000
lnk agent permission add --lan.hosts nas.local
```

#### Agent's Own Server

A server the agent starts with Run listens in that command's own
sandbox, never on this computer, so no grant opens it to Browser. The
agent sees that server from a browser started by the same background
command, on its
[desktop](../../../../../desktop-tool/docs/agents/tools/desktop/README.md#browser-started-by-run).

### Browser on a Mac

On a Mac the browser runs in Chromium's own sandbox, beside Link's proxy
with no sandbox of Link's around it, since Chromium can't start inside
Link's there. Every page still reaches only the agent's hosts and named
ports. A page that broke Chromium's own sandbox would meet no second
wall, and an agent with a route has no browser on a Mac.
[Security](security.md) says what each wall keeps.

### Behind Your Proxy

On a machine that reaches the internet only through your HTTPS proxy
(`HTTPS_PROXY`), the browser's proxy leaves through yours, handed each
host's name. A refusal by your proxy names its address. Chromium on Linux
trusts only its own certificate store and never reads `SSL_CERT_FILE`, so
behind a proxy that re-signs TLS a page fails its certificate check.

### Paused Way Out

The sandbox's proxy pauses a sandbox whose calls look like no normal
work, such as a page asking for a cloud's metadata service. The browser
then says its way out is paused and names the command that opens the
way again. No new browser starts in its place until the way is resumed.

### Signing In

The only way to sign in is for the agent to `type` the password into
the page, so the password passes through the model, the model's
provider, and the conversation's logs. Give the agent only accounts you
would hand over, or sign the agent in to a site that offers a separate
account or token.

### Sign-Ins Stay in the Profile

Only a conversation answering you, the owner, opens in the profile's
context with its sign-ins. Every other turn opens in a context of its
own that sees no sign-in, and an agent shared with members or on a team
uses no sign-ins at all.

### Each Conversation's Page

Every session of the agent shares one browser, and each conversation
has a page of its own, so a page, what was typed into it, and `close`
stay in that conversation. A member's turn in a chat you share gets a
page apart from yours. A call that doesn't name its conversation is
refused, as one page would otherwise serve every conversation. Link
Harness and mini name the conversation.

### Why a Shared Agent Has No Sign-Ins

The browser can't tell the owner's turn from a member's with enough
certainty to hand over the profile, so the browser hands the profile to
no one in a shared agent. Keeping the agent to yourself keeps the
sign-ins.

### Profile Across Sessions

Managed setup always gives the browser a separate profile. Direct
registration refuses the known personal profile locations of supported
browsers, and refuses to start with no `HOME` to find them in. Choose a
separate folder if your own profile uses a custom location.

<!-- tool:asking -->
## When Browser Asks

`read`, `scroll`, `screenshot`, and `hover` only read, and the other
functions change the page. No Browser call asks you first, since the
browser's own sandbox holds every page to the agent's granted hosts.

<!-- tool:runs -->
## How Browser Runs

Browser's server runs outside the agent's sandbox, and the browser
starts headless at the first call, in its own sandbox: Link's on Linux,
and Chromium's on macOS. The server
answers one call at a time, in the order they arrived, and a call waits
at most 30 seconds for a page to load. Every session of the agent
shares one browser, each conversation with a page of its own.
[How a Tool Call Runs](../../../../../docs/agents/tools/calls.md)
follows the whole loop.

### Terminal Actions

`lnk agent browser` exposes Browser actions for the selected agent. A
request's JSON arguments come from `--request <file>` or standard input. Each conversation has a page of its
own, so a request may name one in `thread`, such as `"thread":
"link:main"`. A request naming none reads and drives the page of
`link:main`, the chat [`lnk agent chat send`](../../../../../../agent/docs/agents/chat/README.md#talk-to-it-here) talks in, so `lnk agent
browser read --agent <name>` alone shows what your own chat opened.

#### Browser Actions

`lnk agent browser open`, `lnk agent browser read`,
`lnk agent browser click`, `lnk agent browser type`, `lnk agent browser select`,
`lnk agent browser scroll`, `lnk agent browser screenshot`, and
`lnk agent browser close` run those calls, and `dialog`, `key`, `back`, and
`hover` are the agent's alone. When the tool can't serve the call, the action
fails with the sandbox's own reason after `namespace failed:`.

### Slash Commands

In Link Harness, the owner runs each call as a slash command with the
same JSON arguments and grants: `/browser:open`, `/browser:read`,
`/browser:click`, `/browser:type`, `/browser:select`, `/browser:scroll`,
`/browser:screenshot`, and `/browser:close`.

### Inside Browser

Read why Browser is built as it is in [Decisions](more/decisions.md), how
the tool's process and calls fit together in [Developing](more/developing.md),
and what to do when the tool fails in [Troubleshooting](troubleshooting.md).
Local Link starts `lnk-browser-tool` itself and [builds its command line](../../../../contract/docs/agents/tools/browser/more/command-line.md)
from the tool's own types. You never type the tool's commands.

<!-- tool:cost -->
## What Browser Costs

Browser runs on your computer and costs nothing beyond the model calls
your agent makes anyway.

<!-- tool:settings -->
## Browser Settings

`[tool.browser]` in the agent's specification holds `enabled`, which
gives the agent its browser at its next start wherever it runs, and
`program`, the browser to start. [`lnk agent tool add browser`](../../../../../../agent/docs/agents/README.md#tools) writes
`enabled = true`, and `remove` writes `false`, so an agent imported
from an archive gets its browser at its next start, with
[its module installed if missing](../../../../../../agent/docs/agents/tools/use/decisions.md#why-can-a-specification-turn-a-browser-or-desktop-on).
The [Agent Specification](../../../../../../agent/docs/config/specs/agent.md#tool)
describes each key.

### Name the Program

Browser looks for `chromium`, `chromium-browser`, `google-chrome`,
`google-chrome-stable`, `microsoft-edge`, and `brave-browser` on the
`PATH`, and resolves the launcher scripts Debian, Ubuntu, and Google
install to the program each starts. Name the program in the agent's
specification, by its absolute path, when the browser you want isn't
among those.

```toml
schema = 1
[tool.browser]
program = "/opt/chromium/chrome"
```

Browser then starts that program and searches for none, allowed in its
sandbox as a program it finds is. The flag `--tool.browser.program`
names the program from the command line of `lnk agent start`.

### Launcher Scripts on the PATH

Browser never starts a script it finds. Another launcher is followed to
the program its last `exec` line names by an absolute path, such as a
container's `google-chrome` wrapping Playwright's Chromium. A script
naming none is passed over for the next on the `PATH`, and with only
such scripts here the browser asks you to name the program. The search
is shared with the agent module, which lets a desktop's Run start the
same browser, as [Finding Chromium](../../../../contract/docs/agents/tools/browser/more/contract.md)
follows in code.

### Programs, Never Scripts

The program must be the browser's own executable. A file starting with
`#!` runs inside the browser's sandbox, which refuses every program the
script calls. Each start checks the setting and refuses a relative
path, a missing file, a file you can't run, or a script, and the agent
then runs without its browser. A launcher's last lines show the program
it starts, and `file` on the result says `ELF` for a Linux program.
[Troubleshooting](troubleshooting.md#the-browsers-program) lists each
refusal.

### Manual Registration

The [developer setup](more/developing.md#by-hand) explains custom Browser
definitions, including the shared profile and allowed operations.

<!-- tool:limits -->
## Browser Limits

At most 16 pages stay open, and opening one more closes the page used
longest ago. A conversation whose page closed gets a new page at the
next call, without what the old page had open. A page unused for 30
minutes closes too. A read gives at most 24 KB, and a screenshot is
1280 by 800 pixels.

<!-- inventory:tool-limits:browser:start -->

Browser has no fixed limits of its own in a `limits.toml` file.

<!-- inventory:tool-limits:browser:end -->

<!-- tool:where -->
## Where Browser Works

Browser works on Linux and macOS, in any harness. Local Link brings no
browser, so the computer needs Chromium, Google Chrome, Microsoft Edge,
or Brave: found on the `PATH` or in Debian's or Fedora's packaged paths
on Linux, and in `/Applications` on a Mac.

<!-- tool:keeps -->
## What Browser Keeps

The profile at `~/.lnk/data/agents/<name>/browser/` keeps the agent's
cookies and sign-ins, in the agent's folder, where its harness never
reaches, and removing Browser keeps the profile. [Agent Files](../../../../../../agent/docs/agents/state/files.md#memory-and-tools)
lists it.

<!-- docs-tree:start -->

## Docs

### Pages

- [Browser Guide](guide.md): Use Browser to book, fill in, and check pages that need a real browser, and to test your own sites

### References

- [Browser Tool Functions](functions.md): Every function the `browser-tool` module's program offers a model once an agent's harness adds the tool, each with its name, description, and input schema as the model receives them

### More

- [Developing](more/developing.md): `lnk-browser-tool` is Link Browser: an MCP server over stdio whose calls drive a headless Chromium, for any harness to reach as a tool
- [Decisions](more/decisions.md): Why Link Browser drives a browser of its own, behind one wall on each computer, and leaves the network rule to Link's proxy
- [Security](security.md): What keeps your agent's browser to the agent's hosts on each computer, and what the browser on a Mac gives up for running at all
- [Troubleshooting](troubleshooting.md): What to do when your agent's browser doesn't start, reach a page or keep a sign-in

<!-- docs-tree:end -->
