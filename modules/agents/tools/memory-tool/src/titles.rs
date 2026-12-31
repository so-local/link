//! A document's title, as the index keeps it: its first heading or its
//! name.

use super::*;

/// A title's most characters; the rest is dropped.
const MAX_TITLE: usize = 200;

/// A document's title: its first heading (`# ...`), else its
/// conversation's folder or its file's name, at most [`MAX_TITLE`]
/// characters.
pub(crate) fn title(path: &str, kind: Kind, body: &str, titled: Titled) -> String {
    whole_title(path, kind, body, titled)
        .chars()
        .take(MAX_TITLE)
        .collect()
}

fn whole_title(path: &str, kind: Kind, body: &str, titled: Titled) -> String {
    let heading = match titled {
        Titled::ByHeading => body
            .lines()
            .take(40)
            .find_map(|line| line.strip_prefix("# "))
            .map(str::trim)
            .filter(|h| !h.is_empty()),
        Titled::ByName => None,
    };
    if let Some(heading) = heading {
        return heading.to_string();
    }
    let parts: Vec<&str> = path.split('/').collect();
    match kind {
        Kind::Conversation if parts.len() > 2 => parts[parts.len() - 2].to_string(),
        // Every skill's file has one name: a skill is called by its folder.
        _ if parts.len() > 1 && parts[parts.len() - 1] == link_harness_wire::skill::FILE => {
            parts[parts.len() - 2].to_string()
        }
        _ => parts[parts.len() - 1].to_string(),
    }
}

/// Where a document's title comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Titled {
    /// Its first heading, else its name.
    ByHeading,
    /// Its name alone: its text is unread, so a heading in it may be a
    /// message's, not the document's.
    ByName,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_is_the_heading_else_the_name() {
        let by = Titled::ByHeading;
        assert_eq!(
            title("a/b.md", Kind::File, "text\n# Plans \nmore", by),
            "Plans"
        );
        assert_eq!(title("a/b.md", Kind::File, "no heading", by), "b.md");
        assert_eq!(
            title("chats/t42/conversation.md", Kind::Conversation, "", by),
            "t42"
        );
    }
}
