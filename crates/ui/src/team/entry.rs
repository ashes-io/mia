//! Those who can do a duty: who each is, with which model, and what it is good for.

use std::rc::Rc;

use gpui_kit::{
    base,
    component::{
        StyledExt as _,
        input::{InputEvent, InputState},
        menu::{DropdownMenu as _, PopupMenuItem},
        popover::{Popover, PopoverState},
    },
    prelude::*,
    *,
};
use jiff::{Timestamp, tz::TimeZone};
use mia_domain::{AgentChoice, Selection, TeamEntry, Who, WhyNot};

use super::People;
use crate::{
    ActiveLanguage as _, ActivePalette as _, Effort, Icon, KeyboardRing as _, Language,
    Measures as _, Sign, TextSize as _, agent_tile, bot::models_or_note, hint, icon_button,
    picture_button, portrait, pt, radius, sign, small_button, spoken, tall_model_control,
    text_field, under, window::desk::Desk,
};

type OnChange = Rc<dyn Fn(Vec<TeamEntry>, &mut Window, &mut App)>;

/// Those who can do a duty, in order, with a way to add another. `on_change` gets them as the user
/// wants them.
pub fn entries(
    desk: &Entity<Desk>,
    people: &Rc<People>,
    entries: &[TeamEntry],
    on_change: impl Fn(Vec<TeamEntry>, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let p = cx.palette();
    let on_change: OnChange = Rc::new(on_change);
    let controls = entries.iter().enumerate().map(|(nth, _)| {
        let or = (nth > 0).then(|| {
            let or = div().second().text_color(p.faint);
            or.child(cx.language().or_else())
        });
        let control = EntryControl(Chosen {
            desk: desk.clone(),
            people: people.clone(),
            entries: entries.to_vec(),
            nth,
            on_change: on_change.clone(),
        });
        div()
            .h_flex()
            .min_w_0()
            .max_w_full()
            .gap(pt(8.))
            .children(or)
            .child(control)
    });
    div()
        .h_flex()
        .flex_wrap()
        .gap_x(pt(8.))
        .gap_y(pt(6.))
        .children(controls)
        .child(another(people, entries, on_change.clone(), cx))
}

/// Adds somebody who does the duty if none of the others can.
fn another(
    people: &Rc<People>,
    entries: &[TeamEntry],
    on_change: OnChange,
    cx: &App,
) -> impl IntoElement + use<> {
    let (people, entries) = (people.clone(), entries.to_vec());
    let name = cx.language().add_another_entry();
    icon_button("another", Icon::Add.regular(), name).dropdown_menu(crate::live_menu(
        move |menu, l, _, cx| {
            let is_new = |who: &Who| match who {
                // The same agent can be there with another model.
                Who::Agent(_) => true,
                Who::AsTheBot | Who::Bot(_) => entries.iter().all(|entry| entry.who != *who),
            };
            let all = candidates(&people).into_iter().filter(is_new);
            all.fold(menu.min_w(cx.pixels(pt(170.))), |menu, who| {
                let (people, look) = (people.clone(), who.clone());
                let name = l.somebody(&who, &people);
                let item = PopupMenuItem::element({
                    let name = name.clone();
                    move |_, cx| {
                        let picture = Look::of(&look, &people, cx).picture;
                        div()
                            .h_flex()
                            .gap(pt(8.))
                            .child(div().text_color(cx.palette().soft).child(picture))
                            .child(name.clone())
                    }
                });
                let (mut entries, on_change) = (entries.clone(), on_change.clone());
                entries.push(who.into());
                menu.item(
                    item.accessibility_label(name)
                        .on_click(move |_, window, cx| on_change(entries.clone(), window, cx)),
                )
            })
        },
    ))
}

/// How somebody is shown.
struct Look {
    picture: AnyElement,
    name: SharedString,
    effort: Option<Effort>,
}

impl Look {
    /// An agent goes by its model, because its tile already says which one it is.
    fn of(who: &Who, people: &People, cx: &App) -> Self {
        let l = cx.language();
        let size = pt(15.);
        let unknown = |name: SharedString| Self {
            picture: Icon::Agent.regular().size(size).into_any_element(),
            name,
            effort: None,
        };
        match who {
            Who::AsTheBot => unknown(l.as_the_bot().into()),
            Who::Bot(id) => match people.bot(*id) {
                Some(bot) => Self {
                    picture: portrait(bot.portrait, size).into_any_element(),
                    name: l.bot(bot).into(),
                    effort: None,
                },
                None => unknown(l.someone_who_is_gone().into()),
            },
            Who::Agent(choice) => {
                let Some(profile) = people.profile(&choice.agent) else {
                    return unknown(choice.agent.0.clone().into());
                };
                let (model, selection) = people.runs(choice);
                let name = match (&selection.model, model) {
                    (None, _) => profile.name.clone(),
                    (Some(_), Some(model)) => model.name.clone(),
                    (Some(id), None) => id.clone(),
                };
                Self {
                    picture: agent_tile(profile.tile, size).into_any_element(),
                    name: name.into(),
                    effort: model.and_then(|model| Effort::of(model, &selection)),
                }
            }
        }
    }

    fn words(&self) -> Vec<SharedString> {
        let effort = self.effort.as_ref().map(|effort| effort.word.clone());
        [self.name.clone()].into_iter().chain(effort).collect()
    }

    fn drawn(self, cx: &App) -> Div {
        let p = cx.palette();
        let effort = self.effort.map(|effort| {
            let word = div().text_color(p.soft).child(effort.word.clone());
            div()
                .h_flex()
                .flex_none()
                .gap(pt(6.))
                .child(effort.bars(cx))
                .child(word)
        });
        div()
            .h_flex()
            .min_w_0()
            .gap(pt(7.))
            .second()
            .text_color(p.ink)
            .child(div().flex_none().text_color(p.soft).child(self.picture))
            .child(div().min_w_0().truncate().child(self.name))
            .children(effort)
    }
}

/// Everybody who can be chosen: whoever is like the bot, every agent, and every bot of the user.
fn candidates(people: &People) -> Vec<Who> {
    let agents = people.profiles.iter().map(|profile| {
        Who::Agent(AgentChoice {
            agent: profile.id.clone(),
            selection: Selection::default(),
        })
    });
    let bots = people.bots.iter().map(|bot| Who::Bot(bot.id));
    [Who::AsTheBot]
        .into_iter()
        .chain(agents)
        .chain(bots)
        .collect()
}

fn is_same(one: &Who, other: &Who) -> bool {
    match (one, other) {
        (Who::Agent(one), Who::Agent(other)) => one.agent == other.agent,
        _ => one == other,
    }
}

/// Shows an entry, what it is good for and why it cannot work now. Pressed, it opens the one
/// control for all of that.
#[derive(IntoElement)]
struct EntryControl(Chosen);

/// One entry among those of its duty.
#[derive(Clone)]
struct Chosen {
    desk: Entity<Desk>,
    people: Rc<People>,
    entries: Vec<TeamEntry>,
    nth: usize,
    on_change: OnChange,
}

impl RenderOnce for EntryControl {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let (l, p) = (cx.language(), cx.palette());
        let Self(chosen) = self;
        let (people, entry) = (&chosen.people, chosen.entry());
        let look = Look::of(&entry.who, people, cx);
        let good_for = Some(SharedString::from(&entry.good_for)).filter(|it| !it.is_empty());
        let why_not = people.staff().why_not(&entry.who);
        let why_not = why_not.map(|why| (sign_of(&why), l.why_not(&why, people.now)));

        let beside = [good_for.clone(), why_not.as_ref().map(|it| it.1.clone())];
        let aside = |words: SharedString| div().second().text_color(p.faint).child(words);
        div()
            .h_flex()
            .flex_wrap()
            .min_w_0()
            .max_w_full()
            .gap_x(pt(6.))
            .child(chosen.pill(look, beside.into_iter().flatten(), cx))
            .children(good_for.map(aside))
            .children(why_not.map(|(what, words)| {
                div()
                    .h_flex()
                    .gap(pt(4.))
                    .child(sign(what, pt(12.), cx))
                    .child(aside(words))
            }))
    }
}

/// The one of these entries who does the duty, as what `runs` then. Pressed, it opens the control
/// for that entry.
pub fn whoever_does_it(
    desk: &Entity<Desk>,
    people: &Rc<People>,
    entries: &[TeamEntry],
    (nth, runs): (usize, Option<&AgentChoice>),
    on_change: impl Fn(Vec<TeamEntry>, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Popover {
    let chosen = Chosen {
        desk: desk.clone(),
        people: people.clone(),
        entries: entries.to_vec(),
        nth,
        on_change: Rc::new(on_change),
    };
    let look = match (&chosen.entry().who, runs) {
        (Who::AsTheBot | Who::Agent(_), Some(runs)) => {
            Look::of(&Who::Agent(runs.clone()), people, cx)
        }
        (who, _) => Look::of(who, people, cx),
    };
    chosen.pill(look, [], cx)
}

impl Chosen {
    fn entry(&self) -> &TeamEntry {
        &self.entries[self.nth]
    }

    /// The button that opens the control. Its name ends with what stands `beside` it.
    fn pill(self, look: Look, beside: impl IntoIterator<Item = SharedString>, cx: &App) -> Popover {
        let words: Vec<_> = look.words().into_iter().chain(beside).collect();
        let words: Vec<&str> = words.iter().map(|it| it.as_ref()).collect();
        let trigger = picture_button("entry", cx.language().row(&words))
            .child(look.drawn(cx))
            .child(
                Icon::Down
                    .regular()
                    .size(pt(11.))
                    .text_color(cx.palette().faint),
            );
        Popover::new(("entry", self.nth))
            .trigger(trigger)
            .p(pt(10.))
            .content(move |_, window, cx| self.draw(window, cx))
    }

    /// Tells how the entries are to be.
    fn change(
        &self,
        change: impl FnOnce(&mut Vec<TeamEntry>, usize),
        window: &mut Window,
        cx: &mut App,
    ) {
        let mut entries = self.entries.clone();
        change(&mut entries, self.nth);
        (self.on_change)(entries, window, cx);
    }

    fn draw(&self, window: &mut Window, cx: &mut Context<PopoverState>) -> Div {
        div()
            .flex()
            .w(pt(420.))
            .gap(pt(12.))
            .text_color(cx.palette().ink)
            .child(self.who(cx))
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(pt(10.))
                    .child(self.how(window, cx))
                    .child(self.what_for(window, cx))
                    .child(self.place(cx)),
            )
    }

    /// Everybody it could be.
    fn who(&self, cx: &App) -> impl IntoElement + use<> {
        let (l, p) = (cx.language(), cx.palette());
        let staff = self.people.staff();
        let rows = candidates(&self.people).into_iter().enumerate();
        let rows = rows.map(|(nth, who)| {
            let is_it = is_same(&who, &self.entry().who);
            let name = l.somebody(&who, &self.people);
            let kind = match &who {
                Who::Bot(_) => Some(l.a_bot()),
                _ => None,
            };
            let why_not = staff
                .why_not(&who)
                .map(|why| l.why_not(&why, self.people.now));
            let note = why_not.or(kind.map(Into::into));
            let picture = Look::of(&who, &self.people, cx).picture;
            let words = [Some(name.clone()), note.clone()];
            let words: Vec<&str> = words.iter().flatten().map(|it| it.as_ref()).collect();
            let chosen = self.clone();
            base::Radio::new(nth)
                .accessibility_label(l.row(&words))
                .checked(is_it)
                .on_change(move |_, _, window, cx| {
                    chosen.change(|all, nth| all[nth].who = who.clone(), window, cx);
                })
                .keyboard_ring(cx)
                .h_flex()
                .flex_none()
                .w_full()
                .h(pt(30.))
                .px(pt(8.))
                .gap(pt(8.))
                .rounded(radius::CONTROL)
                .cursor_pointer()
                .map(|row| match is_it {
                    true => row.bg(p.quiet),
                    false => row.hover(|row| row.bg(p.hover)),
                })
                .child(div().flex_none().text_color(p.soft).child(picture))
                .child(div().min_w_0().flex_1().truncate().list().child(name))
                .children(note.map(|note| {
                    div()
                        .max_w(relative(0.5))
                        .truncate()
                        .label()
                        .text_color(p.faint)
                        .child(note)
                }))
        });
        base::RadioGroup::new("who")
            .aria_label(l.who_does_it())
            .v_flex()
            .flex_none()
            .w(pt(168.))
            .max_h(pt(300.))
            .overflow_y_scroll()
            .gap(pt(1.))
            .children(rows)
    }

    /// The model with its options, where there is something to choose.
    fn how(&self, window: &mut Window, cx: &mut App) -> AnyElement {
        let l = cx.language();
        let about = |words: &'static str| {
            let words = spoken(words).list().text_color(cx.palette().soft);
            words.into_any_element()
        };
        let choice = match &self.entry().who {
            Who::AsTheBot => return about(l.what_as_the_bot_means()),
            Who::Bot(_) => return about(l.a_bot_takes_part()),
            Who::Agent(choice) => choice.clone(),
        };
        let Some(profile) = self.people.profile(&choice.agent).cloned() else {
            return div().into_any_element();
        };
        let models = match models_or_note(&self.desk, &profile, cx) {
            Ok(models) => models,
            Err(note) => return note,
        };
        let chosen = self.clone();
        let (agent, selection) = (choice.agent, choice.selection);
        let id = ElementId::Name(agent.0.clone().into());
        let on_change = move |selection, window: &mut Window, cx: &mut App| {
            let agent = agent.clone();
            let who = Who::Agent(AgentChoice { agent, selection });
            chosen.change(|all, nth| all[nth].who = who, window, cx);
        };
        tall_model_control(id, &models, &selection, on_change, window, cx).into_any_element()
    }

    fn what_for(&self, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
        let l = cx.language();
        let field =
            window.use_keyed_state("good-for", cx, |window, cx| GoodFor::new(self, window, cx));
        field.update(cx, |field, cx| field.update(self, window, cx));
        let input = field.read(cx).input.clone();
        under(l.good_for(), text_field(&input, l.good_for(), cx), cx)
    }

    /// Where it stands among the others.
    fn place(&self, cx: &mut Context<PopoverState>) -> impl IntoElement + use<> {
        let l = cx.language();
        let popover = cx.entity();
        // What was here is somewhere else then.
        let act = |change: fn(&mut Vec<TeamEntry>, usize)| {
            let (popover, chosen) = (popover.clone(), self.clone());
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                popover.update(cx, |popover, cx| popover.dismiss(window, cx));
                chosen.change(change, window, cx);
            }
        };
        let forward = (self.nth > 0).then(|| {
            let forward = act(|all, nth| all.swap(nth - 1, nth));
            small_button("forward", l.put_before()).on_click(forward)
        });
        // A duty that nobody else does is done by whoever is like the bot.
        let has_effect = self.entries.len() > 1 || self.entry().who != Who::AsTheBot;
        let remove = has_effect.then(|| {
            let remove = act(|all, nth| drop(all.remove(nth)));
            small_button("remove", l.take_out()).on_click(remove)
        });
        div()
            .h_flex()
            .justify_end()
            .gap(pt(6.))
            .children(forward)
            .children(remove)
    }
}

/// The field that says what an entry is good for.
struct GoodFor {
    input: Entity<InputState>,
    /// What it says, as far as the user has been heard.
    text: String,
    chosen: Chosen,
    _typing: Subscription,
}

impl GoodFor {
    fn new(chosen: &Chosen, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let text = &chosen.entry().good_for;
        let input = cx.new(|cx| InputState::new(window, cx).default_value(text));
        hint(&input, |l| l.good_for_example(), window, cx);
        let typing = cx.subscribe_in(&input, window, |field, input, event, window, cx| {
            let text = input.read(cx).value().trim().to_owned();
            if !matches!(event, InputEvent::Change) || field.text == text {
                return;
            }
            field.text.clone_from(&text);
            let chosen = field.chosen.clone();
            window.defer(cx, move |window, cx| {
                chosen.change(|all, nth| all[nth].good_for = text, window, cx);
            });
        });
        Self {
            input,
            text: text.clone(),
            chosen: chosen.clone(),
            _typing: typing,
        }
    }

    /// Takes in what is chosen now. What is being typed stays, unless that is something else.
    fn update(&mut self, chosen: &Chosen, window: &mut Window, cx: &mut Context<Self>) {
        let (old, new) = (&self.chosen.entry().good_for, &chosen.entry().good_for);
        if old != new && self.text != *new {
            self.text.clone_from(new);
            (self.input).update(cx, |input, cx| input.set_value(new, window, cx));
        }
        self.chosen = chosen.clone();
    }
}

pub fn sign_of(why: &WhyNot) -> Sign {
    match why {
        WhyNot::Limited(_) => Sign::Waiting,
        WhyNot::BotPaused | WhyNot::Shares(_) => Sign::Stopped,
        WhyNot::CannotStart(_) | WhyNot::NoTools | WhyNot::NoSuchModel(_) | WhyNot::BotGone => {
            Sign::Failed
        }
    }
}

impl Language {
    /// What somebody is called who can be chosen.
    pub fn somebody(self, who: &Who, people: &People) -> SharedString {
        match who {
            Who::AsTheBot => self.as_the_bot().into(),
            Who::Agent(choice) => match people.profile(&choice.agent) {
                Some(profile) => profile.name.clone().into(),
                None => choice.agent.0.clone().into(),
            },
            Who::Bot(id) => match people.bot(*id) {
                Some(bot) => self.bot(bot).into(),
                None => self.someone_who_is_gone().into(),
            },
        }
    }

    /// Why somebody else does a duty that was meant for `who`.
    pub fn instead_of(self, who: &Who, why: &WhyNot, people: &People) -> String {
        self.in_place_of(&self.somebody(who, people), &self.why_not(why, people.now))
    }

    /// Why somebody does not do a duty.
    pub fn why_not(self, why: &WhyNot, now: Timestamp) -> SharedString {
        match why {
            WhyNot::CannotStart(obstacle) => self.short_obstacle(obstacle).into(),
            WhyNot::NoTools => self.cannot_use_tools_of_mia().into(),
            WhyNot::NoSuchModel(_) => self.model_is_gone().into(),
            WhyNot::Limited(until) => {
                let until = self.soon(*until, now, &TimeZone::system());
                self.at_its_limit_until(&until).into()
            }
            WhyNot::BotGone => self.bot_is_gone().into(),
            WhyNot::BotPaused => self.bot_is_paused().into(),
            WhyNot::Shares(_) => self.has_much_in_common().into(),
        }
    }
}
