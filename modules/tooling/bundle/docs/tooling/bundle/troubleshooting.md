# Bundle Troubleshooting

Bundle builds run Cargo, Git, and the signer's tools, so a failure names the step that stopped. Each section below quotes what Link prints, the cause, and the fix.

## Build Problems

A build runs Cargo for each target, so the first lines of a failure often come from Cargo.

### Folder Isn't a Cargo Workspace

Link prints "isn't a Cargo workspace: `lnk bundle create` builds from the root of Link's public source". The command ran outside the source's root. Run it from that folder, or name the root with `--source`. See [From Another Folder](README.md#from-another-folder).

```sh
lnk bundle create devbox --source link-public
```

### Program Is Built Twice

Link prints "is built by both" two workspaces, "a bundle holds one". Two `--source` workspaces build a program of one name. Drop one source, or choose programs with `--program`. See [Choose the Programs](README.md#choose-the-programs).

### Target Isn't Built

Link prints "isn't a target a bundle builds". Only the four release targets and `host` are accepted. Use one of them. See [Choose the Targets](README.md#choose-the-targets).

```sh
lnk bundle create --target x86_64-unknown-linux-musl --signer dev
```

### Build for Another Machine Failed

Link prints "building `lnk` for x86_64-unknown-linux-musl failed: building for another machine's target needs cargo zigbuild". Install the two tools it names, `ziglang` with `pip` and `cargo-zigbuild` with `cargo install`, then build again. The messages above it are Cargo's. See [Before You Begin](README.md#before-you-begin).


### Second Build Is Refused

A second build in one checkout is refused while the first holds `bundle/source.lock`. Wait for the first build to end, then run yours. See [Find the Build Worktree](README.md#find-the-build-worktree).

### Parts Hold No Programs

Link prints "the parts hold no programs" when `--from` finds nothing to seal. Point `--from` at folders an earlier `lnk bundle create` wrote. See [Seal Parts Built Elsewhere](README.md#seal-parts-built-elsewhere).

## Signer Problems

A signer lives in Link Safe, and each stage of a build limits which signer may sign it.

### No Signer Is Kept

Link prints "no signer test is kept in" the folder, "`lnk bundle signer create test` makes it". The name you gave `--signer` has no folder in Link Safe. Make the signer, then build. See [Make a Signer](signers/README.md#make-a-signer).

```sh
lnk bundle signer create test
lnk bundle create devbox --signer test
```

### Signer Is Kept Already

Link prints "a signer test is kept already" with its folder, or "test's ML-DSA half is kept already" for `link` and `staging`. Creation never replaces a signer. Show the one you have, or choose another name.

```sh
lnk bundle signer show test
```

### Signer Has No ML-DSA Line

Link prints "signer test has no one ML-DSA line: `lnk bundle signer create test` makes its ML-DSA half". The signer's folder lacks its post-quantum half. Run the command it names. See [Two Signatures](signers/README.md#two-signatures).

```sh
lnk bundle signer create link
```

### Build Is Signed by the Wrong Signer

Link prints "a dev build is signed by a signer of your own, never Link's or the staging signer", "a staging build is signed by the staging signer", or "a prod build is never signed by the staging signer". The stage limits who signs. Pick the signer its stage allows. See [Choose Its Stage](README.md#choose-its-stage).

```sh
lnk bundle create devbox --signer dev
```

### Secret Can't Be Read

Link refuses a secret `ssh-keygen` can't read and says what is wrong with it, such as empty, a public line, Windows line endings, or lost line breaks. It also prints "the ML-DSA secret" with its path "holds no ML-DSA-65 seed" for a wrong ML-DSA file. Pass the right file with `--signing-secret` or `--ml-dsa-secret`. See [Unreadable Secrets](README.md#unreadable-secrets).

## Check Problems

Checking a bundle finds it by folder, by name, or by version.

### No Bundle Is Kept

Link prints "no bundle devbox is kept here: `lnk bundle create devbox` makes it". `lnk bundle show` found no built bundle of that name in `~/.lnk/data/bundles`, and no folder of that name. Build it first, or give the folder's path.

```sh
lnk bundle list
lnk bundle create devbox
```

### Bundle Holds More Than One Version

Link prints "holds more than one version: name its download/v<version> folder". A bundle folder kept more than one release. Name the version's folder, or the version, to the show command.
