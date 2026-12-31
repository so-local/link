# Signers

**A signer is what signs a bundle, with a secret that stays on the machine that signs.** Every machine that installs the bundle trusts a line from the signer.
Name a signer of your own, and the module makes it the first time. The
module keeps the signer in Link Safe, where no run reaches it.

```sh
lnk bundle create devbox --signer dev
```

## Make a Signer

`lnk bundle signer create` makes a signer of your own before any bundle
names it. Use it for a source whose `scripts/release/staging-signers` must
name the signer's line first. It refuses a signer you already keep. For
Local Link's own signers it makes the ML-DSA-65 half alone.

```sh
lnk bundle signer create my-staging
```

## Where Signers Are Kept

Each signer has a folder of its own, `~/.lnk/safe/bundles/signers/<name>/`.
The folder holds `secret`, which only you read, and `signers`, the signer's
one allowed-signers line, written last. A signer is kept once its line is
written. A run interrupted before then starts again from the start and
replaces the secret. A machine trusts the signer by that line, such as in a
server's own `release-signers` file. `lnk bundle signer show` prints a
signer's folder, its file and its line, and `--json` gives them to another
program. A signer never made is an error that names the command that makes
it.

```sh
lnk bundle signer show my-staging --json
```

### Two Signatures

A signer signs a bundle's `SHA256SUMS` twice. Ed25519 makes
`SHA256SUMS.sig`, and ML-DSA-65 makes `SHA256SUMS.ml-dsa.sig`. ML-DSA-65
is the post-quantum signature NIST standardized as FIPS 204, so a forged
bundle needs both keys broken.

#### Each Signer's ML-DSA-65 Half

The signer's folder holds its ML-DSA-65 half beside the rest:
`ml-dsa-secret`, which only you read, and `ml-dsa`, its one line
(`ml-dsa-65 <key> <name>`). A `lnk` compiled to trust a signer requires
both signatures. A signer kept from before it had an ML-DSA-65 half gets
one the next time a bundle names it.

#### Signer Given by Variable

A signer given by `--signing-secret-variable` is kept nowhere, so its
ML-DSA-65 half is given too, as `--ml-dsa-secret`. The bundle trusts both
halves given, each line made from its secret's public half.

## Use Local Link's Signers

`link` and `staging` are Local Link's own signers. Their lines are in the
public source's `scripts/release/`: `link-signers` and `link-ml-dsa`, and
`staging-signers` and `staging-ml-dsa`. Their secrets aren't made here: a
maintainer who holds one keeps it in its folder, and CI writes each from
the signing environment's secrets for one run. Named without its secret, one of them
leaves the bundle unsigned, a part compiled to trust it, which [the job
holding the secret seals](../README.md#seal-parts-built-elsewhere).

### Local Link's ML-DSA-65 Halves

`lnk bundle signer create link` makes Link's ML-DSA-65 half alone, in its
folder here, and prints its line. `lnk bundle signer create staging`
does the same for the staging signer.

### Moving Link's Signer to `link`

Local Link's approved signing secret belongs in the named `link` folder. A
maintainer whose approved secret is kept under `release` can move that
folder to `link`. `--signer release` names a custom signer. It does not
select Local Link's committed signer declaration.

```sh
mv ~/.lnk/safe/bundles/signers/release ~/.lnk/safe/bundles/signers/link
```
