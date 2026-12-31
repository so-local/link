# Staging Releases

**A staging release lets anyone try the next version of Local Link before production.** Staging holds the same programs, and nobody gets one without asking.

## Switch Between Production, Staging, and Dev

Paste the block for the build you want, whichever of the others you have now. Production, staging, and dev share your agents, settings, and files, so each block removes only the programs, keeps all your data, and starts every agent on the new build. If a line fails, the lines after it don't run, so fix what it says and paste the block again. On Linux, it may ask for your password.

### Go to Staging

Production and dev both move to the newest staging release with this block, and an older staging release moves up with it too. It needs Git, and it checks that the release can be downloaded before it removes anything.

```sh
STAGING=$(git ls-remote --tags --refs --sort=version:refname https://github.com/so-local/link 'v*-staging.*' | tail -n 1 | sed 's|.*/v||') &&
curl -fsSLo /dev/null "https://github.com/so-local/link/releases/download/v$STAGING/install.sh" &&
if command -v lnk > /dev/null; then lnk uninstall --yes --keep agents,buckets,clouds,drive,environments,files-in-use,measures,rest,runtimes,secrets,services-off; fi &&
curl -fsSL "https://github.com/so-local/link/releases/download/v$STAGING/install.sh" | sh &&
export PATH="$HOME/.lnk/exec/bin:$PATH" &&
lnk up agents &&
lnk --version &&
lnk agent start --all
```

### Go to Production

Staging and dev both move to the latest production release with this block. It checks that the installer can be downloaded before it removes anything.

```sh
curl -fsSLo /dev/null https://local.link/install.sh &&
if command -v lnk > /dev/null; then lnk uninstall --yes --keep agents,buckets,clouds,drive,environments,files-in-use,measures,rest,runtimes,secrets,services-off; fi &&
curl -fsSL https://local.link/install.sh | sh &&
export PATH="$HOME/.lnk/exec/bin:$PATH" &&
lnk up agents &&
lnk --version &&
lnk agent start --all
```

### Go to Dev

Production and staging both move to a build of your own [checkout](../../../../docs/more/developing/setup/README.md) with this block. Paste it in the checkout's root folder, with Rust installed. It builds `lnk` before it removes anything.

```sh
cargo build --release --locked -p link-cli --bin lnk &&
if command -v lnk > /dev/null; then lnk uninstall --yes --keep agents,buckets,clouds,drive,environments,files-in-use,measures,rest,runtimes,secrets,services-off; fi &&
sh core/cli/install.sh --source &&
export PATH="$HOME/.cargo/bin:$PATH" &&
lnk up --source . &&
lnk --version &&
lnk agent start --all
```

### Check Which Build You Have

`lnk --version` prints the version and where that `lnk` is. The blocks set PATH for the terminal they run in. For new ones, add `export PATH="$HOME/.lnk/exec/bin:$PATH"` to your shell's startup file, or `$HOME/.cargo/bin` for dev. When the wrong `lnk` answers, [Check It Worked](../../../../docs/more/developing/setup/install.md#check-it-worked) finds another copy that comes first.

```sh
lnk --version
```

### Modules You Added

The blocks install what agents need. Any other module installs again when a command needs it, and `lnk up` offers them all. Add a module from outside Local Link again [by its address](../../../../docs/more/modules/guide.md#add-or-remove-a-module).

### Files a Newer Build Changed

An older build never reads or changes a file that a newer one converted. It names the file and refuses it, so an agent may not start until you go forward again. [Going Back](../../../../docs/more/modules/guide.md#going-back) has the details.

## Tell Staging From Production

Every place that shows a version says when the build is staging. Downloaded files are the exception, because their names hold no version.

| Where | Staging | Production |
|---|---|---|
| Repository | `so-local/link` | `so-local/link-releases` |
| Release title | `Staging: lnk 0.0.1-staging.…`, a prerelease | `lnk v0.0.1` |
| Tag and download address | `v0.0.1-staging.…` | `v0.0.1` |
| `VERSION` and `lnk --version` | `0.0.1-staging.…` | `0.0.1` |
| File names | `lnk-core-aarch64-apple-darwin.tar.gz` | The same |
| Signer | The staging signer | Link's signer |

### Staging Versions

A version such as `0.0.1-staging.202612190900.g0123456789ab` holds the release it comes before, the commit's time, and the start of the commit's hash. Every module in the build has that exact version, and `lnk` refuses to run a module from another build.

### Files Keep the Same Names

The installer, `lnk upgrade`, and boxes find a file by its name, and each release keeps the names the oldest supported version asks for. The version is in the address and in the signed `VERSION` file instead. A file moved between releases fails the check against the signed `SHA256SUMS`.

### Two Repositories

Staging releases sit beside the source and the pull request they were built from. Production releases have a repository of their own, so its latest release is always one to install. A staging build remembers the repository it came from and reads its modules there, unless `LNK_RELEASES_URL` names another.

## Set Up Staging Once

A repository needs a signer, its two public lines, and its two secrets before it can build staging. The signer belongs to its maintainer rather than to the repository, so moving a repository doesn't change it.

### Make the Staging Signer

Make the signer on your own machine and keep a backup of its folder, `~/.lnk/safe/bundles/signers/link-staging/`. [Signers](../../../../modules/tooling/bundle/docs/tooling/bundle/signers/README.md) explains each file in it.

```sh
lnk bundle signer create link-staging
lnk bundle signer show link-staging
```

### Commit the Public Lines

A staging release is signed twice, so the source names two public lines. The line starting `link-release` goes in `scripts/release/staging-signers`, and the line starting `ml-dsa-65` goes in `scripts/release/staging-ml-dsa`. Both are safe to share, and a staging build can't be made until both are committed.

### Add the Secrets to GitHub

Create an environment named `bundle-staging`, limit it to the `staging` branch, and require a maintainer's approval. Set its `SIGNING_SECRET` from the signer's `secret` file and its `SIGNING_SECRET_ML_DSA` from its `ml-dsa-secret` file. A secret goes nowhere else, and never in a commit or a chat. Only the job that seals the build reads them.

## Cut a Staging Release

Merge a pull request into `staging` to build one. `staging.yml` builds the four targets, waits for approval to sign, and publishes a prerelease of `so-local/link`. A release that's out is never replaced, so a fix is a new commit and a new version.

### Test the Commit First

Clippy, the tests, and the Linux builds all run on your own machine, and each fails there sooner than on GitHub. Run them on the exact commit before merging it, as [Build and Test](../../../../docs/more/developing/guide.md) says.

### Build One Yourself

The built-in `staging` bundle is built from the selected commit in a worktree of its own, which leaves the checkout as it was. `--releases` records where its programs read their modules from.

```sh
lnk bundle create staging --signer link-staging --releases github://example/builds
```

### Promote a Staging Release

Review the published build, then open a pull request from `staging` into `main`. Production requires the same files and a published staging release of that exact commit. It rebuilds them at the production version, [signed by Link's signer](releases.md#how-a-release-is-signed).

## Who Trusts a Staging Release

A staging `lnk` trusts the staging signer and Link's signer, so it can install either kind of release. A production `lnk` trusts Link's signer alone and never installs a staging release.

### Private Repositories

A `github://<owner>/<repository>` source reads releases through GitHub's own `gh` program and its login. Install `gh` and sign in with access to the repository before running the installer. `GH_TOKEN` and `GITHUB_TOKEN` are passed only to `gh`. A public `https://` address needs no login.

### Builds From Source

A `lnk` built with Cargo is a source build, never a staging one, and installs its modules from its checkout. A build with the release profile records its commit and refuses a module from another. `lnk --version` says it's a source build, with its commit when that's known.
