//! What is in mia's window, as a screen reader learns of it.

use std::collections::HashMap;

use gpui_kit::{
    App, Bounds, ElementId, Pixels, Role, Window,
    test::{ElementSnapshot, TestQueryExt as _, TestWindowExt as _},
};
use mia_domain::{Outline, Thing};

/// Something that can be seen in the window.
pub struct Element {
    pub seen: ElementSnapshot,
    /// How far it is set in below what it is part of.
    depth: usize,
    /// What nothing can be done with has none.
    pub number: Option<u32>,
}

/// The numbers by which those who look at the window name its elements. An element that has
/// changed what it is or what it is called gets a new one, so that nobody presses `Send` who has
/// seen `Stop` there.
#[derive(Default)]
pub struct Numbers(HashMap<(Vec<ElementId>, String), u32>);

impl Numbers {
    /// Everything that can be seen, in the order in which one reads.
    pub fn elements(&mut self, window: &mut Window, cx: &mut App) -> Vec<Element> {
        window.render_frame(cx);
        let mut seen = window.elements();
        seen.retain(|it| it.visible() && (it.role().is_some() || it.label().is_some()));
        let mut elements = Vec::new();
        self.add(seen, 0, 0, &mut elements);
        elements
    }

    /// Adds the elements that lie in the same view or element, which is so many steps from the
    /// window. What says nothing of itself still keeps together what is in it.
    fn add(
        &mut self,
        mut seen: Vec<ElementSnapshot>,
        steps: usize,
        mut depth: usize,
        elements: &mut Vec<Element>,
    ) {
        if let Some(whole) = seen.iter().position(|it| it.path().len() == steps) {
            let seen = seen.remove(whole);
            elements.push(Element {
                depth,
                number: is_of_use(&seen).then(|| self.number(&seen)),
                seen,
            });
            depth += 1;
        }
        let mut parts: Vec<(Bounds<Pixels>, Vec<ElementSnapshot>)> = Vec::new();
        let mut places = HashMap::new();
        for it in seen {
            let Some(step) = it.path().get(steps).cloned() else {
                continue;
            };
            let place = *places.entry(step).or_insert(parts.len());
            match parts.get_mut(place) {
                Some((room, part)) => {
                    *room = room.union(&it.bounds());
                    part.push(it);
                }
                None => parts.push((it.bounds(), vec![it])),
            }
        }
        put_in_reading_order(&mut parts);
        for (_, part) in parts {
            self.add(part, steps + 1, depth, elements);
        }
    }

    fn number(&mut self, seen: &ElementSnapshot) -> u32 {
        let what = format!("{:?} {:?}", seen.role(), seen.label());
        let next = self.0.len() as u32 + 1;
        *self.0.entry((seen.path().to_vec(), what)).or_insert(next)
    }
}

/// What stands side by side is read from left to right, and what stands below that comes after.
fn put_in_reading_order<T>(parts: &mut [(Bounds<Pixels>, T)]) {
    parts.sort_by_key(|(room, _)| (room.top(), room.left()));
    let mut start = 0;
    while let Some((first, _)) = parts.get(start) {
        let is_beside = |it: &Bounds<Pixels>| {
            it.center().y < first.bottom()
                && (it.left() >= first.right() || it.right() <= first.left())
        };
        let row = parts[start + 1..].iter();
        let row = 1 + row.take_while(|(it, _)| is_beside(it)).count();
        parts[start..start + row].sort_by_key(|(room, _)| room.left());
        start += row;
    }
}

fn is_of_use(seen: &ElementSnapshot) -> bool {
    !matches!(
        seen.role(),
        None | Some(Role::Label | Role::Heading | Role::Paragraph)
    )
}

/// Describes the elements, or one of them and what is in it. `None` if there is no such element.
pub fn outline(elements: &[Element], within: Option<u32>, limit: Option<usize>) -> Option<Outline> {
    let elements = match within {
        None => elements,
        Some(number) => {
            let start = elements.iter().position(|it| it.number == Some(number))?;
            let (whole, rest) = elements[start..].split_first()?;
            let parts = rest.iter().take_while(|it| it.depth > whole.depth);
            &elements[start..=start + parts.count()]
        }
    };
    let mut outline = Outline::new(limit);
    let least = elements.first().map_or(0, |it| it.depth);
    for element in elements {
        if !element.with_thing(|thing| outline.add(element.depth - least, thing)) {
            break;
        }
    }
    Some(outline)
}

impl Element {
    /// Its line in the outline.
    pub fn line(&self) -> String {
        self.with_thing(|thing| thing.to_string())
    }

    fn with_thing<T>(&self, use_it: impl FnOnce(&Thing) -> T) -> T {
        let seen = &self.seen;
        let mut states = Vec::new();
        let flags = [
            // It is no matter here whether a control says that it can have the focus.
            ("focused", seen.try_focused().ok().flatten()),
            ("disabled", seen.disabled()),
            ("selected", seen.selected()),
            ("checked=mixed", seen.indeterminate()),
        ];
        states.extend(
            flags
                .iter()
                .filter(|(_, is_so)| *is_so == Some(true))
                .map(|(name, _)| String::from(*name)),
        );
        states.extend(seen.checked().map(|it| format!("checked={it}")));
        states.extend(seen.expanded().map(|it| format!("expanded={it}")));
        for (name, text) in [
            ("description", seen.description()),
            ("placeholder", seen.placeholder()),
        ] {
            states.extend(text.map(|text| format!("{name}={}", serde_json::json!(text))));
        }
        let bounds = seen.bounds();
        let edges = [
            bounds.left(),
            bounds.top(),
            bounds.size.width,
            bounds.size.height,
        ];
        let [left, top, width, height] = edges.map(|edge| f32::from(edge).round());
        states.push(format!("box={left},{top},{width},{height}"));
        let number = seen.numeric_value().map(|number| number.to_string());
        use_it(&Thing {
            role: &role(seen.role()),
            name: seen.label().unwrap_or_default(),
            states,
            value: seen.value().or(number.as_deref()),
            number: self.number,
        })
    }
}

/// Roles are called as on the pages of the browser.
fn role(role: Option<Role>) -> String {
    match role {
        None | Some(Role::Label | Role::Paragraph) => "text".into(),
        Some(Role::TextInput | Role::MultilineTextInput | Role::PasswordInput) => "textbox".into(),
        Some(Role::SearchInput) => "searchbox".into(),
        Some(Role::RadioButton) => "radio".into(),
        Some(Role::ListBoxOption) => "option".into(),
        Some(Role::GenericContainer) => "generic".into(),
        Some(role) => format!("{role:?}").to_lowercase(),
    }
}
