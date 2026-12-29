//! What the user finds while nothing is open: choose a project and an optional task work mode,
//! write what to build, and press Enter — Mia opens the project's unified Room and spawns the
//! lead and specialists from role templates automatically.

use gpui_kit::{
    component::{
        Disableable as _, StyledExt as _, WindowExt as _,
        button::ButtonVariants as _,
        input::{InputEvent, InputState},
    },
    prelude::*,
    *,
};
use mia_domain::{Animal, Character, Person, ProjectCommand, WishedMission, Words};

use super::new_session::Beginning;
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Icon, Measures as _, STRONG, Surfaces as _,
    TextSize as _,
    album::Thing,
    bot::{BUILTIN_IDS, builtin_position},
    bust, choice, circle,
    conversation::project_room_mention_candidates,
    form, heading, icon_button, main_button, main_icon_button,
    mission::task_mode_choice,
    pt, radius, small_button, spoken, text_field,
    window::{
        desk::{Desk, Page, Spot},
        pane::Content,
    },
    words_field::{WordsField, Wrote},
};

/// How many lines the field shows before it scrolls.
const LINES: usize = 8;

/// Built-in specialist chips previewed quietly below the start field.
const PREVIEW_ROLES: usize = 6;

pub fn open(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| Start::new(desk, window, cx)).into()
}

struct Start {
    desk: Entity<Desk>,
    beginning: Entity<Beginning>,
    words: Entity<WordsField>,
    wish: Option<WishedMission>,
    is_sending: bool,
    /// On a brand-new install, whether the user chose to connect to another computer instead.
    connects_elsewhere: bool,
    device_name: Entity<InputState>,
    pairing_code: Entity<InputState>,
    connecting: bool,
    connect_problem: Option<String>,
    was_showing: bool,
    _connecting_task: Option<Task<()>>,
}

impl Start {
    fn new(desk: &Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let beginning = cx.new(|cx| Beginning::for_start(desk, window, cx));
        cx.observe(&beginning, |_, _, cx| cx.notify()).detach();
        let host = desk.read(cx).host().clone();
        let desk_mentions = desk.clone();
        let beginning_mentions = beginning.clone();
        let words = cx.new(|cx| {
            let mut field =
                WordsField::with_hint(LINES, |l| l.example_of_a_wish(), &host, window, cx);
            field.set_mentions(move |cx| {
                let project = beginning_mentions.read(cx).trusted_project(cx);
                let workbench = desk_mentions.read(cx).workbench();
                project_room_mention_candidates(project, workbench, cx.language())
            });
            field
        });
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

        let device_name = cx.new(|cx| InputState::new(window, cx).default_value("Laptop"));
        let pairing_code = cx.new(|cx| InputState::new(window, cx).placeholder("mia1-…"));
        cx.subscribe_in(
            &pairing_code,
            window,
            |start, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => start.connect(window, cx),
                InputEvent::Change => {
                    start.connect_problem = None;
                    cx.notify();
                }
                _ => {}
            },
        )
        .detach();
        let mut start = Self {
            desk: desk.clone(),
            beginning,
            words,
            wish: None,
            is_sending: false,
            connects_elsewhere: false,
            device_name,
            pairing_code,
            connecting: false,
            connect_problem: None,
            was_showing: true,
            _connecting_task: None,
        };
        start.apply_start_project(window, cx);
        cx.observe_in(desk, window, |start, _, window, cx| {
            start.follow(window, cx)
        })
        .detach();
        start
    }

    fn apply_start_project(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.desk.read(cx).has_start_project() {
            return false;
        }
        if let Some(project) = self.desk.update(cx, |desk, _| desk.take_start_project()) {
            (self.beginning).update(cx, |it, cx| it.select_project(project, window, cx));
            return true;
        }
        false
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked_project = self.apply_start_project(window, cx);
        let showing = {
            let desk = self.desk.read(cx);
            desk.page() == Some(Page::Start) || (desk.page().is_none() && desk.shows_start())
        };
        if showing && (!self.was_showing || picked_project) && !window.has_active_dialog(cx) {
            let focus = if self.is_brand_new(cx) && self.connects_elsewhere {
                self.pairing_code.focus_handle(cx)
            } else {
                self.words.focus_handle(cx)
            };
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        self.was_showing = showing;
    }

    fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.connecting {
            return;
        }
        let code = self.pairing_code.read(cx).value().trim().to_owned();
        if code.is_empty() {
            return;
        }
        let name = self.device_name.read(cx).value().trim().to_owned();
        let name = if name.is_empty() {
            "Laptop".into()
        } else {
            name
        };
        self.connecting = true;
        self.connect_problem = None;
        cx.notify();
        let host = self.desk.read(cx).host().clone();
        let task = host.connect_device(&name, &code, cx);
        self._connecting_task = Some(cx.spawn_in(window, async move |this, cx| {
            let outcome = task.await;
            this.update_in(cx, |this, _, cx| {
                this.connecting = false;
                if let Err(problem) = outcome {
                    this.connect_problem = Some(problem);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn is_brand_new(&self, cx: &App) -> bool {
        let desk = self.desk.read(cx);
        let wb = desk.workbench();
        desk.host().is_here()
            && wb.projects.is_empty()
            && wb.bots.is_empty()
            && wb.sessions.is_empty()
    }

    fn where_choice(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let selected = usize::from(self.connects_elsewhere);
        let this = cx.weak_entity();
        choice(
            "where-to-work",
            [l.work_here(), l.connect_to_another_computer()],
            selected,
            move |nth, window, cx| {
                this.update(cx, |this, cx| {
                    this.connects_elsewhere = nth == 1;
                    this.connect_problem = None;
                    if this.connects_elsewhere {
                        this.pairing_code
                            .update(cx, |input, cx| input.focus(window, cx));
                    } else {
                        window.focus(&this.words.focus_handle(cx), cx);
                    }
                    cx.notify();
                })
                .ok();
            },
            cx,
        )
    }

    fn connect_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let has_code = !self.pairing_code.read(cx).value().trim().is_empty();
        let label = if self.connecting {
            l.connecting_device()
        } else {
            l.connect_device()
        };
        let connect_btn = main_button("connect-device", label)
            .disabled(self.connecting || !has_code)
            .on_click(cx.listener(|this, _, window, cx| this.connect(window, cx)));
        let lines = [
            FormLine::new(
                l.name_of_this_device(),
                text_field(&self.device_name, l.name_of_this_device(), cx),
            ),
            FormLine::new(
                l.pairing_code(),
                text_field(&self.pairing_code, l.pairing_code(), cx),
            ),
        ];
        div()
            .id("connect-elsewhere")
            .test_support()
            .v_flex()
            .max_w(pt(580.))
            .gap(pt(12.))
            .child(heading(l.connect_to_another_computer()).greeting())
            .child(
                spoken(l.enter_pairing_code_about())
                    .reading()
                    .text_color(p.soft),
            )
            .child(form(lines, cx))
            .children(self.connect_problem.as_ref().map(|problem| {
                div()
                    .id("connect-problem")
                    .role(Role::Alert)
                    .aria_label(problem.clone())
                    .test_support()
                    .list()
                    .font_weight(STRONG)
                    .text_color(p.red.text)
                    .child(spoken(problem.clone()))
            }))
            .child(div().h_flex().justify_end().child(connect_btn))
    }

    /// Sends `ProjectCommand::Say` to the chosen trusted project and opens its unified Room.
    fn begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_sending {
            return;
        }
        let Some(project) = self.beginning.read(cx).trusted_project(cx) else {
            return;
        };
        let words = Words {
            wish: self.wish,
            ..self.words.read(cx).said(cx)
        };
        if words.is_empty() {
            return;
        }
        self.is_sending = true;
        cx.notify();
        let command = ProjectCommand::Say { project, words };
        let sent = self.desk.update(cx, |desk, cx| desk.order(command, cx));
        cx.spawn_in(window, async move |start, cx| {
            let ok = sent.await;
            start
                .update_in(cx, |start, window, cx| {
                    start.is_sending = false;
                    if ok {
                        start.wish = None;
                        start
                            .words
                            .update(cx, |field, cx| field.write(Words::default(), window, cx));
                        start
                            .desk
                            .update(cx, |desk, cx| desk.open(Content::Room { project }, cx));
                    }
                    cx.notify();
                })
                .ok();
        })
        .detach();
    }

    fn field(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let has_words = !self.words.read(cx).is_empty(cx);
        let (projects, hurdle, is_ready) = self.beginning.update(cx, |it, cx| {
            let hurdle = it.hurdle(cx).map(IntoElement::into_any_element);
            let projects = it.projects(cx);
            let is_ready = !self.is_sending && it.trusted_project(cx).is_some();
            (projects, hurdle, is_ready)
        });
        let this = cx.weak_entity();
        let mode = task_mode_choice(
            self.wish,
            move |wish, _, cx| {
                this.update(cx, |start, cx| {
                    start.wish = wish;
                    cx.notify();
                })
                .ok();
            },
            cx,
        );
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
                            .flex_wrap()
                            .gap(pt(6.))
                            .child(add)
                            .child(div().w(pt(160.)).child(projects.w_full()))
                            .child(mode)
                            .child(div().flex_1())
                            .child(begin),
                    ),
            )
            .children(hurdle)
    }

    /// Quiet strip below the field showing built-in role pills and the link to Bot templates.
    fn roles_strip(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let pills = BUILTIN_IDS[..PREVIEW_ROLES]
            .iter()
            .filter_map(|id| builtin_position(id, l))
            .map(|position| {
                spoken(position)
                    .px(pt(8.))
                    .py(pt(2.))
                    .rounded(radius::CONTROL)
                    .bg(p.quiet)
                    .label()
                    .text_color(p.soft)
            });
        let desk = self.desk.clone();
        let manage = small_button("manage-templates", l.manage_templates())
            .ghost()
            .icon(Icon::Team.regular())
            .on_click(move |_, _, cx| {
                desk.update(cx, |desk, cx| desk.open_settings(Spot::Templates, cx));
            });
        let desk_direct = self.desk.clone();
        let direct = small_button("direct-session", l.direct_session())
            .ghost()
            .icon(Icon::NewSession.regular())
            .on_click(move |_, window, cx| {
                super::new_session::open(&desk_direct, window, cx);
            });
        div()
            .h_flex()
            .flex_none()
            .flex_wrap()
            .justify_between()
            .gap(pt(8.))
            .mt(pt(14.))
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .gap(pt(6.))
                    .child(
                        spoken(l.roles_ready_on_demand())
                            .second()
                            .text_color(p.faint),
                    )
                    .children(pills),
            )
            .child(
                div()
                    .h_flex()
                    .flex_none()
                    .flex_wrap()
                    .gap(pt(4.))
                    .child(direct)
                    .child(manage),
            )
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
        let is_new = self.is_brand_new(cx);
        let switcher = is_new.then(|| {
            div()
                .h_flex()
                .flex_none()
                .pb(pt(16.))
                .child(self.where_choice(cx))
        });
        if is_new && self.connects_elsewhere {
            return div()
                .id("start")
                .v_flex()
                .size_full()
                .overflow_y_scroll()
                .px(pt(16.))
                .py(pt(24.))
                .child(div().flex_1())
                .child(
                    div()
                        .v_flex()
                        .w_full()
                        .max_w(pt(580.))
                        .mx_auto()
                        .children(switcher)
                        .child(self.connect_card(cx)),
                )
                .child(div().flex_1());
        }
        let has_room = cx.points(window.viewport_size().width) >= ROOM_FOR_CROWD;
        let greeting = div()
            .flex_1()
            .min_w_0()
            .pb(pt(16.))
            .child(heading(l.what_to_do_today()).greeting())
            .child(spoken(l.how_to_begin()).reading().text_color(p.soft));
        let field = self.field(cx);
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
                    .v_flex()
                    .w_full()
                    .max_w(pt(820.))
                    .mx_auto()
                    .children(switcher)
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
                    .child(self.roles_strip(cx)),
            )
            .child(div().flex_1())
    }
}
