//! What an agent does to a page.

use std::{fs, path::PathBuf};

use mia_domain::Permit;
use serde_json::{Value, json};

use crate::{
    Event, Key, Refusal,
    address::host,
    visit::{LOAD, PATIENCE, Visit, not_usable},
};

impl Visit {
    pub fn open(&self, address: &str) -> Result<Value, Refusal> {
        let link = self.link()?;
        let params = json!({ "url": address });
        let answer = self.call_within(LOAD, &link, "Page.navigate", params);
        let answer = match answer {
            // It opens a dialog as soon as it loads.
            Err(Refusal::DialogOpen(_)) => json!({}),
            answer => answer?,
        };
        if answer["isDownload"] == true {
            return self.finish(json!({ "downloading": true }));
        }
        if let Some(reason) = answer["errorText"].as_str() {
            let kept_from = self.kept_from();
            return Err(kept_from.unwrap_or_else(|| Refusal::NotOpened {
                address: address.to_owned(),
                reason: reason.to_owned(),
            }));
        }
        if let Some(document) = answer["loaderId"].as_str() {
            // The browser answers a little before that. If it is late, the page is described as
            // it is.
            let _ = self.until(LOAD, |state| {
                let page = state.pages.get(&self.page)?;
                (page.document() == document).then_some(())
            });
        }
        self.finish(json!({}))
    }

    pub fn click(&self, number: u32) -> Result<Value, Refusal> {
        let at = self.reach(number)?;
        self.house.followers.tell(Event::Pressed(self.page, at));
        let mouse = |kind: &str, button: &str, count: u32| {
            let params = json!({
                "type": kind,
                "x": at.x,
                "y": at.y,
                "button": button,
                "clickCount": count,
            });
            ("Input.dispatchMouseEvent", params)
        };
        self.push(vec![
            mouse("mouseMoved", "none", 0),
            mouse("mousePressed", "left", 1),
            mouse("mouseReleased", "left", 1),
        ])?;
        self.finish(json!({}))
    }

    pub fn fill(&self, number: u32, text: &str) -> Result<Value, Refusal> {
        const READY: &str = include_str!("scripts/ready_to_fill.js");
        const VALUE: &str = include_str!("scripts/value.js");
        let has_it = match self.ask(number, READY, &json!([text]))? {
            Value::String(reason) => return Err(not_usable(number, &reason)),
            has_it => has_it == true,
        };
        if !has_it && text.is_empty() {
            self.push(key_events("Delete")?)?;
        } else if !has_it {
            self.push(vec![("Input.insertText", json!({ "text": text }))])?;
        }
        // The field may be gone, because the page reacts at once.
        let value = self.ask(number, VALUE, &json!([])).ok();
        self.finish(json!({ "untrusted_value": value }))
    }

    pub fn press(&self, key: &str) -> Result<Value, Refusal> {
        self.push(key_events(key)?)?;
        self.finish(json!({}))
    }

    pub fn select(&self, number: u32, options: &[String]) -> Result<Value, Refusal> {
        const SELECT: &str = include_str!("scripts/select.js");
        let mut answer = self.ask(number, SELECT, &json!([options]))?;
        if let Value::String(problem) = answer["problem"].take() {
            return Err(not_usable(number, &problem));
        }
        self.finish(json!({ "untrusted_selected": answer["selected"] }))
    }

    pub fn scroll(&self, number: Option<u32>, down: f64) -> Result<Value, Refusal> {
        const SCROLL: &str = include_str!("scripts/scroll.js");
        let place = match number {
            Some(number) => self.ask(number, SCROLL, &json!([down]))?,
            None => {
                let middle = "document.elementFromPoint(innerWidth / 2, innerHeight / 2)";
                self.script(&format!("({SCROLL}).call({middle}, {down})"))?
            }
        };
        self.finish(json!({ "scrolled": place }))
    }

    pub fn evaluate(&self, script: &str) -> Result<Value, Refusal> {
        let value = match self.script_within(PATIENCE, script) {
            Err(Refusal::Unresponsive) => {
                let link = self.look(|page| page.link.clone())?;
                self.run
                    .post(&link, "Runtime.terminateExecution", json!({}));
                return Err(Refusal::TimedOut);
            }
            value => value?,
        };
        self.finish(json!({ "untrusted_value": value }))
    }

    pub fn upload(&self, number: Option<u32>, files: Vec<PathBuf>) -> Result<Value, Refusal> {
        let (link, node) = match number {
            Some(number) => {
                let element = self.element(number)?;
                (element.link, element.node)
            }
            None => {
                let field = self.look(|page| page.file_field.clone())?;
                field.ok_or(Refusal::NoFilesWanted)?
            }
        };
        let folder = fs::canonicalize(self.house.sessions.rules(self.session).folder).ok();
        let inside = |file: PathBuf| match fs::canonicalize(&file) {
            Ok(real)
                if folder
                    .as_ref()
                    .is_some_and(|folder| real.starts_with(folder)) =>
            {
                Ok(real)
            }
            _ => Err(Refusal::OutsideFolder(file)),
        };
        let files = files
            .into_iter()
            .map(inside)
            .collect::<Result<Vec<_>, _>>()?;
        let address = self.look(|page| page.page.address.clone())?;
        let to = host(&address).unwrap_or_default();
        let permit = Permit::Upload {
            files: files.clone(),
            to: to.to_owned(),
        };
        self.house.sessions.check(self.session, permit)?;

        let params = json!({ "files": files, "backendNodeId": node });
        let given = self.call(&link, "DOM.setFileInputFiles", params);
        if let (Err(Refusal::Failed(reason)), Some(number)) = (&given, number) {
            return Err(not_usable(number, reason));
        }
        given?;
        self.look(|page| page.files_given())?;
        self.finish(json!({}))
    }
}

fn key_events(key: &str) -> Result<Vec<(&'static str, Value)>, Refusal> {
    let key = Key::parse(key).ok_or_else(|| Refusal::UnknownKey(key.to_owned()))?;
    let events = [true, false].map(|down| ("Input.dispatchKeyEvent", key.event(down)));
    Ok(events.to_vec())
}
