#!/bin/sh
# Installs lnk, the Local Link command line.
#
#   curl -fsSL https://local.link/install.sh | sh
#
# It downloads lnk alone; afterwards, `lnk up` installs what you choose.
#
# You can change what it does with these environment variables:
#   LNK_VERSION       the version to install, such as 0.0.1 (default: the latest)
#   LNK_INSTALL_DIR   the folder lnk goes in (default: ~/.lnk/exec/bin)
#   LNK_RELEASES_URL  where the releases are (default: Local Link's public releases)
#   LNK_INSECURE=1    install even without ssh-keygen, skipping the signature check
#
# From a checkout of Local Link's source, it builds lnk with Cargo instead:
#
#   sh core/cli/install.sh --source [checkout]
#
# How it keeps you safe
# ---------------------
# A release is a folder of files: lnk for each kind of computer, a file
# called VERSION that says which version the release is, and SHA256SUMS.
#
# SHA256SUMS lists a fingerprint (a SHA-256 checksum) of every file. Change
# one byte of a file and its fingerprint changes completely.
#
# SHA256SUMS.sig is Local Link's signature on that list. Only Local Link
# holds the secret that makes the signature, and anyone can check it with
# the public half, RELEASE_SIGNERS below. A good signature proves Local
# Link wrote the list.
#
# So the script checks, in order, and installs nothing until all pass:
#   1. The signature on SHA256SUMS is Local Link's.
#   2. Every file it downloads matches its fingerprint in SHA256SUMS.
#   3. The release is the version you asked for. When you ask for the
#      latest, it's no earlier than this script (MIN_VERSION): otherwise
#      someone who took over the download page could hand you an old
#      release Local Link really did sign, one with a known security hole.
#      For the same reason it's no earlier than the lnk already installed.
#   4. The lnk it downloaded runs here, and says it's that same version.
#
# How it prints
# -------------
# It prints the way every lnk command does: each step as it goes, then the
# outcome with its mark, then what to type next. It exits as lnk does too:
# 0 when it installed lnk, 1 when something failed, 2 for a wrong command
# line, 3 when a check refused the release, and 130 for Ctrl-C.
set -eu
# What it makes is written by you alone, whatever your shell's umask (a
# group-writable ~/.lnk is one lnk refuses to read its settings through).
umask 022

# --- Settings ----------------------------------------------------------------

# The earliest release this script installs as the latest: the website, or
# a release, writes its own version here. Empty in a copy of the source.
MIN_VERSION=''

# The public half of Local Link's signing secret, as ssh-keygen reads it.
# Keep in sync with scripts/release/link-signers (a test checks).
RELEASE_SIGNERS='link-release namespaces="link-release" ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIHp9FYhACN84gXoMD6Rk86T2o/IKuGIq2AFvFwyddCCA link-release'

# Where Local Link's releases are, unless LNK_RELEASES_URL says otherwise.
RELEASES='https://github.com/so-local/link-releases/releases'

# The marks lnk prints before an outcome. A terminal gets emoji and bold
# headlines and commands; a pipe or a file gets plain marks and no bold.
if [ -t 2 ]; then
    DONE='✅' FAILED='❌' REFUSED='⛔' WARNING='⚠️ '
    BOLD=$(printf '\033[1m') UNBOLD=$(printf '\033[0m')
else
    DONE='✓' FAILED='✗' REFUSED='✗' WARNING='!'
    BOLD='' UNBOLD=''
fi

# --- The steps, in order -----------------------------------------------------

main() {
    choose_version         # which release: the latest, or LNK_VERSION
    choose_build           # which lnk: the one for this computer
    choose_folder          # where lnk goes, and that we can write there
    make_scratch_folders   # where downloads wait until they're checked
    check_signature        # check 1
    check_version          # check 3
    download_lnk           # check 2, on the file that matters
    try_lnk                # check 4
    stop_a_removed_install # what one deleted by hand still runs
    put_lnk_in_place
    say_what_next
}

# The steps share what they find in these variables:
#   version   the version asked for, such as 0.0.1, or "latest"
#   url       where this release's files are
#   os, cpu   this computer's operating system and processor
#   build     the release's name for that pair, such as x86_64-apple-darwin
#   dir       the folder lnk goes in
#   tmp       a scratch folder for downloads
#   unpacked  a scratch folder inside $dir, where lnk is tried
#   release   the version the release says it is, in its VERSION file

# Which release: LNK_VERSION's, or the latest. A version may start with v.
choose_version() {
    version=${LNK_VERSION:-latest}
    version=${version#v}
    releases=${LNK_RELEASES_URL:-$RELEASES}
    if [ "$version" = latest ]; then
        url="$releases/latest/download"
    else
        url="$releases/download/v$version"
    fi
}

# Which lnk: each release has one for each of these computers.
choose_build() {
    os=$(uname -s)
    cpu=$(uname -m)
    case "$os $cpu" in
        "Darwin arm64")   build=aarch64-apple-darwin ;;
        "Darwin x86_64")  build=x86_64-apple-darwin ;;
        "Linux x86_64")   build=x86_64-unknown-linux-musl ;;
        "Linux aarch64")  build=aarch64-unknown-linux-musl ;;
        "Linux arm64")    build=aarch64-unknown-linux-musl ;;
        *)
            report "$FAILED" "Couldn't install lnk on this computer." \
                "Local Link has no prebuilt lnk for $os $cpu."
            next "sh core/cli/install.sh --source" "build lnk from a checkout of Local Link's source"
            exit 1
            ;;
    esac
}

# Where lnk goes. lnk later installs its modules beside itself, so this
# must be a folder you can write to. We find out before downloading.
choose_folder() {
    dir=${LNK_INSTALL_DIR:-$HOME/.lnk/exec/bin}
    made=''
    if ! made=$(mkdir -p "$dir" 2>&1) || [ ! -w "$dir" ]; then
        fail "Couldn't install lnk in $(shown "$dir")." \
            "You can't write to $(shown "$dir"), where lnk would install itself and its modules.${made:+ mkdir said: $made}" \
            "Set LNK_INSTALL_DIR to a folder you own, or leave it out for ~/.lnk/exec/bin."
    fi
}

# Two scratch folders, deleted however the script ends: when it finishes,
# fails, or you press Ctrl-C (the `trap` lines). lnk is tried inside $dir,
# not in /tmp, because some computers forbid running programs from /tmp.
make_scratch_folders() {
    tmp=$(mktemp -d)
    unpacked=$(mktemp -d "$dir/.lnk-install.XXXXXX")
    trap 'rm -rf "$tmp" "$unpacked"' EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM
}

# Check 1: SHA256SUMS really is Local Link's, because the signature on it is.
check_signature() {
    if [ "$version" = latest ]; then wanted="the latest lnk"; else wanted="lnk $version"; fi
    step 1 "Downloading the fingerprints of $wanted for $build"
    download SHA256SUMS
    download SHA256SUMS.sig
    step 2 "Checking Local Link's signature"
    if command -v ssh-keygen >/dev/null 2>&1; then
        echo "$RELEASE_SIGNERS" > "$tmp/signers"
        if ! ssh-keygen -Y verify -f "$tmp/signers" -I link-release -n link-release \
                -s "$tmp/SHA256SUMS.sig" < "$tmp/SHA256SUMS" > "$tmp/verify.txt" 2>&1; then
            refuse "Local Link's signature on SHA256SUMS didn't verify: $(tail -n 1 "$tmp/verify.txt")" \
                "Checking it needs OpenSSH 8.1 or newer, which ssh -V shows."
        fi
    elif [ "${LNK_INSECURE:-}" = 1 ]; then
        report "$WARNING" "Installing without checking Local Link's signature." \
            "ssh-keygen isn't installed and LNK_INSECURE=1 is set, so only HTTPS and the fingerprints vouch for lnk."
        echo >&2
    else
        fail "Couldn't check Local Link's signature." \
            "ssh-keygen, part of OpenSSH, isn't installed." \
            "Install OpenSSH, or set LNK_INSECURE=1 to install without the check."
    fi
}

# Check 3: the release is the version you asked for, and the latest is no
# earlier than this script or than the lnk already here.
check_version() {
    step 3 "Checking which version the release is"
    if [ -z "$(fingerprint_in_list VERSION)" ]; then
        refuse "The release doesn't say which version it is (no VERSION)."
    fi
    download_and_check VERSION
    release=$(tr -d ' \t\r\n' < "$tmp/VERSION")
    release=${release#v}
    if [ "$version" != latest ] && [ "$release" != "$version" ]; then
        refuse "You asked for \"$version\", but the release under it is lnk $release."
    fi
    if [ "$version" = latest ] && [ -n "$MIN_VERSION" ] && older "$release" "$MIN_VERSION"; then
        refuse "The latest release is lnk $release, behind this installer's $MIN_VERSION." \
            "A release may be on its way: try again in a few minutes, or set LNK_VERSION."
    fi
    if [ "$version" = latest ] && [ -x "$dir/lnk" ]; then
        if ! installed=$("$dir/lnk" --version 2>"$tmp/installed.txt"); then
            report "$WARNING" "The lnk in $(shown "$dir") doesn't run, so it will be replaced." \
                "It said: $(tail -n 1 "$tmp/installed.txt")"
            echo >&2
        fi
        installed=$(echo "$installed" | head -n 1 | cut -d ' ' -f 2)
        case $installed in
            [0-9]*.[0-9]*.[0-9]*)
                if older "$release" "$installed"; then
                    refuse "The latest release is lnk $release, behind the lnk $installed in $(shown "$dir"), which stays." \
                        "To go back to it anyway, set LNK_VERSION=$release."
                fi
                ;;
        esac
    fi
}

# Check 2: lnk comes packed in a .tar.gz file, which must match its
# fingerprint. Then we unpack it into the scratch folder.
download_lnk() {
    step 4 "Downloading lnk $release"
    archive="lnk-core-$build.tar.gz"
    if [ -z "$(fingerprint_in_list "$archive")" ]; then
        fail "Couldn't install lnk on this computer." \
            "lnk $release has no build for $os $cpu ($build); a newer release may."
    fi
    download_and_check "$archive"
    tar -xzf "$tmp/$archive" -C "$unpacked"
    if [ ! -f "$unpacked/lnk" ]; then
        refuse "The release's $archive holds no lnk."
    fi
    chmod 755 "$unpacked/lnk"
}

# Check 4: the lnk runs on this computer, and says it's the release's
# version. lnk answers `lnk --version` with a line such as "lnk 0.0.1".
try_lnk() {
    step 5 "Trying lnk $release"
    if ! said=$("$unpacked/lnk" --version 2>"$tmp/version.txt"); then
        fail "Couldn't run the downloaded lnk." \
            "It didn't run in $(shown "$dir"): $(tail -n 1 "$tmp/version.txt")"
    fi
    found=$(echo "$said" | head -n 1 | cut -d ' ' -f 2)
    if [ "$found" != "$release" ]; then
        refuse "The release is lnk $release, but it holds lnk ${found:-with no version}."
    fi
}

# Where no lnk is installed, a program still running from $dir may be left
# from an install whose folder was deleted by hand. It would run on beside
# the new one, so its services are stopped and removed, then its programs.
stop_a_removed_install() {
    for installed in "$dir"/lnk*; do
        if [ -e "$installed" ]; then return; fi
    done
    real=$(CDPATH='' cd -P -- "$dir" && pwd)
    unstopped=''
    stop_its_services
    left=$(removed_programs)
    if [ -z "$left" ]; then
        say_unstopped
        return
    fi
    signal_each TERM "$left"
    waited=0
    while [ -n "$(removed_programs)" ] && [ "$waited" -lt 5 ]; do
        sleep 1
        waited=$((waited + 1))
    done
    signal_each KILL "$(removed_programs)"
    echo "  Stopped the programs a removed install left running."
    say_unstopped
}

# A service that didn't stop is worth saying where a program still runs, or
# the service manager answers and may start it again. With no user systemd
# its unit was never more than a file.
say_unstopped() {
    if [ -z "$unstopped" ]; then return; fi
    if { [ "$os" = Linux ] && systemctl --user show-environment >"$tmp/answers.txt" 2>&1; } ||
        [ -n "$(removed_programs)" ]; then
        report "$WARNING" "Couldn't stop$unstopped, which a removed install left." \
            "$(tail -n 1 "$tmp/stopped.txt")"
    fi
}

# This user's services that start a program in $dir: systemd's units on
# Linux, launchd's agents on a Mac. Each is stopped, removed and named.
stop_its_services() {
    removed=''
    if [ "$os" = Linux ] && command -v systemctl >/dev/null 2>&1; then
        for unit in "${XDG_CONFIG_HOME:-$HOME/.config}"/systemd/user/lnk-*; do
            if [ -f "$unit" ] && grep -qF "$dir/" "$unit"; then
                remove_service "$(basename "$unit")" "$unit" \
                    systemctl --user disable --now "$(basename "$unit")"
            fi
        done
        if [ -n "$removed" ] && ! systemctl --user daemon-reload 2>"$tmp/reload.txt"; then
            report "$WARNING" "systemd didn't reload its services." "$(tail -n 1 "$tmp/reload.txt")"
        fi
    elif [ "$os" = Darwin ]; then
        for plist in "$HOME"/Library/LaunchAgents/link.*.plist; do
            if [ -f "$plist" ] && grep -qF "$dir/" "$plist"; then
                remove_service "$(basename "$plist" .plist)" "$plist" \
                    launchctl bootout "gui/$(id -u)" "$plist"
            fi
        done
    fi
    if [ -n "$removed" ] && [ -d "$HOME/.lnk/safe/agents" ]; then
        echo "  Your agents are still here: lnk agent start brings one back."
    fi
}

# Stops service $1 with the command after its file $2, then removes the
# file. One that didn't stop keeps it, so it still has its name.
remove_service() {
    service=$1
    file=$2
    shift 2
    if "$@" >"$tmp/stopped.txt" 2>&1; then
        rm -f "$file"
        removed=yes
        echo "  Stopped $service, which a removed install left, and removed it."
    else
        unstopped="$unstopped $service"
    fi
}

# The IDs of this user's processes left running from $dir. On Linux the
# system says so itself: the file one runs is in $dir and deleted, which no
# command line can claim and another install's or a container's isn't. A
# Mac has no /proc, so there the command starts in $dir.
removed_programs() {
    if [ "$os" = Linux ]; then
        for process in /proc/[0-9]*; do
            # Another user's, or one that has ended, can't be read.
            exe=$(readlink "$process/exe" 2>"$tmp/exe.txt") || continue
            case $exe in
                "$real"/lnk*" (deleted)") ;;
                *) continue ;;
            esac
            # A container's has the same path in its own mounts: not ours.
            mounts=$(readlink "$process/ns/mnt" 2>"$tmp/exe.txt") || continue
            if [ "$mounts" = "$(readlink /proc/self/ns/mnt)" ]; then
                echo "${process#/proc/}"
            fi
        done
    else
        ps -ww -u "$(id -u)" -o pid= -o command= | while read -r pid command; do
            case $command in
                "$dir"/lnk*) echo "$pid" ;;
            esac
        done
    fi
}

# Signal $1 to each process of $2. One already gone needs none.
signal_each() {
    for pid in $2; do
        kill -s "$1" "$pid" 2>"$tmp/kill.txt" || :
    done
}

# Everything checked: move lnk into place. A move within one folder
# happens all at once, so a running lnk is never half replaced.
put_lnk_in_place() {
    mv -f "$unpacked/lnk" "$dir/lnk"
    echo
    echo "$DONE Installed lnk $release in $(shown "$dir")."
}

# What to do next: put lnk's folder on your PATH, notice another lnk that
# would run instead, and say which lnk command comes next.
say_what_next() {
    # PATH is the list of folders your shell looks in for commands.
    # A ~ inside quotes is never expanded, so "~/.lnk/exec/bin" won't work.
    case ":$PATH:" in
        *":$dir:"*)
            ;;
        *":$(shown "$dir"):"*)
            echo
            report "$WARNING" "lnk won't be found: your PATH holds \"$(shown "$dir")\" with a literal ~." \
                "A shell never expands ~ inside quotes. In your shell profile, write this instead, then open a new terminal:"
            command_line "export PATH=\"$(typed "$dir"):\$PATH\"" >&2
            ;;
        *)
            echo
            echo "  $(shown "$dir") isn't on your PATH, the folders your shell finds commands in. Add it, for your shell:"
            path_line "$dir"
            ;;
    esac

    other=$(command -v lnk 2>/dev/null || true)
    if [ -n "$other" ] && [ "$other" != "$dir/lnk" ]; then
        report "$WARNING" "Another lnk runs first: $(shown "$other")." \
            "Remove it, or put $(shown "$dir") first on your PATH."
    fi

    # Modules an earlier install left (lnk-agent and the like) belong to
    # its release until `lnk upgrade` brings them up to this one. One this
    # release doesn't list is one Link renamed or removed since, which the
    # new lnk's history names, or comes from outside Link, with releases of
    # its own.
    old_modules=''
    history=''
    for module in "$dir"/lnk-*; do
        [ -f "$module" ] || continue
        if [ -z "$(fingerprint_in_list "$(basename "$module")-$build.tar.zst")" ]; then
            if [ -z "$history" ] && ! history=$("$dir/lnk" --link-history); then
                report "$WARNING" "lnk didn't say which modules Link no longer has."
                history=unsaid
            fi
            history=$(printf '%s' "$history" | tr -d '[:space:]')
            # The history names each as "module":"<name>".
            case $history in
                *"\"module\":\"$(basename "$module" | cut -c 5-)\""*) ;;
                *) continue ;;
            esac
        fi
        module_said=''
        if ! module_said=$("$module" --version 2>&1); then
            report "$WARNING" "$(basename "$module") didn't answer --version." \
                "It said: $(printf '%s' "$module_said" | tail -n 3 | tr '\n' ' ')"
        fi
        module_version=$(printf '%s\n' "$module_said" | head -n 1 | cut -d ' ' -f 2)
        if [ "$module_version" != "$release" ]; then
            old_modules="$old_modules $(basename "$module")"
        fi
    done
    if [ -n "$old_modules" ]; then
        echo
        echo "  Your modules are another release's:$old_modules."
        next "lnk upgrade $release" "bring them, and your files, to lnk $release"
    else
        next "lnk up" "choose what you want Local Link for"
    fi
}

# --- Printing ----------------------------------------------------------------
# Progress and outcomes that aren't the result go to stderr, as lnk's do,
# so a pipe gets only the result.

# A step in progress: "[2/5] Checking Local Link's signature..."
step() {
    echo "[$1/5] $2..." >&2
}

# An outcome: its mark and headline, then each further line indented.
report() {
    mark=$1
    headline=$2
    shift 2
    echo >&2
    echo "$mark $BOLD$headline$UNBOLD" >&2
    for line in "$@"; do
        echo "  $line" >&2
    done
}

# Stops because something went wrong, such as a download.
fail() {
    report "$FAILED" "$@"
    exit 1
}

# Stops because a check didn't pass, so the script won't install the release.
refuse() {
    report "$REFUSED" "The installer refused the release." "$@"
    exit 3
}

# What to type next: a command in bold, then why.
next() {
    echo >&2
    echo "  ${BOLD}Next$UNBOLD" >&2
    echo "    $BOLD$1$UNBOLD   $2" >&2
}

# A command to type, on its own line, in bold.
command_line() {
    echo "    $BOLD$1$UNBOLD"
}

# A path as it's shown: ~/.lnk/exec/bin rather than /home/you/.lnk/exec/bin.
shown() {
    case $1 in
        "$HOME"/*) printf '~%s\n' "${1#"$HOME"}" ;;
        *) echo "$1" ;;
    esac
}

# A path as a shell profile writes it: $HOME/.lnk/exec/bin, which works
# for every user, rather than /home/you/.lnk/exec/bin.
typed() {
    case $1 in
        "$HOME"/*) printf "\$HOME%s\n" "${1#"$HOME"}" ;;
        *) echo "$1" ;;
    esac
}

# The line that puts a folder on the PATH, for the shell you log in with.
# Each shell reads its own file when it starts: zsh reads ~/.zshrc, bash
# reads ~/.bashrc (or ~/.bash_profile on a Mac), fish has a command of its
# own, and other shells read ~/.profile.
path_line() {
    export_line="echo 'export PATH=\"$(typed "$1"):\$PATH\"'"
    case "${SHELL:-}" in
        */fish)
            command_line "fish_add_path $(shown "$1")" ;;
        */bash)
            if [ "$os" = Darwin ]; then file=.bash_profile; else file=.bashrc; fi
            command_line "$export_line >> ~/$file && exec bash" ;;
        */zsh)
            command_line "$export_line >> ~/.zshrc && exec zsh" ;;
        *)
            command_line "$export_line >> ~/.profile"
            echo "  Then log in again." ;;
    esac
}

# --- Helpers -----------------------------------------------------------------

# Downloads one file of the release into $tmp, or says why it couldn't:
# the release has no such file, or the network didn't answer. A server may
# send curl on to another address, over HTTPS alone. curl's
# status tells them apart: 22 means the server answered "not found", and
# 37 means a release in a local folder (a file:// URL) has no such file.
download() {
    status=0
    case "$url" in
        github://*)
            command -v gh >/dev/null 2>&1 || fail "Reading this release needs the GitHub command line." "Install gh and sign in with gh auth login."
            github_location=${url#github://}
            case "$github_location" in
                */latest/download)
                    github_repository=${github_location%/latest/download}
                    gh release download --repo "$github_repository" --pattern "$1" --output "$tmp/$1" 2>"$tmp/download.txt" || status=$?
                    ;;
                */download/v*)
                    github_repository=${github_location%%/download/*}
                    github_tag=${github_location#*/download/}
                    gh release download "$github_tag" --repo "$github_repository" --pattern "$1" --output "$tmp/$1" 2>"$tmp/download.txt" || status=$?
                    ;;
                *) fail "This isn't a GitHub release location: $url." ;;
            esac
            ;;
        *) curl -fsSL --proto-redir '=https' --retry 3 "$url/$1" -o "$tmp/$1" 2>"$tmp/download.txt" || status=$? ;;
    esac
    if [ "$status" = 0 ]; then
        return
    fi
    why=$(tail -n 1 "$tmp/download.txt")
    if [ "$status" != 22 ] && [ "$status" != 37 ]; then
        fail "Couldn't download $1 from $url." \
            "$why (download exit $status)" \
            "Check your connection and try again."
    fi
    if [ "$1" = SHA256SUMS.sig ]; then
        refuse "The release is not signed: it has no SHA256SUMS.sig."
    fi
    fail "Couldn't download $1." "The release at $url has no $1 ($why)."
}

# Downloads one file, then compares its fingerprint with SHA256SUMS's.
download_and_check() {
    download "$1"
    expected=$(fingerprint_in_list "$1")
    actual=$(fingerprint_of "$tmp/$1")
    if [ -z "$expected" ] || [ "$expected" != "$actual" ]; then
        refuse "$1 doesn't match its fingerprint in SHA256SUMS (checksum mismatch)."
    fi
}

# The fingerprint SHA256SUMS lists for a file, or nothing. Each line of
# SHA256SUMS is a fingerprint, then the file's name.
fingerprint_in_list() {
    while read -r fingerprint name; do
        if [ "$name" = "$1" ]; then
            echo "$fingerprint"
            return
        fi
    done < "$tmp/SHA256SUMS"
}

# A file's fingerprint. Linux has sha256sum, a Mac has shasum; both print
# the fingerprint, a space, then the file's name.
fingerprint_of() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d ' ' -f 1
    else
        shasum -a 256 "$1" | cut -d ' ' -f 1
    fi
}

# Whether version $1 comes before version $2, the way lnk decides.
#
# A version is three numbers, major.minor.patch, such as 0.0.4. A test
# build adds a dash and a label made of pieces between dots, such as
# 0.0.4-staging.202610131900 (staging, then the date and time it was made).
#
#   Rule 1. Compare major, then minor, then patch, as numbers: 0.0.9 comes
#           before 0.0.10.
#   Rule 2. A test build comes before its release: 0.0.4-staging.1 comes
#           before 0.0.4.
#   Rule 3. Two test builds compare their labels piece by piece:
#           two numbers as numbers (rc.9 before rc.10), a number before a
#           word (99 before rc), two words alphabetically (alpha before
#           beta). If every piece matches, the shorter label comes first.
#
# A test checks it against every pair in packages/version/orders.txt.
older() {
    # Rule 1. ${1%%-*} is $1 up to its first dash: 0.0.4-staging.1 -> 0.0.4
    a=${1%%-*}
    b=${2%%-*}
    for _ in major minor patch; do
        x=${a%%.*}   # the first number: 0.0.4 -> 0
        y=${b%%.*}
        if [ "$x" -lt "$y" ]; then return 0; fi
        if [ "$x" -gt "$y" ]; then return 1; fi
        a=${a#*.}    # the rest: 0.0.4 -> 0.4
        b=${b#*.}
    done

    # Rule 2. The labels: what comes after the first dash, if anything.
    case $1 in *-*) a=${1#*-} ;; *) a='' ;; esac
    case $2 in *-*) b=${2#*-} ;; *) b='' ;; esac
    if [ "$a" = "$b" ]; then return 1; fi   # the same version
    if [ -z "$a" ]; then return 1; fi       # $1 is the release itself
    if [ -z "$b" ]; then return 0; fi       # $2 is the release itself

    # Rule 3. Take the first piece off each label until two differ.
    while [ -n "$a" ] && [ -n "$b" ]; do
        x=${a%%.*}
        y=${b%%.*}
        case $a in *.*) a=${a#*.} ;; *) a='' ;; esac
        case $b in *.*) b=${b#*.} ;; *) b='' ;; esac
        if [ "$x" = "$y" ]; then continue; fi

        case $x in *[!0-9]*) x_is=word ;; *) x_is=number ;; esac
        case $y in *[!0-9]*) y_is=word ;; *) y_is=number ;; esac
        if [ "$x_is" = number ] && [ "$y_is" = number ]; then
            if [ "$x" -lt "$y" ]; then return 0; else return 1; fi
        fi
        if [ "$x_is" = number ]; then return 0; fi
        if [ "$y_is" = number ]; then return 1; fi
        # Two words: sort puts the alphabetically first one first.
        first=$(printf '%s\n%s\n' "$x" "$y" | LC_ALL=C sort | head -n 1)
        if [ "$first" = "$x" ]; then return 0; else return 1; fi
    done
    # Every piece matched, so the label with pieces left over comes after.
    if [ -n "$b" ]; then return 0; else return 1; fi
}

# Builds lnk from a checkout of Local Link's source with Cargo, Rust's
# build tool, instead of downloading it. The checkout is the one given, or
# the one this script is in.
install_from_source() {
    if ! command -v cargo >/dev/null 2>&1; then
        fail "Couldn't build lnk from source." \
            "Building it needs Rust and Cargo, from https://rustup.rs."
    fi
    checkout=${1:-$(dirname -- "$0")/../..}
    checkout=$(CDPATH='' cd -- "$checkout" && pwd)
    exec cargo install --locked --force --path "$checkout/core/cli" --bin lnk --target-dir "$checkout/target"
}

# --- Start -------------------------------------------------------------------

# With nothing after it, the script installs a release; with --source, it
# builds from source.
case "$#:${1:-}" in
    "0:")                         main ;;
    "1:--source" | "2:--source")  install_from_source "${2:-}" ;;
    *) echo "Usage: sh install.sh [--source [checkout]]" >&2; exit 2 ;;
esac
