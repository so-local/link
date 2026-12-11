# Browser Guide

Use Browser to book, fill in, and check pages that need a real browser, and to test your own sites. Each use case below starts from [Browser](README.md), which explains how the tool works.

## Book or Fill In a Form

You want a table for two, a form filled, or a booking checked, and the site needs scripts and clicks. Personal Assistant, the readymade agent that comes with Browser on, does this out of the box. Ask it:

> "Find me a table for two at Tasca do Chico on Friday, and show me a screenshot before booking."

The agent [opens and reads the page](README.md#browser-functions), works it by the [numbers a read gives](README.md#read-by-numbers), and takes a [`screenshot`](functions.md#screenshot) for you. Browser's grants add no booking confirmation of their own, and Personal Assistant [asks before it books](../../../../../../../../agents/docs/agents/readymade/personal-assistant.md#browser), so put any other approval step in the request. For the best result, name the site and the last step the agent may take. Ask the agent to read the page again after any change, since [the numbers belong to the last read](README.md#read-by-numbers). A drop-down takes [`select`](functions.md#select), and a menu that opens on hover takes [`hover`](functions.md#hover).

## Reach a Site Behind a Sign-In

You want your agent to use an account, such as a dashboard or a booking site, across many sessions. Ask:

> "Sign in to the supplier portal and download nothing, just tell me the status of order 4412."

The browser keeps [cookies and sign-ins in its profile](README.md#what-browser-keeps), and a conversation answering you, the owner, opens in that profile, so a sign-in lasts from one session to the next. The agent signs in by typing the password, which [passes through the model](README.md#signing-in), so use an account you would hand the agent, or one with a separate token. Keep the agent to yourself for this use case, since [a shared agent uses no sign-ins](README.md#why-a-shared-agent-has-no-sign-ins). Grant only the hosts the sign-in needs through the [agent's internet hosts](README.md#internet-hosts), so a page can't send the agent anywhere else.

## Check a Site on Your Machine

You build a site and want your agent to click through it as a visitor does. Start the site, grant its port as [a page on your network](README.md#open-a-page-on-your-network), and ask:

> "Open localhost:3000, try the sign-up form with a bad email, and tell me what the page says."

The agent works the page, reads the error text, and takes a screenshot of the layout. A site on another machine of your network takes a host grant in place of a port. To get the most out of the check, ask for one flow at a time, and ask for a screenshot where the layout matters, since a read gives the text and a [screenshot](functions.md#screenshot) gives the look.

## Run Browser on a Box

You want an agent on a cloud box, such as `gcp-1`, to browse around the clock. The box needs a Chromium-based browser, and [on Ubuntu that means Google Chrome's Debian package](README.md#browser-on-ubuntu-and-boxes), since Ubuntu's Chromium snap can't start inside the browser's sandbox. Once the browser is installed, add Browser to the agent on the box as usual and ask for the job, such as a daily page check. [Browser's limits](README.md#browser-limits) apply there too, and a page unused for 30 minutes closes. When the browser doesn't start, [Troubleshooting](troubleshooting.md#the-browser-didnt-start) names the denied resource.

## Drive a Page from a Script

You want a script or a scheduled job to open a page and read it without a conversation. The [terminal actions](README.md#terminal-actions) of `lnk agent browser` run the same calls against the running agent, each with a `thread` that names the page to work. A script writes a request file with `"thread"` and the call's arguments, runs the action with `--request`, and reads the answer, with `--json` for a program. Use one thread per job so each job keeps a page of its own.
