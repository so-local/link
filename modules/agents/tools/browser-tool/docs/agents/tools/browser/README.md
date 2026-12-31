# Browser

> Browser Pages Your Agent Clicks and Fills In

**Browser gives your agent a web browser of its own, to read pages, click, fill in forms, and take screenshots.** It works on Linux and macOS, with [Chromium, Google Chrome, Edge, or Brave](#what-browser-needs) on the computer. [Browser Tool Functions](functions.md) shows every function.

```sh
lnk agent start
lnk agent tool add browser
```

Adding Browser installs the tool's module if it's missing, restarts the agent with the tool, and writes `[tool.browser] enabled = true` in its specification. `--agent <name>` picks another agent, and the first [`lnk agent start`](../../../../../../agent/docs/agents/README.md#start-your-agent) offers Browser too. [`lnk agent tool remove browser`](../../../../../../agent/docs/agents/README.md#tools) takes the tool away and keeps its profile. The browser reaches only the [internet hosts](#internet-hosts) you grant the agent, and with none it opens nothing. [`lnk agent permission add --internet.hosts '*'`](../../../../../../agent/docs/tooling/sandbox/permissions/README.md#choose-what-your-agent-can-reach) opens every public site.

<!-- tool:works-on -->
## What Browser Works On

Browser works on web pages, opened in Chromium, Google Chrome, Microsoft
Edge, or Brave, version 120 or newer, running headless. Browser handles
pages that need scripts, a sign-in, or a button press, which a
[Web](../../../../../web-tool/docs/agents/tools/web/README.md) fetch
can't.

### Book or Fill In a Form

Ask `Find me a table for two at Tasca do Chico on Friday, and show me a screenshot before booking`. [Personal Assistant](../../../../../../../../agents/docs/agents/readymade/personal-assistant.md#browser), the readymade agent with Browser on, asks before it books. Browser itself [asks you nothing](#when-browser-asks) unless you set it to, so name the site, the last step the agent may take, and any approval you want.

### Reach a Site Behind a Sign-In

Ask `Sign in to the supplier portal and tell me the status of order 4412`. The agent types the password, so it [passes through the model](#signing-in): use an account you would hand over. The sign-in [stays in the browser's profile](#sign-ins-stay-in-the-profile) for later sessions, as long as you keep the agent to yourself. Grant only the hosts the sign-in needs.

### Check a Site on Your Machine

Start your site, grant its port, and ask `Open localhost:3000, try the sign-up form with a bad email, and tell me what the page says`. Ask for one flow at a time, and for a screenshot where the layout matters, since a read gives only the text. A server your agent started with Run [needs Desktop instead](#agents-own-server).

```sh
lnk agent permission add --localhost.ports 3000
```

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

The model opens a page with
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

### Find Before You Read

[`find`](functions.md#find) answers only the lines of the page that hold
some words, such as `Checkout`, each under the heading it sits below, at
most 20 lines of 400 bytes each. A find costs a few lines where a read
costs the whole page, and its numbers are the ones a click takes next.
A find with no match says to read the page or take a screenshot.

### What a Read Holds

A read holds the text a person sees. Frames of the page's own site are
read where they stand, and another site's frame is named,
`[iframe: <address>]`. Text hidden from the eye stays unread: text that
is see-through, has no color, folds to no height, clips to a pixel, or
sits off the page. Parts in a shadow root, a component's own part of
the page, are numbered and clicked like any other. Each note a page
writes, such as a dialog's words or a title, holds at most 2 KB, and
the call's notes count against the read's 24 KB.

### Pages Too Long to Read

A read collects at most 4 million characters of a page, some hundred
times a long article. Past that it says only the page's start is here,
and a find looks through that start alone. A drop-down's options are
listed up to 2 KB, then counted.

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

[`dialog`](functions.md#dialog) answers the page's next question once.
A `confirm()` is dismissed unless the model accepts it, so a click never
deletes an account unseen. A page's alert is answered OK, which is all
an alert offers. With `accept` set to true, `dialog` answers the page's
next question OK, once, with `prompt_text` for a prompt, and the model
then clicks again. `dialog` names the site it answers, the one whose
question the model last read: another site's is dismissed. [`screenshot`](functions.md#screenshot) shows the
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

### Dialogs of the Browser's Own

Chrome sometimes opens a dialog of its own over a page and stops passing
clicks to it. The agent's clicks still work then, and the answer says to
open a page again, which closes the dialog.

<!-- tool:reach -->
## What Browser Reaches

The browser reaches only what the agent's grants name, through Link's
proxy. On Linux it runs in a sandbox of its own, which reads its program
and writes only its profile. On macOS it runs in Chromium's own sandbox,
as [Browser on a Mac](#browser-on-a-mac) says.

### Internet Hosts

The browser reaches exactly the internet hosts the agent's `[internet]
hosts` names. An agent with no hosts granted browses nothing, and
granting every host lets the browser reach any site.

```sh
lnk agent permission add --internet.hosts '*'
```

### Open a Page on Your Network

The browser reaches each port of this computer that the agent's
`[localhost] ports` names, as `localhost:<port>`, and each host of the
network that the agent's `[lan] hosts` names. A grant of every port or
every private range (`*`) names no site, so the browser reaches none of
them by it. A browser defined by hand names its own
[network settings](more/developing.md#open-a-page-on-your-network).

```sh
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
would hand over, or sign it in to a site that offers a separate account
or token.

### Sign-Ins Stay in the Profile

Only a conversation answering you, the owner, opens in the profile's
context with its sign-ins. Every other turn opens in a context of its
own that sees no sign-in. An agent shared with members or on a team uses
no sign-ins at all, since the browser can't tell your turn from a
member's with enough certainty to hand over the profile.

### Each Conversation's Page

Every session of the agent shares one browser, and each conversation
has a page of its own, so a page, what was typed into it, and `close`
stay in that conversation. A member's turn in a chat you share gets a
page apart from yours. A call that doesn't name its conversation is
refused, as one page would otherwise serve every conversation. Local
Link names the conversation [on every harness](../../../../../../../../interop/agents/harnesses/docs/agents/harnesses/adapters/compare.md#tools-that-need-the-conversation).

#### What Stays in a Conversation

What a conversation copies, with a key or a page's copy button, only it
can paste, with `Control+v`: no other conversation's page reads or
changes it. `close` also closes any tab the page opened later by itself.

#### What a Copy Keeps

A copy keeps plain text, up to 262,144 characters: no formatting,
pictures or files. The answer to the click or key says what was copied,
and when its text couldn't be had, which leaves nothing to paste. A copy
inside another site's frame isn't kept, nor one a page makes after the
answer. A paste needs a field with the focus, and says so without one.

### Profile Across Sessions

Managed setup always gives the browser a separate profile. Direct
registration refuses the known personal profile locations of supported
browsers, and refuses to start with no `HOME` to find them in. Choose a
separate folder if your own profile uses a custom location.

<!-- tool:asking -->
## When Browser Asks

`read`, `find`, `scroll`, `screenshot`, and `hover` only read, and the
other functions change the page. No Browser call asks you first, since the
browser's own sandbox holds every page to the agent's granted hosts.

### What a Question Names

If you set `click`, `type` or `select` to ask, the question names the
site and the part, such as `On https://example.com, click the button the
page calls "Delete account"`. The page wrote the name in quotes, so it can
mislead: go by the site. If the page changes before you answer, so that part is gone or
renamed, nothing is done and the agent is told to read the page again.

#### Where the Click Lands

A click lands on the part the question names, or on nothing. A button
inside the part, one hidden in a component, and another site's frame over
it aren't clicked: the agent is told what's there, and another part's
number to click. A checkbox drawn by its label is clicked on that label,
and what the label's own script does with a click happens too. One whose
name changed, as in a list that redraws while it scrolls, isn't clicked,
and the agent is told its new name.

#### While Keys Are Pressed

A page can put another button under the pointer just before the press. So
the press is checked as it reaches the page: one that lands on anything
but the part, by the name it had, is stopped before that button hears it.
If the page changes between the press and its end, the end is stopped, and
the agent is told. Other sites' frames take no clicks meanwhile.

#### What a Page Can Hide

The name is the page's own word, and a page that means to mislead can.
What Link holds is that the part it named is the part it presses. Two
things can't be seen. A script that hears clicks for the whole page may do
something of its own for a spot inside the part, and may hear a press Link
stops. Another site's frame that the page moves or adds in the last
moment, and forces to take clicks, may get the press. When the page hears
nothing of a click, the agent is told so, and to read the page again.

#### Keys Press Buttons Too

Asking about `click` alone leaves `key`, which can press a button with
`Tab` and `Enter`. Set `key` to ask as well where a press matters. Its
question names the key, not the button.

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

`lnk agent browser` runs Browser actions for the selected agent, so a
script or scheduled job can open a page without a conversation. A
request's JSON arguments come from `--request <file>` or standard input,
and `--json` gives output a program reads. Each conversation has a page
of its own, so the request names one in `thread`, such as `"thread":
"chat:k7m2p9q4r8s3"`, and a request without one is refused. Use one
thread per job.

#### Browser Actions

`lnk agent browser open`, `lnk agent browser read`,
`lnk agent browser click`, `lnk agent browser type`, `lnk agent browser select`,
`lnk agent browser scroll`, `lnk agent browser screenshot`, and
`lnk agent browser close` run those calls, and `find`, `dialog`, `key`,
`back`, and `hover` are the agent's alone. When the tool can't serve the call, the action
fails with the sandbox's own reason after `namespace failed:`.

### Slash Commands

In Link Harness, the owner runs each call as a slash command with the
same JSON arguments and grants: `/browser:open`, `/browser:read`,
`/browser:click`, `/browser:type`, `/browser:select`, `/browser:scroll`,
`/browser:screenshot`, and `/browser:close`.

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

### Close an Unused Browser

A browser holds hundreds of megabytes of memory, so a page only read closes
once unused for a minute and a half, and the browser with the last page. A
page clicked, typed or chosen on since it loaded stays 30 minutes, as does
a sent form's answer. `[tool.browser] idle`, or `--tool.browser.idle` at
`lnk agent start`, sets one time for both, from 10 seconds to a day. A page
also stays while a question about a call on it waits for you.

### Come Back to a Closed Page

The next call opens a closed page again at its address, still signed in, but
what was typed on it is gone. A page that a click or a form led to is only
named, since opening its address may repeat what the click did, and the
agent decides. The answer says either.

### Name the Program

Browser looks for `chromium`, `chromium-browser`, `google-chrome`,
`google-chrome-stable`, `microsoft-edge`, and `brave-browser` on the
`PATH`, and resolves the launcher scripts Debian, Ubuntu, and Google
install to the program each starts. Playwright's own is found where
`PLAYWRIGHT_BROWSERS_PATH` names its folder. Name the program in the agent's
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

### Folders the Agent Writes

A browser starts outside the agent's own sandbox, so Browser takes none
from a folder the agent writes, where the agent could change it. A
launcher script there is never followed, and neither is a link or a
script elsewhere that leads there. The search goes on to the next
browser, and the first page opened says which were passed over. Your
grant stays as you made it: only the browser is taken from elsewhere. A
program you name in such a folder is refused at the start, so name one
in a folder the agent doesn't write.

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
longest ago.
[An unused page closes too](#close-an-unused-browser), and either comes
back at its conversation's next call. A read gives at most 24 KB, a
screenshot is 1280 by 800 pixels, and a page has 30 seconds to load.

<!-- inventory:tool-limits:browser:start -->

Browser has no fixed limits of its own in a `limits.toml` file.

<!-- inventory:tool-limits:browser:end -->

<!-- tool:where -->
## Where Browser Works

Browser works on Linux and macOS, in any harness. Local Link brings no
browser: Browser finds yours on the `PATH` or in Debian's or Fedora's
packaged paths on Linux, and in `/Applications` on a Mac.

<!-- tool:keeps -->
## What Browser Keeps

The profile at `~/.lnk/data/agents/<name>/browser/` keeps the agent's
cookies and sign-ins, in the agent's folder, where its harness never
reaches, and removing Browser keeps the profile. [Agent Files](../../../../../../agent/docs/agents/state/files.md#memory-and-tools)
lists it.

### Fix or Study Browser

[Troubleshooting](troubleshooting.md) fixes Browser when it fails, and
[Decisions](more/decisions.md) says why it works this way. To work on its code,
read [Developing](more/developing.md) and the [command line](../../../../contract/docs/agents/tools/browser/more/command-line.md) Local Link starts it with.

<!-- docs-tree:start -->

## Docs

### References

- [Browser Tool Functions](functions.md): Every function the `browser-tool` module's program offers a model once an agent's harness adds the tool, each with its name, description, and input schema as the model receives them

### More

- [Developing](more/developing.md): `lnk-browser-tool` is Link Browser: an MCP server over stdio whose calls drive a headless Chromium, for any harness to reach as a tool
- [Decisions](more/decisions.md): Why Link Browser drives a browser of its own, behind one wall on each computer, and leaves the network rule to Link's proxy
- [Security](security.md): What keeps your agent's browser to the agent's hosts on each computer, and what the browser on a Mac gives up for running at all
- [Troubleshooting](troubleshooting.md): What to do when your agent's browser doesn't start, reach a page or keep a sign-in

<!-- docs-tree:end -->
