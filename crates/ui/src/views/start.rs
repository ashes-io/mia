//! What the user finds while nothing is open: a field to begin something at once, and bots to ask
//! for what goes on for long.

use gpui_kit::{
    base,
    component::{Disableable as _, StyledExt as _},
    prelude::*,
    *,
};
use mia_domain::{Animal, Character, Person, Words};

use super::{beside_each_other, new_session::Beginning};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, KeyboardRing as _, Measures as _, Surfaces as _,
    TextSize as _,
    album::Thing,
    bot::{Setup, TEMPLATES, free_portraits},
    bust, chip, circle, form, form_name, heading, icon_button, main_icon_button, pt, spoken,
    window::desk::Desk,
    words_field::{WordsField, Wrote},
};

/// How many lines the field shows before it scrolls.
const LINES: usize = 8;

pub fn open(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| Start::new(desk, window, cx)).into()
}

struct Start {
    desk: Entity<Desk>,
    beginning: Entity<Beginning>,
    words: Entity<WordsField>,
    /// Whether how the agent is run stands below the field to be changed.
    shows_setup: bool,
}

impl Start {
    fn new(desk: &Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let beginning = cx.new(|cx| Beginning::new(desk, window, cx));
        cx.observe(&beginning, |_, _, cx| cx.notify()).detach();
        let hint = cx.language().example_of_a_wish();
        let host = desk.read(cx).host().clone();
        let words = cx.new(|cx| WordsField::empty(LINES, hint, &host, window, cx));
        cx.observe(&words, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&words, window, |start, _, event, window, cx| match event {
            Wrote::Go { .. } => start.begin(window, cx),
            Wrote::Refused(refused) => {
                (start.desk).update(cx, |desk, cx| desk.refuse(refused.clone(), cx));
            }
            Wrote::Change => {}
        })
        .detach();
        window.focus(&words.focus_handle(cx), cx);
        Self {
            desk: desk.clone(),
            beginning,
            words,
            shows_setup: false,
        }
    }

    /// The words stay in the field until something has begun with them.
    fn begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.words.read(cx).said(cx);
        let begun = self.beginning.update(cx, |it, cx| it.begin(words, cx));
        cx.spawn_in(window, async move |start, cx| {
            if begun.await {
                start
                    .update_in(cx, |start, window, cx| {
                        start
                            .words
                            .update(cx, |field, cx| field.write(Words::default(), window, cx));
                    })
                    .ok();
            }
        })
        .detach();
    }

    fn field(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let has_words = !self.words.read(cx).is_empty(cx);
        let shows_setup = self.shows_setup;
        let (projects, hurdle, setup, is_ready, lines) = self.beginning.update(cx, |it, cx| {
            let hurdle = it.hurdle(cx).map(IntoElement::into_any_element);
            let lines = shows_setup.then(|| it.setup_lines(false, window, cx));
            let projects = it.projects(cx);
            (projects, hurdle, it.setup(cx), it.is_ready(cx), lines)
        });
        let how = setup.map(|setup| {
            chip("setup", self.how(&setup, cx), cx).on_click(cx.listener(|start, _, _, cx| {
                start.shows_setup = !start.shows_setup;
                cx.notify();
            }))
        });
        let begin = main_icon_button("begin", Icon::Send.filled(), l.begin());
        let begin = circle(begin)
            .disabled(!(is_ready && has_words))
            .on_click(cx.listener(|start, _, _, cx| {
                start.words.update(cx, |words, cx| words.go(false, cx));
            }));
        let add = icon_button("add", Icon::Add.regular(), l.add_files()).on_click(cx.listener(
            |start, _, window, cx| {
                (start.words).update(cx, |words, cx| words.add_files(window, cx));
            },
        ));
        let pictures = WordsField::pictures(&self.words, cx);
        let words = WordsField::text(&self.words, cx)
            .aria_label(l.what_is_to_be_done())
            .appearance(false);
        div()
            .v_flex()
            .flex_none()
            .gap(pt(12.))
            .child(
                div()
                    .v_flex()
                    .p(pt(8.))
                    .gap(pt(8.))
                    .field_card(cx)
                    .children(pictures.map(|it| it.px(pt(8.)).pt(pt(4.))))
                    .child(words)
                    .child(
                        div()
                            .h_flex()
                            .gap(pt(6.))
                            .child(add)
                            .child(div().w(pt(160.)).child(projects.w_full()))
                            .child(div().flex_1())
                            .children(how)
                            .child(begin),
                    ),
            )
            .children(hurdle)
            .children(lines.map(|lines| form(lines, cx)))
    }

    /// Who does it and what they may do, in a few words.
    fn how(&self, setup: &Setup, cx: &App) -> SharedString {
        let agents = self.desk.read(cx).agents().read(cx);
        let profile = agents.profile(&setup.agent.agent);
        let agent = profile.map_or(&setup.agent.agent.0, |profile| &profile.name);
        format!("{agent}, {}", cx.language().permission(setup.permission)).into()
    }

    /// Bots that somebody could begin with, each with whom it would be.
    fn templates(&self, cx: &App) -> Div {
        let l = cx.language();
        let portraits = free_portraits(&self.desk.read(cx).workbench().bots);
        let cards = TEMPLATES.iter().zip(portraits).enumerate();
        let cards = cards.map(|(nth, (template, portrait))| {
            let desk = self.desk.clone();
            let card = base::Button::new(ElementId::named_usize("template", nth))
                .accessibility_label(template.spoken(l))
                .on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.begin_bot(nth, cx)))
                .keyboard_ring(cx);
            template.on_card(card, portrait, cx)
        });
        beside_each_other(cards, pt(240.), TEMPLATES.len())
    }
}

/// Those who look over the edge of the field: how large each of them is, and how far from the
/// first.
const CROWD: [(Character, f32, f32); 6] = [
    (Character::Person(Person::Astronaut), 92., 0.),
    (Character::Animal(Animal::Cat), 84., 70.),
    (Character::Person(Person::Chef), 98., 134.),
    (Character::Person(Person::Elder), 90., 214.),
    (Character::Animal(Animal::Fox), 88., 286.),
    (Character::Person(Person::Star), 94., 356.),
];

/// From this width of the window on, in points, they have room beside the greeting.
const ROOM_FOR_CROWD: f32 = 1060.;

fn crowd() -> impl IntoElement {
    let (_, size, left) = CROWD[CROWD.len() - 1];
    let busts = CROWD.map(|(character, size, left)| {
        let bust = bust(character, pt(size));
        bust.absolute().bottom_0().left(pt(left))
    });
    div()
        .relative()
        .flex_none()
        .w(pt(left + size))
        .h_full()
        .mr(pt(14.))
        .children(busts)
}

impl Render for Start {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let has_room = cx.points(window.viewport_size().width) >= ROOM_FOR_CROWD;
        let greeting = div()
            .flex_1()
            .min_w_0()
            .pb(pt(16.))
            .child(heading(l.what_to_do_today()).greeting())
            .child(spoken(l.how_to_begin()).reading().text_color(p.soft));
        let field = self.field(window, cx);
        div()
            .id("start")
            .v_flex()
            .size_full()
            .overflow_y_scroll()
            .px(pt(16.))
            .py(pt(24.))
            .drag_over::<ExternalPaths>(|over, _, _, cx| over.bg(cx.palette().quiet))
            .on_drop(cx.listener(|start, files: &ExternalPaths, window, cx| {
                (start.words).update(cx, |words, cx| words.add(Thing::files(files), window, cx));
            }))
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_end()
                    .h(pt(98.))
                    .child(greeting)
                    .children(has_room.then(crowd)),
            )
            .child(field)
            .child(
                form_name(l.or_ask_a_bot(), None, cx)
                    .flex_none()
                    .mt(pt(12.)),
            )
            .child(self.templates(cx).flex_none())
            .child(div().flex_1())
    }
}
