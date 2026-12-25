//! All models, and how a provider gets more of them.

use gpui_kit::{
    base,
    component::{
        StyledExt as _,
        input::{InputEvent, InputState},
        spinner::Spinner,
    },
    prelude::*,
    *,
};
use mia_domain::ProviderId;
use mia_models::{Model, Provider};

use super::{
    page::{Entry, Group, group, page},
    setup::Setup,
    trial::trial,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, KeyboardRing as _, Language, Sign,
    TextSize as _, button, empty_state, form, height, hint, main_button, problem_note, pt, radius,
    sign, spoken, text_field,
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
        let search = search_field(|l| l.search_the_models(), window, cx);
        cx.observe(&search, |_, _, cx| cx.notify()).detach();
        Models {
            desk: desk.clone(),
            setup: setup.clone(),
            search,
        }
    })
    .into()
}

fn search_field(
    example: fn(Language) -> &'static str,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    let field = cx.new(|cx| InputState::new(window, cx));
    hint(&field, example, window, cx);
    field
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
        let page = page(l.models_heading(), l.about_models());
        if providers.is_empty() {
            let desk = self.desk.clone();
            let add = main_button("add-provider", l.add_a_provider()).on_click(move |_, _, cx| {
                desk.update(cx, |desk, cx| desk.open_settings(Spot::NewProvider, cx));
            });
            let none = empty_state(l.no_model_yet(), l.models_need_a_provider(), cx);
            return page.above([none.child(div().pt(pt(12.)).child(add))]);
        }
        let many = providers.iter().map(|it| it.models.len()).sum::<usize>() >= MANY;
        let query = self.search.read(cx).value();
        let query = query.trim();
        let search = many.then(|| {
            let search = text_field(&self.search, l.search_the_models(), cx);
            div().max_w(pt(320.)).child(search)
        });
        let groups = providers.iter().filter_map(|provider| {
            let found: Vec<_> = (0..provider.models.len())
                .filter(|nth| {
                    let model = &provider.models[*nth];
                    fit(query, &model.name, &joined([&model.id, &provider.name])).is_some()
                })
                .collect();
            if found.is_empty() && !query.is_empty() {
                return None;
            }
            let models = models(provider, found, &self.desk, cx);
            let add = add_more(provider, &self.desk, l);
            Some(group(provider.name.clone(), models).action(add))
        });
        let mut groups: Vec<_> = groups.collect();
        let nothing = groups.is_empty().then(|| {
            spoken(l.no_model_is_called_that())
                .list()
                .text_color(cx.palette().faint)
        });
        let second = groups.split_off(groups.len().div_ceil(2));
        page.above(search).above(nothing).left(groups).right(second)
    }
}

/// Models of a provider by their numbers, each leading to its own page.
fn models(
    provider: &Provider,
    which: impl IntoIterator<Item = usize>,
    desk: &Entity<Desk>,
    cx: &App,
) -> Div {
    let l = cx.language();
    let entries = which.into_iter().map(|nth| {
        let model = &provider.models[nth];
        let (desk, spot) = (desk.clone(), Spot::Model(provider.id, nth));
        let open = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            desk.update(cx, |desk, cx| desk.open_settings(spot.clone(), cx));
        };
        let id = ElementId::from((ElementId::Uuid(provider.id.into()), format!("{nth}")));
        let entry = Entry::new(id, model.name.clone(), l.about_model(model), open);
        match model.options.len() {
            0 => entry,
            count => entry.state(None, l.options(count)),
        }
    });
    let entries: Vec<_> = entries.collect();
    match entries.is_empty() {
        true => {
            let none = spoken(l.choose_models_for_mia()).list();
            div().child(none.text_color(cx.palette().soft))
        }
        false => form(entries, cx),
    }
}

fn add_more(provider: &Provider, desk: &Entity<Desk>, l: Language) -> impl IntoElement + use<> {
    let (desk, spot) = (desk.clone(), Spot::AddModels(provider.id));
    button(
        ElementId::from((ElementId::Uuid(provider.id.into()), "add")),
        l.add_models(),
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
) -> Group {
    let l = cx.language();
    let trial = provider.models.first().map(|model| {
        let label = l.test_with(&model.name);
        trial(provider.id, 0, label, setup, |test| test, cx)
    });
    let all = models(provider, 0..provider.models.len(), desk, cx);
    group(l.models_heading(), all)
        .action(add_more(provider, desk, l))
        .below(trial)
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
        let search = search_field(|l| l.name_or_id(), window, cx);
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
                .gap(pt(6.))
                .text_color(p.soft)
                .child(sign(Sign::Done, pt(14.), cx))
                .child(l.added()),
            None => div()
                .h_flex()
                .gap(pt(6.))
                .text_color(p.soft)
                .child(Icon::Add.regular())
                .child(l.add()),
        };
        let (desk, provider) = (self.desk.clone(), self.provider);
        let model_to_add = model.clone();
        let press = cx.listener(move |page, _, _, cx| match added {
            Some(nth) => desk.update(cx, |desk, cx| {
                desk.open_settings(Spot::Model(provider, nth), cx);
            }),
            None => page.add(model_to_add.clone(), cx),
        });
        let row = base::Button::new(("model", nth))
            .accessibility_label(match added {
                Some(_) => l.added_named(&model.name),
                None => l.add_named(&model.name),
            })
            .on_click(press)
            .keyboard_ring(cx)
            .w_full()
            .min_h(height::DOUBLE)
            .px(pt(8.))
            .gap(pt(8.))
            .rounded(radius::CONTROL)
            .hover(|row| row.bg(p.hover))
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().list().truncate().child(model.name.clone()))
                    .child(div().label().truncate().text_color(p.faint).child(about)),
            )
            .child(end.flex_none().list());
        div().p(pt(4.)).child(row)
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
                    .gap(pt(6.))
                    .child(Spinner::new())
                    .child(spoken(l.asking(&provider_name)).list().text_color(p.soft));
                state = Some(asking.into_any_element());
            }
            Some(Some(Err(error))) => {
                let provider = self.provider;
                let again = {
                    let setup = self.setup.clone();
                    button("again", l.try_again()).on_click(move |_, _, cx| {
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
                    .gap(pt(8.))
                    .child(problem_note(l.call_error(error), cx))
                    .child(div().flex().gap(pt(6.)).child(again).children(look));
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
                    let none = l.no_models_are_listed();
                    state = Some(spoken(none).list().text_color(p.soft).into_any_element());
                }
            }
        }

        // Whatever the list says, the user may know better.
        let by_hand = (!query.is_empty() && !is_listed).then(|| {
            let about = l.id_is_not_listed();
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
        let search = text_field(&self.search, l.name_or_id(), cx);
        let models: Vec<_> = by_hand.into_iter().chain(rows).collect();
        page(l.add_models(), l.how_to_find_a_model())
            .back(
                Spot::Provider(self.provider),
                &provider_name,
                &self.desk,
                cx,
            )
            .above([div().max_w(pt(320.)).child(search)])
            .above(state)
            .above((!models.is_empty()).then(|| form(models, cx)))
            .above(more.map(|more| div().flex().child(more)))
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
        let context = (model.context_window).map(|tokens| self.context_of(&short(tokens)));
        joined([Some(model.id.clone()), context].into_iter().flatten()).into()
    }
}
