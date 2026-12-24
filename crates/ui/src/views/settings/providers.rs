//! All providers, and how another one is added.

use std::env;

use gpui_kit::{
    base,
    component::{Disableable as _, StyledExt as _, spinner::Spinner},
    prelude::*,
    *,
};
use mia_domain::ProviderId;
use mia_models::{KeySource, Preset, Protocol, Provider, presets};
use uuid::Uuid;

use super::{
    ask_once, head,
    key::Key,
    provider::{ProviderForm, protocol_name},
    setup::Setup,
    way_back,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, KeyboardRing as _, Language, Row, STRONG,
    TextSize as _, button, empty_state, main_button, problem_note, pt, radius,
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
        let head = head(
            l.pick("Providers", "服务商"),
            l.pick(
                "AI APIs that mia itself calls, for small texts such as commit messages. Your \
                 agents do not need any: they use their own sign-in.",
                "mia 自己会调用的 AI API，用来写提交说明这类小段文字。\
                 agent 用自己的登录，不需要在这里设置。",
            ),
            cx,
        );
        let page = div().v_flex().gap(pt(12.)).child(head);
        if let Some(reason) = setup.unreadable() {
            return page.child(unreadable(reason, &self.setup, cx));
        }
        let left_behind = setup
            .left_behind()
            .map(|(name, error)| problem_note(l.left_behind(name, &l.call_error(error)), cx));
        let page = page.children(left_behind);
        if setup.providers().is_empty() {
            let title = l.pick("No provider yet", "还没有服务商");
            let hint = l.pick(
                "mia works without one. Add one to have a model of your choice write for you.",
                "没有也能用。想让自己选的模型来写这些文字时，再添加。",
            );
            let add = div().pt(pt(12.)).child(add);
            return page.child(empty_state(title, hint, cx).child(add));
        }
        let rows = setup.providers().iter().map(|provider| {
            let (desk, id) = (self.desk.clone(), provider.id);
            let detail = joined([protocol_name(provider.protocol), host(&provider.base_url)]);
            let open = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                desk.update(cx, |desk, cx| desk.open_settings(Spot::Provider(id), cx));
            };
            Row::new(ElementId::Uuid(id.into()), provider.name.clone(), open)
                .icon(initial(&provider.name, cx))
                .detail(detail)
                .time(l.models(provider.models.len()))
        });
        page.child(div().v_flex().mx(pt(-8.)).children(rows))
            .child(div().flex().child(add))
    }
}

/// Says that the stored settings make no sense, and offers to begin anew.
fn unreadable(reason: &str, setup: &Entity<Setup>, cx: &App) -> impl IntoElement + use<> {
    let l = cx.language();
    let setup = setup.clone();
    let start_over =
        button("start-over", l.pick("Start over…", "重新开始…")).on_click(move |_, window, cx| {
            let setup = setup.clone();
            ask_once(
                l.pick("Start over without providers?", "清空服务商，重新开始？"),
                l.pick(
                    "The providers and models that mia cannot read are lost. Keys in the system \
                     keyring stay there.",
                    "mia 读不懂的这些服务商和模型会丢失。系统密钥环里的密钥不受影响。",
                ),
                l.pick("Start over", "重新开始"),
                move |_, cx| setup.update(cx, Setup::start_over),
                window,
                cx,
            );
        });
    let what = l.pick(
        "mia cannot read the providers and models it has stored, and leaves them as they are. A \
         newer mia may have written them.",
        "mia 读不懂已保存的服务商和模型，所以没有改动它们。它们可能是更新版本的 mia 写的。",
    );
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
        .size(pt(22.))
        .rounded(radius::CONTROL)
        .bg(p.selected)
        .text_color(p.blue.text)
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
        if let KeySource::Environment(name) = &draft.key
            && env::var_os(name).is_none()
        {
            draft.key = KeySource::Keyring;
        }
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
        let other = (
            l.pick("Another one", "其他服务"),
            l.pick("Fill in everything yourself", "全部自己填写"),
        );
        let cards = known
            .chain([other])
            .enumerate()
            .map(|(nth, (name, about))| {
                let chosen = self.chosen == Some(nth);
                base::Button::new(("preset", nth))
                    .accessibility_label(name)
                    .aria_selected(chosen)
                    .on_click(cx.listener(move |page, _, window, cx| page.begin(nth, window, cx)))
                    .keyboard_ring(cx)
                    .v_flex()
                    .items_start()
                    .justify_center()
                    .flex_basis(pt(168.))
                    .flex_grow(1.)
                    .min_w_0()
                    .h(pt(48.))
                    .px(pt(12.))
                    .rounded(radius::WELL)
                    .border_1()
                    .map(|card| match chosen {
                        true => card.border_color(p.blue.sign).bg(p.selected),
                        false => card
                            .border_color(p.strong_line)
                            .bg(p.card)
                            .hover(|card| card.bg(p.card.blend(p.hover))),
                    })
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
        let page = div()
            .v_flex()
            .gap(pt(12.))
            .child(way_back(
                Spot::Providers,
                l.pick("Providers", "服务商"),
                &self.desk,
                cx,
            ))
            .child(head(
                l.add_a_provider(),
                l.pick(
                    "Choose what to start from. Everything can be changed.",
                    "先选一个起点，之后都可以改。",
                ),
                cx,
            ))
            .child(self.cards(l, cx));
        let Some(form) = &self.form else {
            return page;
        };
        let busy = form.read(cx).key().read(cx).is_storing();
        let this = cx.entity();
        let add = main_button("add", l.pick("Add the provider", "添加这个服务商"))
            .disabled(busy)
            .on_click(move |_, window, cx| Self::add(&this, window, cx));
        let cancel = button("cancel", l.pick("Cancel", "取消"))
            .on_click(cx.listener(|page, _, _, cx| page.cancel(cx)));
        page.child(form.clone()).child(
            div()
                .h_flex()
                .gap(pt(6.))
                .pt(pt(8.))
                .child(add)
                .child(cancel)
                .children(busy.then(Spinner::new)),
        )
    }
}

impl Language {
    pub(super) fn add_a_provider(self) -> &'static str {
        self.pick("Add a provider", "添加服务商")
    }

    pub(super) fn models(self, count: usize) -> SharedString {
        match (self, count) {
            (Self::English, 0) => "No models".into(),
            (Self::English, 1) => "1 model".into(),
            (Self::English, _) => format!("{count} models").into(),
            (Self::Chinese, 0) => "没有模型".into(),
            (Self::Chinese, _) => format!("{count} 个模型").into(),
        }
    }

    fn left_behind(self, provider: &str, reason: &str) -> SharedString {
        match self {
            Self::English => {
                format!("{provider} is removed, but its key is still in the keyring. {reason}")
            }
            Self::Chinese => format!("{provider} 已移除，但它的密钥还在密钥环里。{reason}"),
        }
        .into()
    }
}
