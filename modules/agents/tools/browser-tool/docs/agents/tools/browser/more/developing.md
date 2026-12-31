# Developing

`lnk-browser-tool` is Link Browser: an MCP server over stdio whose
calls drive a headless Chromium, for any harness to reach as a tool. How
to use it: [Link Browser](../README.md).

## How it drives Chromium

The wall comes from the operating system, `Wall` in
`link-browser-tool-contract`. On Linux it starts Chromium as `<sandbox>
--files.read <its folder> --files.write <profile> --internet.hosts
<host>... -- /bin/sh -c 'exec chromium ...'`, the sandbox being what
follows `--` in `serve`, so [`lnk sandbox run`](../../../../../../../../security/sandbox/docs/tooling/sandbox/README.md#sandbox).

### Hosts and program

The hosts are those `--internet-host` names, the agent's `[internet]
hosts`, and none gives no internet. The program is the one `--chromium`
gives, which the agent module passes from the specification's `[tool.browser]
program` after checking it (`link-browser-tool-contract`'s `program`),
else the one found on `PATH`, neither from a folder `--agent-write` names. It's Chromium's own, links resolved, and
its folder alone is read, never the folder a link to it sits in. It refuses a Chromium older than `minimum_major` in
`src/browser.toml`, read from DevTools' `Browser.getVersion`.

### DevTools pipe

Chromium's
DevTools speak over a pipe (`--remote-debugging-pipe`, descriptors 3
and 4), which the shell maps onto the sandbox's own input and output,
since `lnk sandbox run` passes no other descriptor: one JSON message
each way, ended by a NUL byte.

### Its proxy

Its proxy is the one `HTTPS_PROXY` names (`--proxy-server`, given the
address without its password). On Linux a loopback address skips it and meets the sandbox's wall, which
opens only the ports `--private-host` names. On macOS only those ports
skip it, under each of `loopback_names`. Chromium would also skip it for a
link-local address, where a cloud's metadata service answers, so
`--proxy-bypass-list` (`proxy_bypass` in `src/browser.toml`) drops that
rule with `<-loopback>`: such a request reaches the proxy, which refuses
it and pauses the browser's network.

### Chromium's flags

It runs with `--no-sandbox` on Linux alone, since Chromium's own
sandbox needs a user namespace Link's sandbox refuses. It runs with
`--disable-extensions`, `--use-mock-keychain` and
`--password-store=basic`, keeping sign-ins in its profile. The flags in
`browser.toml`'s `quiet` stop its calls to Google's services, since the
proxy pauses its whole network after 30 refused calls in a minute. The
flags in `proxied` keep pages from WebRTC's UDP and from QUIC.

## How each conversation keeps its own

One Chromium serves every conversation, so the tool keeps apart what
Chromium shares: pages, sign-ins and the clipboard.

### Pages by conversation

Each call's `_meta` names its conversation (`link.local/thread`) and its
standing (`link.local/standing`), at most `--floor`, the agent's floor,
or `--floor` itself when it says none. Each conversation and standing
has a tab of its own (`src/tab.rs`): an owner's in the default browser
context, the profile's, and any other in one made with
`Target.createBrowserContext`, which keeps nothing on disk and refuses
downloads as the default one does.

### Closing and refusing

`close` closes the tab and disposes of its context, and the browser
quits with the last tab. In the profile's context, which stays, it also
closes each page no conversation has (`close_strays` in `src/leaving.rs`),
again until none is left, but the browser's own first page and one
another conversation's page opened, which that one's next call takes. A call whose `_meta` names no conversation is refused (`Who::of`). Past `pages_max` the least recently used closes
before a call (`evicted` in `src/resting.rs`).

### Resting

The server reads its input on a thread of its own, so the one that
answers also wakes when a page has been unused for `--idle-ms`
(`Browser::rest` in `src/resting.rs`), and quits the browser with the
last. A page's address, a context's cookies, and the profile's session
cookies, which a closing Chromium forgets, stay in the server's memory,
never on disk, for the next call to restore.

### Pages Kept Longer

`Tab::touched` picks between
`idle_ms` and `touched_idle_ms`: input sets it, and a load after the input
clears it, unless DevTools' history says a form was sent. `Tab::reached`
keeps an address from being opened by itself. A page a person is asked about, since its call was described, stays for
`asked_idle_ms`, or `--asked-idle-ms` where that's longer.

### One clipboard

Chromium's contexts share one clipboard, which any page may write to, so
the tool never reads it or pastes from it (`src/clipboard.rs`), and
refuses pages reading it. Each click and key is watched for a copy
(`src/copying.js`), in the page's own world, as a copy button calls the
page's own `navigator.clipboard`. The functions it replaces are put back
before the answer, or after `watched_ms`. The text is kept in the
conversation's `Tab`, up to `copied_chars`.

### Copies that leave the page

As a click may copy and leave
the page at once, each copy is also told as it's made, up to `told_chars`,
by a DevTools binding. Another site's frame can find the binding, so what
it's told counts only after a word the watch alone was given.

### Pastes from a tool

`Control+v` is never pressed. The page is sent a paste event with the text
kept (`src/paste.js`), which an editor takes in its own way, and where
none takes it the text is typed with `Input.insertText` in the field with
the focus, or in another site's frame, whose fields the tool can't see.

## How it works a page

The tool reads a page and acts in it over the DevTools pipe, and answers
what the page asks while it does.

### Events

A thread reads the DevTools pipe (`src/cdp.rs`). It keeps only the
events the tool reads (`events` in `src/browser.toml`), and only those of
a tab it watches: a subframe's loads, and tabs no page opened, are
dropped as they come. It keeps at most `events_bytes` of each page's,
the oldest dropped past it, so one page never pushes out another's
events, and drops an event larger than that.

### Dialogs

The thread answers a page's dialog as it opens, since a dialog holds the page and a click's
own call until answered. An alert gets OK, and any other dialog gets
what the conversation's last `dialog` call said, once, or is dismissed.

### Whose question an OK answers

The answer holds for the site whose question the model was last shown,
until it's shown a page of another site (`shows` in `src/tab.rs`), a
frame's maybe, or the page's own with none shown yet, and another site's
question drops it.

### Paused ways out

The paused-wire check reads the sandbox's pause list for `run-<pid>-<word>`,
the name `lnk sandbox run` gives itself, or on macOS for the proxy's own
name.

### Reading and working a page

A page is read by a script (`src/page.js`) run in an isolated world,
one made with `Page.createIsolatedWorld`, which shares the page's
document but none of its scripts' variables. The script numbers each
part that can be clicked or typed into and keeps the parts by number in
that world (`__linkParts`), so the page can neither see nor forge them,
and parts in shadow roots and same-site frames are found too. A form's
fields hide its own properties (`<input name=childNodes>`), so every
script reads the page through `__linkOf`, which asks the platform's.

### What a page may send

A read collects at most `page_chars` characters and says when it stopped, since
a DevTools message past `message_bytes` is passed over, and the call it
answers fails (`TooLong` in `src/cdp.rs`). A choice's options
(`src/choose.js`) are cut in the page too.

### What a question says

`describing.rs` answers the sandbox's
`link.local/describe` for `click`, `type` and `select` from the part as
it is on the page then, by `described.js`. The site comes first, whole. The page's name for the part is cleaned, cut
to `asked_name_chars` (`browser.toml`), escaped, quoted and said to be the
page's.
`asked` holds those words and an ID that only that element of that page
load has. A call carrying it is made only if describing it again gives
the same, so an element put in its place under the same name isn't
clicked.

## How it clicks

A click is looked for, checked and pressed only on the part it names.

### Where a click lands

A click is the mouse's own events, and typing is a click, then text input.
`clicking.rs` asks Chromium where the part's boxes are
(`DOM.getContentQuads`) and what's on top at points of each
(`DOM.getNodeForLocation`), so lines, frames' transforms and closed shadow
roots are Chromium's to work out, and `place.js` whether that's the
part's. It goes on to press only if, with the pointer there, the point
still is, the part matches `:hover` and describing it gives what it did as
the click began. It scrolls to the middle only when no point is found.

### Key presses

The page's scripts run between any look and the press, so `guard` in
`place.js` listens in the tool's world, first on each window the part is
in, and stops a press, its end or its click that isn't the part's. No
window here hears a press in another site's frame, so frames are given
`pointer-events: none` until the click ends. The node at the point is
asked for once more as the last call before `mousePressed`.

### What's inside a part

`place.js` walks up from the hit as the page is drawn, through slots, and
gives another control on the way its own number. `clicking.rs` then asks
Chromium for the click listeners of each node on the way
(`DOMDebugger.getEventListeners`, in the page's own world, since a world
is told only of its own) and for a slot of a closed shadow root. A
listener on the document can't be told from any other, so it isn't looked
for.

### Another site's frame under a click

Chromium names the frame's element where the site has a process of its
own, and otherwise a node the tool's world can't hold. Both count as the
frame, and neither is clicked.

### Dialogs of Chromium's own

Chromium drops every pointer and key sent to a page while it shows a
dialog of its own over it, such as one asking whether to open another
program. No screenshot shows the dialog, DevTools can't close it, and it
stays until the tab leaves the host. `unheard.rs` tells such a page by a
pointer moved over it that no listener hears.

### Pages that hear nothing

A click is made from inside such a page (`press` in `place.js`), which
looks at the part's name and what's on top in the same turn as each event,
so one covered or renamed is refused as ever. Enter is done there too
(`enter.js`), and any other key is refused. `open` passes through a blank
page, which closes the dialog.

### Keys that can't be followed

A key in another site's frame, or in a frame of a closed component, can't
be heard from the tool's world, so it counts as heard. Enter sent twice
would be worse than one lost.

### Chrome's stolen-password warning

Chrome asks Google whether a password sent with a form is known to be
stolen, and warns in such a dialog. `preferences.rs` turns that off in the
profile before each start, as `src/browser.toml` lists.

### Which browsers show one

Chrome shows these dialogs and Chromium's headless shell shows none, so
`tests/browser/unheard.rs` runs on Playwright's whole Chromium where it's
installed.

## Beside Chromium's Own Sandbox

On macOS Chromium runs in its own sandbox, with no wall of Link's,
beside a proxy of Link's.

### Starting Chromium

On macOS nothing follows `--`, and `serve` refuses a sandbox given
there. The tool asks `lnk sandbox wrap` for a program with no wall
(`link_sandbox_client::Unwalled`), named `browser-<pid>` (`proxy_name`
in `src/browser.toml`), its proxy's rules made from the same hosts. It
runs what that answers, `lnk sandbox proxy --listen` in front of the same
`/bin/sh -c 'exec chromium ...'`, with only the variables `kept` names
and the proxy's own.

### Routes

On Linux the browser leaves through the agent's route when it has one, `serve`'s
`--upstream`, which the tool hands `lnk sandbox run`. On macOS a route
is refused at the browser's start.

### Proxy's Password

On macOS the proxy's address names the run's password. The tool then
calls `Fetch.enable` with `handleAuthRequests` on the browser itself,
and the DevTools reader (`src/challenge.rs`) lets each paused request go
and answers the proxy's challenge with the password, once per request.
It cancels a site's own challenge and a second one from the proxy. These
events are answered and dropped (`Keep::through` in `src/cdp.rs`), never
kept.

### Stopping the Browser

The browser is stopped by its process group, asked first with SIGTERM
and killed past `end_ms`. The proxy on macOS starts Chromium in a group
of its own, so asking first lets the proxy stop Chromium before it ends.
On Linux a browser whose server is killed outright is asked to stop by the
kernel, and `lnk sandbox run` kills one that hangs 35 seconds later.

## Build and test

From the repository root, run:

```sh
cargo build -p link-browser-tool
cargo test -p link-browser-tool --test browser
```

### `tests/browser/`

`tests/browser/` drives it against a site served on this machine,
named with `--private-host localhost:<port>`, in `lnk sandbox run`: a
form, conversations' pages and sign-ins, and a page of dialogs, frames,
shadow roots, a covered part and hidden text. It
finds Chromium at `$CHROMIUM`, on PATH or in Playwright's folder
(`$PLAYWRIGHT_BROWSERS_PATH`), and reports an explicit skip without one. No
test reaches the internet.

## Direct Tool Setup

Manual Browser registration supplies its private profile, sandbox command, and permitted operations. The managed [Browser](../README.md) prepares those inputs for the agent.

### By hand

[`lnk agent tool add browser`](../../../../../../../agent/docs/agents/README.md#tools) is the `browser-tool` module, the tool shared by every
session of the agent with its calls allowed, and your agent allowed to
call it. The sandbox command after `serve`'s `--` is `lnk sandbox
run`: the tool adds Chromium, its folder of helpers, and the shell that
starts it, each named, so the sandbox runs nothing else.

```sh
lnk mod add browser-tool
lnk sandbox tool add browser --shared --add open --add read --add click --add type --add select --add scroll --add screenshot --add dialog --add key --add back --add hover --add close -- lnk-browser-tool serve --profile ~/.lnk/data/agents/main/browser --floor owner --internet-host '*' -- lnk sandbox run
lnk agent permission add --tools.names browser
```

At the agent's next start, the [terminal actions](../README.md#terminal-actions)
of `lnk agent browser` reach this tool too, as they reach the one
`lnk agent tool add browser` defines, which comes first when both are there.

### On a Mac

On a Mac the same `serve` line ends before its last `-- lnk sandbox
run`, since Chromium runs in its own sandbox there.

### Its flags

`--floor owner` lets a call that names no standing use the profile's
sign-ins; leave it out for an agent others reach. `--internet-host '*'`
lets it reach any host. The browser's sandbox reaches the internet on
ports 443 and 80 only, since it names no other endpoint, and a page on
another port fails to load.

## Open a page on your network

Name a host to let it through. A host of your network is given as a
name, an address or a range; a port of this computer as
`localhost:<port>`.

```sh
lnk sandbox tool add browser --shared --add open --add read --add click --add type --add select --add scroll --add screenshot --add dialog --add key --add back --add hover --add close -- lnk-browser-tool serve --profile ~/.lnk/data/agents/main/browser --internet-host '*' --private-host nas.local --private-host localhost:3000 -- lnk sandbox run
```
