#!/usr/bin/env bash
# Set the public workspace's version and update its one lockfile offline.
# All public members inherit this version. Called by releases and staging builds.
#   scripts/release/set-version.sh <workspace> <version> [further workspace...]
# <workspace> is the public workspace's folder (. from it); each further
# workspace, Cargo's or npm's, is a folder of its own, from where it's run.
set -euo pipefail
root=$1
version=$2
shift 2
# A version lnk reads (link_core::Version): numbers, then perhaps
# a prerelease of letters, digits, dots and dashes.
grep -qE '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$' <<< "$version" || {
    echo "set-version: $version isn't a version: 0.0.1, or 0.0.1-staging.202610131900" >&2
    exit 1
}
# A workspace's first version line, its [workspace.package] one, which
# every package inherits.
set_version() {
    awk -v version="$version" '
        !done && /^version = "[^"]*"$/ { print "version = \"" version "\""; done = 1; next }
        { print }
    ' "$1" >"$1.new"
    mv "$1.new" "$1"
}
# The workspace owns every public package's version and its one lock.
manifest=$root/Cargo.toml
[ -f "$manifest" ] || { echo "set-version: no $manifest" >&2; exit 1; }
set_version "$manifest"
(cd "$root" && cargo update --workspace --offline --quiet) || {
    echo "set-version: the public lock file cannot be updated offline; run cargo fetch first" >&2
    exit 1
}
# Each further workspace takes the same version. A Cargo one does since lnk
# embeds a component only at its own version, and refreshes its lock for its
# path dependencies. An npm one's own packages do, in its lock too, and what
# it installs keeps its versions. Public-only callers name `web`.
for workspace in "$@"; do
    if [ -f "$workspace/Cargo.toml" ]; then
        set_version "$workspace/Cargo.toml"
        (cd "$workspace" && cargo update --workspace --offline --quiet)
    elif [ -f "$workspace/package.json" ]; then
        while IFS= read -r file; do
            # `$version` is jq's, given by --arg.
            # shellcheck disable=SC2016
            case $file in
                */package-lock.json) filter='.version = $version | .packages |= with_entries(
                    if (.key | contains("node_modules") | not) and .value.version
                    then .value.version = $version else . end)' ;;
                *) filter='.version = $version' ;;
            esac
            jq --arg version "$version" "$filter" "$file" >"$file.new"
            cat "$file.new" >"$file"
            rm "$file.new"
        done < <(git ls-files --full-name -- "$workspace/package.json" "$workspace/**/package.json" "$workspace/package-lock.json" \
            | sed "s|^|$(git rev-parse --show-toplevel)/|")
    else
        echo "set-version: no $workspace/Cargo.toml or package.json" >&2
        exit 1
    fi
done
