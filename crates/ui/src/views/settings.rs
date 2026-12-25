//! What the user can set. Every change takes effect and is kept at once, so there is no button
//! to save anything. A value that makes no sense is said so at its field and never kept.
//!
//! A [`Spot`] is one page of the settings, and each kind of page has a file of its own.

mod agent;
mod agents;
mod browser;
mod command;
mod devices;
mod duty;
mod environment;
mod helpers;
mod key;
mod keys;
mod limits;
mod look;
mod model;
mod models;
mod notices;
mod option;
mod page;
pub mod places;
mod program;
mod provider;
mod providers;
mod request;
mod setup;
mod teams;
mod trial;
mod user;
mod words;

use std::rc::Rc;

use gpui_kit::{
    base,
    component::{
        StyledExt as _, WindowExt as _,
        dialog::DialogButtonProps,
        input::{InputEvent, InputState},
    },
    prelude::*,
    *,
};

pub use self::words::{Problem, read_tokens, whole};
use self::{
    page::{Entry, Page, page},
    places::Setting,
    setup::Setup,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Icon, KeyboardRing as _, Language, LiveText,
    STRONG, Sign, Surfaces as _, TextSize as _, form, height, hint, mission, pt, radius, sign,
    spoken, team, text_field,
    window::{
        column_button,
        desk::{Desk, LedToSettings, Spot},
        moves_window, window_buttons,
    },
};

pub fn open(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    let desk = desk.clone();
    desk.update(cx, |desk, cx| desk.set_searching_settings(false, cx));
    cx.new(|cx| {
        cx.observe(&desk, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(
            &desk,
            window,
            |settings: &mut Settings, _, _: &LedToSettings, window, cx| {
                // They have found what they searched for.
                (settings.search).update(cx, |search, cx| search.set_value("", window, cx));
                settings
                    .desk
                    .update(cx, |desk, cx| desk.set_searching_settings(false, cx));
                window.focus(&settings.focus, cx);
                cx.notify();
            },
        )
        .detach();
        let search = cx.new(|cx| InputState::new(window, cx).clean_on_escape());
        hint(&search, |l| l.search(), window, cx);
        cx.subscribe(&search, |settings: &mut Settings, search, event, cx| {
            let is_searching = !search.read(cx).value().trim().is_empty();
            settings
                .desk
                .update(cx, |desk, cx| desk.set_searching_settings(is_searching, cx));
            if let InputEvent::PressEnter { .. } = event
                && let Some(first) = settings.found(cx).into_iter().flatten().next()
            {
                let desk = settings.desk.clone();
                desk.update(cx, |desk, cx| desk.open_settings(first.spot, cx));
            }
            cx.notify();
        })
        .detach();
        Settings {
            setup: cx.new(|cx| Setup::new(&desk, cx)),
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
            Spot::You => user::open(desk, window, cx),
            Spot::Look => look::open(desk, window, cx),
            Spot::Notices => notices::open(desk, cx),
            Spot::Keys => keys::open(desk, cx),
            Spot::Devices => devices::open(desk, window, cx),
            Spot::Program => program::open(desk, cx),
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
            Spot::NewDuty => duty::open_new(desk, window, cx),
            Spot::Duty(id) => {
                let duty = mission::missions(desk, cx)
                    .duties
                    .into_iter()
                    .find(|it| it.id == *id);
                match duty {
                    Some(duty) => duty::open(duty, desk, window, cx),
                    None => teams::open(desk, cx),
                }
            }
            Spot::Teams => teams::open(desk, cx),
        }
    }

    /// What fits the words the user searches for, best first. `None` if there are none.
    fn found(&self, cx: &App) -> Option<Vec<Setting>> {
        let query = self.search.read(cx).value();
        let query = query.trim();
        (!query.is_empty()).then(|| {
            let agents = self.desk.read(cx).agents().read(cx);
            let models = self.setup.read(cx).settings();
            let teams = team::teams(&self.desk, cx);
            let own = mission::missions(&self.desk, cx).duties;
            let all = places::all(models, agents.profiles(), &teams, &own, cx.language());
            places::search(query, all)
        })
    }

    /// Stands in the place of the page while the user searches.
    fn results(&self, found: Vec<Setting>, cx: &App) -> Page {
        let l = cx.language();
        let page = page(l.settings(), l.settings_found(found.len()));
        if found.is_empty() {
            return page;
        }
        let rows = found.into_iter().take(MOST_RESULTS).enumerate();
        let rows = rows.map(|(nth, it)| {
            let desk = self.desk.clone();
            let go = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                desk.update(cx, |desk, cx| desk.open_settings(it.spot.clone(), cx));
            };
            Entry::new(nth, it.name, it.about, go)
        });
        page.above([form(rows, cx)])
    }

    /// What the user searches for, beside the name of every page.
    fn search(&self, cx: &App) -> Div {
        let icon = Icon::Search.regular().text_color(cx.palette().faint);
        let name = cx.language().search_the_settings();
        let search = text_field(&self.search, name, cx)
            .prefix(icon)
            .cleanable(true);
        div().flex_none().w(pt(SEARCH_WIDTH)).child(search)
    }
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match self.found(cx) {
            Some(found) => self.results(found, cx).into_any_element(),
            None => self.page(window, cx).into_any_element(),
        };
        // Without a side column the parts stand above the page, and so at the top of the window.
        let has_column = self.desk.read(cx).has_column();
        let top = (!has_column).then(|| {
            let top = div()
                .h_flex()
                .size_full()
                .pl(pt(10.))
                .children(column_button(&self.desk, cx))
                .child(parts_in_a_row(&self.desk, &self.parts, cx))
                .child(window_buttons(&self.desk));
            moves_window(top, height::HEADER)
        });
        let beside_the_name = div()
            .absolute()
            .top_0()
            .right_0()
            .h_flex()
            .h(height::PAGE)
            .child(self.search(cx))
            .child(div().w(pt(16.)))
            .children(has_column.then(|| window_buttons(&self.desk)));
        let page = div()
            .relative()
            .flex_1()
            .min_h_0()
            .track_focus(&self.focus)
            .children(has_column.then(|| {
                let top = div().absolute().top_0().left_0().w_full();
                top.child(moves_window(div(), height::PAGE))
            }))
            .child(page)
            .child(beside_the_name);
        div().v_flex().size_full().children(top).child(page)
    }
}

/// How wide the field for the search is.
const SEARCH_WIDTH: f32 = 180.;
/// How much the buttons of the window take, where the desktop leaves them to mia.
const WINDOW_BUTTONS_WIDTH: f32 = 102.;

/// The parts of the settings in their groups, one below the other. They lead there from wherever
/// they stand.
pub fn parts(desk: &Entity<Desk>, cx: &App) -> Div {
    let l = cx.language();
    let groups = Part::GROUPS.iter().enumerate().map(|(nth, parts)| {
        let name = l.group_of_parts(nth);
        let rows = parts
            .iter()
            .map(|part| part.tab(desk, cx).justify_start().w_full().h(height::ROW));
        div()
            .v_flex()
            .child(
                spoken(name)
                    .px(pt(8.))
                    .pt(pt(12.))
                    .pb(pt(4.))
                    .label()
                    .text_color(cx.palette().faint),
            )
            .child(
                base::Tabs::new(name)
                    .axis(Axis::Vertical)
                    .v_flex()
                    .gap(pt(1.))
                    .children(rows),
            )
    });
    div().v_flex().w_full().children(groups)
}

/// The same above a page, where there is no room beside it.
fn parts_in_a_row(desk: &Entity<Desk>, scroll: &ScrollHandle, cx: &App) -> impl IntoElement {
    let state = desk.read(cx);
    let here = state.spot().part();
    let all = || Part::GROUPS.iter().copied().flatten().copied();
    if !state.is_searching_settings()
        && let Some(nth) = all().position(|part| part == here)
    {
        scroll.scroll_to_item(nth);
    }
    let parts = base::Tabs::new("settings")
        .h_flex()
        .gap(pt(4.))
        .track_scroll(scroll)
        .overflow_x_scroll()
        .children(all().map(|part| part.tab(desk, cx).h(height::CONTROL)));
    div().flex_1().min_w_0().px(pt(12.)).child(parts)
}

/// Nobody reads on after so many. Another letter helps more.
const MOST_RESULTS: usize = 50;

/// The parts the settings are divided into.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    You,
    Look,
    Notices,
    Keys,
    Devices,
    Program,
    Agents,
    Teams,
    Browser,
    Providers,
    Models,
    Helpers,
    Limits,
}

impl Part {
    /// What is about mia itself, about the agents, and about the AI that mia uses itself.
    const GROUPS: [&[Self]; 3] = [
        &[
            Self::You,
            Self::Look,
            Self::Notices,
            Self::Keys,
            Self::Devices,
            Self::Program,
        ],
        &[Self::Agents, Self::Teams, Self::Limits, Self::Browser],
        &[Self::Providers, Self::Models, Self::Helpers],
    ];

    /// Leads to it, wherever the user is.
    fn tab(self, desk: &Entity<Desk>, cx: &App) -> base::Tab {
        let (p, name) = (cx.palette(), cx.language().part(self));
        let state = desk.read(cx);
        let is_open = !state.is_searching_settings() && state.spot().part() == self;
        // They lie on the ground there.
        let hover = match desk.read(cx).has_column() {
            true => p.ground_hover,
            false => p.hover,
        };
        let desk = desk.clone();
        base::Tab::new(name)
            .accessibility_label(name)
            .selected(is_open)
            .on_click(move |_, _, cx| {
                desk.update(cx, |desk, cx| desk.open_settings(self.spot(), cx));
            })
            .keyboard_ring(cx)
            .h_flex()
            .flex_none()
            .px(pt(8.))
            .gap(pt(8.))
            .rounded(radius::CONTROL)
            .list()
            .map(|tab| match is_open {
                true => tab.card(cx).text_color(p.ink).font_weight(STRONG),
                false => tab.text_color(p.soft).hover(|tab| tab.bg(hover)),
            })
            .child(self.icon().when_on(is_open).flex_none())
            .child(div().truncate().child(name))
    }

    fn icon(self) -> Icon {
        match self {
            Self::You => Icon::Profile,
            Self::Look => Icon::Color,
            Self::Notices => Icon::News,
            Self::Keys => Icon::Keyboard,
            Self::Devices => Icon::Provider,
            Self::Program => Icon::Info,
            Self::Agents => Icon::Agent,
            Self::Teams => Icon::Team,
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
            Self::You => Spot::You,
            Self::Look => Spot::Look,
            Self::Notices => Spot::Notices,
            Self::Keys => Spot::Keys,
            Self::Devices => Spot::Devices,
            Self::Program => Spot::Program,
            Self::Agents => Spot::Agents,
            Self::Teams => Spot::Teams,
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
            Self::You => Part::You,
            Self::Look => Part::Look,
            Self::Notices => Part::Notices,
            Self::Keys => Part::Keys,
            Self::Devices => Part::Devices,
            Self::Program => Part::Program,
            Self::Agents | Self::Agent(_) | Self::NewAgent => Part::Agents,
            Self::Teams | Self::NewDuty | Self::Duty(_) => Part::Teams,
            Self::Browser => Part::Browser,
            Self::Providers | Self::NewProvider | Self::Provider(_) => Part::Providers,
            Self::Models | Self::AddModels(_) | Self::Model(..) => Part::Models,
            Self::Helpers => Part::Helpers,
            Self::Limits => Part::Limits,
        }
    }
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
        .text_color(cx.palette().soft)
        .child(sign(Sign::Done, pt(14.), cx))
        .child(spoken(text))
}

/// Has the user confirm something that cannot be undone. The words say what will be lost.
pub fn ask_once<Q, L, D>(
    words: impl Fn(Language) -> (Q, L, D) + 'static,
    act: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) where
    Q: Into<SharedString>,
    L: Into<SharedString>,
    D: Into<SharedString>,
{
    let (words, act) = (Rc::new(words), Rc::new(act));
    window.open_alert_dialog(cx, move |dialog, _, cx| {
        let l = cx.language();
        let (question, loss, deed) = words(l);
        let act = act.clone();
        dialog
            .confirm()
            .title(question.into())
            .description(loss.into())
            .button_props(
                DialogButtonProps::default()
                    .ok_text(deed.into())
                    .cancel_text(l.keep_it()),
            )
            .on_ok(move |_, window, cx| {
                act(window, cx);
                true
            })
    });
}

impl Language {
    /// The name of one of [`Part::GROUPS`].
    fn group_of_parts(self, nth: usize) -> &'static str {
        [self.about_mia(), self.agents(), self.the_ai_of_mia()][nth]
    }

    fn part(self, part: Part) -> &'static str {
        match part {
            Part::You => self.name_and_picture(),
            Part::Look => self.look_and_language(),
            Part::Notices => self.notifications(),
            Part::Keys => self.shortcuts(),
            Part::Devices => self.other_computers(),
            Part::Program => self.start_and_version(),
            Part::Agents => self.agents(),
            Part::Teams => self.teams(),
            Part::Browser => self.browser(),
            Part::Providers => self.providers(),
            Part::Models => self.models_heading(),
            Part::Helpers => self.helpers(),
            Part::Limits => self.limits(),
        }
    }
}
