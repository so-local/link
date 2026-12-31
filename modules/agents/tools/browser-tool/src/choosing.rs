//! Choosing in a page's drop-down, and saying what it offers.

use anyhow::{Result, bail};
use serde_json::Value;

use crate::by_page;
use crate::fencing::PAGE;
use crate::tab::{Page, gone};

impl Page<'_> {
    /// Chooses `values` (each an option's text or value) in choice `n`:
    /// the one value of a choice of one, each value of a choice of many,
    /// its other options unchosen, as Playwright's `selectOption` does.
    pub fn select(&mut self, n: u64, values: &[String]) -> Result<Vec<String>> {
        self.tab.touch();
        self.forget_loading();
        let settings = crate::settings::get();
        let chosen = self.evaluate(&format!(
            "({})({n}, {}, {}, {})",
            include_str!("choose.js").trim(),
            serde_json::to_string(values)?,
            settings.option_chars,
            settings.note_bytes,
        ))?;
        if chosen.is_null() {
            bail!("{}", gone(n));
        }
        if chosen["one"] == true {
            bail!(
                "[{n}] is a choice of one: give one value, not {}",
                values.len()
            );
        }
        if let Some(error) = chosen["error"].as_str() {
            bail!("[{n}] is {error}: 'click' or 'type' it");
        }
        if let Some(missing) = chosen["missing"].as_array() {
            let missing: Vec<&str> = missing.iter().filter_map(Value::as_str).collect();
            bail!(
                "[{n}] has no option {missing:?}: it has these\n{}",
                options(&chosen["options"])?
            );
        }
        let mut notes = vec![format!(
            "Chose this in [{n}]:\n{}",
            options(&chosen["chose"])?
        )];
        self.after_input(&mut notes);
        Ok(notes)
    }
}

/// Options as `choose.js` says them, and how many it left out.
fn options(said: &Value) -> Result<String> {
    let text = said["text"].as_str().unwrap_or_default();
    let fenced = by_page(link_untrusted::Kind::Page, PAGE, text)?;
    Ok(match said["more"].as_u64() {
        None | Some(0) => fenced,
        Some(more) => format!("{fenced}\n[It has {more} more options.]"),
    })
}
