use super::*;
use link_markdown::Document;

/// A terminal `width` wide with no styles, to read the layout alone.
fn unstyled(width: usize) -> Ctx {
    Ctx {
        width,
        ..Ctx::plain()
    }
}

fn shown(markdown: &str, ctx: &Ctx) -> String {
    blocks(&Document::parse(markdown).blocks, ctx)
}

/// The Markdown's own characters go: a heading's hashes, stars, backticks
/// and fences, so the answer reads as text.
#[test]
fn markdown_marks_are_rendered_not_shown() {
    let text = "# Plan\n\nSome **bold**, *italic*, ~~gone~~ and `code`.\n\n```sh\nls -l\n```";
    assert_eq!(
        shown(text, &unstyled(80)),
        "Plan\n\nSome bold, italic, gone and code.\n\n  ls -l\n"
    );
}

/// Bold is the only emphasis: a heading, strong text and inline code
/// are bold, and nothing else is styled.
#[test]
fn bold_is_the_only_emphasis() {
    let ctx = Ctx {
        bold: true,
        color: true,
        ..unstyled(80)
    };
    let bold = |text: &str| ctx.bold(text);
    assert_eq!(
        shown("## Next\n\nRun `lnk up` *now*.", &ctx),
        format!(
            "{}\n\nRun {} {} now.\n",
            bold("Next"),
            bold("lnk"),
            bold("up")
        )
    );
}

/// Prose wraps at the terminal's width, never inside a word, and each
/// list item's and quote's lines stay under their bullet or bar.
#[test]
fn prose_wraps_under_its_bullet_and_bar() {
    let text = "- one two three four five six\n- seven\n\n> eight nine ten eleven twelve";
    assert_eq!(
        shown(text, &unstyled(20)),
        "- one two three four\n  five six\n- seven\n\n\u{2502} eight nine ten\n\u{2502} eleven twelve\n"
    );
}

/// Code keeps its lines whatever the width, its tabs as spaces and no
/// control character, so an answer can't move the cursor.
#[test]
fn code_is_never_wrapped_or_trusted() {
    let text = "```\nalpha beta gamma delta epsilon\n\tx\x1b[2J\n```";
    assert_eq!(
        shown(text, &unstyled(20)),
        "  alpha beta gamma delta epsilon\n      x[2J\n"
    );
}

/// A link shows its address after its text, unless its text is the
/// address.
#[test]
fn a_link_shows_where_it_goes() {
    assert_eq!(
        shown(
            "See [the docs](https://x.io) or <https://y.io>.",
            &unstyled(80)
        ),
        "See the docs (https://x.io) or https://y.io.\n"
    );
}

/// A table's columns line up; one too wide for the terminal shows each
/// row's cells beside their heads.
#[test]
fn a_table_lines_up_or_turns_into_rows() {
    let text = "| Name | Age |\n|---|---|\n| Alice | 30 |\n| Bo | 7 |";
    assert_eq!(
        shown(text, &unstyled(80)),
        "Name   Age\nAlice  30\nBo     7\n"
    );
    assert_eq!(
        shown(text, &unstyled(8)),
        "Name  Alice\nAge  30\n\nName  Bo\nAge  7\n"
    );
}

/// Numbered lists count on from their first number, and a nested list
/// sits under its item's text.
#[test]
fn lists_number_on_and_nest() {
    assert_eq!(
        shown("3. first\n4. second\n   - inner", &unstyled(80)),
        "3. first\n4. second\n   - inner\n"
    );
}
