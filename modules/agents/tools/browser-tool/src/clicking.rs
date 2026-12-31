//! Clicking a part, and pointing at one: the browser says where the part is
//! and what's on top there, into frames and closed shadow roots, and
//! `place.js` whether a click on that is the part's.

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::by_page;
use crate::fencing::PAGE;
use crate::tab::{Page, gone};

/// The objects of the page's held while a click looks for its part.
const GROUP: &str = "link-click";

/// The events a click is.
const CLICKS: [&str; 7] = [
    "click",
    "focus",
    "focusin",
    "mousedown",
    "mouseup",
    "pointerdown",
    "pointerup",
];

/// A point in the window, in whole pixels, as the browser is asked of one.
pub(crate) type Point = (i64, i64);

/// What a click at a point would land on instead of its part.
#[derive(Debug, PartialEq)]
struct Other {
    kind: String,
    words: String,
}

impl Other {
    fn none() -> Self {
        Self {
            kind: "none".into(),
            words: String::new(),
        }
    }

    /// What `place.js` says is there.
    fn said(there: &Value) -> Result<Self> {
        let word = |name: &str| there[name].as_str().map(str::to_string);
        Ok(Self {
            kind: word("kind").context("the page said nothing of what's there")?,
            words: word("words").unwrap_or_default(),
        })
    }

    /// Why part `n` isn't clicked, and what to do instead.
    fn refused(&self, n: u64) -> anyhow::Error {
        let next = match self.kind.as_str() {
            "part" => {
                "A click on [{n}] would land on another part, in it or over it; it's this: \
                 {words}\nClick that if it's what you want, or close or scroll past what covers \
                 [{n}], then try again."
            }
            "frame" => {
                "A click on [{n}] would land in a frame of another site, whose parts can't be \
                 told from here; it's this: {words}\nTo use it, 'open' its address by itself."
            }
            "cover" => {
                "[{n}] is under another part of the page, which a click would land on instead; \
                 it's this: {words}\nClose or scroll past what covers it, then try again."
            }
            "dialog" => {
                "[{n}] takes no click while a dialog of the page is open; it's this: {words}\n\
                 Answer or close it, then try again."
            }
            "hidden" => {
                "What a click on [{n}] would press is hidden in a component of the page. Press \
                 Tab until it has the focus and then Enter, with 'key', or 'read' the page for \
                 another part that does the same."
            }
            "changed" => {
                "[{n}] changed as the pointer came, so it wasn't clicked; it's now this: \
                 {words}\nClick it again if that's what you want."
            }
            "late" => {
                "The click was pressed on [{n}], but by its end the page had put another part \
                 there; it's this: {words}\nThat part wasn't clicked. Read the page before \
                 clicking [{n}] again."
            }
            "lost" => {
                "The page heard nothing of the click on [{n}]: a script of its own or a frame of \
                 another site took it. Read the page before clicking [{n}] again."
            }
            _ => {
                "[{n}] takes no click where it stands: it has no room on the page, or lets clicks \
                 through. Press Tab until it has the focus and then Enter, with 'key', or 'read' \
                 the page for another part that does the same."
            }
        };
        let next = next.replace("{n}", &n.to_string());
        match self.words.is_empty() {
            true => anyhow::anyhow!("{}", next.replace(": {words}\n", ".\n")),
            false => match by_page(link_untrusted::Kind::Page, PAGE, &self.words) {
                Ok(words) => anyhow::anyhow!("{}", next.replace(" {words}", &format!("\n{words}"))),
                Err(err) => err,
            },
        }
    }
}

/// What came of a press.
enum Pressed {
    On,
    /// Begun, and what of it isn't the part's.
    Then(Other),
    /// Kept from the page, with what was there.
    Not(Other),
}

/// A part of the page as `place.js` holds it, and whether what's there must
/// be the part itself.
struct Held {
    object: String,
    exact: bool,
}

/// The window's size, and where in the page it is.
pub(crate) struct View {
    pub(crate) size: Point,
    at: Point,
}

impl Page<'_> {
    /// Clicks part `n`, for `call` pressing Enter after with `submit`: the
    /// pointer moved over it, which may change the page, then pressed only
    /// where the part still is and only while it's what the click began on,
    /// and what was `asked` about. One that moved from under the pointer is
    /// looked for again. What came of a press that didn't end on the part
    /// is said.
    pub(crate) fn click_on(
        &mut self,
        n: u64,
        call: &str,
        submit: bool,
        asked: Option<&str>,
    ) -> Result<Option<String>> {
        self.forget_loading();
        let clicked = self.click_found(n, call, submit, asked);
        self.let_go();
        clicked.map_err(|err| or_gone(err, n))
    }

    fn click_found(
        &mut self,
        n: u64,
        call: &str,
        submit: bool,
        asked: Option<&str>,
    ) -> Result<Option<String>> {
        let was = self.described(call, n, submit)?;
        if let Some(asked) = asked {
            was.is_asked(asked)?;
        }
        let part = self.part(n, true)?;
        let mut looks = crate::settings::get().click_looks;
        loop {
            looks -= 1;
            let at = match self.found(&part)? {
                Ok(at) => at,
                // Nothing there to say: it may not be laid out yet.
                Err(other) if other.kind == "none" && looks > 0 => {
                    self.drawn(&part)?;
                    continue;
                }
                Err(other) => return Err(other.refused(n)),
            };
            self.mouse("mouseMoved", at)?;
            let view = self.view()?;
            let over = "function() { return this.over(); }";
            let hit = self.hit(at, &view)?;
            let other = match self.on(&part, hit)? {
                None if self.said_of(&part.object, over, json!([]))? == true => {
                    self.tab.unheard = false;
                    // A list drawn again as it scrolls puts another's name
                    // on its rows.
                    let now = self.described(call, n, submit)?;
                    if now != was {
                        let changed = Other {
                            kind: "changed".into(),
                            words: now.part,
                        };
                        return Err(changed.refused(n));
                    }
                    match self.pressed(&part, &was.part, at, &view, hit)? {
                        Pressed::On => return Ok(None),
                        Pressed::Then(other) => return Ok(Some(other.refused(n).to_string())),
                        Pressed::Not(other) => other,
                    }
                }
                // It moved from under the pointer, or the page heard none.
                None if (looks == 0 || self.tab.unheard) && !self.takes_input()? => {
                    return self.clicked_inside(&part, &was, n, call, submit);
                }
                None => Other::none(),
                Some(other) => other,
            };
            if looks == 0 {
                return Err(other.refused(n));
            }
            self.drawn(&part)?;
        }
    }

    /// Clicks `part` from inside the page, which the browser sends no
    /// pointer: only what's on top where it is, as any click, and while
    /// it's what `was` seen.
    fn clicked_inside(
        &mut self,
        part: &Held,
        was: &crate::describing::Described,
        n: u64,
        call: &str,
        submit: bool,
    ) -> Result<Option<String>> {
        let now = self.described(call, n, submit)?;
        if now != *was {
            let changed = Other {
                kind: "changed".into(),
                words: now.part,
            };
            return Err(changed.refused(n));
        }
        let (x, y) = match self.found(part)? {
            Ok(at) => at,
            Err(other) => return Err(other.refused(n)),
        };
        // It looks at the name and at what's on top once more, as it presses.
        let press = "function(named, x, y) { return this.press(named, x, y); }";
        let pressed = self.asked(
            "Runtime.callFunctionOn",
            json!({"objectId": part.object, "functionDeclaration": press,
                "arguments": [{"value": was.part}, {"value": x}, {"value": y}],
                "returnByValue": true, "userGesture": true, "objectGroup": GROUP}),
        );
        let came = match pressed {
            Ok(pressed) => {
                thrown(&pressed)?;
                pressed["result"]["value"].clone()
            }
            Err(err) => {
                // The page the click left takes the answer with it.
                link_format::aside_failed("hear how a click ended", &format!("{err:#}"));
                return Ok(None);
            }
        };
        match (came["pressed"] == true, came["there"].is_null()) {
            (true, true) => Ok(None),
            (true, false) => {
                let there = Other::said(&came["there"])?;
                let late = Other {
                    kind: "late".into(),
                    words: there.words,
                };
                Ok(Some(late.refused(n).to_string()))
            }
            (false, false) => Err(Other::said(&came["there"])?.refused(n)),
            (false, true) => Err(Other::none().refused(n)),
        }
    }

    /// Waits until the page is drawn again.
    fn drawn(&self, part: &Held) -> Result<()> {
        self.awaited(
            &part.object,
            "function() { return this.drawn(); }",
            json!([]),
        )
    }

    /// Presses `part`, named `named`, at `at`, where `hit` was: the page's
    /// scripts run between any look and the press, so `place.js` looks once
    /// more as the press comes, and stops one that isn't the part's.
    fn pressed(
        &self,
        part: &Held,
        named: &str,
        at: Point,
        view: &View,
        hit: Option<i64>,
    ) -> Result<Pressed> {
        let guard = "function(named) { return this.guard(named); }";
        let sent = self
            .awaited(&part.object, guard, json!([{"value": named}]))
            .and_then(|()| {
                // The last thing asked before the press.
                let still = self.hit(at, view)? == hit;
                if still {
                    self.mouse("mousePressed", at)?;
                    self.mouse("mouseReleased", at)?;
                }
                Ok(still)
            });
        let unguard = "function() { return this.unguard(); }";
        let came = self.said_of(&part.object, unguard, json!([]));
        if !sent? {
            came?;
            return Ok(Pressed::Not(Other::none()));
        }
        let came = match came {
            Ok(came) => came,
            Err(err) => {
                // The page the click left takes the guard with it.
                link_format::aside_failed("hear how a click ended", &format!("{err:#}"));
                return Ok(Pressed::On);
            }
        };
        let there = match came["there"].is_null() {
            true => None,
            false => Some(Other::said(&came["there"])?),
        };
        let of = |kind: &str, words| {
            Pressed::Then(Other {
                kind: kind.into(),
                words,
            })
        };
        Ok(match (came["pressed"] == true, there) {
            (true, None) => Pressed::On,
            (true, Some(there)) => of("late", there.words),
            (false, Some(there)) => Pressed::Not(there),
            (false, None) => of("lost", String::new()),
        })
    }

    /// Moves the pointer over part `n`, or over a part in it.
    pub(crate) fn point_at(&mut self, n: u64) -> Result<()> {
        self.forget_loading();
        let pointed = self
            .part(n, false)
            .and_then(|part| match self.found(&part)? {
                Ok(at) => {
                    self.mouse("mouseMoved", at)?;
                    let over = "function() { return this.over(); }";
                    match self.said_of(&part.object, over, json!([]))? == true {
                        true => Ok(()),
                        false => self.needs_hearing(),
                    }
                }
                Err(other) => Err(other.refused(n)),
            });
        self.let_go();
        pointed.map_err(|err| or_gone(err, n))
    }

    /// Scrolls part `n` into view.
    pub(crate) fn show(&mut self, n: u64) -> Result<()> {
        let shown = self.part(n, false).and_then(|part| self.center(&part));
        self.let_go();
        shown.map_err(|err| or_gone(err, n))
    }

    /// Scrolls `part` to the window's middle.
    fn center(&self, part: &Held) -> Result<()> {
        let center = "function() { this.center(); }";
        self.said_of(&part.object, center, json!([])).map(|_| ())
    }

    /// Part `n`, scrolled into view, as `place.js` holds it.
    fn part(&mut self, n: u64, exact: bool) -> Result<Held> {
        // The world, made anew where the page changed.
        self.evaluate("0")?;
        let world = self.world()?;
        let made = self.asked(
            "Runtime.evaluate",
            json!({"contextId": world, "objectGroup": GROUP, "expression": format!(
                "({})({n}, {}, {exact})",
                include_str!("place.js").trim(),
                crate::settings::get().click_inside
            )}),
        )?;
        thrown(&made)?;
        let object = object(&made["result"]).with_context(|| gone(n))?;
        Ok(Held { object, exact })
    }

    /// A point where `part` is and takes a click, or what's there instead,
    /// at the first point where anything is. It's scrolled to the middle
    /// only where it has none as it is.
    fn found(&mut self, part: &Held) -> Result<Result<Point, Other>> {
        if let Ok(at) = self.look(part)? {
            return Ok(Ok(at));
        }
        let blocked = "function() { return this.blocked(); }";
        let dialog = self.said_of(&part.object, blocked, json!([]))?;
        if !dialog.is_null() {
            return Ok(Err(Other::said(&dialog)?));
        }
        self.center(part)?;
        self.look(part)
    }

    /// [`Self::found`], with the page as it's scrolled.
    fn look(&mut self, part: &Held) -> Result<Result<Point, Other>> {
        let settings = crate::settings::get();
        let view = self.view()?;
        let room = self.said_of(&part.object, "function() { return this.room; }", json!([]))?;
        let room: [f64; 4] = serde_json::from_value(room).context("reading a part's room")?;
        let (mut left, mut tries, mut other) = (settings.click_boxes, settings.click_tries, None);
        'boxes: for i in 0.. {
            let Some(element) = self.held_of(part, "box", i)? else {
                break;
            };
            for quad in self.quads(&element)? {
                if left == 0 {
                    break 'boxes;
                }
                left -= 1;
                for at in points(&quad, &settings.click_points, &room) {
                    if tries == 0 {
                        break 'boxes;
                    }
                    tries -= 1;
                    let hit = self.hit(at, &view)?;
                    match self.on(part, hit)? {
                        None => return Ok(Ok(at)),
                        Some(there) if there.kind != "none" => {
                            other.get_or_insert(there);
                        }
                        Some(_) => {}
                    }
                }
            }
        }
        Ok(Err(other.unwrap_or_else(Other::none)))
    }

    /// The `i`th of what `place.js` holds of `part` as `name`.
    fn held_of(&self, part: &Held, name: &str, i: usize) -> Result<Option<String>> {
        let of = format!("function(i) {{ return this.{name}(i); }}");
        let held = self.called(&part.object, &of, json!([{"value": i}]), false)?;
        Ok(object(&held))
    }

    pub(crate) fn view(&self) -> Result<View> {
        let view = self.asked("Page.getLayoutMetrics", json!({}))?;
        let view = &view["cssLayoutViewport"];
        let number = |name: &str| view[name].as_i64().context("the browser said no size");
        Ok(View {
            size: (number("clientWidth")?, number("clientHeight")?),
            at: (number("pageX")?, number("pageY")?),
        })
    }

    /// Where the boxes of `element` are in the window, each by its corners:
    /// one for each line of a link over several, and none for one with no
    /// room.
    fn quads(&self, element: &str) -> Result<Vec<[f64; 8]>> {
        let quads = match self.asked("DOM.getContentQuads", json!({"objectId": element})) {
            Err(err) if format!("{err:#}").contains("Could not compute content quads") => {
                return Ok(Vec::new());
            }
            quads => quads?,
        };
        serde_json::from_value(quads["quads"].clone()).context("reading where a part is")
    }

    /// The node a click at `at` lands on, by the browser's number.
    pub(crate) fn hit(&self, at: Point, view: &View) -> Result<Option<i64>> {
        let (x, y) = at;
        if x < 0 || y < 0 || x >= view.size.0 || y >= view.size.1 {
            return Ok(None);
        }
        // It's asked by the place in the page, not in the window.
        let hit = self.asked(
            "DOM.getNodeForLocation",
            json!({"x": x + view.at.0, "y": y + view.at.1}),
        );
        match hit {
            Err(err) if format!("{err:#}").contains("No node found") => Ok(None),
            hit => {
                let node = hit?["backendNodeId"].as_i64();
                node.context("the browser gave no node").map(Some)
            }
        }
    }

    /// What a click on `hit` would land on instead of `part`: none where
    /// it's the part's.
    fn on(&mut self, part: &Held, hit: Option<i64>) -> Result<Option<Other>> {
        let Some(hit) = hit else {
            return Ok(Some(Other::none()));
        };
        let world = self.world()?;
        let node = self.asked(
            "DOM.resolveNode",
            json!({"backendNodeId": hit, "executionContextId": world,
                "objectGroup": GROUP}),
        )?;
        // Another site's document isn't the tool's world's to hold.
        let Some(node) = object(&node["object"]) else {
            return Ok(Some(Other {
                kind: "frame".into(),
                words: String::new(),
            }));
        };
        let there = self.said_of(
            &part.object,
            "function(hit) { return this.on(hit); }",
            json!([{"objectId": node}]),
        )?;
        match there.is_null() {
            false => Other::said(&there).map(Some),
            true if part.exact => self.hears(part, &node),
            true => Ok(None),
        }
    }

    /// What hears a click on `hit` before `part`, that only the browser
    /// knows of: a script listening on what's between them, or what a
    /// closed shadow root draws there.
    fn hears(&self, part: &Held, hit: &str) -> Result<Option<Other>> {
        let hidden = || {
            Ok(Some(Other {
                kind: "hidden".into(),
                words: String::new(),
            }))
        };
        let described = |node: &str| self.asked("DOM.describeNode", json!({"objectId": node}));
        let roots = &described(hit)?["node"]["shadowRoots"];
        let closed = roots
            .as_array()
            .is_some_and(|roots| roots.iter().any(|root| root["shadowRootType"] == "closed"));
        let worded = "function() { return [...globalThis.__linkOf(this, 'childNodes')].some((node) => \
                      globalThis.__linkOf(node, 'nodeType') === Node.TEXT_NODE && \
                      node.data.trim() !== ''); }";
        if closed && self.said_of(hit, worded, json!([]))? == true {
            return hidden();
        }
        for i in 0.. {
            let Some(node) = self.held_of(part, "below", i)? else {
                break;
            };
            let of = described(&node)?;
            // The page's scripts' listeners are told of in their own world.
            let theirs = self.asked(
                "DOM.resolveNode",
                json!({"backendNodeId": of["node"]["backendNodeId"], "objectGroup": GROUP}),
            )?;
            let theirs = object(&theirs["object"]).context("the browser gave no node")?;
            let listened =
                self.asked("DOMDebugger.getEventListeners", json!({"objectId": theirs}))?;
            let clicks = |listener: &Value| {
                listener["type"]
                    .as_str()
                    .is_some_and(|event| CLICKS.contains(&event))
            };
            if listened["listeners"]
                .as_array()
                .is_some_and(|all| all.iter().any(clicks))
            {
                let another = self.said_of(
                    &part.object,
                    "function(node) { return this.another(node); }",
                    json!([{"objectId": node}]),
                )?;
                // Nothing where it's the part's own.
                if !another.is_null() {
                    return Other::said(&another).map(Some);
                }
            }
            // `place.js` sees no slot of a closed root.
            let unseen = "function() { return !globalThis.__linkOf(this, 'assignedSlot'); }";
            if of["node"]["assignedSlot"].is_object()
                && self.said_of(&node, unseen, json!([]))? == true
            {
                return hidden();
            }
        }
        Ok(None)
    }

    /// The value of `function` called on object `on` with `arguments`.
    pub(crate) fn said_of(&self, on: &str, function: &str, arguments: Value) -> Result<Value> {
        Ok(self.called(on, function, arguments, true)?["value"].clone())
    }

    /// Calls `function` on object `on`, and waits until it's done.
    fn awaited(&self, on: &str, function: &str, arguments: Value) -> Result<()> {
        let said = self.asked(
            "Runtime.callFunctionOn",
            json!({"objectId": on, "functionDeclaration": function, "arguments": arguments, "awaitPromise": true,
                "objectGroup": GROUP}),
        )?;
        thrown(&said)
    }

    fn called(&self, on: &str, function: &str, arguments: Value, value: bool) -> Result<Value> {
        let said = self.asked(
            "Runtime.callFunctionOn",
            json!({"objectId": on, "functionDeclaration": function, "arguments": arguments,
                "returnByValue": value, "objectGroup": GROUP}),
        )?;
        thrown(&said)?;
        Ok(said["result"].clone())
    }

    pub(crate) fn asked(&self, method: &str, params: Value) -> Result<Value> {
        self.cdp.call(
            method,
            params,
            Some(&self.tab.session),
            crate::settings::get().call(),
        )
    }

    /// Lets go of what a click held of the page.
    fn let_go(&self) {
        self.let_go_of(GROUP);
    }

    /// Lets go of what's held of the page as `group`.
    pub(crate) fn let_go_of(&self, group: &str) {
        let released = self.asked("Runtime.releaseObjectGroup", json!({"objectGroup": group}));
        if let Err(err) = released {
            // A page left since holds none of it.
            link_format::aside_failed("let go of a page's parts", &format!("{err:#}"));
        }
    }

    /// Tells the page of mouse event `kind` at a point in its window.
    pub(crate) fn mouse(&self, kind: &str, (x, y): Point) -> Result<()> {
        let mut event = json!({"type": kind, "x": x, "y": y});
        if kind != "mouseMoved" {
            event["button"] = json!("left");
            event["clickCount"] = json!(1);
        }
        self.asked("Input.dispatchMouseEvent", event).map(|_| ())
    }
}

/// `err`, or that part `n` is gone where the page went from under the call.
fn or_gone(err: anyhow::Error, n: u64) -> anyhow::Error {
    let said = format!("{err:#}");
    let left = [
        "Cannot find context",
        "Could not find object",
        "No node with given id",
    ];
    match left.iter().any(|words| said.contains(words)) {
        true => anyhow::anyhow!("{}", gone(n)),
        false => err,
    }
}

pub(crate) fn object(result: &Value) -> Option<String> {
    result["objectId"].as_str().map(str::to_string)
}

fn thrown(said: &Value) -> Result<()> {
    if let Some(thrown) = said.get("exceptionDetails") {
        let words = thrown["exception"]["description"].as_str();
        bail!("the page: {}", words.unwrap_or("an error"));
    }
    Ok(())
}

/// The points of `quad` to look at: `shares` of its width at each of its
/// height, however it's turned, in the `room` of it that's the part's (the
/// shares its left, top, right and bottom are at).
fn points(quad: &[f64; 8], shares: &[f64], room: &[f64; 4]) -> Vec<Point> {
    let [ax, ay, bx, by, cx, cy, dx, dy] = *quad;
    let between = |a: f64, b: f64, c: f64, d: f64, u: f64, v: f64| {
        let (top, bottom) = (a + (b - a) * u, d + (c - d) * u);
        (top + (bottom - top) * v).floor() as i64
    };
    let mut points = Vec::new();
    let [left, top, right, bottom] = *room;
    for v in shares.iter().map(|v| top + (bottom - top) * v) {
        for u in shares.iter().map(|u| left + (right - left) * u) {
            let at = (between(ax, bx, cx, dx, u, v), between(ay, by, cy, dy, u, v));
            if !points.contains(&at) {
                points.push(at);
            }
        }
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHOLE: [f64; 4] = [0.0, 0.0, 1.0, 1.0];

    /// The middle comes first, and a turned box's points are its own.
    #[test]
    fn a_boxs_points_are_inside_it() {
        let flat = points(
            &[10.0, 10.0, 110.0, 10.0, 110.0, 30.0, 10.0, 30.0],
            &[0.5, 0.25],
            &WHOLE,
        );
        assert_eq!(flat, [(60, 20), (35, 20), (60, 15), (35, 15)]);
        let turned = points(
            &[50.0, 0.0, 100.0, 50.0, 50.0, 100.0, 0.0, 50.0],
            &[0.5, 0.25],
            &WHOLE,
        );
        assert_eq!(turned, [(50, 50), (37, 37), (62, 37), (50, 25)]);
        // One pixel is looked at once.
        assert_eq!(
            points(
                &[3.0, 3.0, 3.5, 3.0, 3.5, 3.5, 3.0, 3.5],
                &[0.5, 0.25],
                &WHOLE
            ),
            [(3, 3)]
        );
        // An image map's area has only its own room.
        let area = [0.5, 0.0, 1.0, 1.0];
        let quad = [0.0, 0.0, 100.0, 0.0, 100.0, 20.0, 0.0, 20.0];
        assert_eq!(points(&quad, &[0.5], &area), [(75, 10)]);
    }

    #[test]
    fn a_refusal_says_what_to_do() {
        for kind in [
            "part", "frame", "cover", "dialog", "hidden", "changed", "none",
        ] {
            for words in ["", "x"] {
                let other = Other {
                    kind: kind.into(),
                    words: words.into(),
                };
                let said = other.refused(7).to_string();
                assert!(said.contains("[7]") && !said.contains(['{', '}']), "{said}");
            }
        }
    }
}
