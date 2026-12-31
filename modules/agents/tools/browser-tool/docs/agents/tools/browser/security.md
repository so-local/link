# Security

What keeps [your agent's browser](README.md) to the agent's hosts on
each computer, and what the browser on a Mac gives up for running at all.

## What the Agent Reaches

The agent never touches Chromium. The agent calls the browser's
functions, such as `open` and `click`, and the tool turns each call into
messages on Chromium's DevTools pipe. No port is opened for DevTools, so
no other program on the computer drives the browser.

### Checked Before Opening

The tool checks an address before opening it. Only `http://` and
`https://` pages open, so a page never shows a file of the computer. An
address on this computer or its network opens only when the agent's
grants name it. A download is refused, and a page asking for a file to
upload is refused too.

### Web Page Reach

The agent therefore does only what a web page does. A link, a redirect,
or a page's script is held to the same rules as `open`, because each
request goes through the same proxy.

### Browser Program Is Never the Agent's

The browser runs outside the agent's sandbox, so the agent never chooses
what runs there. No browser, and no script that starts one, is
[taken from a folder the agent writes](README.md#folders-the-agent-writes),
whatever links lead to it.

## Two Walls

Each computer keeps the browser's pages in with one wall. Linux uses
Link's sandbox, and macOS uses Chromium's own sandbox. The choice is
the operating system's, never a setting.

### Link's Sandbox on Linux

On Linux Chromium runs in [`lnk sandbox run`](../../../../../../../security/sandbox/docs/tooling/sandbox/README.md#sandbox).
The sandbox lets Chromium read its own program and write only its
profile. Its network is the sandbox's proxy alone, and of this
computer's ports only the ones the agent names. Chromium's own sandbox
is off there, since it needs a user namespace, a Linux feature Link's
sandbox refuses to the programs it runs.

### Chromium's Own Sandbox on macOS

On macOS Chromium runs in its own sandbox, with no wall of Link's around
it. Chromium can't start inside Link's sandbox there. Seatbelt, the
macOS feature both sandboxes use, refuses Chromium the system services
it needs before it logs a word. Opened further, it still stops Chromium's
helper processes, which each apply a Seatbelt profile of their own. Only
a profile that allows everything starts it, which would hold nothing.

### Chromium's Sandbox

Chromium's sandbox runs each page in a renderer process with a Seatbelt
profile of its own. A renderer reads no file, opens no connection, and
starts no program. It asks Chromium's browser process for what a page
needs, and the network goes through Chromium's network process.

## What macOS Keeps

The browser on a Mac keeps the rules a page meets in Link's sandbox,
except the second wall.

### Agent's Hosts

Chromium sends every request to a proxy of Link's, which `lnk sandbox
wrap` starts beside it with no wall around Chromium. The proxy keeps the
agent's internet hosts and hosts of your network, logs what it carries,
and pauses the browser's network as the sandbox's proxy does. A page
can't change Chromium's flags, so a page can't send a request around
the proxy.

### No Way Around the Proxy

WebRTC, the way pages make calls, sends no UDP, which no proxy carries.
QUIC, the protocol under HTTP/3 and WebTransport, is off. Both hold on
Linux too.

### This Computer's Ports

Only the ports the agent names as `localhost:<port>` skip the proxy. A
request to any other port of the computer goes to the proxy, which
refuses it, as it refuses a link-local address such as a cloud's
metadata service.

### Proxy's Password

The proxy listens on the computer's loopback, where any program of the
computer reaches it. It carries a request only with the run's password.
Chromium takes no password on its command line, so the tool gives it over
DevTools each time the proxy asks. A request a page makes never sees it.

### Profile and Keychain

The profile is in the agent's data folder, which no harness reaches.
Chromium runs with `--use-mock-keychain` and `--password-store=basic`.
The browser therefore never asks the keychain, the macOS store of your
passwords, and keeps the key to its cookies in its profile.

### Environment Kept Small

Chromium and its proxy get only `PATH` and `HOME`. The tool's other
variables, whatever started it, stay with the tool.

## What macOS Gives Up

The Mac's browser trades the second wall for running at all.

### One Wall Instead of Two

On Linux a page that broke into Chromium would still be in Link's
sandbox. On a Mac the page must break two things, a renderer and then
Chromium's sandbox, and then the page is Chromium's browser process. That
process runs as you, so it reads and writes what you can. It reaches
your files, the agent's other folders, and Link's settings, the network
and this computer's ports directly, and your keychain as you.

### Keep Chromium Current

Chromium's own sandbox is then the only wall, so the version matters
more. The browser refuses a Chromium older than its floor, and an
up-to-date Chrome or Chromium keeps the holes known since closed.

### Proxy by Agreement

On Linux nothing in the sandbox reaches the network but through the
proxy. On a Mac Chromium uses the proxy because its flags say to, and
nothing below Chromium holds it there. The flags hold for every page,
so the limit matters only once Chromium itself is broken.

### No Route on a Mac

An agent whose traffic leaves through a route, such as an exit on
another machine, has no browser on a Mac. Only Link's sandbox keeps a
program to a route, so the browser refuses to start rather than leave
another way. [Troubleshooting](troubleshooting.md#cant-be-kept-to-a-route)
says what to do.

### Files Outside the Profile

Chromium writes a few files outside its profile on a Mac, such as the
socket that keeps one browser per profile, in the temporary folder macOS
gives each user.
