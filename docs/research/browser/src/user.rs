//! The user's hands on a page. Touching the page takes control of it.

use std::time::Duration;

use serde_json::{Value, json};

use crate::{
    browser::{Browser, Control, PageId},
    cdp::CdpError,
};

const ANSWER: Duration = Duration::from_secs(5);

pub struct User<'a> {
    pub browser: &'a Browser,
    pub page: PageId,
}

impl User<'_> {
    async fn send(&self, method: &str, params: Value) -> Result<Value, CdpError> {
        let session = self
            .browser
            .state()
            .pages
            .get(&self.page)
            .map(|page| page.session.clone())
            .unwrap_or_default();
        self.browser
            .cdp
            .call(&session, method, params, ANSWER)
            .await
    }

    /// Presses at a point given in the page's CSS pixels.
    pub async fn press(&self, x: f64, y: f64) -> Result<(), CdpError> {
        let (x, y) = (x * self.browser.scale, y * self.browser.scale);
        self.browser.give(self.page, Control::User);
        for (kind, button, count) in [
            ("mouseMoved", "none", 0),
            ("mousePressed", "left", 1),
            ("mouseReleased", "left", 1),
        ] {
            self.send(
                "Input.dispatchMouseEvent",
                json!({ "type": kind, "x": x, "y": y, "button": button, "clickCount": count }),
            )
            .await?;
        }
        Ok(())
    }

    /// Shows the input method's unfinished text in the field.
    pub async fn compose(&self, text: &str) -> Result<(), CdpError> {
        self.browser.give(self.page, Control::User);
        let end = text.encode_utf16().count();
        self.send(
            "Input.imeSetComposition",
            json!({ "text": text, "selectionStart": end, "selectionEnd": end }),
        )
        .await?;
        Ok(())
    }

    pub async fn commit(&self, text: &str) -> Result<(), CdpError> {
        self.send("Input.insertText", json!({ "text": text }))
            .await?;
        Ok(())
    }

    /// The caret's box in the page, where the input method should put its candidates.
    pub async fn caret(&self) -> Result<Value, CdpError> {
        let field = self
            .send(
                "Runtime.evaluate",
                json!({ "expression": "document.activeElement" }),
            )
            .await?;
        let field = &field["result"]["objectId"];
        let node = self
            .send(
                "DOM.describeNode",
                json!({ "objectId": field, "depth": -1, "pierce": true }),
            )
            .await?;
        // A text field keeps its text in a shadow tree that only the protocol can reach.
        let inner = node["node"]["shadowRoots"][0].clone();
        let offset = self
            .send("Runtime.callFunctionOn", json!({ "objectId": field, "functionDeclaration": "function() { return this.selectionStart ?? null }", "returnByValue": true }))
            .await?;
        let (target, function) = match first_text(&inner) {
            Some(text) => (
                self.send("DOM.resolveNode", json!({ "backendNodeId": text }))
                    .await?["object"]["objectId"]
                    .clone(),
                "function(offset) { const r = document.createRange(); r.setStart(this, Math.min(offset, this.length)); const b = r.getBoundingClientRect(); return { x: b.x, y: b.y, height: b.height } }",
            ),
            None => (
                field.clone(),
                "function() { const s = getSelection(); const b = s.rangeCount && s.getRangeAt(0).getClientRects()[0] || this.getBoundingClientRect(); return { x: b.x, y: b.y, height: b.height } }",
            ),
        };
        let caret = self
            .send("Runtime.callFunctionOn", json!({ "objectId": target, "functionDeclaration": function, "arguments": [offset["result"]], "returnByValue": true }))
            .await?;
        Ok(caret["result"]["value"].clone())
    }
}

fn first_text(node: &Value) -> Option<i64> {
    if node["nodeName"] == "#text" {
        return node["backendNodeId"].as_i64();
    }
    node["children"].as_array()?.iter().find_map(first_text)
}
