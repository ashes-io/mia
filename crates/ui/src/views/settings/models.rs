//! All models, and how a provider gets more of them.

use gpui_kit::{
    assets::IconName,
    base,
    component::{
        Icon, StyledExt as _,
        input::{InputEvent, InputState},
        spinner::Spinner,
    },
    prelude::*,
    *,
};
use mia_domain::ProviderId;
use mia_models::{Model, Provider};

use super::{head, setup::Setup, trial::trial, way_back};
use crate::{
    ActiveLanguage as _, ActivePalette as _, KeyboardRing as _, Language, Row, TextSize as _,
    button, empty_state, main_button, problem_note, section_label, spoken, text_field,
    window::{
        desk::{Desk, Spot},
        search::fit,
        words::joined,
    },
};

/// With this many models, the page has a field to search them.
const MANY: usize = 10;

/// How many of a provider's models are offered before the user asks for all.
const ENOUGH: usize = 50;

pub fn open(
    desk: &Entity<Desk>,
    setup: &Entity<Setup>,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    cx.new(|cx| {
        cx.observe(setup, |_, _, cx| cx.notify()).detach();
        let search = search_field(window, cx);
        cx.observe(&search, |_, _, cx| cx.notify()).detach();
        Models {
            desk: desk.clone(),
            setup: setup.clone(),
            search,
        }
    })
    .into()
}

fn search_field(window: &mut Window, cx: &mut App) -> Entity<InputState> {
    let hint = cx.language().pick("Search", "搜索");
    cx.new(|cx| InputState::new(window, cx).placeholder(hint))
}

struct Models {
    desk: Entity<Desk>,
    setup: Entity<Setup>,
    search: Entity<InputState>,
}

impl Render for Models {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let providers = self.setup.read(cx).providers();
        let page = div().v_flex().gap(px(14.)).child(head(
            l.pick("Models", "模型"),
            l.pick(
                "The models of your providers that mia can use.",
                "各个服务商那里 mia 可以使用的模型。",
            ),
            cx,
        ));
        if providers.is_empty() {
            let desk = self.desk.clone();
            let title = l.pick("No model yet", "还没有模型");
            let hint = l.pick(
                "Models belong to a provider, so add one of those first.",
                "模型属于服务商，所以要先添加服务商。",
            );
            let add = main_button("add-provider", l.pick("Add a provider", "添加服务商")).on_click(
                move |_, _, cx| {
                    desk.update(cx, |desk, cx| desk.open_settings(Spot::NewProvider, cx));
                },
            );
            return page.child(empty_state(title, hint, cx).child(add.mt(px(14.))));
        }
        let many = providers.iter().map(|it| it.models.len()).sum::<usize>() >= MANY;
        let query = self.search.read(cx).value();
        let query = query.trim();
        let name = l.pick("Search the models", "搜索模型");
        let search = many.then(|| text_field(&self.search, name, cx));
        let mut nothing = true;
        let groups = providers.iter().map(|provider| {
            let found: Vec<_> = (0..provider.models.len())
                .filter(|nth| {
                    let model = &provider.models[*nth];
                    fit(query, &model.name, &joined([&model.id, &provider.name])).is_some()
                })
                .collect();
            if found.is_empty() && !query.is_empty() {
                return div();
            }
            nothing = false;
            let label = section_label(provider.name.clone(), found.len(), cx).pt(px(4.));
            let add = query.is_empty().then(|| add_more(provider, &self.desk, l));
            div()
                .v_flex()
                .child(label)
                .children(rows(provider, found, &self.desk, l))
                .child(div().flex().px(px(10.)).pt(px(6.)).children(add))
        });
        let groups: Vec<_> = groups.collect();
        let nothing = nothing.then(|| {
            spoken(l.pick("No model is called that.", "没有这样的模型。"))
                .name()
                .text_color(cx.palette().faint)
        });
        page.children(search)
            .child(div().v_flex().gap(px(14.)).mx(px(-10.)).children(groups))
            .children(nothing)
    }
}

/// Models of a provider by their numbers, each leading to its own page.
fn rows(
    provider: &Provider,
    which: impl IntoIterator<Item = usize>,
    desk: &Entity<Desk>,
    l: Language,
) -> impl IntoIterator<Item = Row> {
    let row = |nth: usize| {
        let model = &provider.models[nth];
        let (desk, spot) = (desk.clone(), Spot::Model(provider.id, nth));
        let open = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            desk.update(cx, |desk, cx| desk.open_settings(spot.clone(), cx));
        };
        let id = ElementId::from((ElementId::Uuid(provider.id.into()), format!("{nth}")));
        let row = Row::new(id, model.name.clone(), open).detail(l.about_model(model));
        match model.options.len() {
            0 => row,
            count => row.time(l.options(count)),
        }
    };
    which.into_iter().map(row).collect::<Vec<_>>()
}

fn add_more(provider: &Provider, desk: &Entity<Desk>, l: Language) -> impl IntoElement + use<> {
    let (desk, spot) = (desk.clone(), Spot::AddModels(provider.id));
    button(
        ElementId::from((ElementId::Uuid(provider.id.into()), "add")),
        l.pick("Add models", "添加模型"),
    )
    .accessibility_label(l.add_models_to(&provider.name))
    .on_click(move |_, _, cx| {
        desk.update(cx, |desk, cx| desk.open_settings(spot.clone(), cx));
    })
}

/// The models on the page of their provider, with a call that shows whether it works.
pub fn of_provider(
    provider: &Provider,
    desk: &Entity<Desk>,
    setup: &Entity<Setup>,
    cx: &App,
) -> Div {
    let l = cx.language();
    let trial = provider.models.first().map(|model| {
        trial(
            provider.id,
            0,
            l.test_with(&model.name),
            setup,
            |test| test,
            cx,
        )
    });
    let none = provider.models.is_empty().then(|| {
        spoken(l.pick(
            "Choose which of its models mia may use.",
            "选择 mia 可以使用它的哪些模型。",
        ))
        .list()
        .text_color(cx.palette().soft)
    });
    let rows = rows(provider, 0..provider.models.len(), desk, l);
    div()
        .v_flex()
        .gap(px(10.))
        .children(trial)
        .children(none)
        .child(div().v_flex().mx(px(-10.)).children(rows))
        .child(div().flex().child(add_more(provider, desk, l)))
}

/// Where models of a provider are added, from its own list or by hand.
pub fn open_new(
    provider: ProviderId,
    desk: &Entity<Desk>,
    setup: &Entity<Setup>,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    setup.update(cx, |setup, cx| setup.list_models(provider, cx));
    cx.new(|cx| {
        cx.observe(setup, |_, _, cx| cx.notify()).detach();
        let search = search_field(window, cx);
        search.update(cx, |search, cx| search.focus(window, cx));
        cx.subscribe(&search, |page: &mut AddModels, _, event, cx| {
            if let InputEvent::PressEnter { .. } = event {
                page.add_by_hand(cx);
            }
            cx.notify();
        })
        .detach();
        AddModels {
            provider,
            desk: desk.clone(),
            setup: setup.clone(),
            search,
            all: false,
        }
    })
    .into()
}

struct AddModels {
    provider: ProviderId,
    desk: Entity<Desk>,
    setup: Entity<Setup>,
    search: Entity<InputState>,
    /// Whether the list goes on after [`ENOUGH`].
    all: bool,
}

impl AddModels {
    /// Adds the model with the id that was typed, unless it is there already.
    fn add_by_hand(&mut self, cx: &mut Context<Self>) {
        let id = self.search.read(cx).value();
        if !id.trim().is_empty() {
            let known = self.setup.read(cx).listing(self.provider);
            let known = known.and_then(|listing| listing.outcome.as_ref()?.as_ref().ok());
            let mut known = known.into_iter().flatten();
            let known = known.find(|model| model.id == id.trim()).cloned();
            self.add(known.unwrap_or_else(|| Model::new(id.trim())), cx);
        }
    }

    fn add(&self, model: Model, cx: &mut App) {
        let provider = self.provider;
        self.setup
            .update(cx, |setup, cx| setup.add_model(provider, model, cx));
    }

    /// One model to add, or one that has been.
    fn offer(
        &self,
        nth: usize,
        model: &Model,
        about: SharedString,
        added: Option<usize>,
        l: Language,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let p = cx.palette();
        let end = match added {
            Some(_) => div()
                .h_flex()
                .gap(px(6.))
                .text_color(p.jade)
                .child(Icon::new(IconName::Check).size(px(14.)))
                .child(l.pick("Added", "已添加")),
            None => div()
                .h_flex()
                .gap(px(6.))
                .text_color(p.soft)
                .child(Icon::new(IconName::Plus).size(px(14.)))
                .child(l.pick("Add", "添加")),
        };
        let (desk, provider) = (self.desk.clone(), self.provider);
        let model_to_add = model.clone();
        let press = cx.listener(move |page, _, _, cx| match added {
            Some(nth) => desk.update(cx, |desk, cx| {
                desk.open_settings(Spot::Model(provider, nth), cx);
            }),
            None => page.add(model_to_add.clone(), cx),
        });
        base::Button::new(("model", nth))
            .accessibility_label(match added {
                Some(_) => l.added_named(&model.name),
                None => l.add_named(&model.name),
            })
            .on_click(press)
            .keyboard_ring(cx)
            .w_full()
            .h(px(52.))
            .px(px(10.))
            .gap(px(10.))
            .rounded(px(8.))
            .hover(|row| row.bg(p.canvas.alpha(0.5)))
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().name().truncate().child(model.name.clone()))
                    .child(div().label().truncate().text_color(p.faint).child(about)),
            )
            .child(end.flex_none().list())
    }
}

impl Render for AddModels {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let setup = self.setup.read(cx);
        let Some(provider) = setup.provider(self.provider).cloned() else {
            return div().into_any_element();
        };
        let provider_name = provider.name.clone();
        let query = self.search.read(cx).value();
        let query = query.trim().to_owned();
        let place = |id: &str| provider.models.iter().position(|model| model.id == id);

        let (mut offers, mut is_listed, mut left) = (Vec::new(), false, 0);
        let mut state = None;
        match setup.listing(self.provider).map(|listing| &listing.outcome) {
            None | Some(None) => {
                let asking = div()
                    .h_flex()
                    .gap(px(8.))
                    .child(Spinner::new())
                    .child(spoken(l.asking(&provider_name)).list().text_color(p.soft));
                state = Some(asking.into_any_element());
            }
            Some(Some(Err(error))) => {
                let provider = self.provider;
                let again = {
                    let setup = self.setup.clone();
                    button("again", l.pick("Try again", "再试一次")).on_click(move |_, _, cx| {
                        setup.update(cx, |setup, cx| setup.list_models(provider, cx));
                    })
                };
                let (desk, name) = (self.desk.clone(), &provider_name);
                let look = setup.trouble_of_provider(provider).map(|_| {
                    button("provider", l.look_at(name)).on_click(move |_, _, cx| {
                        desk.update(cx, |desk, cx| {
                            desk.open_settings(Spot::Provider(provider), cx);
                        });
                    })
                });
                let failed = div()
                    .v_flex()
                    .items_start()
                    .gap(px(10.))
                    .child(problem_note(l.call_error(error), cx))
                    .child(div().flex().gap(px(8.)).child(again).children(look));
                state = Some(failed.into_any_element());
            }
            Some(Some(Ok(models))) => {
                is_listed = models.iter().any(|model| model.id == query);
                let mut found: Vec<_> = models
                    .iter()
                    .filter_map(|model| Some((fit(&query, &model.name, &model.id)?, model)))
                    .collect();
                // The best come first, and those that fit equally well stay in order.
                found.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
                let shown = if self.all { usize::MAX } else { ENOUGH };
                left = found.len().saturating_sub(shown);
                offers = found
                    .into_iter()
                    .take(shown)
                    .map(|(_, it)| it.clone())
                    .collect();
                if models.is_empty() {
                    let none = l.pick(
                        "The provider lists no models. Type the id of the one you want.",
                        "服务商没有列出任何模型。请直接输入想用的模型的 ID。",
                    );
                    state = Some(spoken(none).list().text_color(p.soft).into_any_element());
                }
            }
        }

        // Whatever the list says, the user may know better.
        let by_hand = (!query.is_empty() && !is_listed).then(|| {
            let about = l.pick(
                "This very id, though it is not listed",
                "列表里没有，按这个 ID 添加",
            );
            let model = Model::new(query.clone());
            self.offer(usize::MAX, &model, about.into(), place(&query), l, cx)
                .into_any_element()
        });
        let rows: Vec<_> = offers
            .iter()
            .enumerate()
            .map(|(nth, model)| {
                let about = l.about_model(model);
                self.offer(nth, model, about, place(&model.id), l, cx)
                    .into_any_element()
            })
            .collect();
        let more = (left > 0).then(|| {
            button("all", l.show_more(left)).on_click(cx.listener(|page, _, _, cx| {
                page.all = true;
                cx.notify();
            }))
        });
        let name = l.pick("Name or id of a model", "模型的名称或 ID");
        div()
            .v_flex()
            .gap(px(14.))
            .child(way_back(
                Spot::Provider(self.provider),
                provider_name.clone(),
                &self.desk,
                cx,
            ))
            .child(head(
                l.pick("Add models", "添加模型"),
                l.pick(
                    "Choose from the provider's list, or type an id that is not in it.",
                    "从服务商的列表里选，或者输入列表里没有的 ID。",
                ),
                cx,
            ))
            .child(text_field(&self.search, name, cx))
            .children(state)
            .child(div().v_flex().mx(px(-10.)).children(by_hand).children(rows))
            .children(more.map(|more| div().flex().child(more)))
            .into_any_element()
    }
}

/// A number of tokens in short: 200K or 1M.
fn short(tokens: u64) -> String {
    match tokens {
        ..1000 => tokens.to_string(),
        1000..1_000_000 => format!("{}K", tokens / 1000),
        _ => {
            let millions = format!("{:.1}", tokens as f64 / 1e6);
            format!("{}M", millions.trim_end_matches(".0"))
        }
    }
}

impl Language {
    fn about_model(self, model: &Model) -> SharedString {
        let context = model.context_window.map(|tokens| match self {
            Self::English => format!("{} context", short(tokens)),
            Self::Chinese => format!("{} 上下文", short(tokens)),
        });
        joined([Some(model.id.clone()), context].into_iter().flatten())
    }

    fn options(self, count: usize) -> SharedString {
        match (self, count) {
            (Self::English, 1) => "1 option".into(),
            (Self::English, _) => format!("{count} options").into(),
            (Self::Chinese, _) => format!("{count} 个选项").into(),
        }
    }

    fn add_models_to(self, provider: &str) -> SharedString {
        match self {
            Self::English => format!("Add models of {provider}"),
            Self::Chinese => format!("添加 {provider} 的模型"),
        }
        .into()
    }

    fn test_with(self, model: &str) -> SharedString {
        match self {
            Self::English => format!("Test with {model}"),
            Self::Chinese => format!("用 {model} 测试"),
        }
        .into()
    }

    fn asking(self, provider: &str) -> SharedString {
        match self {
            Self::English => format!("Asking {provider} for its models…"),
            Self::Chinese => format!("正在向 {provider} 询问它的模型……"),
        }
        .into()
    }

    fn add_named(self, model: &str) -> SharedString {
        match self {
            Self::English => format!("Add {model}"),
            Self::Chinese => format!("添加 {model}"),
        }
        .into()
    }

    fn added_named(self, model: &str) -> SharedString {
        match self {
            Self::English => format!("{model}, added"),
            Self::Chinese => format!("{model}，已添加"),
        }
        .into()
    }

    fn show_more(self, count: usize) -> SharedString {
        match self {
            Self::English => format!("Show {count} more"),
            Self::Chinese => format!("再显示 {count} 个"),
        }
        .into()
    }
}
