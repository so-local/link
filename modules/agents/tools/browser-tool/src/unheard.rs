//! A page the browser sends no pointer or key: Chromium takes them all
//! while a dialog of its own is open over the page, such as one asking
//! whether to open another program. No screenshot shows it, DevTools can't
//! close it, and it stays from one page of a host to the next. What's done
//! on such a page is done from inside it, until it's opened again.

use std::time::Instant;

use anyhow::{Result, bail};
use serde_json::json;

use crate::clicking::{Point, object};
use crate::tab::Page;

/// The objects of the page's held to tell whether it hears, apart from a
/// click's own.
const GROUP: &str = "link-hears";

/// Said with what was done from inside a page.
pub(crate) const INSIDE: &str = "A dialog of the browser's own is open over the page and takes \
     every click and key, so this was done from inside the page. 'open' a page to close it.";

/// Said as a page is opened past such a dialog.
const LEFT: &str = "The browser's own dialog over the page before was closed, and 'back' \
     doesn't go back past here.";

/// Why something only the pointer or the keys can do wasn't.
const UNHEARD: &str = "The page heard nothing: a dialog of the browser's own is open over it and \
     takes every click and key. 'open' the page again, which closes it, then try again.";

impl Page<'_> {
    /// Whether the browser sends the page the pointer: one moved over a
    /// place of its own is heard by a listener. Where every place looked at
    /// is a frame's, even one in a component, it can't be told, which counts
    /// as heard.
    pub(crate) fn takes_input(&mut self) -> Result<bool> {
        let Some((x, y)) = self.own_place()? else {
            return Ok(true);
        };
        self.evaluate(
            "globalThis.__linkMoved = false; addEventListener('mousemove', (e) => { \
             if (e.isTrusted) globalThis.__linkMoved = true; }, { capture: true, once: true }); 0",
        )?;
        // Two places, as one it's at already may be no move.
        self.mouse("mouseMoved", (x + 1, y))?;
        self.mouse("mouseMoved", (x, y))?;
        let heard = self.evaluate("globalThis.__linkMoved !== false")? == true;
        self.tab.unheard = !heard;
        Ok(heard)
    }

    /// A place in the window where the page itself is on top, no frame.
    fn own_place(&mut self) -> Result<Option<Point>> {
        let view = self.view()?;
        let world = self.world()?;
        let own = "function() { return this.ownerDocument === document && \
                   !/^(I?FRAME|EMBED|OBJECT|FENCEDFRAME)$/.test(this.nodeName); }";
        let shares = &crate::settings::get().hears_points;
        let at = |share: f64, size: i64| (size as f64 * share) as i64;
        let mut found = None;
        for (v, u) in shares
            .iter()
            .flat_map(|v| shares.iter().map(move |u| (*v, *u)))
        {
            let place = (at(u, view.size.0), at(v, view.size.1));
            let Some(node) = self.hit(place, &view)? else {
                continue;
            };
            let node = self.asked(
                "DOM.resolveNode",
                json!({"backendNodeId": node, "executionContextId": world, "objectGroup": GROUP}),
            )?;
            // Another site's document isn't the tool's world's to hold.
            let Some(node) = object(&node["object"]) else {
                continue;
            };
            if self.said_of(&node, own, json!([]))? == true {
                found = Some(place);
                break;
            }
        }
        self.let_go_of(GROUP);
        Ok(found)
    }

    /// Refuses what a page that hears nothing can't do.
    pub(crate) fn needs_hearing(&mut self) -> Result<()> {
        match self.takes_input()? {
            true => Ok(()),
            false => bail!("{UNHEARD}"),
        }
    }

    /// Listens for the key about to be pressed, where the focus is. A frame
    /// that can't be seen into, another site's or one in a closed component,
    /// keeps its own, so there it isn't told.
    fn listen_for_key(&mut self) -> Result<()> {
        self.evaluate("delete globalThis.__linkKeyed; 0")?;
        let world = self.world()?;
        let focused = self.asked(
            "Runtime.evaluate",
            json!({"contextId": world, "objectGroup": GROUP, "expression": format!(
                "({})()?.e", include_str!("focused.js").trim()
            )}),
        )?;
        let Some(focused) = object(&focused["result"]) else {
            return Ok(());
        };
        let described = self.asked("DOM.describeNode", json!({"objectId": focused}))?;
        self.let_go_of(GROUP);
        let closed = described["node"]["shadowRoots"]
            .as_array()
            .is_some_and(|roots| roots.iter().any(|root| root["shadowRootType"] == "closed"));
        if closed {
            return Ok(());
        }
        self.evaluate(&format!(
            "(() => {{ const at = ({})(); if (!at) return; globalThis.__linkKeyed = false; \
             at.view.addEventListener('keydown', (e) => {{ \
             if (e.isTrusted) globalThis.__linkKeyed = true; }}, {{ capture: true, once: true }}); \
             }})()",
            include_str!("focused.js").trim()
        ))
        .map(|_| ())
    }

    /// Whether the key pressed since [`Self::listen_for_key`] came.
    fn key_came(&mut self) -> bool {
        // A page the key left has a new world, which was told nothing.
        let came = self
            .evaluate("String(globalThis.__linkKeyed)")
            .and_then(|heard| match heard.as_str() {
                Some("false") => self.takes_input(),
                Some("true") => {
                    self.tab.unheard = false;
                    Ok(true)
                }
                _ => Ok(true),
            });
        came.unwrap_or_else(|err| {
            link_format::aside_failed("hear whether a key came", &format!("{err:#}"));
            true
        })
    }

    /// Presses `combo`: on a page that hears no key, Enter's work is done
    /// from inside it, and any other is refused.
    pub(crate) fn key_heard(&mut self, combo: &str) -> Result<()> {
        self.listen_for_key()?;
        self.key(combo)?;
        match self.key_came() {
            true => Ok(()),
            false if combo == "Enter" => self.enter_inside(),
            false => self.needs_hearing(),
        }
    }

    /// Goes to a blank page where the browser has a dialog of its own over
    /// this one, which closes as the tab leaves the host: whether it did.
    pub(crate) fn leave_dialog(&mut self, notes: &mut Vec<String>) -> Result<bool> {
        if !std::mem::take(&mut self.tab.unheard) {
            return Ok(false);
        }
        self.forget_loading();
        let settings = crate::settings::get();
        self.cdp.call(
            "Page.navigate",
            json!({"url": "about:blank"}),
            Some(&self.tab.session),
            settings.call(),
        )?;
        self.loaded(Instant::now() + settings.load(), notes)?;
        notes.push(LEFT.into());
        Ok(true)
    }

    /// Has going back never reach the blank page [`Self::leave_dialog`]
    /// passed through.
    pub(crate) fn forget_blank(&self) {
        link_format::Reported::reported(
            self.cdp.call(
                "Page.resetNavigationHistory",
                json!({}),
                Some(&self.tab.session),
                crate::settings::get().call(),
            ),
            "forget the blank page before this one",
        );
    }

    /// Does what Enter does where the page's focus is, from inside it.
    fn enter_inside(&mut self) -> Result<()> {
        self.evaluate(&format!(
            "({})(({})()?.e)",
            include_str!("enter.js").trim(),
            include_str!("focused.js").trim()
        ))
        .map(|_| ())
    }
}
