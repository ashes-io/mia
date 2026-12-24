//! What an agent learns about a page without changing it.

use std::{
    io::Cursor,
    time::{Duration, Instant},
};

use base64::{Engine as _, prelude::BASE64_STANDARD};
use image::{ImageFormat, ImageResult, imageops};
use mia_domain::Outline;
use serde_json::{Value, json};

use crate::{
    Page, Point, Rect, Refusal, Until,
    run::ANSWER,
    tracked::{Element, FrameState},
    tree::Tree,
    visit::Visit,
};

impl Visit {
    pub fn snapshot(&self, within: Option<u32>, limit: Option<usize>) -> Result<Value, Refusal> {
        let mut outline = Outline::new(limit);
        let (frame, start) = match within {
            Some(number) => {
                let element = self.element(number)?;
                (element.frame, Some((number, element.node)))
            }
            None => (self.look(|page| page.target.clone())?, None),
        };
        self.describe(&frame, start, 0, &mut outline)?;
        let mut answer = json!({
            "page": self.look(|page| page.brief())?,
            "untrusted_content": outline.text(),
        });
        if outline.is_cut_off() {
            answer["cut_off"] = true.into();
        }
        Ok(answer)
    }

    /// Describes a frame, or one element in it, and the frames inside.
    fn describe(
        &self,
        id: &str,
        start: Option<(u32, i64)>,
        depth: usize,
        outline: &mut Outline,
    ) -> Result<(), Refusal> {
        // A frame may go at any time.
        let Some(frame) = self.look(|page| page.frames.get(id).cloned())? else {
            return Ok(());
        };
        let params = json!({ "frameId": id });
        let tree = told(self.call(&frame.link, "Accessibility.getFullAXTree", params))?;
        let Some(tree) = tree.and_then(Tree::read) else {
            return Ok(());
        };
        let start = match start {
            Some((number, element)) => tree.of_element(element).ok_or(Refusal::StaleRef(number))?,
            None => tree.root(),
        };
        let inner = self.frames_in(id, &frame)?;
        let mut waiting = vec![(start, depth)];
        while let Some((node, depth)) = waiting.pop() {
            let mut deeper = depth;
            if let Some(mut thing) = node.describe() {
                if let Some(node) = node.element.filter(|_| node.is_control()) {
                    let element = Element {
                        frame: id.to_owned(),
                        document: frame.document.clone(),
                        link: frame.link.clone(),
                        node,
                    };
                    thing.number = Some(self.look(|page| page.number(element))?);
                }
                if !outline.add(depth, &thing) {
                    return Ok(());
                }
                deeper += 1;
            }
            let framed = inner.iter().find(|(owner, _)| Some(*owner) == node.element);
            if let Some((_, frame)) = framed {
                self.describe(frame, None, deeper, outline)?;
            }
            waiting.extend(tree.parts(node).rev().map(|part| (part, deeper)));
        }
        Ok(())
    }

    /// The frames that lie directly in this one, each after the element that holds it.
    fn frames_in(&self, id: &str, frame: &FrameState) -> Result<Vec<(i64, String)>, Refusal> {
        let inner = self.look(|page| {
            let frames = page.frames.iter();
            let inner = frames.filter(|(_, frame)| frame.parent.as_deref() == Some(id));
            inner.map(|(id, _)| id.clone()).collect::<Vec<_>>()
        })?;
        let mut held = Vec::new();
        for id in inner {
            let params = json!({ "frameId": id });
            let owner = told(self.call(&frame.link, "DOM.getFrameOwner", params))?;
            if let Some(node) = owner.and_then(|owner| owner["backendNodeId"].as_i64()) {
                held.push((node, id));
            }
        }
        Ok(held)
    }

    /// Takes a picture of what is visible, or of one element, at one pixel for each of the page's.
    ///
    /// The browser could do the cutting itself. The user would see it, because it moves the page
    /// for that.
    pub fn screenshot(&self, number: Option<u32>) -> Result<Vec<u8>, Refusal> {
        let _shown = self.run.show(self.page, self.window);
        let part = number.map(|number| self.place(number)).transpose()?;
        let density = self.script("devicePixelRatio")?.as_f64();
        let density = density.filter(|density| (0.1..10.0).contains(density));
        let params = json!({ "format": "png", "optimizeForSpeed": true });
        let link = self.look(|page| page.link.clone())?;
        let shot = self.call(&link, "Page.captureScreenshot", params)?;
        let picture = BASE64_STANDARD.decode(shot["data"].as_str().unwrap_or_default());
        let picture = picture.map_err(|error| Refusal::Failed(error.to_string()))?;
        cut(&picture, part, density.unwrap_or(1.0))
            .map_err(|error| Refusal::Failed(error.to_string()))
    }

    /// Brings an element into view and finds the room it takes in it.
    fn place(&self, number: u32) -> Result<Rect, Refusal> {
        self.reach(number)?;
        let element = self.element(number)?;
        let node = json!({ "backendNodeId": element.node });
        let model = self.call(&element.link, "DOM.getBoxModel", node)?;
        let corner = |at: usize| model["model"]["border"][at].as_f64().unwrap_or_default();
        let origin = self.origin(&element.frame)?;
        Ok(Rect {
            at: Point {
                x: origin.x + corner(0),
                y: origin.y + corner(1),
            },
            width: corner(4) - corner(0),
            height: corner(5) - corner(1),
        })
    }

    pub fn logs(&self) -> Result<Value, Refusal> {
        self.look(|page| {
            json!({
                "page": page.brief(),
                "untrusted_log": page.log,
                "older_lines_lost": page.log_lost,
            })
        })
    }

    pub fn wait(&self, until: Until, limit: Duration) -> Result<Value, Refusal> {
        let deadline = Instant::now() + limit;
        let selector = |selector: String| format!("document.querySelector({})", json!(selector));
        let on_page = |ready: &dyn Fn(&Page) -> bool| {
            self.until(limit, |state| {
                let page = state.pages.get(&self.page)?;
                ready(&page.page).then_some(())
            })
        };
        match until {
            Until::Loaded => on_page(&|page| !page.loading)?,
            Until::Address(address) => on_page(&|page| page.address == address)?,
            Until::Present(wanted) => self.wait_in_page(&selector(wanted), deadline)?,
            Until::Absent(unwanted) => {
                self.wait_in_page(&format!("!{}", selector(unwanted)), deadline)?;
            }
            Until::Script(script) => self.wait_in_page(&script, deadline)?,
        }
        self.look(|page| json!({ "page": page.brief() }))
    }

    /// Waits for a condition, in the next document too if the page goes somewhere else.
    fn wait_in_page(&self, condition: &str, deadline: Instant) -> Result<(), Refusal> {
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let script = format!(
                "new Promise((done, fail) => {{
                    const end = performance.now() + {}
                    const look = () => {{
                        try {{
                            if ({condition}) done(true)
                            else if (performance.now() > end) done(false)
                            else setTimeout(look, 50)
                        }} catch (error) {{ fail(error) }}
                    }}
                    look()
                }})",
                left.as_millis()
            );
            let document = self.look(|page| page.document())?;
            match self.script_within(left + ANSWER, &script) {
                Ok(Value::Bool(true)) => return Ok(()),
                Ok(_) => return Err(Refusal::TimedOut),
                Err(Refusal::Failed(_)) => {}
                Err(refusal) => return Err(refusal),
            }
            // The document was left.
            let left = deadline.saturating_duration_since(Instant::now());
            self.until(left, |state| {
                let page = state.pages.get(&self.page)?;
                (page.document() != document && !page.page.loading).then_some(())
            })?;
        }
    }
}

/// What the browser refuses to tell about a part of the page is left out, because that part may
/// have gone.
fn told(answer: Result<Value, Refusal>) -> Result<Option<Value>, Refusal> {
    match answer {
        Err(Refusal::Failed(_)) => Ok(None),
        answer => answer.map(Some),
    }
}

/// Takes a part of a picture, or all of it, and scales it down by its density.
fn cut(png: &[u8], part: Option<Rect>, density: f64) -> ImageResult<Vec<u8>> {
    if part.is_none() && density == 1.0 {
        return Ok(png.to_vec());
    }
    let whole = image::load_from_memory_with_format(png, ImageFormat::Png)?.into_rgb8();
    let (width, height) = whole.dimensions();
    let part = part.unwrap_or(Rect {
        at: Point::default(),
        width: width.into(),
        height: height.into(),
    });
    // Only what is visible can be taken, and at least one pixel.
    let span = |start: f64, length: f64, limit: u32| {
        let pixel = |at: f64| ((at * density).round() as u32).min(limit);
        let end = pixel(start + length).max(1);
        let start = pixel(start).min(end - 1);
        (start, end - start)
    };
    let (left, width) = span(part.at.x, part.width, width);
    let (top, height) = span(part.at.y, part.height, height);
    let part = imageops::crop_imm(&whole, left, top, width, height).to_image();
    let scaled = |pixels: u32| ((f64::from(pixels) / density).round() as u32).max(1);
    let mut png = Cursor::new(Vec::new());
    imageops::thumbnail(&part, scaled(width), scaled(height))
        .write_to(&mut png, ImageFormat::Png)?;
    Ok(png.into_inner())
}
