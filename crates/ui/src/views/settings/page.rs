//! How the pages of the settings are laid out: their name with how things stand, and below it
//! groups of rows, in two columns where there is room for them.

use gpui_kit::{base, component::StyledExt as _, prelude::*, *};

use super::{SEARCH_WIDTH, WINDOW_BUTTONS_WIDTH};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, KeyboardRing as _, Measures as _, STRONG, Sign,
    TextSize as _, heading, height, icon_button, pt, radius, sign, spoken,
    window::{
        MEDIUM,
        desk::{Desk, Spot},
    },
};

/// The least width of a column.
const COLUMN: f32 = 400.;

#[derive(IntoElement)]
pub struct Page {
    back: Option<AnyElement>,
    name: SharedString,
    about: SharedString,
    actions: Vec<AnyElement>,
    above: Vec<AnyElement>,
    columns: [Vec<AnyElement>; 2],
}

/// A page with its name, and in a sentence what it is about.
pub fn page(name: impl Into<SharedString>, about: impl Into<SharedString>) -> Page {
    Page {
        back: None,
        name: name.into(),
        about: about.into(),
        actions: Vec::new(),
        above: Vec::new(),
        columns: [Vec::new(), Vec::new()],
    }
}

impl Page {
    /// Leads back to the page that this one belongs to.
    pub fn back(mut self, to: Spot, name: &str, desk: &Entity<Desk>, cx: &App) -> Self {
        let desk = desk.clone();
        let back = icon_button("back", Icon::Back.regular(), cx.language().back_to(name))
            .occlude()
            .on_click(move |_, _, cx| {
                desk.update(cx, |desk, cx| desk.open_settings(to.clone(), cx));
            });
        self.back = Some(back.into_any_element());
        self
    }

    /// What can be done with all that is on the page.
    pub fn actions<E: IntoElement>(mut self, actions: impl IntoIterator<Item = E>) -> Self {
        self.actions.extend(drawn(actions));
        self
    }

    /// What comes before the groups, and takes the whole width.
    pub fn above<E: IntoElement>(mut self, content: impl IntoIterator<Item = E>) -> Self {
        self.above.extend(drawn(content));
        self
    }

    /// Groups in the first column.
    pub fn left<E: IntoElement>(mut self, groups: impl IntoIterator<Item = E>) -> Self {
        self.columns[0].extend(drawn(groups));
        self
    }

    /// Groups in the second column, or below the first where there is only one.
    pub fn right<E: IntoElement>(mut self, groups: impl IntoIterator<Item = E>) -> Self {
        self.columns[1].extend(drawn(groups));
        self
    }
}

fn drawn<E: IntoElement>(
    elements: impl IntoIterator<Item = E>,
) -> impl Iterator<Item = AnyElement> {
    elements.into_iter().map(IntoElement::into_any_element)
}

impl RenderOnce for Page {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette();
        let is_narrow = cx.points(window.viewport_size().width) < MEDIUM;
        let about = || spoken(self.about.clone()).detail().text_color(p.faint);
        let header = div()
            .h_flex()
            .flex_none()
            .w_full()
            .min_h(height::PAGE)
            .gap(pt(10.))
            .pl(pt(16.))
            // The search and the buttons of the window have their place there.
            .pr(pt(match is_narrow {
                true => SEARCH_WIDTH + 26.,
                false => SEARCH_WIDTH + WINDOW_BUTTONS_WIDTH + 26.,
            }))
            .children(self.back)
            .child(heading(self.name.clone()).min_w_0().truncate())
            .when(!is_narrow, |header| {
                header.child(about().flex_1().min_w_0().pt(pt(3.)))
            });
        let actions = (!self.actions.is_empty()).then(|| {
            div()
                .h_flex()
                .flex_none()
                .gap(pt(6.))
                .children(self.actions)
        });
        let (header, actions) = match is_narrow {
            true => (header, actions),
            false => (
                header.children(actions.map(InteractiveElement::occlude)),
                None,
            ),
        };
        let columns = self.columns.map(|groups| {
            div()
                .v_flex()
                .flex_basis(pt(COLUMN))
                .flex_grow(1.)
                .min_w_0()
                .gap(pt(20.))
                .children(groups)
        });
        let content = div()
            .v_flex()
            .gap(pt(16.))
            .px(pt(16.))
            .pt(pt(4.))
            .pb(pt(24.))
            .when(is_narrow, |content| content.child(about()))
            .children(actions)
            .children(self.above)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .gap_x(pt(16.))
                    .gap_y(pt(20.))
                    .children(columns),
            );
        div().v_flex().size_full().child(header).child(
            div()
                // Another page begins at its top.
                .id(ElementId::Name(self.name))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(content),
        )
    }
}

/// Rows that belong together, under their name.
#[derive(IntoElement)]
pub struct Group {
    name: SharedString,
    about: Option<SharedString>,
    actions: Vec<AnyElement>,
    content: Vec<AnyElement>,
}

pub fn group(name: impl Into<SharedString>, content: impl IntoElement) -> Group {
    Group {
        name: name.into(),
        about: None,
        actions: Vec::new(),
        content: vec![content.into_any_element()],
    }
}

impl Group {
    /// A sentence, if the name does not say enough.
    pub fn about(mut self, about: impl Into<SharedString>) -> Self {
        self.about = Some(about.into());
        self
    }

    /// Something to do with all rows of the group, or to add another.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }

    /// What stands below the rows.
    pub fn below<E: IntoElement>(mut self, content: impl IntoIterator<Item = E>) -> Self {
        self.content.extend(drawn(content));
        self
    }
}

impl RenderOnce for Group {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette();
        let name = div()
            .h_flex()
            .min_h(height::CONTROL)
            .gap(pt(6.))
            .child(div().flex_1().min_w_0().child(spoken(self.name).title()))
            .children(self.actions);
        let about = self
            .about
            .map(|about| spoken(about).second().text_color(p.faint));
        div()
            .v_flex()
            .gap(pt(7.))
            .child(
                div()
                    .v_flex()
                    .px(pt(2.))
                    .gap(pt(1.))
                    .child(name)
                    .children(about),
            )
            .children(self.content)
    }
}

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A row of a group that has a page of its own, and leads there.
#[derive(IntoElement)]
pub struct Entry {
    id: ElementId,
    picture: Option<AnyElement>,
    name: SharedString,
    about: SharedString,
    state: Option<(Option<Sign>, SharedString)>,
    control: Option<AnyElement>,
    on_click: OnClick,
}

impl Entry {
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        about: impl Into<SharedString>,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            picture: None,
            name: name.into(),
            about: about.into(),
            state: None,
            control: None,
            on_click: Box::new(on_click),
        }
    }

    pub fn picture(mut self, picture: impl IntoElement) -> Self {
        self.picture = Some(picture.into_any_element());
        self
    }

    /// How it stands, or how much of it there is.
    pub fn state(mut self, sign: Option<Sign>, words: impl Into<SharedString>) -> Self {
        self.state = Some((sign, words.into()));
        self
    }

    /// What can be done with it without opening it.
    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }
}

impl RenderOnce for Entry {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette();
        let words = self.state.as_ref().map(|(_, words)| words.clone());
        let all = [Some(self.name.clone()), Some(self.about.clone()), words];
        let all: Vec<_> = (all.iter().flatten())
            .filter(|text| !text.is_empty())
            .map(|text| text.as_ref())
            .collect();
        let state = self.state.map(|(what, words)| {
            div()
                .h_flex()
                .flex_none()
                .gap(pt(6.))
                .detail()
                .text_color(p.soft)
                .children(what.map(|what| sign(what, pt(14.), cx)))
                .child(words)
        });
        let about = (!self.about.is_empty())
            .then(|| (div().truncate().second().text_color(p.faint)).child(self.about));
        let row = base::Button::new(self.id)
            .accessibility_label(cx.language().row(&all))
            .on_click(self.on_click)
            .keyboard_ring(cx)
            .h_flex()
            .justify_start()
            .flex_1()
            .min_w_0()
            .min_h(height::SETTING - pt(8.))
            .px(pt(8.))
            .gap(pt(12.))
            .rounded(radius::CONTROL)
            .text_color(p.ink)
            .hover(|row| row.bg(p.hover))
            .children(self.picture)
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .child((div().truncate().list().font_weight(STRONG)).child(self.name))
                    .children(about),
            )
            .children(state)
            .child(Icon::Forward.regular().flex_none().text_color(p.faint));
        let control = (self.control).map(|control| div().flex_none().px(pt(8.)).child(control));
        (div().h_flex().gap(pt(4.)).p(pt(4.)))
            .child(row)
            .children(control)
    }
}
