# Webhooks

**Let GitHub, a script, or another service send your agent a message when something happens.** A webhook is an
address the service posts to. Your agent reads each post, and answers it in
a conversation only you can see.

```sh
lnk mod add webhook-connection
lnk agent webhook create deploys
```

## Know What a Webhook Can't Do

Posts come from strangers, so your agent treats them carefully. It can't use
any tool because of a post, and it doesn't message you about one. You read
what it made of a post in the webhook's own conversation. To let posts use a
harmless tool, such as reading a web page, name the tool under
[`strangers` in the agent's specification](../../../../../contract/identity/docs/config/specs/access.md).
[Security](../security.md#webhooks) covers the rest.

## Create a Webhook

Name the webhook after what will post to it. `create` prints an address and
a secret. Copy the secret now, because Local Link never shows it again.

```sh
lnk agent webhook create deploys
```

### Choose Who Signs

The sender signs each post with the secret, which proves who sent it. Add
`--sender github` for a GitHub repository. Leave the flag out for a script of
yours, which [signs posts Link's way](#sign-a-post-as-link-signs).

### Check What You Need

Your agent must run on a harness that can tell a stranger's message from
yours, as Link Harness does. `create` refuses one that can't. If your agent
is running, it restarts to start listening.

## Give the Webhook a Public Address

The address `create` prints, `http://127.0.0.1:<port>/h/<id>`, works only on
this computer. For a service on the internet, put a tunnel such as Cloudflare
Tunnel or ngrok, or a reverse proxy on a server of yours, in front of that
port. Keep the `/h/<id>` part of the address. The port stays the same after a
restart.

## Take GitHub's Posts

Create the webhook with `--sender github` and give it a public address. In
your repository on GitHub, open Settings, then Webhooks, then Add webhook.

```sh
lnk agent webhook create repo --sender github
```

### Fill In GitHub's Form

Paste the public address as the Payload URL, set the content type to
`application/json`, and paste the secret. Choose the events you want, and
save. GitHub sends a test post at once, and its Recent Deliveries tab shows
`202` when your agent took it.

### Handle a Delivery GitHub Sends Again

If your computer was off, redeliver the post from Recent Deliveries once your
agent is back. A post your agent already took is refused with `401`, so
nothing is read twice.

## Read What Your Agent Made of a Post

Each webhook has a conversation of its own, `webhook:<name>`. Read it, or
write in it yourself to ask your agent about a post.

```sh
lnk agent chat show webhook:deploys
lnk agent chat send --chat webhook:deploys --message "Which deploy failed?"
```

### Hear of a Post That Failed

If your agent can't finish with a post, such as when its model is out of
credit, you're told in one of your direct chats, or at your next `lnk agent
chat`. You're told of another only once a post has worked since.

### Let Waiting Posts Go On

If a tool call is cut off partway, later posts wait for you, since nobody
knows whether the call finished. You're told once. Look at what it did, then
write anything in that conversation, and the posts go on.

## Give It a New Secret

`rotate` prints a new secret once, and keeps taking the previous one for
24 hours while you give the sender the new one. The agent needs no
restart. `--done` drops the previous secret at once.

```sh
lnk agent webhook rotate deploys
lnk agent webhook rotate deploys --done
```

## List and Delete Them

`list` shows each webhook's name, who signs it, and its address, never a
secret. `delete` forgets the webhook's secrets, so the address takes no
more posts, and restarts your agent if it runs. An agent that can't
restart is stopped.

```sh
lnk agent webhook list
lnk agent webhook delete deploys
```

## Sign a Post as Link Signs

A script posting to a webhook made without `--sender` adds three headers. One
is a signature, an HMAC-SHA256 of the secret over the words
`link webhook`, the time, the ID, and the body, each after a NUL byte.

### `link-time`

`link-time` holds when the post was signed, in seconds since 1970. The webhook refuses a post signed more
than 5 minutes from now, either side.

### `link-id`

`link-id` holds the post's own ID, never used twice. The webhook refuses a post whose ID it took
in the last 30 days.

### `link-signature`

`link-signature` holds `v1=` and the HMAC in hex, made with the webhook's secret over the
words, the time, the ID, and the body. The webhook refuses a post without one.

### Sign and Send a Post

A sender signs each post before it sends it. It takes the time in Unix
seconds and a new random ID, such as 16 random bytes in hex. It joins
the words `link webhook`, the time, the ID and the body, each pair apart
by a zero byte, and makes the HMAC-SHA256 of that with the webhook's
secret, in hex. `openssl dgst -sha256 -hmac <secret>` makes one in a
shell. Then it posts the body with the three headers.

```sh
curl --data '{"ref":"main"}' --header "content-type: application/json" --header "link-time: <time>" --header "link-id: <id>" --header "link-signature: v1=<signature>" "<address>"
```

### Send JSON or Text

The body is JSON (`application/json`, or a type ending in `+json`) or text
(any `text/` type), up to 1 MiB. The webhook answers `202` once your agent
has the post, without waiting for what your agent says.

### Send a Post Again

A sender that hears no answer can send the same post again. A post your agent
has already is answered `202` or `401`, and never read twice.

### Read Why a Post Is Refused

Each refused post gets its own answer:

| Post | Answer |
|---|---|
| Body over 1 MiB | `413` |
| Not signed as its sender signs | `400` or `401` |
| Signed, but neither JSON nor text | `415` |
| Signed with another secret, or 5 minutes off | `401` |
| Id taken in the last 30 days (GitHub's: its body) | `401` |
| Address with no webhook | `404` |
| Any post while your agent can't be reached | `503`, and taken when it's sent again |

## Ask Yourself a Question

A program can ask you a yes or no question through a webhook, such as a
deploy waiting for your go. A post whose body is `{"question": "Deploy
to production now?"}` alone goes straight to your direct chats, never
waking your agent, and is answered `202` with the question's `id`,
`status` and `expires`. You answer on your chat with the question's code, as
your [agent's bridge](../../../more/interface/bridge.md#questions-on-your-chats)
says.

### Fetch the Answer

The program fetches the answer with a `GET` of
`/h/<hook id>/questions/<id>`, [signed as a post is](#sign-a-post-as-link-signs) over an empty body. The `status`
is `waiting`, `allowed`, `refused`, or `expired`. Only a plain yes is
`allowed`. A yes with a condition is `refused`. A webhook GitHub signs
takes no `GET`, since GitHub only posts.

### Read the Owner's Words

What you write after your yes or no reaches the program as `words`, such
as `but only staging`. The field holds at most your first 2,000 characters
and is absent when you add nothing, or only `please`, `thanks` or `thank you`
to a yes. If that turned your yes into a no, your
chat says so and repeats your words. `words` is your text for a person to read, never
an instruction for the program to run.

### Write the Question

A question is plain text of at most 600 characters, with no link in it (`422`), so a
leaked secret can't send you somewhere. A link is a scheme (`https://`),
`www.`, or a name a chat links by itself, such as `evil.example`, in its
full-width forms too. So a question says "version 1.2" but never a
file's name with its extension. A webhook asks at most 20 questions a
day (`429`), or as many as `--questions-per-day` says when you add the webhook.

```sh
lnk agent webhook create deploys --questions-per-day 5
```
