use super::*;

fn span(text: &str, marks: &[Mark]) -> Span {
    Span {
        text: text.into(),
        marks: marks.to_vec(),
    }
}

#[test]
fn markdown_is_read_into_blocks_and_marked_spans() {
    let document = Document::parse(
        "# Plan\n\nSome **bold _and nested_** text, `code` and [a link](https://x.io).\n\n\
         ```rust\nfn main() {}\n```\n\n- one\n- two\n\n> quoted\n\n~~gone~~",
    );
    assert_eq!(
        document.blocks,
        vec![
            Block::Heading {
                level: 1,
                spans: vec![span("Plan", &[])]
            },
            Block::Paragraph(vec![
                span("Some ", &[]),
                span("bold ", &[Mark::Bold]),
                span("and nested", &[Mark::Bold, Mark::Italic]),
                span(" text, ", &[]),
                span("code", &[Mark::Code]),
                span(" and ", &[]),
                span("a link", &[Mark::Link("https://x.io".into())]),
                span(".", &[]),
            ]),
            Block::Code {
                language: Some("rust".into()),
                text: "fn main() {}".into()
            },
            Block::List {
                start: None,
                items: vec![
                    vec![Block::Paragraph(vec![span("one", &[])])],
                    vec![Block::Paragraph(vec![span("two", &[])])],
                ]
            },
            Block::Quote(vec![Block::Paragraph(vec![span("quoted", &[])])]),
            Block::Paragraph(vec![span("gone", &[Mark::Strike])]),
        ]
    );
}

#[test]
fn a_table_is_aligned_text() {
    let document = Document::parse("| Name | Age |\n|---|--:|\n| Alice | 30 |\n| Bo | 7 |");
    let Block::Table(table) = &document.blocks[0] else {
        panic!("{document:?}")
    };
    assert_eq!(
        table.monospace(),
        "Name  | Age\n------+----\nAlice | 30\nBo    | 7"
    );
}

#[test]
fn an_answer_cut_short_still_reads() {
    // An unclosed fence is code to the end; unclosed stars are text.
    let document = Document::parse("**half\n\n```sh\nls -l");
    assert_eq!(
        document.blocks,
        vec![
            Block::Paragraph(vec![span("**half", &[])]),
            Block::Code {
                language: Some("sh".into()),
                text: "ls -l".into()
            },
        ]
    );
}

#[test]
fn emphasis_leaves_its_spaces_unmarked() {
    // Space at emphasis's edges, as a cut leaves it, goes outside it.
    let spans = vec![
        span("a ", &[Mark::Bold]),
        span("b ", &[Mark::Bold, Mark::Italic]),
        span(" ", &[]),
    ];
    assert_eq!(
        parse::hoisted(spans),
        vec![
            span("a ", &[Mark::Bold]),
            span("b", &[Mark::Bold, Mark::Italic]),
            span("  ", &[]),
        ]
    );
}

/// Each block before the last is finished once a later one begins; the
/// last stays open, however it ends.
#[test]
fn finished_blocks_are_settled_the_last_left_open() {
    assert_eq!(settled(""), 0);
    assert_eq!(settled("One paragraph, still"), 0);
    let two = "First.\n\nSecond, still";
    assert_eq!(&two[settled(two)..], "Second, still");
    // A blank line alone starts nothing: the paragraph may still be a
    // list's first item, or go on.
    assert_eq!(settled("First.\n\n"), 0);
    let ruled = "Above.\n\n---\n\nBelow";
    assert_eq!(&ruled[settled(ruled)..], "Below");
    let rule_last = "Above.\n\n***";
    assert_eq!(&rule_last[settled(rule_last)..], "***");
}

/// A code block or a list stays open until a block after it begins, so
/// a fence still open, or a list still growing, is never cut.
#[test]
fn an_open_code_block_or_list_is_never_settled() {
    let code = "Intro.\n\n```sh\nls\n\necho";
    assert_eq!(&code[settled(code)..], "```sh\nls\n\necho");
    assert_eq!(settled("- one\n\n- two\n  more"), 0);
    let closed = "```sh\nls\n```\nAfter";
    assert_eq!(&closed[settled(closed)..], "After");
}

/// The text before what's settled reads as the whole text does: its
/// blocks are the whole's, but the last.
#[test]
fn what_is_settled_reads_as_the_whole_does() {
    let text = "# Plan\n\n1. a\n2. b\n\n| x | y |\n|---|---|\n| 1 | 2 |\n\n> said\n\nEnd";
    let whole = Document::parse(text).blocks;
    let before = Document::parse(&text[..settled(text)]).blocks;
    assert_eq!(before, whole[..whole.len() - 1]);
}
