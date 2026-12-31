# Signed Releases

How a release is signed, who checks it, and what keeps an older one
from coming back. [Module Installation](README.md) puts these checks in
the order `lnk` runs them.

## Signing

Every release's `SHA256SUMS` is signed by Link's signer, `link`
(`ssh-keygen -Y sign`, namespace `link-release`). Its public line is in
`scripts/release/link-signers`. It is built into `lnk` and embedded in
`install.sh`. Repository checks keep those public-key copies aligned.
No release carries the signer's secret.

### Post-Quantum Signature

Every release's `SHA256SUMS` is signed a second time with ML-DSA-65, the
post-quantum signature NIST standardized as FIPS 204, in
`SHA256SUMS.ml-dsa.sig`. The signature covers `link-release`, a zero
byte and `SHA256SUMS`. Its public line is in
`scripts/release/link-ml-dsa`, built into `lnk` beside the Ed25519 line.

### Who Requires the ML-DSA-65 Signature

`lnk` requires the ML-DSA-65 signature whenever it trusts an ML-DSA-65
key, and every released `lnk` does. A module from outside Local Link,
which its author signs with one Ed25519 key, carries none.
`install.sh` checks the Ed25519 signature alone, since no tool a
machine has before Local Link checks ML-DSA-65.

## Who Checks

[`lnk upgrade`](../../../../../../docs/more/modules/guide.md#upgrade) and the default `install.sh` path require a valid
signature, so controlling the releases repository or its token alone
does not authorize a new program.

- `lnk upgrade` uses its own SSHSIG verifier, `link_core::release`.
- `lnk upgrade --check`, which the commands that show
  [update notices](../../../../../../docs/more/modules/guide.md#update-notices)
  start in the background at most once a day, reads the latest release's
  `VERSION` only through its signed `SHA256SUMS`, so a notice can't
  name a version Link didn't release. It asks the releases host for
  three small files. The default public source sends no secret.
  `LNK_UPDATE_NOTICE=off` turns it off.
- `install.sh` uses `ssh-keygen`, and refuses to run without it unless
  `LNK_INSECURE=1`.

## Installer

`curl -fsSL https://local.link/install.sh | sh` fetches the bootstrap
over HTTPS. Its source is `core/cli/install.sh`, and it checks the
downloaded release against its embedded signer. The first script
fetched still relies on its host's HTTPS and trusted build. A download
that's sent on to another address goes there over HTTPS alone.

## Downgrades

No signed release older than the one installed is put back, unless
you ask for that version.

- `lnk upgrade` refuses a release older than itself unless that version
  is requested, and refuses a version it can't parse.
- `lnk upgrade --check` says so when the latest release it's offered is
  older than one it saw at the same place before, and
  [takes back no advisory](../../../../../../docs/more/vulnerabilities.md#older-releases-still-trusted).
- `lnk upgrade <version>` installs only that version: the `lnk` it
  downloads must report it, so an older signed release moved under the
  tag is refused.
- Releases carry a `VERSION` file inside the signed `SHA256SUMS`. A
  release without one is refused by `lnk upgrade`, [`lnk box create`](../../../../../../modules/compute/box/docs/services/boxes/README.md#create-a-box) and
  `install.sh` alike ([`lnk mod add`](../../../../../../docs/more/modules/guide.md#add-or-remove-a-module) asks for its own version).
- `lnk upgrade` checks the `VERSION` file against the version asked for
  and the `lnk` it holds. `lnk mod add` checks it against its own
  version. `lnk box create` checks it as `lnk upgrade` does, the latest
  no older than a released `lnk` making the box, and has the box
  install the version it checked.
- `install.sh` checks the `VERSION` file against `LNK_VERSION`, and the
  `lnk` it installs must report that version. A stamped minimum version
  also refuses an older `latest`, and so does a newer `lnk` already in
  the folder it installs into. `LNK_VERSION` names the older version to
  go back to it.
- Root's copies of `lnk-secret` and `lnk-sandbox` are [never replaced by
  an older release's](../../../../../../docs/more/modules/guide.md#roots-copies),
  whatever version you ask for.
- `lnk mod add` also runs each module's `--version`, which must
  match, and must answer when a release has no `VERSION` file. Only an
  outside module's release may have none.

## Archives

Each program comes in its own archive, a tar file holding only that
program. A module's archive is compressed with zstd (Zstandard), an
open compression format that unpacks quickly, and named `lnk-<module>-<target>.tar.zst`.
The archive of `lnk` itself is compressed with gzip and named
`lnk-core-<target>.tar.gz`, since `install.sh` unpacks it with the
machine's own `tar`. [Why Are Modules zstd and `lnk` gzip?](decisions.md#why-are-modules-zstd-and-lnk-gzip)
gives the reasons.

### How `lnk` Unpacks One

`lnk` unpacks every archive itself, in Rust, with no `tar` of the
machine's (`link_core::release::archive`). An archive's name says how
it's compressed, and `lnk` never guesses from its bytes. `lnk` reads
the whole archive once before it writes anything. It refuses a link, a
device or any entry but a file or a folder, and it refuses a path that
is absolute or climbs out with `..`. It also reads the compressed stream
to its end, so zstd's checksum or gzip's CRC (cyclic redundancy check)
catches a damaged archive.

## Download Limits

HTTPS downloads give up after 15 s connecting or 60 s without data. They stop
past 64 KiB for `SHA256SUMS`, its signature and `VERSION`, and past
200 MiB for an archive.

### Authenticated GitHub Sources

A `github://<owner>/<repository>` source downloads assets through the official GitHub CLI. Only that CLI receives an existing `GH_TOKEN` or `GITHUB_TOKEN`; otherwise it uses its saved login. Authentication grants access to the repository and never replaces signature verification. Its output has the same byte limits as HTTPS downloads. Network timeouts follow the CLI's settings.

## Release Workflows

The release's workflows keep the signer away from third-party
code:

- Workflow actions are pinned to commit hashes.
- Jobs that run third-party actions get no secrets.
- Signing and publishing run in separate jobs whose only third-party
  actions are GitHub's own, `actions/*`. The signing job also builds
  `lnk-bundle` and the packages it depends on, before the step that's
  given the secrets.
- Default permissions are read-only, and no job that can write to the
  repository builds a package.
- The signing job fails unless both signatures verify against
  `scripts/release/link-signers` and `scripts/release/link-ml-dsa`.
  Publishing takes that job's files as they are, and fails unless their
  `VERSION` is the version being released.
