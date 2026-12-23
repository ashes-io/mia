//! What the user can set. Every change takes effect and is kept at once, so there is no button
//! to save anything. A value that makes no sense is said so at its field and never kept.
//!
//! A [`Spot`] is one page of the settings, and each kind of page has a file of its own.

mod general;
mod key;
mod model;
mod models;
mod option;
mod provider;
mod providers;
mod request;
mod setup;
mod trial;
mod words;

use std::rc::Rc;

use gpui_kit::{
    assets::IconName,
    base,
    component::{
        Icon, StyledExt as _, WindowExt as _, button::ButtonVariants as _,
        dialog::DialogButtonProps,
    },
    prelude::*,
    *,
};

use self::{setup::Setup, words::Problem};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, KeyboardRing as _, Language, LiveText,
    TextSize as _, button, heading, spoken, text_field,
    window::{
        MEDIUM,
        desk::{Desk, Spot},
    },
};

pub fn open(desk: &Entity<Desk>, _: &mut Window, cx: &mut App) -> AnyView {
    let desk = desk.clone();
    cx.new(|cx| {
        cx.observe(&desk, |_, _, cx| cx.notify()).detach();
        Settings {
            setup: cx.new(|cx| Setup::new(&desk, cx)),
            desk,
            page: None,
            focus: cx.focus_handle(),
        }
    })
    .into()
}

struct Settings {
    desk: Entity<Desk>,
    setup: Entity<Setup>,
    page: Option<(Spot, AnyView)>,
    focus: FocusHandle,
}

impl Settings {
    /// The page the user is on. It is built when they come to it.
    fn page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyView {
        let mut spot = self.desk.read(cx).spot().clone();
        // Any change would overwrite what mia cannot read, so the user has to give it up first.
        if self.setup.read(cx).unreadable().is_some() && spot.part() != Part::General {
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
            _ => true,
        };
        match spot {
            Spot::General => general::open(desk, cx),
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
        }
    }

    /// The parts of the settings, beside the page or, where there is little room, above it.
    fn parts(&self, narrow: bool, cx: &App) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let here = self.desk.read(cx).spot().part();
        let parts = Part::ALL.into_iter().map(|part| {
            let desk = self.desk.clone();
            let selected = part == here;
            base::Tab::new(part as usize)
                .accessibility_label(l.part(part))
                .selected(selected)
                .on_click(move |_, _, cx| {
                    desk.update(cx, |desk, cx| desk.open_settings(part.spot(), cx));
                })
                .keyboard_ring(cx)
                .h_flex()
                .justify_start()
                .flex_none()
                .h(px(34.))
                .px(px(10.))
                .gap(px(10.))
                .rounded(px(8.))
                .map(|tab| match selected {
                    true => tab.bg(p.canvas).text_color(p.ink),
                    false => (tab.text_color(p.soft)).hover(|tab| tab.bg(p.canvas.alpha(0.5))),
                })
                .child(Icon::new(part.icon()).size(px(16.)).flex_none())
                .child(div().name().truncate().child(l.part(part)))
        });
        let tabs = base::Tabs::new("settings").children(parts).flex_none();
        match narrow {
            false => tabs
                .axis(Axis::Vertical)
                .v_flex()
                .w(px(208.))
                .h_full()
                .px(px(10.))
                .pt(px(28.))
                .gap(px(2.))
                .border_r_1()
                .border_color(p.line),
            true => tabs
                .h_flex()
                .w_full()
                .px(px(14.))
                .py(px(8.))
                .gap(px(4.))
                .overflow_x_scroll()
                .border_b_1()
                .border_color(p.line),
        }
    }
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let narrow = window.viewport_size().width < MEDIUM;
        let page = self.page(window, cx);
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
                    .max_w(px(740.))
                    .mx_auto()
                    .px(px(24.))
                    .pt(px(if narrow { 20. } else { 28. }))
                    .pb(px(40.))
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

/// The parts the settings are divided into.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    General,
    Providers,
    Models,
}

impl Part {
    const ALL: [Self; 3] = [Self::General, Self::Providers, Self::Models];

    fn icon(self) -> IconName {
        match self {
            Self::General => IconName::Settings2,
            Self::Providers => IconName::Plug,
            Self::Models => IconName::Sparkles,
        }
    }

    /// Where the part begins.
    fn spot(self) -> Spot {
        match self {
            Self::General => Spot::General,
            Self::Providers => Spot::Providers,
            Self::Models => Spot::Models,
        }
    }
}

impl Spot {
    fn part(&self) -> Part {
        match self {
            Self::General => Part::General,
            Self::Providers | Self::NewProvider | Self::Provider(_) => Part::Providers,
            Self::Models | Self::AddModels(_) | Self::Model(..) => Part::Models,
        }
    }
}

/// What a page begins with: its name, and in a sentence what it is about.
fn head(title: impl Into<SharedString>, about: &'static str, cx: &App) -> Div {
    div()
        .v_flex()
        .gap(px(4.))
        .child(heading(title))
        .child(spoken(about).name().text_color(cx.palette().soft))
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
        .gap(px(6.))
        .list()
        .text_color(cx.palette().jade)
        .child(Icon::new(IconName::Check).size(px(14.)).flex_none())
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
    div().flex().ml(px(-8.)).mb(px(-6.)).child(
        button("back", name.clone())
            .accessibility_label(cx.language().back_to(&name))
            .icon(Icon::new(IconName::ChevronLeft))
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
            Part::Providers => self.pick("Providers", "服务商"),
            Part::Models => self.pick("Models", "模型"),
        }
    }
}
