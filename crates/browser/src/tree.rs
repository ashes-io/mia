//! What is on a page, as the browser tells it to those who cannot see.

use std::collections::HashMap;

use mia_domain::Thing;
use serde::Deserialize;
use serde_json::Value;

/// What users act on, by the names that accessibility gives it.
const CONTROLS: [&str; 17] = [
    "button",
    "checkbox",
    "combobox",
    "link",
    "listbox",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "option",
    "radio",
    "searchbox",
    "slider",
    "spinbutton",
    "switch",
    "tab",
    "textbox",
    "treeitem",
];

/// What says nothing that another line does not say.
const NOTHING: [&str; 5] = [
    "InlineTextBox",
    "LineBreak",
    "ListMarker",
    "MenuListPopup",
    "none",
];

/// What a page says about its things to those who cannot see them, for one frame.
pub struct Tree {
    nodes: HashMap<String, Node>,
    root: String,
}

/// One thing on a page.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Node {
    node_id: String,
    #[serde(default)]
    ignored: bool,
    #[serde(default)]
    role: Said,
    #[serde(default)]
    name: Said,
    #[serde(default)]
    value: Said,
    #[serde(default)]
    properties: Vec<Property>,
    #[serde(default)]
    child_ids: Vec<String>,
    /// The element in the document.
    #[serde(rename = "backendDOMNodeId")]
    pub element: Option<i64>,
}

#[derive(Default, Deserialize)]
struct Said {
    #[serde(default)]
    value: Value,
}

#[derive(Deserialize)]
struct Property {
    name: String,
    value: Said,
}

impl Tree {
    /// Reads the browser's answer. `None` if the frame is empty.
    pub fn read(mut answer: Value) -> Option<Self> {
        let nodes = Vec::<Node>::deserialize(answer["nodes"].take()).ok()?;
        let root = nodes.first()?.node_id.clone();
        let nodes = nodes.into_iter().map(|node| (node.node_id.clone(), node));
        Some(Self {
            nodes: nodes.collect(),
            root,
        })
    }

    pub fn root(&self) -> &Node {
        &self.nodes[&self.root]
    }

    pub fn of_element(&self, element: i64) -> Option<&Node> {
        let mut nodes = self.nodes.values();
        nodes.find(|node| node.element == Some(element))
    }

    /// The parts of a thing that its own line does not tell about.
    pub fn parts(&self, node: &Node) -> impl DoubleEndedIterator<Item = &Node> {
        let summed_up = match node.role.text() {
            "button" | "heading" | "link" | "menuitem" | "option" | "tab" => {
                !node.name.text().is_empty()
            }
            "searchbox" | "textbox" => node.value.value.is_string(),
            _ => false,
        };
        let parts = if summed_up { &[] } else { &*node.child_ids };
        parts.iter().filter_map(|id| self.nodes.get(id))
    }
}

impl Node {
    /// Whether an agent may want to act on it.
    pub fn is_control(&self) -> bool {
        let role = self.role.text();
        CONTROLS.contains(&role) || role != "RootWebArea" && self.is("focusable")
    }

    /// What it is, without its number. `None` if it only holds other things together.
    pub fn describe(&self) -> Option<Thing<'_>> {
        let (role, name) = (self.role.text(), self.name.text());
        if self.ignored || NOTHING.contains(&role) {
            return None;
        }
        if role == "StaticText" {
            return (!name.is_empty()).then(|| Thing {
                role: "text",
                name,
                ..Thing::default()
            });
        }
        let holds = matches!(role, "generic" | "paragraph" | "LabelText" | "Section");
        if holds && name.is_empty() && !self.is_control() {
            return None;
        }
        let are = [
            "busy", "disabled", "focused", "modal", "readonly", "required", "selected",
        ];
        let are = are.into_iter().filter(|state| self.is(state));
        let have = ["checked", "expanded", "invalid"].into_iter();
        let have = have.filter_map(|state| match self.property(state)? {
            Value::String(value) if state == "invalid" && value == "false" => None,
            Value::String(value) => Some(format!("{state}={value}")),
            value => Some(format!("{state}={value}")),
        });
        Some(Thing {
            role,
            name,
            states: are.map(str::to_owned).chain(have).collect(),
            // The browser gives passwords as dots.
            value: self.value.value.as_str(),
            number: None,
        })
    }

    fn property(&self, name: &str) -> Option<&Value> {
        let property = self
            .properties
            .iter()
            .find(|property| property.name == name);
        property.map(|property| &property.value.value)
    }

    fn is(&self, name: &str) -> bool {
        self.property(name) == Some(&Value::Bool(true))
    }
}

impl Said {
    fn text(&self) -> &str {
        self.value.as_str().unwrap_or_default().trim()
    }
}
