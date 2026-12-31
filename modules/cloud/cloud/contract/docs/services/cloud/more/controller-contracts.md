# Cloud Controller Contracts

**A controller can record each machine before creating one, so none is lost in a crash.** Account details reach
the cloud adapter through protected subprocess input.
The commands themselves are on [Cloud Adapters](adapters.md).

## Durable launch intent

A controller can set `LNK_RESOURCE_JOURNAL` to a private JSONL file. Before
`call(kind, "launch", request)` invokes the adapter, the contract locks, appends
and syncs an intent of only the adapter kind, account name, place, logical name,
generated installation ID and owner, never credentials or cloud-init. Failure to
preserve it refuses launch. A lost response keeps its intent, evidence of a
possible allocation rather than success. Each line names its schema
(`link_files::saved::line`), read by `ownership::parse_launch`.

### Reconciliation

Match a provider's `lnk-machine` tag or label to that generated ID, with the
same account, place, owner and logical name. Preserve every preexisting native
identity and every foreign or concurrent resource; neither names nor discovery
into a local registry establish ownership. Verify removal against the native
inventory and retain unreadable inventory or failed removal as unknown.

### Capability discovery

`lnk-box resource-journal-schema` is reserved program plumbing. With
those exact arguments it returns the typed schema version, currently 1, without
sign-in or allocation. It stays out of human help. A caller requiring the journal
checks this response before starting paid work; ordinary successful help from an
older binary does not establish support.

### Disposable job identities

An adapter advertising `job_identities: true` also journals a self-removing VM's
service account and exact conditional provider grant. Before any permission change it
syncs `JobEvent::Intent` to `job-identities.jsonl` beside the machine journal:
account, project, zone, installation ID, nonce, email, binding and the preexisting
role, account and binding, with no credential. The account's `uniqueId` is
synced before its grant; a lost response is recovered by the nonce in its
description, never its email. Lines name their schema (`job::parse`).

### Shared job role

Google Cloud's ordinary shared `lnkBoxEnd` role must already exist and grant
only `compute.instances.delete`. Journaled jobs refuse a missing or malformed
role and preserve its snapshot; they never create or delete that shared role.
Cleanup removes only a proven new service account and its exact conditional
member binding, preserving other members, conditions and native identities.

### Shared firewall rules

Google Cloud's two firewall rules for boxes tagged `lnk-box`, `lnk-box-deny`
and `lnk-box-ssh`, must also exist already: journaled jobs never make
them, and no launch or cleanup deletes them. `ownership/firewall.toml` declares them, with their actions,
sources and priorities, for the adapter and a project's setup alike
(`link_cloud_contract::ownership::firewall`).
An older capability response without the flag does not provide this guarantee.

## Connected context transfer

`lnk-cloud account-input-schema` reports version 1 for protected connected
account transfer. With exactly `account-input`, it reads a versioned
`{version, account}` on stdin and validates the account identity before saving it
through the ordinary private account/Keychain writer. It preserves every typed
profile, project, zone, credential-file selector and guarded credential; it does
not repeat sign-in with a context's defaults. Existing named accounts are never
replaced. The acknowledgement names only version, account name and adapter kind.

### Credential boundary

The input and `cloud env` output contain credentials: transfer them only between
controlled processes, outside command capture, with no credential in arguments.
Malformed input and storage errors return a generic refusal, without rendering
the raw input or its parser errors. A caller checks the versioned capability
before sending any credential-bearing input. These reserved arguments stay out
of human menus.
