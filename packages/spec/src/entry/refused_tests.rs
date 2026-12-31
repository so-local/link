//! What a mistyped line is refused with.
use super::*;

#[derive(Parser, Debug)]
struct WithHidden {
    #[command(subcommand)]
    command: Hidden,
}

#[derive(Subcommand, Debug)]
enum Hidden {
    Start,
    Show,
    Say {
        text: Option<String>,
    },
    #[command(hide = true)]
    State,
}

#[test]
fn a_hidden_command_is_never_suggested() {
    let Err(refused) = try_run::<WithHidden>(&Example, args(&["lnk-example", "stat"]), |c| c)
    else {
        panic!("stat is no command");
    };
    let refused = refused.to_string();
    assert!(refused.contains("'start'"), "{refused}");
    assert!(!refused.contains("'state'"), "{refused}");
}

/// What's said of the line `typed`, as the program's end says it.
fn reported(typed: &[&str]) -> String {
    let Err(Refused::Usage(error)) = try_run::<WithHidden>(&Example, args(typed), |c| c) else {
        panic!("{typed:?} is refused by the parser");
    };
    link_format::render::block(
        &link_format::Block::from(usage_report(&error).unwrap()),
        &link_format::render::Ctx::plain(),
    )
}

#[test]
fn a_mistyped_line_is_refused_in_links_blocks_with_one_next_step() {
    let unknown = reported(&["lnk-example", "stat"]);
    assert!(
        unknown.contains("There is no command lnk-example stat."),
        "{unknown}"
    );
    assert!(unknown.contains("lnk-example start "), "{unknown}");
    let status = reported(&["lnk-example", "status"]);
    assert!(status.contains("lnk-example show "), "{status}");
    let flag = reported(&["lnk-example", "start", "--jsno"]);
    assert!(
        flag.contains("lnk-example start has no flag --jsno."),
        "{flag}"
    );
}

#[test]
fn a_word_that_starts_like_a_flag_is_told_how_to_be_a_word() {
    let message = reported(&["lnk-example", "say", "--maybe"]);
    assert!(message.contains("put -- before it"), "{message}");
    let flag = reported(&["lnk-example", "start", "--maybe"]);
    assert!(!flag.contains("put -- before it"), "{flag}");
}
