//! What the user can set. Every change takes effect and is kept at once, so there is no button
//! to save anything. A value that makes no sense is said so at its field and never kept.
//!
//! A [`Spot`] is one page of the settings, and each kind of page has a file of its own.

mod agent;
mod agents;
mod browser;
mod command;
mod environment;
mod general;
mod helpers;
mod key;
mod keys;
mod limits;
mod model;
mod models;
mod notices;
mod option;
pub mod places;
mod provider;
mod providers;
mod request;
mod setup;
mod trial;
mod user;
mod words;

use std::rc::Rc;

use gpui_kit::{
    base,
    component::{
        StyledExt as _, WindowExt as _,
        button::ButtonVariants as _,
        dialog::DialogButtonProps,
        input::{InputEvent, InputState},
    },
    prelude::*,
    *,
};

use self::{places::Setting, setup::Setup, words::Problem};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Icon, KeyboardRing as _, Language, LiveText,
    Measures as _, Row, STRONG, TextSize as _, button, heading, height, pt, radius, spoken,
    text_field,
    window::{
        MEDIUM,
        desk::{Desk, Spot},
    },
};

pub fn open(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    let desk = desk.clone();
    cx.new(|cx| {
        cx.observe_in(
            &desk,
            window,
            |settings: &mut Settings, desk, window, cx| {
                // Whoever is led elsewhere has found what they searched for.
                let spot = desk.read(cx).spot().clone();
                if settings.last_spot != spot {
                    settings.last_spot = spot;
                    settings.end_search(window, cx);
                }
                cx.notify();
            },
        )
        .detach();
        let hint = cx.language().pick("Search", "搜索");
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(hint)
                .clean_on_escape()
        });
        cx.subscribe_in(
            &search,
            window,
            |settings: &mut Settings, _, event, window, cx| {
                if let InputEvent::PressEnter { .. } = event
                    && let Some(first) = settings.found(cx).into_iter().flatten().next()
                {
                    settings.go(first.spot, window, cx);
                }
                cx.notify();
            },
        )
        .detach();
        Settings {
            setup: cx.new(|cx| Setup::new(&desk, cx)),
            last_spot: desk.read(cx).spot().clone(),
            desk,
            page: None,
            focus: cx.focus_handle(),
            search,
            parts: ScrollHandle::new(),
        }
    })
    .into()
}

struct Settings {
    desk: Entity<Desk>,
    setup: Entity<Setup>,
    page: Option<(Spot, AnyView)>,
    focus: FocusHandle,
    search: Entity<InputState>,
    last_spot: Spot,
    /// How far the parts are scrolled where they stand above the page.
    parts: ScrollHandle,
}

impl Settings {
    /// The page the user is on. It is built when they come to it.
    fn page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyView {
        let mut spot = self.desk.read(cx).spot().clone();
        // Any change would overwrite what mia cannot read, so the user has to give it up first.
        let is_about_models = matches!(spot.part(), Part::Providers | Part::Models | Part::Helpers);
        if self.setup.read(cx).unreadable().is_some() && is_about_models {
            spot = Spot::Providers;
        }
        if let Some((open, page)) = &self.page
            && *open == spot
        {
            return page.clone();
        }
        let page = self.build(&spot, window, cx);
        // The control that led here is gone, so the keyboard goes on at the top of the new page.
        if self.page.replace((spot, page.clone())).is_some() {
            window.focus(&self.focus, cx);
        }
        page
    }

    fn build(&self, spot: &Spot, window: &mut Window, cx: &mut App) -> AnyView {
        let (desk, setup) = (&self.desk, &self.setup);
        let is_known = |spot: &Spot| match spot {
            Spot::Provider(provider) | Spot::AddModels(provider) => {
                setup.read(cx).provider(*provider).is_some()
            }
            Spot::Model(provider, nth) => setup.read(cx).model(*provider, *nth).is_some(),
            Spot::Agent(agent) => {
                let agents = desk.read(cx).agents().read(cx);
                agents.profile(agent).is_some()
            }
            _ => true,
        };
        match spot {
            Spot::General => general::open(desk, window, cx),
            Spot::You => user::open(desk, window, cx),
            Spot::Notices => notices::open(desk, cx),
            Spot::Keys => keys::open(desk, cx),
            Spot::NewProvider => providers::open_new(desk, setup, window, cx),
            Spot::Provider(id) if is_known(spot) => provider::open(*id, desk, setup, window, cx),
            Spot::Providers | Spot::Provider(_) => providers::open(desk, setup, cx),
            Spot::AddModels(id) if is_known(spot) => models::open_new(*id, desk, setup, window, cx),
            Spot::Model(provider, nth) if is_known(spot) => {
                model::open((*provider, *nth), desk, setup, window, cx)
            }
            Spot::Models | Spot::AddModels(_) | Spot::Model(..) => {
                models::open(desk, setup, window, cx)
            }
            Spot::Helpers => helpers::open(desk, setup, cx),
            Spot::Limits => limits::open(desk, window, cx),
            Spot::Browser => browser::open(desk, window, cx),
            Spot::Agent(agent) if is_known(spot) => agent::open(agent.clone(), desk, window, cx),
            Spot::NewAgent => command::open_new(desk, window, cx),
            Spot::Agents | Spot::Agent(_) => agents::open(desk, cx),
        }
    }

    /// What fits the words the user searches for, best first. `None` if there are none.
    fn found(&self, cx: &App) -> Option<Vec<Setting>> {
        let query = self.search.read(cx).value();
        let query = query.trim();
        (!query.is_empty()).then(|| {
            let agents = self.desk.read(cx).agents().read(cx);
            let models = self.setup.read(cx).settings();
            let all = places::all(models, agents.profiles(), cx.language());
            places::search(query, all)
        })
    }

    fn end_search(&self, window: &mut Window, cx: &mut App) {
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
    }

    /// Goes to a page and leaves the search.
    fn go(&mut self, spot: Spot, window: &mut Window, cx: &mut Context<Self>) {
        self.end_search(window, cx);
        window.focus(&self.focus, cx);
        self.desk
            .update(cx, |desk, cx| desk.open_settings(spot, cx));
    }

    /// Stands in the place of the page while the user searches.
    fn results(&self, found: Vec<Setting>, cx: &mut Context<Self>) -> Div {
        let l = cx.language();
        if found.is_empty() {
            let nothing = l.pick("No setting goes by that name.", "没有这样的设置。");
            return div().child(spoken(nothing).list().text_color(cx.palette().faint));
        }
        let rows = found
            .into_iter()
            .take(MOST_RESULTS)
            .enumerate()
            .map(|(nth, it)| {
                let go = cx.listener(move |settings, _, window, cx| {
                    settings.go(it.spot.clone(), window, cx);
                });
                Row::new(nth, it.name, go).detail(it.about)
            });
        div().v_flex().mx(pt(-8.)).children(rows)
    }

    /// The parts of the settings, beside the page or, where there is little room, above it.
    fn parts(&self, narrow: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let here = self.desk.read(cx).spot().part();
        self.parts.scroll_to_item(here as usize);
        let is_searching = !self.search.read(cx).value().trim().is_empty();
        let parts = Part::ALL.map(|part| {
            let selected = part == here && !is_searching;
            base::Tab::new(part as usize)
                .accessibility_label(l.part(part))
                .selected(selected)
                .on_click(cx.listener(move |settings, _, window, cx| {
                    settings.go(part.spot(), window, cx);
                }))
                .keyboard_ring(cx)
                .h_flex()
                .justify_start()
                .flex_none()
                .h(height::ROW)
                .px(pt(8.))
                .gap(pt(8.))
                .rounded(radius::CONTROL)
                .map(|tab| match selected {
                    true => tab.bg(p.quiet).text_color(p.ink).font_weight(STRONG),
                    false => (tab.text_color(p.soft)).hover(|tab| tab.bg(p.hover)),
                })
                .child(part.icon().when_on(selected).flex_none())
                .child(div().list().truncate().child(l.part(part)))
        });
        let tabs = base::Tabs::new("settings").children(parts);
        let icon = Icon::Search.regular().text_color(p.faint);
        let name = l.pick("Search the settings", "搜索设置");
        let search = text_field(&self.search, name, cx)
            .prefix(icon)
            .cleanable(true);
        let side = div().flex().flex_none().border_color(p.line);
        match narrow {
            false => side
                .flex_col()
                .w(pt(172.))
                .h_full()
                .px(pt(8.))
                .pt(pt(22.))
                .gap(pt(10.))
                .border_r_1()
                .child(search)
                .child(tabs.axis(Axis::Vertical).v_flex().gap(pt(2.))),
            true => side
                .items_center()
                .w_full()
                .px(pt(12.))
                .py(pt(6.))
                .gap(pt(6.))
                .border_b_1()
                .child(div().w(pt(124.)).flex_none().child(search))
                .child(
                    tabs.h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(pt(4.))
                        .track_scroll(&self.parts)
                        .overflow_x_scroll(),
                ),
        }
    }
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let narrow = cx.points(window.viewport_size().width) < MEDIUM;
        let page = match self.found(cx) {
            Some(found) => self.results(found, cx).into_any_element(),
            None => self.page(window, cx).into_any_element(),
        };
        let content = div()
            // Another page begins at its top.
            .id(ElementId::Name(
                format!("{:?}", self.desk.read(cx).spot()).into(),
            ))
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .track_focus(&self.focus)
            .child(
                div()
                    .w_full()
                    .max_w(pt(620.))
                    .mx_auto()
                    .px(pt(20.))
                    .pt(pt(if narrow { 20. } else { 28. }))
                    .pb(pt(32.))
                    .child(page),
            );
        div()
            .size_full()
            .flex()
            .when(narrow, |page| page.flex_col())
            .child(self.parts(narrow, cx))
            .child(content)
    }
}

/// Nobody reads on after so many. Another letter helps more.
const MOST_RESULTS: usize = 50;

/// The parts the settings are divided into.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    General,
    You,
    Notices,
    Keys,
    Agents,
    Browser,
    Providers,
    Models,
    Helpers,
    Limits,
}

impl Part {
    const ALL: [Self; 10] = [
        Self::General,
        Self::You,
        Self::Notices,
        Self::Keys,
        Self::Agents,
        Self::Browser,
        Self::Providers,
        Self::Models,
        Self::Helpers,
        Self::Limits,
    ];

    fn icon(self) -> Icon {
        match self {
            Self::General => Icon::Settings,
            Self::You => Icon::Profile,
            Self::Notices => Icon::News,
            Self::Keys => Icon::Keyboard,
            Self::Agents => Icon::Agent,
            Self::Browser => Icon::Browser,
            Self::Providers => Icon::Provider,
            Self::Models => Icon::Model,
            Self::Helpers => Icon::Writing,
            Self::Limits => Icon::Limits,
        }
    }

    /// Where the part begins.
    fn spot(self) -> Spot {
        match self {
            Self::General => Spot::General,
            Self::You => Spot::You,
            Self::Notices => Spot::Notices,
            Self::Keys => Spot::Keys,
            Self::Agents => Spot::Agents,
            Self::Browser => Spot::Browser,
            Self::Providers => Spot::Providers,
            Self::Models => Spot::Models,
            Self::Helpers => Spot::Helpers,
            Self::Limits => Spot::Limits,
        }
    }
}

impl Spot {
    fn part(&self) -> Part {
        match self {
            Self::General => Part::General,
            Self::You => Part::You,
            Self::Notices => Part::Notices,
            Self::Keys => Part::Keys,
            Self::Agents | Self::Agent(_) | Self::NewAgent => Part::Agents,
            Self::Browser => Part::Browser,
            Self::Providers | Self::NewProvider | Self::Provider(_) => Part::Providers,
            Self::Models | Self::AddModels(_) | Self::Model(..) => Part::Models,
            Self::Helpers => Part::Helpers,
            Self::Limits => Part::Limits,
        }
    }
}

/// What a page begins with: its name, and in a sentence what it is about.
fn head(title: impl Into<SharedString>, about: &'static str, cx: &App) -> Div {
    div()
        .v_flex()
        .gap(pt(4.))
        .child(heading(title))
        .child(spoken(about).list().text_color(cx.palette().soft))
}

/// A line with a text field that takes effect at once.
fn live_line(
    name: &'static str,
    field: &Entity<LiveText<Problem>>,
    l: Language,
    cx: &App,
) -> FormLine {
    let text = field.read(cx);
    FormLine::new(name, text_field(text.input(), name, cx))
        .problem(text.problem().map(|problem| l.complaint(problem)))
}

/// Says that something is as it should be.
fn well(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .h_flex()
        .gap(pt(6.))
        .list()
        .text_color(cx.palette().blue.text)
        .child(Icon::Done.regular().flex_none())
        .child(spoken(text))
}

/// Has the user confirm something that cannot be undone. The words say what will be lost.
fn ask_once(
    question: impl Into<SharedString>,
    loss: impl Into<SharedString>,
    deed: impl Into<SharedString>,
    act: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let (question, loss, deed) = (question.into(), loss.into(), deed.into());
    let act = Rc::new(act);
    window.open_alert_dialog(cx, move |dialog, _, cx| {
        let act = act.clone();
        let l = cx.language();
        dialog
            .confirm()
            .title(question.clone())
            .description(loss.clone())
            .button_props(
                DialogButtonProps::default()
                    .ok_text(deed.clone())
                    .cancel_text(l.pick("Keep it", "保留")),
            )
            .on_ok(move |_, window, cx| {
                act(window, cx);
                true
            })
    });
}

/// Leads back to the page that this one belongs to.
fn way_back(
    to: Spot,
    name: impl Into<SharedString>,
    desk: &Entity<Desk>,
    cx: &App,
) -> impl IntoElement {
    let (desk, name) = (desk.clone(), name.into());
    // Its text stands where the heading beneath it begins.
    div().flex().ml(pt(-6.)).mb(pt(-6.)).child(
        button("back", name.clone())
            .accessibility_label(cx.language().back_to(&name))
            .icon(Icon::Back.regular())
            .ghost()
            .on_click(move |_, _, cx| {
                desk.update(cx, |desk, cx| desk.open_settings(to.clone(), cx));
            }),
    )
}

impl Language {
    fn back_to(self, page: &str) -> SharedString {
        match self {
            Self::English => format!("Back to {page}"),
            Self::Chinese => format!("回到{page}"),
        }
        .into()
    }

    fn part(self, part: Part) -> &'static str {
        match part {
            Part::General => self.pick("General", "通用"),
            Part::You => self.you(),
            Part::Notices => self.notifications(),
            Part::Keys => self.shortcuts(),
            Part::Agents => self.pick("Agents", "Agent"),
            Part::Browser => self.pick("Browser", "浏览器"),
            Part::Providers => self.pick("Providers", "服务商"),
            Part::Models => self.pick("Models", "模型"),
            Part::Helpers => self.pick("Helpers", "代写"),
            Part::Limits => self.pick("Limits", "上限"),
        }
    }
}
