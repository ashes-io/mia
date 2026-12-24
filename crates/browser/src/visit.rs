//! One page, for as long as an agent does one thing with it.

use std::{sync::Arc, time::Duration};

use mia_display::{Awake, WindowId};
use mia_domain::SessionId;
use serde_json::{Value, json};

use crate::{
    PageId, Point, Refusal,
    pages::Shown,
    protocol::Link,
    run::{ANSWER, House, Run},
    state::State,
    tracked::{Element, Tracked},
};

/// How long an action waits for a page to load. After that it tells that the page still does.
pub const LOAD: Duration = Duration::from_secs(15);

/// How long an action waits for its turn on the page, and how long a script may take.
pub const PATIENCE: Duration = Duration::from_secs(30);

/// One action on one page. It ends early if the page cannot go on: when it closes or crashes, a
/// dialog opens, or the user takes over from an agent that acts.
pub struct Visit {
    pub run: Arc<Run>,
    pub house: Arc<House>,
    pub session: SessionId,
    pub page: PageId,
    /// The agent changes something, and does not only look.
    acts: bool,
    /// The last page there was when the action began.
    last_page: PageId,
    pub window: WindowId,
    /// Pages draw, and react to what is done to them, only while someone looks.
    _awake: Awake,
    /// What is done to a page behind others can take it seconds to notice.
    _shown: Option<Shown>,
}

impl Visit {
    /// Goes to a page of the session. Those who act on the same page do it one after the other.
    pub fn new(
        run: Arc<Run>,
        house: Arc<House>,
        session: SessionId,
        page: PageId,
        acts: bool,
    ) -> Result<Self, Refusal> {
        let window = run.until(PATIENCE, |state| {
            if let Some(refusal) = interruption(state, session, page, acts) {
                return Some(Err(refusal));
            }
            let found = state.pages.get_mut(&page)?;
            let window = found.window?;
            if acts {
                if found.busy {
                    return None;
                }
                found.busy = true;
                found.kept_from = None;
            }
            Some(Ok(window))
        })??;
        Ok(Self {
            window,
            _awake: run.display.wake(window),
            _shown: acts.then(|| run.show(page, window)),
            last_page: house.last_page(),
            run,
            house,
            session,
            page,
            acts,
        })
    }

    /// Lets the page react to what was done, waits for what that leads to, and describes it.
    pub fn finish(&self, mut outcome: Value) -> Result<Value, Refusal> {
        const REACT: &str =
            "new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)))";
        let settled = self.script(REACT).and_then(|_| self.loaded());
        let settled = match settled {
            // The document was left meanwhile.
            Err(Refusal::Failed(_)) => self.loaded(),
            settled => settled,
        };
        match settled {
            // These are what the action led to, not a reason why it was not carried out.
            Ok(()) | Err(Refusal::DialogOpen(_) | Refusal::NoSuchPage(_)) => {}
            // It is still loading, and is described so.
            Err(Refusal::TimedOut) => {}
            Err(refusal) => return Err(refusal),
        }
        if let Some(refusal) = self.kept_from() {
            return Err(refusal);
        }
        let state = self.run.state();
        outcome["page"] = match state.pages.get(&self.page) {
            Some(page) => page.brief(),
            None => json!("closed"),
        };
        let opened: Vec<_> = self.opened(&state).map(Tracked::brief).collect();
        if !opened.is_empty() {
            outcome["opened"] = opened.into();
        }
        Ok(outcome)
    }

    /// Waits until the page has loaded, and those that it has opened.
    fn loaded(&self) -> Result<(), Refusal> {
        self.until(LOAD, |state| {
            let page = state.pages.get(&self.page)?;
            let all = page.is_settled() && self.opened(state).all(Tracked::is_settled);
            all.then_some(())
        })
    }

    /// The pages that this one has opened since the action began.
    fn opened<'a>(&self, state: &'a State) -> impl Iterator<Item = &'a Tracked> {
        let (opener, last) = (Some(self.page), self.last_page);
        let pages = state.pages.values();
        pages.filter(move |page| page.page.opener == opener && page.page.id > last)
    }

    pub fn kept_from(&self) -> Option<Refusal> {
        self.run
            .change(|state| state.pages.get_mut(&self.page)?.kept_from.take())
    }

    /// Waits for something about the page, but no longer than the page can go on.
    pub fn until<T>(
        &self,
        limit: Duration,
        mut ready: impl FnMut(&State) -> Option<T>,
    ) -> Result<T, Refusal> {
        let found = self.run.until(limit, |state| {
            ready(state)
                .map(Ok)
                .or_else(|| self.interruption(state).map(Err))
        });
        match found {
            Err(Refusal::Unresponsive) => Err(Refusal::TimedOut),
            found => found?,
        }
    }

    fn interruption(&self, state: &State) -> Option<Refusal> {
        interruption(state, self.session, self.page, self.acts)
    }

    pub fn call(&self, link: &Link, method: &str, params: Value) -> Result<Value, Refusal> {
        self.call_within(ANSWER, link, method, params)
    }

    pub fn call_within(
        &self,
        limit: Duration,
        link: &Link,
        method: &str,
        params: Value,
    ) -> Result<Value, Refusal> {
        let id = self.run.send(link, method, params);
        self.run.answer(id, limit, |state| self.interruption(state))
    }

    /// Gives the page input, and waits until it has been taken in. What the page makes of it is
    /// for `finish` to tell.
    pub fn push(&self, input: Vec<(&str, Value)>) -> Result<(), Refusal> {
        let link = self.link()?;
        let sent = input
            .into_iter()
            .map(|(method, params)| self.run.send(&link, method, params));
        for id in sent.collect::<Vec<_>>() {
            let taken = self
                .run
                .answer(id, ANSWER, |state| self.interruption(state));
            match taken {
                Ok(_) | Err(Refusal::DialogOpen(_) | Refusal::NoSuchPage(_)) => {}
                Err(refusal) => return Err(refusal),
            }
        }
        Ok(())
    }

    pub fn script(&self, script: &str) -> Result<Value, Refusal> {
        self.script_within(ANSWER, script)
    }

    pub fn script_within(&self, limit: Duration, script: &str) -> Result<Value, Refusal> {
        let params = json!({
            "expression": script,
            "awaitPromise": true,
            "returnByValue": true,
            "userGesture": true,
        });
        value_of(self.call_within(limit, &self.link()?, "Runtime.evaluate", params)?)
    }

    /// Looks up something that is known about the page.
    pub fn look<T>(&self, read: impl FnOnce(&mut Tracked) -> T) -> Result<T, Refusal> {
        let mut state = self.run.state();
        state.find(self.session, self.page).map(read)
    }

    pub fn link(&self) -> Result<Link, Refusal> {
        self.look(|page| page.link.clone())
    }

    pub fn element(&self, number: u32) -> Result<Element, Refusal> {
        let element = self.look(|page| page.element(number))?;
        element.ok_or(Refusal::StaleRef(number))
    }

    /// Calls a JavaScript function on an element.
    pub fn ask(&self, number: u32, function: &str, arguments: &Value) -> Result<Value, Refusal> {
        let element = self.element(number)?;
        let node = json!({ "backendNodeId": element.node });
        let found = self.call(&element.link, "DOM.resolveNode", node);
        let found = match found {
            Err(Refusal::Failed(_)) => return Err(Refusal::StaleRef(number)),
            found => found?,
        };
        let function = format!(
            "async function (...arguments) {{
                if (!this.isConnected) return {{ gone: true }}
                return {{ value: await ({function}).apply(this, arguments) }}
            }}"
        );
        let arguments = arguments.as_array().into_iter().flatten();
        let params = json!({
            "objectId": found["object"]["objectId"],
            "functionDeclaration": function,
            "arguments": arguments.map(|value| json!({ "value": value })).collect::<Vec<_>>(),
            "awaitPromise": true,
            "returnByValue": true,
            "userGesture": true,
        });
        let mut answer = value_of(self.call(&element.link, "Runtime.callFunctionOn", params)?)?;
        if answer["gone"] == true {
            return Err(Refusal::StaleRef(number));
        }
        Ok(answer["value"].take())
    }

    /// Brings an element into view and finds the point where it can be pressed.
    pub fn reach(&self, number: u32) -> Result<Point, Refusal> {
        const REACH: &str = include_str!("scripts/reach.js");
        let found = self.ask(number, REACH, &json!([]))?;
        if found["hidden"] == true {
            return Err(not_usable(number, "nothing of it is visible"));
        }
        if let Some(by) = found["covered"].as_str() {
            return Err(Refusal::Covered {
                element: number,
                by: by.to_owned(),
            });
        }
        let element = self.element(number)?;
        let node = json!({ "backendNodeId": element.node });
        let quads = self.call(&element.link, "DOM.getContentQuads", node)?;
        let corners: Vec<f64> = quads["quads"][0]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_f64)
            .collect();
        let middle = |axis: usize| corners.iter().skip(axis).step_by(2).sum::<f64>() / 4.0;
        let origin = self.origin(&element.frame)?;
        Ok(Point {
            x: origin.x + middle(0),
            y: origin.y + middle(1),
        })
    }

    /// Where a frame lies in the page, as far as its own process does not know.
    pub fn origin(&self, frame: &str) -> Result<Point, Refusal> {
        let mut origin = Point::default();
        let mut id = frame.to_owned();
        loop {
            let outer = {
                let state = self.run.state();
                let page = state.pages.get(&self.page);
                page.and_then(|page| {
                    let frame = page.frames.get(&id)?;
                    let parent = frame.parent.clone()?;
                    let outer = page.frames.get(&parent)?.link.clone();
                    Some((parent, outer, frame.link.clone()))
                })
            };
            let Some((parent, outer, inner)) = outer else {
                return Ok(origin);
            };
            if inner != outer {
                let owner = self.call(&outer, "DOM.getFrameOwner", json!({ "frameId": id }))?;
                let node = json!({ "backendNodeId": owner["backendNodeId"] });
                let model = self.call(&outer, "DOM.getBoxModel", node)?;
                let corner = |axis: usize| model["model"]["content"][axis].as_f64();
                origin.x += corner(0).unwrap_or_default();
                origin.y += corner(1).unwrap_or_default();
            }
            id = parent;
        }
    }
}

impl Drop for Visit {
    fn drop(&mut self) {
        if self.acts {
            self.run.change(|state| {
                if let Some(page) = state.pages.get_mut(&self.page) {
                    page.busy = false;
                }
            });
        }
    }
}

pub fn not_usable(element: u32, reason: &str) -> Refusal {
    Refusal::NotUsable {
        element,
        reason: reason.to_owned(),
    }
}

/// Why nothing more can be done with a page now.
fn interruption(state: &State, session: SessionId, page: PageId, acts: bool) -> Option<Refusal> {
    let found = state.pages.get(&page).filter(|page| page.owner == session);
    let Some(found) = found else {
        return Some(Refusal::NoSuchPage(page));
    };
    if acts && let Err(refusal) = found.held_by_agent() {
        return Some(refusal);
    }
    if found.page.crashed {
        return Some(Refusal::PageCrashed);
    }
    found.page.dialog.clone().map(Refusal::DialogOpen)
}

/// What a script returned, or how it failed.
fn value_of(mut answer: Value) -> Result<Value, Refusal> {
    let Some(details) = answer.get("exceptionDetails") else {
        return Ok(answer["result"]["value"].take());
    };
    let description = details
        .pointer("/exception/description")
        .or_else(|| details.pointer("/exception/value"))
        .or_else(|| details.get("text"));
    let text = description.map(|text| text.as_str().map_or(text.to_string(), str::to_owned));
    Err(Refusal::Script(text.unwrap_or_default()))
}
