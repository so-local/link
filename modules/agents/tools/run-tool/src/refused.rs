//! What a command printed that says the sandbox refused it something: a host,
//! or a name its owner's own tools run.

/// How a client says its proxy refused a `CONNECT`: curl of today and
/// before, git by the same library, pip, and Node.
const PROXY_REFUSED: [&str; 4] = [
    "CONNECT tunnel failed, response 403",
    "Received HTTP code 403 from proxy after CONNECT",
    "Tunnel connection failed: 403",
    "Proxy response (403)",
];

/// What the owner runs to grant each host in `command`'s own URLs, when
/// `said` (its error output) shows the sandbox's proxy refused one: a
/// paragraph, or nothing. A client never says which host, and a host is
/// never taken from its output: whoever wrote that could ask for theirs.
pub(crate) fn hosts(command: &str, said: &str) -> String {
    if !PROXY_REFUSED.iter().any(|words| said.contains(words)) {
        return String::new();
    }
    let mut asked: Vec<&str> = Vec::new();
    for after in command.split("https://").skip(1) {
        let url = after
            .split(|c: char| c.is_whitespace() || "/?#'\"".contains(c))
            .next()
            .unwrap_or_default();
        // What's before `@` is a user's, never the host.
        let authority = url.rsplit('@').next().unwrap_or_default();
        let host = authority
            .split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '-')))
            .next()
            .unwrap_or_default()
            .trim_end_matches('.');
        if host.contains('.') && !asked.contains(&host) {
            asked.push(host);
        }
    }
    if asked.is_empty() {
        return String::new();
    }
    let grants: Vec<String> = asked
        .iter()
        .map(|host| format!("lnk agent permission add --internet.hosts {host}"))
        .collect();
    format!(
        "\n\nThis sandbox's proxy refused a host this command asks for. If it isn't granted, \
         your owner grants it with {}",
        grants.join(" or ")
    )
}

/// How a program says a name can't be made or written there: macOS's
/// refusal, then a read-only mount's on Linux.
const NOT_WRITTEN: [&str; 2] = ["Operation not permitted", "Read-only file system"];

/// How one says a name is held where it is, as what's kept from one command
/// to the next is, on Linux.
const HELD: &str = "Device or resource busy";

/// What works instead, when a line of `said` (what a command printed) says
/// one of the names an owner's tools run from the top of a folder couldn't be
/// written, was put aside after, or can't be removed: a paragraph, or nothing.
pub(crate) fn dot_files(said: &str) -> String {
    // Each name a line has, and whether it's what the line's path ends in.
    let of = |line: &str| {
        let mut paths = line.split(|c: char| c.is_whitespace() || "'\":".contains(c));
        paths.find_map(|path| {
            let mut parts = path.trim_end_matches('/').split('/');
            let name = parts.find(|part| link_sandbox_contract::dot_files::named(part))?;
            Some((name.to_string(), parts.next().is_none()))
        })
    };
    if let Some((name, true)) = said.lines().filter(|line| line.contains(HELD)).find_map(of) {
        return format!(
            "\n\nWhat it printed says {name} can't be removed or replaced. It's kept for this \
             folder's next command, so it stays while one runs. Change what's in it, or empty it, \
             and it's gone from the next command on."
        );
    }
    let refused = |line: &&str| NOT_WRITTEN.iter().any(|words| line.contains(words));
    // The sandbox's own words may be on more lines than one.
    let aside = said
        .find(link_sandbox_contract::dot_files::PUT_ASIDE)
        .and_then(|at| said[..at].lines().rev().take(3).find_map(of));
    let Some((name, itself)) = said.lines().filter(refused).find_map(of).or(aside) else {
        return String::new();
    };
    if !itself {
        return format!(
            "\n\nWhat it printed says what's in {name} can't be written. Where the project is your \
             owner's, its {name} is read only here, since their own tools run what's in it. They \
             let this sandbox write it with lnk agent permission add --files.write_dot_files and \
             the project's folder."
        );
    }
    format!(
        "\n\nWhat it printed says {name} couldn't stay where it was made. At the top of a folder \
         this sandbox writes, your owner's own tools would run it. Start the project in a new \
         folder inside that one, where it's kept."
    )
}
