use super::*;

/// A terminal 40 wide with no styles but faint, which marks the preview
/// and the calls.
fn terminal() -> Answer {
    Answer::terminal(Ctx {
        width: 40,
        color: true,
        ..Ctx::plain()
    })
}

fn faint(text: &str) -> String {
    format!("{}{text}{:#}", crate::look::FAINT, crate::look::FAINT)
}

const ERASE: &str = "\r\x1b[2K";

/// A block shows once, rendered, when the next begins; meanwhile the end
/// of the one being written shows faint, rewritten in place.
#[test]
fn each_block_shows_once_when_finished() {
    let mut answer = terminal();
    let calls: &[String] = &[];
    assert_eq!(answer.grow(calls, "Hello **wor").0, faint("Hello **wor"));
    assert_eq!(
        answer.grow(calls, "Hello **world**.\n\n- a").0,
        format!("{ERASE}Hello world.\n\n{}", faint("- a"))
    );
    assert_eq!(
        answer.grow(calls, "Hello **world**.\n\n- a\n- b").0,
        format!("{ERASE}{}", faint("- b"))
    );
    assert_eq!(
        answer.end(Some("Hello **world**.\n\n- a\n- b")).0,
        format!("{ERASE}- a\n- b\n")
    );
}

/// A tool's call shows once, faint, on its line, with a blank line
/// between the calls and the text.
#[test]
fn calls_show_once_above_the_text() {
    let mut answer = terminal();
    let one = ["› file read: a.md".to_string()];
    let two = [one[0].clone(), "› file read: b.md".to_string()];
    assert_eq!(answer.grow(&one, "").0, format!("{}\n", faint(&one[0])));
    assert_eq!(answer.grow(&two, "").0, format!("{}\n", faint(&two[1])));
    assert_eq!(
        answer.grow(&two, "Done.").0,
        format!("\n{}", faint("Done."))
    );
    assert_eq!(answer.end(Some("Done.")).0, format!("{ERASE}Done.\n"));
}

/// A preview no wider than the terminal stays on one line, so it can be
/// rewritten: a longer line shows its end.
#[test]
fn a_preview_fits_one_line() {
    let mut answer = terminal();
    let long = "x".repeat(100);
    let shown = answer.grow(&[], &long).0;
    assert_eq!(shown, faint(&format!("\u{2026}{}", "x".repeat(38))));
}

/// Stopped while it was written, the block being written shows as it
/// stands; an answer that isn't what streamed shows whole, below.
#[test]
fn an_answer_stopped_or_rewritten_still_shows() {
    let mut answer = terminal();
    answer.grow(&[], "Half a sen");
    assert_eq!(answer.end(None).0, format!("{ERASE}Half a sen\n"));
    let mut answer = terminal();
    answer.grow(&[], "First.\n\nSecond");
    // The blank line after "First." is on the screen already.
    assert_eq!(answer.end(Some("Other.")).0, format!("{ERASE}Other.\n"));
    let mut answer = terminal();
    assert_eq!(answer.end(Some("Not *streamed*.")).0, "Not streamed.\n");
}

/// Anywhere but a terminal, the text goes out as it comes, as written,
/// cleaned of control characters, ending its line.
#[test]
fn plain_text_goes_out_as_it_comes() {
    let mut answer = Answer::plain();
    let calls = ["› run: ls".to_string()];
    assert_eq!(answer.grow(&calls, "").0, "› run: ls\n");
    assert_eq!(answer.grow(&calls, "Hel").0, "\nHel");
    assert_eq!(answer.grow(&calls, "Hello **x**\x1b[2J").0, "lo **x**[2J");
    assert_eq!(answer.end(Some("› run: ls\n\nHello **x**\x1b[2J")).0, "\n");
    let mut answer = Answer::plain();
    answer.grow(&[], "Draft");
    assert_eq!(answer.end(Some("Final")).0, "\nFinal\n");
}
