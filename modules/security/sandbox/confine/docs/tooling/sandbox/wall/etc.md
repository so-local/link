# `/etc` in the Sandbox

[A Linux sandbox](README.md#the-sandbox-on-linux) shows only part of the
machine's `/etc`, its folder of system settings. It shows what programs
read to load, find users and names, check certificates, tell the time
and start a shell, read-only, a link as the same link. `/etc` is a
folder of the sandbox's own, made read-only once all of it is there:
nothing inside writes it, root included. A program that needs another
file of `/etc` is given it by a specification's `read`.

## Names `/etc` Shows

`alternatives`, `bash.bashrc`, `bashrc`, `ca-certificates`,
`ca-certificates.conf`, `crypto-policies`, `debian_version`, `fonts`,
`gai.conf`, `gnutls`, `group`, `host.conf`, `hosts`, `inputrc`,
`java-*`, `ld.so.cache`, `ld.so.conf`, `ld.so.conf.d`, `locale.alias`,
`locale.conf`, `localtime`, `lsb-release`, `magic`, `magic.mime`,
`mime.types`, `nanorc`, `networks`, `nsswitch.conf`, `os-release`,
`passwd`, `perl`, `pki`, `profile`, `profiles`, `protocols`, `python*`,
`redhat-release`, `resolv.conf`, `rpc`, `services`, `shells`.

## More Names `/etc` Shows

`ssh/ssh_config`, `ssh/ssh_config.d`, `ssh/ssh_known_hosts`, `ssl`,
`static`, `system-release`, `terminfo`, `timezone`, `vim`, `vimrc`,
`xdg` and `xml`. Anything named `private` in them, at any depth and a
link so named too (`ssl/private`, `pki/tls/private`), isn't there, nor
any file whose name ends in `key.pem`, a key's.

## Browser Managed Policies

Chrome and Chromium read the settings a machine's administrator fixes
for them, their managed policies, from `/etc/opt/chrome/policies/managed`,
`/etc/chromium/policies/managed` and, for Chrome for Testing,
`/etc/opt/chrome_for_testing/policies/managed`, the three names `/etc`
shows of them. An administrator puts a certificate authority there, as
a company does whose gateway inspects TLS traffic, and a browser that can't read it refuses every site with
`ERR_CERT_AUTHORITY_INVALID`. The sandbox shows each folder that's
there, read-only, and nothing else of `/etc/opt` or `/etc/chromium`.

## Names `/etc` Hides

Not `shadow`, `gshadow`, SSH's host keys, `/etc/link`, WireGuard's or
NetworkManager's settings, which a sandbox run by root could read
whatever their modes; not what's put there by hand (`environment`,
`profile.d`, `pip.conf`, `npmrc`, `fstab`), nor what can hold a token
(`gitconfig`, `wgetrc`, `nix`); not `machine-id`.
