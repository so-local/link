//! What `lnk box image create` looks for on a box before it's saved:
//! secrets where other tools leave theirs, what Link's modules keep, and
//! the box's users.

use anyhow::ensure;
use link_box::ssh;
use link_format::clean;

use super::on_box;

/// Where other tools usually leave secrets on a box, each found one
/// printed as `<path>\t<what>`, its path from the home folder, and each
/// place it couldn't look into as `!\t<what was said>` ([`UNREAD`]). A
/// file with a token written as `${VARIABLE}` (read from the environment)
/// isn't one. Link's modules say their own ([`kept_secrets`]).
pub(super) const SECRETS: &str = r#"cd "$HOME" || exit 1
found() { printf '%s\t%s\n' "$1" "$2"; }
unread() { printf '!\t%s\n' "$(printf '%s' "$1" | tr '\n' ' ')"; }
has() { [ -e "$1" ] || [ -L "$1" ] || return 1; l=$(ls -A "$1" 2>&1) || { unread "$l"; return 1; }; [ -n "$l" ]; }
for f in .git-credentials .config/git/credentials; do
  [ -s "$f" ] && found "$f" "git credentials"
done
[ -f .netrc ] && grep -Eq '(^|[[:space:]])password[[:space:]]+[^[:space:]]' .netrc && found .netrc "a password for git and other logins"
[ -f .config/gh/hosts.yml ] && grep -q 'oauth_token' .config/gh/hosts.yml && found .config/gh/hosts.yml "GitHub CLI's login"
for f in .ssh/id_*; do
  case "$f" in *.pub) ;; *) [ -f "$f" ] && found "$f" "an SSH private key" ;; esac
done
find . -maxdepth 4 \( -name node_modules -o -name .git -o -name .venv \) -prune -o -type f \
  \( -name .npmrc -o -name .pypirc -o -name .yarnrc.yml \) -print 2>&1 | while IFS= read -r f; do
  case "$f" in ./*) ;; *) unread "$f"; continue ;; esac
  f=${f#./}
  case "$f" in
    *.npmrc) grep -Eq '(_authToken|_auth|_password)[[:space:]]*=[[:space:]]*[^[:space:]$]' "$f" && found "$f" "an npm token" ;;
    *.yarnrc.yml) grep -Eq 'npmAuth(Token|Ident)[[:space:]]*:[[:space:]]*[^[:space:]$]' "$f" && found "$f" "an npm token" ;;
    *.pypirc) grep -Eiq '^[[:space:]]*password[[:space:]]*[=:][[:space:]]*[^[:space:]$]' "$f" && found "$f" "a PyPI password" ;;
  esac
done
for f in .aws/credentials .aws/sso/cache .aws/cli/cache; do
  has "$f" && found "$f" "the AWS CLI's login"
done
for f in .config/gcloud/credentials.db .config/gcloud/access_tokens.db .config/gcloud/application_default_credentials.json .config/gcloud/legacy_credentials; do
  has "$f" && found "$f" "gcloud's login"
done
for f in .azure/msal_token_cache.json .azure/accessTokens.json .azure/msal_token_cache.bin; do
  [ -s "$f" ] && found "$f" "the Azure CLI's login"
done
[ -f .docker/config.json ] && grep -q '"auth"' .docker/config.json && found .docker/config.json "a container registry's login"
[ -f .kube/config ] && grep -Eq '(token|client-key-data|password):' .kube/config && found .kube/config "a Kubernetes login"
exit 0
"#;

/// A script printing each of a box's users, one a line: every member of
/// [`link_sandbox_contract::box_users::GROUP`], and with `homes`
/// (`/home`), every folder there but the SSH user's own, a removed
/// user's kept one among them. The secret scan reads the SSH user's home
/// alone, so an image of a box with users would carry their homes,
/// Safes, keys and secrets unread.
pub(super) fn users_script(homes: Option<&str>) -> String {
    let group = link_sandbox_contract::box_users::GROUP;
    let mut script = format!("getent group {group} | cut -d: -f4 | tr ',' '\\n' | grep . || :\n");
    if let Some(homes) = homes {
        let homes = link_box::setup::quote(homes);
        script += &format!(
            "for d in {homes}/*; do\n\
             \x20 [ -d \"$d\" ] && [ \"$d\" != \"$HOME\" ] && printf '%s\\n' \"${{d##*/}}\"\n\
             done\n"
        );
    }
    script + "exit 0\n"
}

/// The users of the box at `ip`, each once: those who log in, and with
/// `homes`, every folder of a user in it ([`users_script`]).
pub(crate) fn box_users(ip: &str, homes: Option<&str>) -> anyhow::Result<Vec<String>> {
    let said = ssh::script_output(ip, &users_script(homes))?;
    let mut users: Vec<String> = said.lines().map(clean).filter(|u| !u.is_empty()).collect();
    users.sort_unstable();
    users.dedup();
    Ok(users)
}

/// What [`until_users`] says when the box has a user of its own.
pub(crate) const A_USER: &str = "lnk-user";

/// A script that ends once the box has a user of its own
/// ([`users_script`]), printing [`A_USER`], and looks every `every`. It prints
/// an empty line each time, so it ends with its connection too.
pub(crate) fn until_users(every: std::time::Duration) -> String {
    format!(
        "while :; do\nusers=$({})\n\
         [ -n \"$users\" ] && {{ echo {A_USER}; exit 0; }}\n\
         echo || exit 0\nsleep {}\ndone\n",
        users_script(None),
        every.as_secs()
    )
}

/// The secrets on the box at `ip`: where other tools leave theirs
/// ([`SECRETS`]), `~/<path> (<what>)`, and what Link's modules there
/// keep ([`kept_secrets`]).
pub(super) fn secrets(ip: &str) -> anyhow::Result<Vec<String>> {
    let said = ssh::script_output(ip, SECRETS)?;
    let mut found: Vec<String> = found_lines(&said)
        .into_iter()
        .map(|(path, what)| format!("~/{} ({})", clean(path), clean(what)))
        .collect();
    found.extend(kept_secrets(ip)?);
    Ok(found)
}

/// What each of Link's modules on the box at `ip` keeps that an image
/// must never carry, as each says (the box's `lnk uninstall --parts
/// --json`, each part's secret paths): each that holds anything, `<path>
/// (lnk's <part>)`. Every installed module is checked. A box whose lnk doesn't say refuses, so a
/// module that moves its keys never makes this pass.
fn kept_secrets(ip: &str) -> anyhow::Result<Vec<String>> {
    let kept: link_core::uninstall::Kept = on_box(ip, "uninstall --parts --json")
        .and_then(|said| Ok(serde_json::from_value(said)?))
        .map_err(|err| {
            link_format::refused(anyhow::anyhow!(
                "the box's lnk didn't say what its modules keep (an lnk too early to say?): \
                 run lnk box run <box> -- upgrade --yes first: {err:#}"
            ))
        })?;
    let script = held_script(&kept)?;
    let said = ssh::script_output(ip, &script)?;
    Ok(found_lines(&said)
        .into_iter()
        .map(|(path, part)| format!("{} (lnk's {})", clean(path), clean(part)))
        .collect())
}

/// What a scan's line starts with when it couldn't look into a place:
/// what was said follows, after a tab.
pub(super) const UNREAD: &str = "!";

/// The `<path>\t<what>` lines a scan printed, each place it couldn't look
/// into ([`UNREAD`]) said aside as a warning.
pub(super) fn found_lines(said: &str) -> Vec<(&str, &str)> {
    let (unread, found): (Vec<_>, Vec<_>) = said
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .partition(|(path, _)| *path == UNREAD);
    for (_, why) in unread {
        link_format::aside_failed("look into a place on the box for secrets", &clean(why));
    }
    found
}

/// A script printing `<path>\t<part>` for each of `kept`'s secret paths
/// that holds anything: a folder with a file in it (folders with nothing
/// but folders, as an agent's move off leaves, carry no secret), or a file that
/// isn't empty. One it can't look into (a folder above it, or itself,
/// not this user's to search or read: a keeper's store, which is another
/// user's) is taken as holding something, so the check fails closed, and
/// what a listing that failed said is printed as `!\t<what>` ([`UNREAD`]). A
/// path that isn't absolute, or holds a character no path of Link's
/// does, refuses it.
pub(super) fn held_script(kept: &link_core::uninstall::Kept) -> anyhow::Result<String> {
    let quote = |text: &str| format!("'{}'", text.replace('\'', r"'\''"));
    let mut script = String::from(
        "found() { printf '%s\\t%s\\n' \"$1\" \"$2\"; }\n\
         unread() { printf '!\\t%s\\n' \"$(printf '%s' \"$1\" | tr '\\n' ' ')\"; }\n\
         hidden() { d=$(dirname \"$1\"); while [ \"$d\" != / ]; do \
           if [ -e \"$d\" ] && ! [ -x \"$d\" ]; then return 0; fi; d=$(dirname \"$d\"); done; return 1; }\n\
         held() { hidden \"$1\" && return 0; \
           if [ -d \"$1\" ]; then { [ -r \"$1\" ] && [ -x \"$1\" ]; } || return 0; \
           if [ -n \"$image_coordination\" ]; then \
             f=$(find \"$1\" ! -type d -exec sh -c \"$image_coordination\" sh {} + 2>&1); \
           else f=$(find \"$1\" ! -type d -print -quit 2>&1); fi || { unread \"$f\"; return 0; }; [ -n \"$f\" ]; \
           else [ -s \"$1\" ]; fi; }\n",
    );
    for part in &kept.parts {
        ensure!(
            !part.name.chars().any(char::is_control),
            "the box's lnk named a part that isn't plain"
        );
        for path in part.secret_paths() {
            let text = path.to_string_lossy();
            ensure!(
                plain_path(path),
                "the box's lnk named a path that isn't plain: {}",
                clean(&text)
            );
        }
        for path in &part.coordination {
            ensure!(
                plain_path(path)
                    && part
                        .secret_paths()
                        .iter()
                        .any(|root| path != root && path.starts_with(root)),
                "the box's lnk named a coordination path outside its part's protected paths: {}",
                clean(&path.to_string_lossy())
            );
        }
        let check = coordination_check(&part.coordination);
        script.push_str(&format!("image_coordination={}\n", quote(&check)));
        for path in &part.coordination {
            let path = quote(&path.to_string_lossy());
            script.push_str(&format!(
                "if bad=$(sh -c \"$image_coordination\" sh {path} 2>&1); then \
                   [ -z \"$bad\" ] || found {path} {part}; \
                 else unread \"$bad\"; found {path} {part}; fi\n",
                part = quote(&part.name)
            ));
        }
        for path in part.secret_paths() {
            let text = path.to_string_lossy();
            script.push_str(&format!(
                "held {p} && found {p} {name}\n",
                p = quote(&text),
                name = quote(&part.name)
            ));
        }
    }
    script.push_str("exit 0\n");
    Ok(script)
}

fn plain_path(path: &std::path::Path) -> bool {
    use std::path::Component;
    path.is_absolute()
        && !path.to_string_lossy().chars().any(char::is_control)
        && path
            .components()
            .all(|part| matches!(part, Component::RootDir | Component::Normal(_)))
}

/// Run by find with each entry as an argument, never parsed from lines.
/// Only an exact owner-declared path can be nonsecret coordination.
fn coordination_check(paths: &[std::path::PathBuf]) -> String {
    if paths.is_empty() {
        return String::new();
    }
    let patterns = paths
        .iter()
        .map(|path| link_box::setup::quote(&path.to_string_lossy()))
        .collect::<Vec<_>>()
        .join(" | ");
    format!(
        r#"for f do
  case "$f" in
    {patterns})
      [ -e "$f" ] || [ -L "$f" ] || continue
      linked=no
      d=$f
      while [ "$d" != / ]; do
        if [ -L "$d" ]; then linked=yes; break; fi
        d=$(dirname "$d") || exit 1
      done
      if [ "$linked" = no ] && [ -f "$f" ] && [ -r "$f" ]; then
        empty=$(find "$f" -prune -type f -links 1 -size 0 -print 2>&1) || {{ printf '%s\n' "$empty"; exit 1; }}
        [ -z "$empty" ] || continue
      fi
      ;;
  esac
  printf '%s\n' "$f"
done
"#
    )
}

#[cfg(test)]
mod tests;
