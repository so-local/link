//! What a conversation would leave behind in the browser: the tabs its page
//! opened after its call.

use std::time::Instant;

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};

use crate::cdp::Cdp;

/// Every page the browser has open, as DevTools tells each (`TargetInfo`).
pub(crate) fn pages(cdp: &Cdp) -> Result<Vec<Value>> {
    let mut targets = cdp.call(
        "Target.getTargets",
        // Pages alone: a page may hold any number of frames and workers.
        json!({"filter": [{"type": "page"}]}),
        None,
        crate::settings::get().call(),
    )?;
    let Some(Value::Array(targets)) = targets.get_mut("targetInfos").map(Value::take) else {
        bail!("the browser named no pages");
    };
    Ok(targets)
}

/// A page's ID, as DevTools names it.
pub(crate) fn id(page: &Value) -> &str {
    page["targetId"].as_str().unwrap_or_default()
}

/// The browser's own first page: the one it started with, or one made
/// where it hasn't opened it yet.
pub(crate) fn first(cdp: &Cdp) -> Result<String> {
    if let Some(page) = pages(cdp)?.first() {
        return Ok(id(page).to_string());
    }
    let made = cdp.call(
        "Target.createTarget",
        json!({"url": "about:blank"}),
        None,
        crate::settings::get().call(),
    )?;
    Ok(made["targetId"]
        .as_str()
        .context("the browser made no page")?
        .to_string())
}

/// Closes each page in the profile's context that's none of `kept`, nor
/// one a page of `kept` opened, which that conversation's next call
/// takes. One that fails to close is no reason to leave another, and one
/// may open more until it's gone, so it looks again until none is left,
/// for as long as the browser is given to close.
#[expect(
    clippy::disallowed_methods,
    reason = "polls until the closed tabs are gone"
)]
pub(crate) fn close_strays(cdp: &Cdp, kept: &[&str]) -> Result<()> {
    let settings = crate::settings::get();
    let deadline = Instant::now() + settings.close();
    // The profile's context, which `kept`'s first, the browser's own
    // page, is in.
    let mut context = None;
    loop {
        let pages = pages(cdp)?;
        if context.is_none() {
            context = kept
                .first()
                .and_then(|first| pages.iter().find(|page| id(page) == *first))
                .map(|page| page["browserContextId"].clone());
        }
        let context = context
            .as_ref()
            .context("the browser doesn't name its own first page")?;
        let strays: Vec<&str> = pages
            .iter()
            .filter(|page| page["browserContextId"] == *context)
            .filter(|page| {
                let opener = page["openerId"].as_str();
                !kept.contains(&id(page)) && !opener.is_some_and(|by| kept.contains(&by))
            })
            .map(id)
            .collect();
        if strays.is_empty() {
            return Ok(());
        }
        let mut failed = None;
        for stray in &strays {
            let closed = cdp.call(
                "Target.closeTarget",
                json!({"targetId": stray}),
                None,
                settings.call(),
            );
            if let Err(err) = closed {
                failed = Some(err);
            }
        }
        if Instant::now() >= deadline || cdp.ended() {
            let left = strays.len();
            return Err(match failed {
                Some(err) => err.context(format!("{left} stayed open")),
                None => anyhow!("{left} stayed open"),
            });
        }
        std::thread::sleep(settings.end_poll());
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};

    use super::*;

    /// A tab failing to close leaves no other open, one opened meanwhile
    /// closes too, and a blank one no page is named as opening is closed
    /// like any other: only the browser's own first page stays, with
    /// each conversation's and what it opened.
    #[test]
    fn every_stray_closes_past_a_failure() {
        let (to_browser_r, to_browser_w) = std::io::pipe().unwrap();
        let (from_browser_r, mut from_browser_w) = std::io::pipe().unwrap();
        std::thread::spawn(move || {
            let page = |id: &str, by: Option<&str>| {
                let mut page = json!({"targetId": id, "type": "page", "url": "about:blank",
                    "browserContextId": "profile"});
                if let Some(by) = by {
                    page["openerId"] = json!(by);
                }
                page
            };
            let mut open = vec![
                page("first", None),
                page("held", None),
                page("held's", Some("held")),
                page("stuck", Some("gone")),
                page("blank", None),
            ];
            let mut stuck = true;
            let mut reader = BufReader::new(to_browser_r);
            loop {
                let mut bytes = Vec::new();
                if reader.read_until(0, &mut bytes).unwrap() == 0 {
                    return;
                }
                bytes.pop();
                let call: Value = serde_json::from_slice(&bytes).unwrap();
                let answer = if call["method"] == "Target.getTargets" {
                    json!({"id": call["id"], "result": {"targetInfos": open}})
                } else if call["params"]["targetId"] == "stuck" && std::mem::take(&mut stuck) {
                    json!({"id": call["id"], "error": {"message": "not now"}})
                } else {
                    open.retain(|page| page["targetId"] != call["params"]["targetId"]);
                    if call["params"]["targetId"] == "blank" {
                        open.push(page("later", None));
                    }
                    json!({"id": call["id"], "result": {}})
                };
                from_browser_w
                    .write_all(format!("{answer}\0").as_bytes())
                    .unwrap();
            }
        });
        let keep = crate::cdp::Keep {
            methods: Vec::new(),
            bytes: 0,
            message: 1 << 20,
            answer: Box::new(|_| None),
            through: None,
        };
        let cdp = Cdp::new(to_browser_w, from_browser_r, keep);
        close_strays(&cdp, &["first", "held"]).unwrap();
        let left = pages(&cdp).unwrap();
        let left: Vec<&str> = left.iter().map(id).collect();
        assert_eq!(left, ["first", "held", "held's"]);
    }
}
