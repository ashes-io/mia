use std::rc::Rc;

use gpui_kit::{
    component::{
        IndexPath, StyledExt as _,
        searchable_list::{SearchableListItem, SearchableVec},
        select::{SelectEvent, SelectState},
    },
    prelude::*,
    *,
};
use mia_domain::{ModelSpec, OptionSpec, Selection};

use super::{effort, option_control, select};
use crate::{ActiveLanguage as _, ActivePalette as _, Language, TextSize as _, pt};

type Report = Rc<dyn Fn(Selection, &mut Window, &mut App)>;

/// From so many models on, the list has a field to search it.
const MANY: usize = 10;

/// What stands in the place of a model while none is chosen.
#[derive(Clone, Copy, PartialEq)]
enum Unchosen {
    /// The agent or provider takes one, so this can be chosen as well.
    Default,
    /// The user has to choose one.
    Missing,
}

/// Where the names of the parts of a control stand.
#[derive(Clone, Copy, PartialEq)]
enum Names {
    /// At the left.
    Beside,
    /// Each above its part, which has the whole width.
    Above,
}

/// As [`model_control`], where there is no model unless the user chooses one.
pub fn model_choice<Id, OnChange>(
    id: Id,
    models: &[ModelSpec],
    selection: &Selection,
    on_change: OnChange,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<Id, OnChange>
where
    Id: Into<ElementId>,
    OnChange: Fn(Selection, &mut Window, &mut App) + 'static,
{
    let on_change = Rc::new(on_change);
    control(
        id.into(),
        (Unchosen::Missing, Names::Beside),
        models,
        selection,
        on_change,
        window,
        cx,
    )
}

/// The control for a model and its options, one below the other. What is not chosen is left to
/// the agent or provider.
///
/// `on_change` gets the whole choice. Options that another model does not take are dropped with
/// the change to it. The caller keeps the choice, and passes it in again. A model that is not
/// among `models` is shown by its id. `id` has to be different for each control of a view.
pub fn model_control<Id, OnChange>(
    id: Id,
    models: &[ModelSpec],
    selection: &Selection,
    on_change: OnChange,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<Id, OnChange>
where
    Id: Into<ElementId>,
    OnChange: Fn(Selection, &mut Window, &mut App) + 'static,
{
    let on_change = Rc::new(on_change);
    control(
        id.into(),
        (Unchosen::Default, Names::Beside),
        models,
        selection,
        on_change,
        window,
        cx,
    )
}

/// As [`model_control`], with each name above its part, for where the control has a surface of its
/// own. How hard the model thinks is seen at a glance.
pub fn tall_model_control<Id, OnChange>(
    id: Id,
    models: &[ModelSpec],
    selection: &Selection,
    on_change: OnChange,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<Id, OnChange>
where
    Id: Into<ElementId>,
    OnChange: Fn(Selection, &mut Window, &mut App) + 'static,
{
    let on_change = Rc::new(on_change);
    control(
        id.into(),
        (Unchosen::Default, Names::Above),
        models,
        selection,
        on_change,
        window,
        cx,
    )
}

fn control(
    id: ElementId,
    (unchosen, names): (Unchosen, Names),
    models: &[ModelSpec],
    selection: &Selection,
    on_change: Report,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let l = cx.language();
    let picker = window.use_keyed_state((id.clone(), "picker"), cx, |window, cx| {
        Picker::new(models, unchosen, on_change.clone(), window, cx)
    });
    picker.update(cx, |picker, cx| {
        picker.update(models, selection, on_change.clone(), window, cx);
    });
    let name = l.model();
    let model = select(&picker.read(cx).state, name, cx).placeholder(l.choose_a_model());
    let is_missing = unchosen == Unchosen::Missing && selection.model.is_none();
    let taken = options(models, selection.model.as_deref());
    let options: Vec<_> = (taken.into_iter().filter(|_| !is_missing))
        .map(|spec| {
            let on_change = {
                let (selection, spec) = (selection.clone(), spec.id.clone());
                let on_change = on_change.clone();
                move |value, window: &mut Window, cx: &mut App| {
                    let mut selection = selection.clone();
                    match value {
                        Some(value) => selection.options.insert(spec.clone(), value),
                        None => selection.options.remove(&spec),
                    };
                    on_change(selection, window, cx);
                }
            };
            // What is typed for an option of one control is not for that of another.
            let id = ElementId::from((id.clone(), SharedString::from(&spec.id)));
            let value = selection.options.get(&spec.id);
            let control = match effort::levels(spec).filter(|_| names == Names::Above) {
                Some(levels) => {
                    effort::effort_choice(spec, levels, value, on_change, cx).into_any_element()
                }
                None => option_control(id, spec, value, on_change, window, cx).into_any_element(),
            };
            line(spec.label.clone(), control, names, cx)
        })
        .collect();
    let chosen = models
        .iter()
        .find(|it| Some(&it.id) == selection.model.as_ref());
    let is_unknown = chosen.is_some_and(|model| model.options.is_none());
    let unknown = is_unknown.then(|| {
        let words = l.options_are_not_known();
        super::spoken(words).label().text_color(cx.palette().faint)
    });
    div()
        .id(id)
        .v_flex()
        .w_full()
        .gap(match names {
            Names::Beside => pt(6.),
            Names::Above => pt(10.),
        })
        .child(line(name, model, names, cx))
        .children(options)
        .children(unknown)
}

/// A part of the control with its name.
fn line(
    name: impl Into<SharedString>,
    control: impl IntoElement,
    names: Names,
    cx: &App,
) -> AnyElement {
    let p = cx.palette();
    match names {
        Names::Beside => div()
            .h_flex()
            .w_full()
            .gap(pt(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .list()
                    .text_color(p.soft)
                    .child(name.into()),
            )
            .child(div().flex_none().w(relative(0.64)).child(control))
            .into_any_element(),
        Names::Above => under(name, control, cx).into_any_element(),
    }
}

/// A control under its name.
pub fn under(name: impl Into<SharedString>, control: impl IntoElement, cx: &App) -> Div {
    let above = div().px(pt(2.)).label().text_color(cx.palette().faint);
    div()
        .v_flex()
        .w_full()
        .gap(pt(4.))
        .child(above.child(name.into()))
        .child(control)
}

/// The options of a model, or without one those that all models take whose options are known.
fn options<'a>(models: &'a [ModelSpec], chosen: Option<&str>) -> Vec<&'a OptionSpec> {
    let mut known = models
        .iter()
        .filter(|model| chosen.is_none_or(|chosen| model.id == chosen))
        .filter_map(|model| model.options.as_deref());
    let first = known.next().unwrap_or_default();
    let others: Vec<_> = known.collect();
    let is_shared = |spec: &&OptionSpec| others.iter().all(|specs| specs.contains(spec));
    first.iter().filter(is_shared).collect()
}

/// A model in the list. Without an id it stands for whatever the agent takes by itself.
#[derive(Clone, PartialEq)]
struct Offer {
    id: Option<String>,
    name: SharedString,
}

impl SearchableListItem for Offer {
    type Value = Option<String>;

    fn title(&self) -> SharedString {
        self.name.clone()
    }

    fn value(&self) -> &Self::Value {
        &self.id
    }

    fn matches(&self, query: &str) -> bool {
        let query = query.to_lowercase();
        let has = |text: &str| text.to_lowercase().contains(&query);
        has(&self.name) || self.id.as_deref().is_some_and(has)
    }
}

/// The list of models, and what is chosen as far as it knows.
struct Picker {
    state: Entity<SelectState<SearchableVec<Offer>>>,
    offers: Vec<Offer>,
    models: Vec<ModelSpec>,
    selection: Selection,
    unchosen: Unchosen,
    on_change: Report,
    _picks: Subscription,
}

impl Picker {
    fn new(
        models: &[ModelSpec],
        unchosen: Unchosen,
        on_change: Report,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let state = cx.new(|cx| {
            let nothing = SearchableVec::new(Vec::new());
            SelectState::new(nothing, None, window, cx).searchable(models.len() >= MANY)
        });
        let picks = cx.subscribe_in(
            &state,
            window,
            |picker, _, event: &SelectEvent<SearchableVec<Offer>>, window, cx| {
                let SelectEvent::Confirm(chosen) = event;
                if let Some(model) = chosen {
                    picker.pick(model.clone(), window, cx);
                }
            },
        );
        Self {
            state,
            offers: Vec::new(),
            models: Vec::new(),
            selection: Selection::default(),
            unchosen,
            on_change,
            _picks: picks,
        }
    }

    /// Takes in what the caller has now.
    fn update(
        &mut self,
        models: &[ModelSpec],
        selection: &Selection,
        on_change: Report,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.on_change = on_change;
        if self.models != models {
            self.models = models.to_vec();
        }
        let chosen = selection.model.as_deref();
        let offers = cx.language().offers(models, self.unchosen, chosen);
        if self.offers == offers && self.selection == *selection {
            return;
        }
        self.selection.clone_from(selection);
        let chosen = offers.iter().position(|it| it.id == selection.model);
        self.state.update(cx, |state, cx| {
            if self.offers != offers {
                state.set_items(SearchableVec::new(offers.clone()), window, cx);
            }
            let chosen = chosen.map(|nth| IndexPath::default().row(nth));
            state.set_selected_index(chosen, window, cx);
        });
        self.offers = offers;
    }

    fn pick(&mut self, model: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if model == self.selection.model {
            return;
        }
        let taken = options(&self.models, model.as_deref());
        let mut selection = Selection {
            model,
            options: self.selection.options.clone(),
        };
        (selection.options).retain(|id, value| {
            let spec = taken.iter().find(|spec| spec.id == *id);
            spec.is_some_and(|spec| spec.check(value).is_ok())
        });
        let on_change = self.on_change.clone();
        window.defer(cx, move |window, cx| on_change(selection, window, cx));
    }
}

impl Language {
    fn offers(self, models: &[ModelSpec], unchosen: Unchosen, chosen: Option<&str>) -> Vec<Offer> {
        let default = (unchosen == Unchosen::Default).then(|| Offer {
            id: None,
            name: self.default().into(),
        });
        let offer = |model: &ModelSpec| Offer {
            id: Some(model.id.clone()),
            name: model.name.clone().into(),
        };
        let unlisted = chosen.filter(|id| models.iter().all(|model| model.id != **id));
        let unlisted = unlisted.map(|id| Offer {
            id: Some(id.to_owned()),
            name: id.to_owned().into(),
        });
        let listed = models.iter().map(offer);
        default.into_iter().chain(unlisted).chain(listed).collect()
    }
}
