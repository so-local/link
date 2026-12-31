# Troubleshooting

What to do when `lnk cloud` refuses to connect an account or can't find one. Start by listing what you have connected, then use the symptom below to choose the next check.

```sh
lnk cloud list
```

## Names and Kinds

These refusals come from what `connect` was given to name an account or a cloud.

### "isn't a kind of cloud Link has an adapter for"

The first word after `connect` was not a cloud. Most often it is an account's name given where the kind goes. The message names the kinds Link has and the command that calls an account by that name, so run it with the kind you meant. [Account Names Given as a Kind](README.md#account-names-given-as-a-kind) explains the refusal.

```sh
lnk cloud connect aws --name aws-work
```

### "isn't a cloud: lowercase letters and dashes"

The kind has a capital, a digit, or another character a cloud's adapter program can't be named with. A kind is lowercase letters and dashes, as in `aws` and `gcp`. Type the kind again, and use `--name` for any name you want to choose.

### "can't be a name: lowercase letters, digits and dashes, starting with a letter"

An account's name is also the name of its buckets and machines, so it is short and plain: at most 30 characters, no trailing dash. Capitals, underscores, and spaces are converted for you. Pick a name that fits and connect again.

```sh
lnk cloud connect gcp --name gcp-ci
```

### "is the name of a cloud's own account"

A cloud's own name, such as `aws` or `gcp`, belongs to the account of that kind. An account of another kind can't take it. Name the account something else with `--name`.

## Google Cloud

These refusals come from signing in to Google Cloud.

### Credential File and Service Account Together

Link prints "An account is a credential file or this machine's service account, never both." `--credential-file` and `--machine` each name a way to sign in to Google Cloud, and a call may name only one. Drop the flag you don't mean.

```sh
lnk cloud connect gcp --machine
lnk cloud connect gcp --credential-file key.json
```

### "Signing in to Google Cloud needs a terminal."

Signing in to Google Cloud with gcloud opens a page to approve it and reads its code back from a terminal, so a script or another program can't do it. Connect a service account by its key, or, on a Compute Engine machine, the account the machine runs as.

```sh
lnk cloud connect gcp --credential-file key.json
lnk cloud connect gcp --machine
```

### "This machine has no service account attached."

`--machine` found Google's metadata server but no service account on the machine. Attach one to the machine in Google Cloud, then connect again. A message that says the machine has no Google metadata server means it isn't a Compute Engine machine, so use a credential file instead.

### "Google Cloud refused the project"

The project doesn't exist, or the account can't use it. The message ends with Google Cloud's own reason. Connect again with a project the account may use.

```sh
lnk cloud connect gcp --project my-project
```

## Saved Accounts

These refusals come from the accounts Link has saved or discovered.

### "No cloud account is named"

`show` or `disconnect` got a name that is not in your list. The name is the account's name, not its kind, so an account connected with `--name aws-work` is `aws-work`. List your accounts, then use a name from the list.

```sh
lnk cloud list
lnk cloud show aws-work
```

### AWS Access Key Needed

Link prints "A key id and a secret are needed." AWS had no login to use, so `connect` needs an access key from the AWS console's access-management page. Give the key's ID with `--key-id`, and enter its secret when asked. Signing in with `aws configure` first lets Link use that login instead.

```sh
lnk cloud connect aws --key-id AKIAEXAMPLE
```

### Discovered Account Conflicts

Link prints "a discovered account conflicts". A module exposed an account from a sign-in it holds, and a saved account of the same name is of another kind or identity. Disconnect or rename the saved account, then run the command again. [Accounts from a Sign-in](README.md#accounts-from-a-sign-in) explains discovery.

```sh
lnk cloud disconnect aws-work
```

### "What the adapter for aws kept for the account is still there."

`disconnect` forgot the account, and its adapter could not remove what it kept, such as a credential file. Nothing in the cloud was deleted. Read the reason printed beside the warning, then delete that file yourself if it matters.
