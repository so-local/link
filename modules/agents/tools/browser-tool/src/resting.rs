//! The browser at rest: closed once no conversation has used it for a
//! while, as it holds hundreds of megabytes, and back at the next call. A
//! page's address and the cookies a closing browser forgets are kept in
//! this process meanwhile, never on disk.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::cdp::Cdp;
use crate::{Browser, Engine, Who, guard, leaving, settings};

/// What a conversation's page had as it was closed for being unused.
pub(crate) struct Left {
    /// Where it was: none for a page that never opened one.
    address: Option<String>,
    /// Whether something done on a page led there ([`crate::tab::Tab`]).
    reached: bool,
    /// A context's own cookies, gone with it: none for the profile's.
    cookies: Vec<Value>,
}

/// A conversation's page, as the choice of which to close reads it.
pub(crate) struct Used {
    pub who: Who,
    /// When a call last used it.
    pub at: Instant,
    /// How long it stays unused.
    pub idle: Duration,
}

impl Used {
    fn until(&self) -> Instant {
        self.at + self.idle
    }
}

/// The pages of `used` to close at `now`, before `who`'s call where one
/// comes: each unused for its time, and past `pages_max`, with `who`'s
/// counted, the least recently used. Never `who`'s own.
pub(crate) fn evicted(used: &[Used], who: Option<&Who>, now: Instant) -> Vec<Who> {
    let mut others: Vec<&Used> = used.iter().filter(|u| Some(&u.who) != who).collect();
    others.sort_by_key(|used| used.at);
    let room = settings::get().pages_max - usize::from(who.is_some());
    let over = others.len().saturating_sub(room);
    others
        .iter()
        .enumerate()
        .filter(|(n, used)| *n < over || now >= used.until())
        .map(|(_, used)| used.who.clone())
        .collect()
}

impl Browser {
    /// Each page, and until when it stays.
    fn used(&self) -> Vec<Used> {
        let settings = settings::get();
        let idle = |tab: &crate::tab::Tab| {
            let idle = self.config.idle.unwrap_or(settings.idle(tab.touched));
            match tab.waits {
                true => idle
                    .max(settings.asked_idle())
                    .max(self.config.asked_idle.unwrap_or_default()),
                false => idle,
            }
        };
        self.tabs
            .iter()
            .map(|(who, tab)| Used {
                who: who.clone(),
                at: tab.used,
                idle: idle(tab),
            })
            .collect()
    }

    /// How long the browser stays with no page open.
    fn idle(&self) -> Duration {
        self.config.idle.unwrap_or(settings::get().idle(false))
    }

    /// How long from `now` until something rests ([`Self::rest`]): none
    /// while no browser runs.
    pub fn rests_in(&self, now: Instant) -> Option<Duration> {
        self.engine.as_ref()?;
        let first = self.used().iter().map(Used::until).min();
        let until = first.unwrap_or(self.at + self.idle());
        Some(until.saturating_duration_since(now))
    }

    /// Closes each page unused for its time at `now`, and the browser with
    /// the last: the next call finds it where it was.
    pub fn rest(&mut self, now: Instant) {
        self.make_room(None, now);
        let unused = now.saturating_duration_since(self.at) >= self.idle();
        if self.engine.is_some() && self.tabs.is_empty() && unused {
            self.let_go();
        }
    }

    /// A call was answered: its page is unused from now.
    pub(crate) fn answered(&mut self) {
        self.at = Instant::now();
        let caller = self.caller.take();
        if let Some(tab) = caller.and_then(|who| self.tabs.get_mut(&who)) {
            tab.used = self.at;
        }
    }

    /// `who`'s owner is being asked about a call on its page, which stays
    /// for the answer.
    pub(crate) fn waits(&mut self, who: &Who) {
        if let Some(tab) = self.tabs.get_mut(who) {
            tab.waits = true;
        }
    }

    /// Closes the pages that `who`'s call at `now`, or none, leaves no
    /// room for, keeping what each had.
    pub(crate) fn make_room(&mut self, who: Option<&Who>, now: Instant) {
        let gone = evicted(&self.used(), who, now);
        if gone.is_empty() {
            return;
        }
        let open = self
            .engine
            .as_ref()
            .map(|engine| leaving::pages(&engine.cdp));
        let open = match open {
            Some(Ok(open)) => open,
            Some(Err(why)) => {
                link_format::aside_failed(
                    "read where the browser's pages were",
                    &format!("{why:#}"),
                );
                Vec::new()
            }
            None => Vec::new(),
        };
        for who in gone {
            let left = self.left_of(&who, &open);
            self.drop_tab(&who);
            // The oldest let go past the most kept.
            self.left.retain(|(other, _)| *other != who);
            self.left.push((who, left));
            let over = self.left.len().saturating_sub(settings::get().left_max);
            self.left.drain(..over);
        }
    }

    /// What `who`'s page has, among the pages `open`.
    fn left_of(&self, who: &Who, open: &[Value]) -> Left {
        let (Some(tab), Some(engine)) = (self.tabs.get(who), &self.engine) else {
            return Left {
                address: None,
                reached: false,
                cookies: Vec::new(),
            };
        };
        let address = open
            .iter()
            .find(|page| leaving::id(page) == tab.target)
            .and_then(|page| page["url"].as_str())
            .filter(|url| url.len() <= settings::get().left_address_bytes)
            // Only one a call may open: none for a blank page.
            .filter(|url| guard::allowed(url, &self.private).is_ok())
            .map(str::to_string);
        Left {
            address,
            reached: tab.reached,
            cookies: tab
                .context
                .as_deref()
                .map_or(Vec::new(), |context| cookies(&engine.cdp, Some(context))),
        }
    }

    /// Takes what `who`'s page had when it was closed for being unused,
    /// its cookies put back in `context`: the address it was at, and whether
    /// something done on a page led there.
    pub(crate) fn taken_up(&mut self, who: &Who, context: Option<&str>) -> Option<(String, bool)> {
        let at = self.left.iter().position(|(other, _)| other == who)?;
        let (_, left) = self.left.remove(at);
        if let Some(engine) = &self.engine {
            bake(&engine.cdp, context, &left.cookies);
        }
        left.address.map(|address| (address, left.reached))
    }

    /// Forgets what `who`'s closed page had: whether it had any.
    pub(crate) fn forget(&mut self, who: &Who) -> bool {
        let before = self.left.len();
        self.left.retain(|(other, _)| other != who);
        self.left.len() < before
    }

    /// Closes the browser, keeping the cookies of the profile that end
    /// with it, a sign-in's often, for the next one started here.
    pub(crate) fn let_go(&mut self) {
        if let Some(engine) = &self.engine {
            self.jar = cookies(&engine.cdp, None);
            self.jar.retain(|cookie| cookie["session"] == true);
        }
        self.quit();
    }

    /// Gives `engine`, just started, what [`Self::let_go`] kept.
    pub(crate) fn fill(&mut self, engine: &Engine) {
        bake(&engine.cdp, None, &std::mem::take(&mut self.jar));
    }
}

/// The cookies of browser context `context`, the profile's for none.
fn cookies(cdp: &Cdp, context: Option<&str>) -> Vec<Value> {
    let got = cdp.call(
        "Storage.getCookies",
        of(context),
        None,
        settings::get().call(),
    );
    match got {
        Ok(mut got) => match got["cookies"].take() {
            Value::Array(cookies) => cookies,
            _ => Vec::new(),
        },
        // Its error alone, never a cookie.
        Err(why) => {
            link_format::aside_failed("keep the browser's cookies", &format!("{why:#}"));
            Vec::new()
        }
    }
}

/// Puts `cookies`, as [`cookies`] read them, in browser context `context`:
/// one by one where the browser refuses them together, as one it won't take
/// refuses every other's.
fn bake(cdp: &Cdp, context: Option<&str>, cookies: &[Value]) {
    if cookies.is_empty() {
        return;
    }
    let put = |cookies: &[Value]| {
        let mut params = of(context);
        params["cookies"] = cookies.iter().map(given).collect();
        cdp.call("Storage.setCookies", params, None, settings::get().call())
    };
    if put(cookies).is_ok() {
        return;
    }
    for cookie in cookies {
        // Its error alone, never a cookie.
        link_format::Reported::reported(
            put(std::slice::from_ref(cookie)),
            "give the browser one of its cookies back",
        );
    }
}

/// DevTools' parameters naming browser context `context`.
fn of(context: Option<&str>) -> Value {
    match context {
        Some(context) => json!({"browserContextId": context}),
        None => json!({}),
    }
}

/// `cookie` as DevTools takes one, from how it tells one.
fn given(cookie: &Value) -> Value {
    let mut given = cookie.clone();
    if let Some(fields) = given.as_object_mut() {
        let session = fields.remove("session") == Some(json!(true));
        fields.remove("size");
        // Told as -1, which would be long over.
        if session {
            fields.remove("expires");
        }
    }
    given
}
