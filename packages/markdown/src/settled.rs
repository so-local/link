//! How much of an answer still being written is finished.

use pulldown_cmark::{Event, Parser};

/// Where the last top-level block of `markdown` starts, in bytes: every
/// block before it is finished, since a later block has begun, and
/// [`crate::Document::parse`] of the text before it reads the same
/// however `markdown` goes on. The last block may still grow, or change
/// kind (a paragraph whose next line rules it into a heading), so it's
/// left for later. Zero while there's one block or none.
///
/// One exception: a reference link (`[text][1]`) whose definition comes
/// in a later block reads as text in the block before it.
pub fn settled(markdown: &str) -> usize {
    let mut depth = 0usize;
    let mut last = 0;
    for (event, range) in Parser::new_ext(markdown, crate::parse::options()).into_offset_iter() {
        match event {
            Event::Start(_) => {
                if depth == 0 {
                    last = range.start;
                }
                depth += 1;
            }
            Event::End(_) => depth = depth.saturating_sub(1),
            // A thematic break is a block of no events of its own.
            Event::Rule if depth == 0 => last = range.start,
            _ => {}
        }
    }
    last
}
