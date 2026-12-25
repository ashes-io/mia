//! All providers, and how another one is added.

use gpui_kit::{
    component::{Disableable as _, StyledExt as _, spinner::Spinner},
    prelude::*,
    *,
};
use mia_domain::ProviderId;
use mia_models::{KeySource, Preset, Protocol, Provider, presets};
use uuid::Uuid;

use super::{
    ask_once,
    key::Key,
    page::{Entry, group, page},
    provider::{ProviderForm, protocol_name},
    setup::Setup,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, Language, STRONG, TextSize as _, button,
    choice_card, empty_state, form, main_button, problem_note, pt, radius,
    window::{
        desk::{Desk, Spot},
        words::joined,
    },
};

pub fn open(desk: &Entity<Desk>, setup: &Entity<Setup>, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        cx.observe(setup, |_, _, cx| cx.notify()).detach();
        Providers {
            desk: desk.clone(),
            setup: setup.clone(),
        }
    })
    .into()
}

struct Providers {
    desk: Entity<Desk>,
    setup: Entity<Setup>,
}

impl Render for Providers {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let setup = self.setup.read(cx);
        let desk = self.desk.clone();
        let add = main_button("add", l.add_a_provider()).on_click(move |_, _, cx| {
            desk.update(cx, |desk, cx| desk.open_settings(Spot::NewProvider, cx));
        });
        let page = page(l.providers(), l.about_providers());
        if let Some(reason) = setup.unreadable() {
            return page.above([unreadable(reason, &self.setup, cx)]);
        }
        let left_behind = setup
            .left_behind()
            .map(|(name, error)| problem_note(l.left_behind(name, &l.call_error(error)), cx));
        let page = page.above(left_behind);
        if setup.providers().is_empty() {
            let none = empty_state(l.no_provider_yet(), l.no_provider_is_needed(), cx);
            return page.above([none.child(div().pt(pt(12.)).child(add))]);
        }
        let entries = setup.providers().iter().map(|provider| {
            let (desk, id) = (self.desk.clone(), provider.id);
            let about = joined([protocol_name(provider.protocol), host(&provider.base_url)]);
            let open = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                desk.update(cx, |desk, cx| desk.open_settings(Spot::Provider(id), cx));
            };
            Entry::new(
                ElementId::Uuid(id.into()),
                provider.name.clone(),
                about,
                open,
            )
            .picture(initial(&provider.name, cx))
            .state(None, l.models(provider.models.len()))
        });
        let known = group(l.your_providers(), form(entries, cx));
        page.left([known.action(add.icon(Icon::Add.regular()))])
    }
}

/// Says that the stored settings make no sense, and offers to begin anew.
fn unreadable(reason: &str, setup: &Entity<Setup>, cx: &App) -> impl IntoElement + use<> {
    let l = cx.language();
    let setup = setup.clone();
    let start_over = button("start-over", l.start_over()).on_click(move |_, window, cx| {
        let setup = setup.clone();
        ask_once(
            |l| {
                (
                    l.start_over_without_providers(),
                    l.what_starting_over_loses(),
                    l.providers_start_over(),
                )
            },
            move |_, cx| setup.update(cx, Setup::start_over),
            window,
            cx,
        );
    });
    let what = l.providers_are_unreadable();
    let reason = div()
        .code()
        .text_color(cx.palette().faint)
        .child(reason.to_owned());
    div()
        .v_flex()
        .items_start()
        .gap(pt(8.))
        .child(problem_note(what, cx))
        .child(reason)
        .child(start_over)
}

/// A provider's sign in lists.
fn initial(name: &str, cx: &App) -> impl IntoElement {
    let p = cx.palette();
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(pt(30.))
        .rounded(radius::CONTROL)
        .bg(p.quiet)
        .text_color(p.soft)
        .list()
        .font_weight(STRONG)
        .children(
            name.chars()
                .next()
                .map(|first| first.to_uppercase().to_string()),
        )
}

/// The server in an address.
fn host(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    rest.split('/').next().unwrap_or(rest)
}

/// Where a provider is put together, beginning with one that mia knows or with nothing.
pub fn open_new(
    desk: &Entity<Desk>,
    setup: &Entity<Setup>,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    cx.new(|cx| {
        cx.observe(setup, |_, _, cx| cx.notify()).detach();
        let draft = setup.read(cx).draft().map(|draft| draft.id);
        let mut page = NewProvider {
            desk: desk.clone(),
            setup: setup.clone(),
            presets: presets(),
            chosen: None,
            form: None,
        };
        if let Some(draft) = draft {
            page.show_form(draft, window, cx);
        }
        page
    })
    .into()
}

struct NewProvider {
    desk: Entity<Desk>,
    setup: Entity<Setup>,
    presets: Vec<Preset>,
    /// Which one the draft began with. The one after the last is nothing.
    chosen: Option<usize>,
    form: Option<Entity<ProviderForm>>,
}

impl NewProvider {
    fn begin(&mut self, nth: usize, window: &mut Window, cx: &mut Context<Self>) {
        let id: ProviderId = Uuid::now_v7().into();
        let mut draft = match self.presets.get(nth) {
            Some(preset) => preset.provider(id),
            None => Provider {
                key: KeySource::Keyring,
                ..Provider::new(id, "", Protocol::OpenAiChat, "")
            },
        };
        // Started from the desktop, mia sees few variables. The keyring works for everyone.
        let variable_probe = match &draft.key {
            KeySource::Environment(_) => {
                let probe = draft.clone();
                draft.key = KeySource::Keyring;
                Some(probe)
            }
            _ => None,
        };
        let setup = self.setup.read(cx);
        let free = |name: &String| !setup.is_taken(name, id);
        let name = draft.name.clone();
        let numbered = (2..).map(|number| format!("{name} {number}"));
        draft.name = [name.clone()]
            .into_iter()
            .chain(numbered)
            .find(free)
            .unwrap_or(name);
        self.setup
            .update(cx, |setup, cx| setup.set_draft(Some(draft), cx));
        self.chosen = Some(nth);
        self.show_form(id, window, cx);
        if let Some(probe) = variable_probe {
            let host = self.desk.read(cx).host().clone();
            let checked = host.check_key(&probe, cx);
            cx.spawn_in(window, async move |page, cx| {
                if checked.await.is_ok() {
                    page.update_in(cx, |page, window, cx| {
                        let unchanged = page
                            .setup
                            .read(cx)
                            .draft()
                            .is_some_and(|it| it.id == id && it.key == KeySource::Keyring);
                        if unchanged {
                            page.setup.update(cx, |setup, cx| {
                                setup
                                    .change_provider(
                                        id,
                                        None,
                                        |provider| provider.key = probe.key,
                                        cx,
                                    )
                                    .ok();
                            });
                            page.show_form(id, window, cx);
                            cx.notify();
                        }
                    })
                    .ok();
                }
            })
            .detach();
        }
    }

    fn show_form(&mut self, draft: ProviderId, window: &mut Window, cx: &mut Context<Self>) {
        let form = ProviderForm::new(draft, &self.setup, window, cx);
        cx.observe(&form, |_, _, cx| cx.notify()).detach();
        self.form = Some(form);
    }

    /// Adds the provider if nothing is missing or wrong, and goes on to its own page.
    fn add(this: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let page = this.read(cx);
        let Some(form) = page.form.clone() else {
            return;
        };
        let (desk, setup) = (page.desk.clone(), page.setup.clone());
        if !ProviderForm::insist(&form, cx) {
            return;
        }
        let key = form.read(cx).key().clone();
        let add = move |cx: &mut App| {
            let Some(draft) = setup.read(cx).draft().map(|draft| draft.id) else {
                return;
            };
            setup.update(cx, Setup::add_draft);
            desk.update(cx, |desk, cx| desk.open_settings(Spot::Provider(draft), cx));
        };
        Key::settle(&key, add, window, cx);
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.setup.update(cx, |setup, cx| setup.set_draft(None, cx));
        (self.desk).update(cx, |desk, cx| desk.open_settings(Spot::Providers, cx));
    }

    fn cards(&self, l: Language, cx: &mut Context<Self>) -> Div {
        let p = cx.palette();
        let known = self
            .presets
            .iter()
            .map(|preset| (preset.name, host(preset.base_url)));
        let other = (l.another_one(), l.fill_in_everything_yourself());
        let cards = known
            .chain([other])
            .enumerate()
            .map(|(nth, (name, about))| {
                let chosen = self.chosen == Some(nth);
                choice_card(("preset", nth), name, chosen, cx)
                    .on_click(cx.listener(move |page, _, window, cx| page.begin(nth, window, cx)))
                    .flex_basis(pt(168.))
                    .flex_grow(1.)
                    .child(div().list().font_weight(STRONG).child(name))
                    .child(
                        div()
                            .w_full()
                            .label()
                            .truncate()
                            .text_color(if chosen { p.soft } else { p.faint })
                            .child(about),
                    )
            });
        div().flex().flex_wrap().gap(pt(6.)).children(cards)
    }
}

impl Render for NewProvider {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let page = page(l.add_a_provider(), l.choose_a_provider_to_start_from())
            .back(Spot::Providers, l.providers(), &self.desk, cx)
            .above([self.cards(l, cx)]);
        let Some(form) = self.form.clone() else {
            return page;
        };
        let busy = form.read(cx).key().read(cx).is_storing();
        let this = cx.entity();
        let add = main_button("add", l.add_the_provider())
            .disabled(busy)
            .on_click(move |_, window, cx| Self::add(&this, window, cx));
        let cancel =
            button("cancel", l.cancel()).on_click(cx.listener(|page, _, _, cx| page.cancel(cx)));
        let buttons = div()
            .h_flex()
            .justify_end()
            .gap(pt(6.))
            .children(busy.then(Spinner::new))
            .child(cancel)
            .child(add);
        let [connection, key, more] = form.update(cx, ProviderForm::groups);
        page.left([connection, more])
            .right([key, buttons.into_any_element()])
    }
}
